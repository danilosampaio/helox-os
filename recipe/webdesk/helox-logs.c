// helox-logs: takes the screenshots and the recordings of the screen that are asked for, and, on a system
// started from a USB stick made for it, keeps them and what the system says on that stick, so that a
// start on a real machine can be looked into afterwards.
//
// Screenshots and recordings, on any system:
//   Ctrl+Alt+S   a screenshot of the whole screen, every program's windows and the pointer included.
//   Ctrl+Alt+R   starts a recording of the screen, and ends it (a bar along the top of the screen is
//                red while it runs).
// The keys are counted by Orbital, which also gives the screen (recipe/orbital/7-screen-capture.patch);
// the desktop's buttons ask for the same through Orbital's list of windows. Each is kept as a file of
// whoever is signed in (the session says who, in /tmp/helox-session-user): a PNG in Pictures, an AVI of
// JPEG frames in Videos. What was kept is named in a file (/tmp/helox-logs.event) for the desktop to
// say so, and whether a recording runs in another (/tmp/helox-logs.status).
//
// The record on the stick. The image for a stick has a partition of its own for this (build-image.sh
// makes it): FAT, with files of a fixed size. Helox has no FAT; this program finds where the files'
// bytes lie on the stick, from the first of them (helox.map), and writes over them, block by block:
//
//   helox.log    text. What is new, once a second, in the console as the kernel keeps it
//                (/scheme/sys/log: its own lines and those of every driver and service) and in the log
//                files of the session (/tmp/*.log, /tmp/webdesk-*/*.log); which programs started and
//                ended; which windows are on the screen; and a line for every picture or recording
//                kept in the archive.
//   media.tar    an archive that members are added to: the screenshots and the recordings, each in a
//                folder named after the start of the system.
//
// The record of a system installed on a disk. Such a system has no stick to write to, unless one with
// that partition is plugged in at its start (it is then used as above). Without one, the same two
// streams are kept in a file of the system's own, /var/helox-record, made at the first start that needs
// it: a sector that says where the two lie (as helox.map does), 32 MB for the text and 256 MB for the
// archive. From Linux, `helox-install record` reads it out of the partition without writing to the disk.
//
// There, every picture and recording is an event with a number (E012, or A012 when nobody asked for
// it), which is in its file's name, drawn in its corner with the time, and in the line the log has for
// it at that moment: so a moment of the log leads to its picture, and a picture to its moment of the
// log. With each one asked for, and at both ends of a recording, helox-report's account of the system
// goes to the log; the desktop offers to take down a few words about it, which reach the log, under
// the event's number, through the desktop's own log file (/tmp/webdesk-NAME/notes.log). By itself a
// screenshot is taken when the console reports a crash or the desktop's window had to be started over
// (helox-report's account goes with it), and one a minute while the screen changes.
// Each start adds to the ones before it. A log that is three quarters full, or an archive that is
// nearly full, is started over.
//
//   helox-logs          from init, as root, until the system ends
//   helox-logs flush    asks the running one to write the log now, and waits for it (before a shutdown)

#include <dirent.h>
#include <fcntl.h>
#include <setjmp.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#include <jpeglib.h>
#include <png.h>

#define SECTOR 512
#define LABEL "HELOX LOGS"
#define FLUSH "/tmp/helox-logs.flush"
#define STATUS "/tmp/helox-logs.status"
#define EVENT "/tmp/helox-logs.event"
#define CONSOLE (1 << 20)
#define OWN "/var/helox-record"
#define OWN_TEXT (32LL << 20)
#define OWN_MEDIA (256LL << 20)

static int disk = -1;
// Whether the stick's log is kept (1), is still looked for (0), or is not to be had (-1); and whether
// its archive takes pictures.
static int stick, archive;

// A file of the stick that is written from its start on: where it lies (in sectors of the partition),
// how long it is, the first sector not yet full, and the bytes in hand for that one.
struct stream {
    long long start, sectors, at;
    unsigned char partial[SECTOR];
    int held;
    unsigned char filler;
};
static struct stream text = { .filler = '\n' }, media = { .filler = 0 };

static long long now_ms(void) {
    struct timespec time;
    clock_gettime(CLOCK_MONOTONIC, &time);
    return time.tv_sec * 1000LL + time.tv_nsec / 1000000;
}

static void pause_for(int milliseconds) {
    struct timespec time = { milliseconds / 1000, milliseconds % 1000 * 1000000L };
    nanosleep(&time, NULL);
}

// Where the needle first lies in the hay, or NULL.
static unsigned char *find(unsigned char *hay, long hay_length, const unsigned char *needle, long needle_length) {
    for (long i = 0; i + needle_length <= hay_length; i++)
        if (hay[i] == needle[0] && memcmp(hay + i, needle, needle_length) == 0) return hay + i;
    return NULL;
}

static int read_at(long long offset, unsigned char *buffer, int length) {
    if (lseek(disk, offset, SEEK_SET) < 0) return -1;
    for (int done = 0; done < length;) {
        int got = read(disk, buffer + done, length - done);
        if (got <= 0) return -1;
        done += got;
    }
    return 0;
}

static int write_at(long long offset, const unsigned char *buffer, int length) {
    if (lseek(disk, offset, SEEK_SET) < 0) return -1;
    for (int done = 0; done < length;) {
        int put = write(disk, buffer + done, length - done);
        if (put <= 0) return -1;
        done += put;
    }
    return 0;
}

// Whether the partition at this path is the one for logs; if so, it stays open.
static int is_log_partition(const char *path) {
    static unsigned char block[64 * SECTOR];
    disk = open(path, O_RDWR | O_CLOEXEC);
    if (disk < 0) return 0;
    // A FAT partition under our name...
    if (read_at(0, block, SECTOR) == 0 && block[510] == 0x55 && block[511] == 0xAA
        && find(block, SECTOR, (const unsigned char *)LABEL, strlen(LABEL))) {
        // ...whose first file, a sector after the tables, says where the others lie.
        for (long long sector = 0; sector < 32768; sector += 64) {
            if (read_at(sector * SECTOR, block, sizeof block) != 0) break;
            for (int i = 0; i < 64; i++) {
                char *map = (char *)block + i * SECTOR;
                if (memcmp(map, "HELOX-MAP-1 ", 12) != 0) continue;
                map[SECTOR - 1] = 0;
                long long log_at, log_bytes, media_at, media_bytes;
                char *log = strstr(map, "\nlog "), *archive = strstr(map, "\nmedia ");
                if (log && archive && sscanf(log, "\nlog %lld %lld", &log_at, &log_bytes) == 2
                    && sscanf(archive, "\nmedia %lld %lld", &media_at, &media_bytes) == 2 && log_bytes >= 2 * SECTOR
                    && media_bytes >= 8 * SECTOR) {
                    text.start = log_at, text.sectors = log_bytes / SECTOR;
                    media.start = media_at, media.sectors = media_bytes / SECTOR;
                    return 1;
                }
            }
        }
    }
    close(disk);
    disk = -1;
    return 0;
}

static int find_log_partition(char *found, size_t size) {
    DIR *schemes = opendir("/scheme");
    if (!schemes) return 0;
    struct dirent *scheme;
    while (disk < 0 && (scheme = readdir(schemes))) {
        // The disks of USB only: a disk inside the machine is never written to from here.
        if (strncmp(scheme->d_name, "disk.usb", 8) != 0) continue;
        char folder[512];
        snprintf(folder, sizeof folder, "/scheme/%s", scheme->d_name);
        DIR *parts = opendir(folder);
        if (!parts) continue;
        struct dirent *part;
        while (disk < 0 && (part = readdir(parts))) {
            if (!strchr(part->d_name, 'p')) continue;
            snprintf(found, size, "%s/%s", folder, part->d_name);
            is_log_partition(found);
        }
        closedir(parts);
    }
    closedir(schemes);
    return disk >= 0;
}

// The record in a file of the system's own (a system installed on a disk): opened, or made first. It is
// laid out as the stick's two files one after the other, behind a sector that says where they are.
static int own_record(void) {
    static unsigned char lines[64 * SECTOR];
    text.start = 1, text.sectors = OWN_TEXT / SECTOR;
    media.start = 1 + text.sectors, media.sectors = OWN_MEDIA / SECTOR;
    disk = open(OWN, O_RDWR | O_CLOEXEC);
    if (disk >= 0) {
        unsigned char block[SECTOR];
        if (read_at(0, block, SECTOR) == 0 && memcmp(block, "HELOX-MAP-1 ", 12) == 0) return 1;
        close(disk);
    }
    // Not there, or not whole (the system ended while it was being made): made anew.
    disk = open(OWN, O_RDWR | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
    if (disk < 0) return 0;
    memset(lines, '\n', sizeof lines);
    int ok = 1;
    for (long long sector = 1; ok && sector < media.start; sector += 64) {
        long long count = media.start - sector < 64 ? media.start - sector : 64;
        ok = write_at(sector * SECTOR, lines, count * SECTOR) == 0;
    }
    // The archive: nothing in it yet, and its last sector written so that the file has its whole length.
    unsigned char zeros[SECTOR] = { 0 };
    ok = ok && write_at(media.start * SECTOR, zeros, SECTOR) == 0 && write_at((media.start + media.sectors - 1) * SECTOR, zeros, SECTOR) == 0;
    // The map last: a file with it is a whole one.
    int said = snprintf((char *)lines, SECTOR, "HELOX-MAP-1 \nlog %lld %lld\nmedia %lld %lld\n", text.start, OWN_TEXT, media.start, OWN_MEDIA);
    memset(lines + said, '\n', SECTOR - said);
    ok = ok && write_at(0, lines, SECTOR) == 0 && fsync(disk) == 0;
    if (!ok) {
        close(disk);
        disk = -1;
        unlink(OWN);
    }
    return ok;
}

// Puts bytes at the end of a stream: the sectors that are full, and the one being filled, with the
// stream's filler for the rest of it. Says whether it could.
static int put(struct stream *to, const unsigned char *bytes, long length) {
    static unsigned char out[64 * SECTOR];
    int done = 1;
    memcpy(out, to->partial, to->held);
    int used = to->held;
    while (length) {
        int kept = used;
        int take = length < (long)sizeof out - used ? (int)length : (int)sizeof out - used;
        memcpy(out + used, bytes, take);
        used += take, bytes += take, length -= take;
        int whole = used / SECTOR, rest = used % SECTOR;
        memset(out + used, to->filler, (SECTOR - rest) % SECTOR);
        // Full, or the stick did not take it: what was in hand before stays in hand.
        if (to->at + whole + (rest ? 1 : 0) > to->sectors
            || write_at((to->start + to->at) * SECTOR, out, (whole + (rest ? 1 : 0)) * SECTOR) != 0) {
            used = kept;
            done = 0;
            break;
        }
        to->at += whole;
        memmove(out, out + whole * SECTOR, rest);
        used = rest;
    }
    memcpy(to->partial, out, used);
    to->held = used;
    return done;
}

// ---------------------------------------------------------------------------------------------------
// The text of the log.

// Text without what only a screen wants (colours, carriage returns) and without runs of empty lines: a
// sector of nothing but line ends is how the end of the log is known.
static int plain(const unsigned char *from, int length, unsigned char *to) {
    int escape = 0, line_ends = 2, count = 0;
    for (int i = 0; i < length; i++) {
        unsigned char c = from[i];
        if (escape) {
            // After the escape character: "[" starts a sequence that ends at a letter, "]" one that
            // ends at a bell (a window title); anything else is the whole of it.
            if (escape == 1) escape = c == '[' ? 2 : c == ']' ? 3 : 0;
            else if (escape == 2 ? c >= 0x40 && c <= 0x7E : c == 0x07) escape = 0;
            else if (c == 0x1B) escape = 1;
            continue;
        }
        if (c == 0x1B) { escape = 1; continue; }
        if (c == '\n') {
            if (++line_ends > 2) continue;
        } else if (c == '\t' || c >= 0x20) line_ends = 0;
        else continue;
        to[count++] = c;
    }
    if (count && to[count - 1] != '\n') to[count++] = '\n';
    return count;
}

static struct tm *utc_now(void) {
    time_t now = time(NULL);
    return gmtime(&now);
}

// One piece of the log: its heading (the time, where it is from), then the text. Says whether the
// stick took it.
static int piece(const char *from, const char *note, const unsigned char *bytes, int length) {
    static unsigned char out[CONSOLE + 512];
    if (stick != 1) return 1;
    struct tm *utc = utc_now();
    int count = snprintf((char *)out, 400, "[%02d:%02d:%02d %s]%s\n", utc->tm_hour, utc->tm_min, utc->tm_sec, from, note);
    count += plain(bytes, length, out + count);
    return put(&text, out, count);
}

// A line of this program's own in the log.
static void note(const char *from, const char *format, ...) {
    char line[600];
    va_list values;
    va_start(values, format);
    int length = vsnprintf(line, sizeof line, format, values);
    va_end(values);
    piece(from, "", (unsigned char *)line, length < (int)sizeof line ? length : (int)sizeof line - 1);
}

static int console(unsigned char *buffer) {
    int file = open("/scheme/sys/log", O_RDONLY);
    if (file < 0) return 0;
    int length = 0, got;
    while (length < CONSOLE && (got = read(file, buffer + length, CONSOLE - length)) > 0) length += got;
    close(file);
    return length;
}

// The log files of the session, each with how much of it is on the stick already.
#define FILES 32
static struct { char path[300]; long long kept; } files[FILES];

static void follow(const char *folder, const char *name) {
    size_t length = strlen(name);
    if (length < 5 || strcmp(name + length - 4, ".log") != 0) return;
    char path[300];
    if (snprintf(path, sizeof path, "%s/%s", folder, name) >= (int)sizeof path) return;
    for (int i = 0; i < FILES; i++) {
        if (strcmp(files[i].path, path) == 0) return;
        if (!files[i].path[0]) {
            strcpy(files[i].path, path);
            return;
        }
    }
}

static void look_for_files(void) {
    DIR *tmp = opendir("/tmp");
    if (!tmp) return;
    struct dirent *entry;
    while ((entry = readdir(tmp))) {
        follow("/tmp", entry->d_name);
        if (strncmp(entry->d_name, "webdesk-", 8) != 0) continue;
        char folder[280];
        snprintf(folder, sizeof folder, "/tmp/%.200s", entry->d_name);
        DIR *inner = opendir(folder);
        if (!inner) continue;
        struct dirent *file;
        while ((file = readdir(inner))) follow(folder, file->d_name);
        closedir(inner);
    }
    closedir(tmp);
}

// The programs that run, as the kernel lists them (a line for each thread: the number of its process
// first, its name last). What started and what ended since the last look goes to the log; not the
// small tools that scripts run all the time.
#define PROGRAMS 512
static struct program { long pid; char name[72]; } running[PROGRAMS], seen[PROGRAMS];
static int running_count = -1;

static int small_tool(const char *name) {
    static const char *tools[] = { "sleep", "ps", "grep", "cut", "sort", "wc", "tr", "head", "od", "cat", "date", "ls", "uname", "free", NULL };
    const char *last = strrchr(name, '/');
    last = last ? last + 1 : name;
    for (int i = 0; tools[i]; i++)
        if (strcmp(last, tools[i]) == 0) return 1;
    return 0;
}

static void watch_programs(void) {
    static char list[1 << 18], changes[8192];
    int file = open("/scheme/sys/context", O_RDONLY);
    if (file < 0) return;
    int length = 0, got;
    while (length < (int)sizeof list - 1 && (got = read(file, list + length, sizeof list - 1 - length)) > 0) length += got;
    close(file);
    list[length] = 0;

    int count = 0;
    for (char *line = strtok(list, "\n"); line; line = strtok(NULL, "\n")) {
        char *end;
        long pid = strtol(line, &end, 10);
        if (end == line) continue;
        char *name = strrchr(line, ' ');
        if (!name || !name[1] || small_tool(name + 1)) continue;
        int known = 0;
        for (int i = 0; i < count && !known; i++) known = seen[i].pid == pid;
        if (known || count == PROGRAMS) continue;
        seen[count].pid = pid;
        snprintf(seen[count].name, sizeof seen[count].name, "%s", name + 1);
        count++;
    }
    if (!count) return;

    int said = 0;
    if (running_count >= 0) {
        for (int i = 0; i < count; i++) {
            int was = 0;
            for (int j = 0; j < running_count && !was; j++) was = running[j].pid == seen[i].pid;
            if (!was && said < (int)sizeof changes - 120) said += snprintf(changes + said, 120, "started %ld %s\n", seen[i].pid, seen[i].name);
        }
        for (int j = 0; j < running_count; j++) {
            int is = 0;
            for (int i = 0; i < count && !is; i++) is = running[j].pid == seen[i].pid;
            if (!is && said < (int)sizeof changes - 120) said += snprintf(changes + said, 120, "ended %ld %s\n", running[j].pid, running[j].name);
        }
    }
    if (said) piece("programs", "", (unsigned char *)changes, said);
    memcpy(running, seen, count * sizeof seen[0]);
    running_count = count;
}

// The windows on the screen, as Orbital lists them (each line: its number, whether it has the keyboard,
// whether it is hidden, its title). The list goes to the log when it is not what it was.
static void watch_windows(void) {
    static char was[4096];
    char list[4096];
    int file = open("/scheme/orbital/windows", O_RDONLY);
    if (file < 0) return;
    int length = read(file, list, sizeof list - 1);
    close(file);
    if (length < 0) return;
    list[length] = 0;
    if (strcmp(list, was) == 0) return;
    strcpy(was, list);
    for (int i = 0; i < length; i++)
        if (list[i] == '\t') list[i] = ' ';
    piece("windows", length ? " (number, has the keyboard, hidden, title)" : " (none)", (unsigned char *)list, length);
}

// ---------------------------------------------------------------------------------------------------
// The archive: members one after the other, each a header of one block and its bytes, filled up to
// whole blocks; two blocks of zeros after the last.

static long long archive_end = -1; // the block where the next member's header goes
static long long member_header = -1; // of the member being written
static long long member_bytes;
static char member_name[100];

static void tar_header(unsigned char *block, const char *name, long long size) {
    memset(block, 0, SECTOR);
    snprintf((char *)block, 100, "%s", name);
    memcpy(block + 100, "0000644\0" "0000000\0" "0000000\0", 24);
    snprintf((char *)block + 124, 12, "%011llo", size);
    snprintf((char *)block + 136, 12, "%011llo", (long long)time(NULL));
    memset(block + 148, ' ', 8);
    block[156] = '0';
    memcpy(block + 257, "ustar\0" "00", 8);
    unsigned sum = 0;
    for (int i = 0; i < SECTOR; i++) sum += block[i];
    snprintf((char *)block + 148, 8, "%06o", sum);
    block[155] = ' ';
}

// Finds the end of the archive, by going from member to member. Says whether it is one.
static int open_archive(void) {
    unsigned char block[SECTOR];
    long long at = 0;
    for (;;) {
        if (at >= media.sectors || read_at((media.start + at) * SECTOR, block, SECTOR) != 0) return 0;
        if (!block[0]) break;
        if (memcmp(block + 257, "ustar", 5) != 0) {
            if (at == 0) return 0;
            break;
        }
        long long size = strtoll((char *)block + 124, NULL, 8);
        at += 1 + (size + SECTOR - 1) / SECTOR;
    }
    // Nearly full: only the note that the image came with stays.
    if (at > media.sectors - media.sectors / 8) {
        unsigned char zeros[2 * SECTOR] = { 0 };
        if (read_at(media.start * SECTOR, block, SECTOR) != 0) return 0;
        at = 1 + (strtoll((char *)block + 124, NULL, 8) + SECTOR - 1) / SECTOR;
        if (write_at((media.start + at) * SECTOR, zeros, sizeof zeros) != 0) return 0;
    }
    archive_end = at;
    return 1;
}

static long long archive_room(void) {
    return !archive || archive_end < 0 ? 0 : (media.sectors - archive_end - 4) * SECTOR;
}

static void begin_member(const char *name) {
    snprintf(member_name, sizeof member_name, "%s", name);
    member_header = archive_end;
    member_bytes = 0;
    media.at = archive_end + 1;
    media.held = 0;
}

static int member_write(const void *bytes, long length) {
    if (!put(&media, bytes, length)) return 0;
    member_bytes += length;
    return 1;
}

// Writes the header of the member in hand, for the bytes it has so far; when it is whole, also the end
// of the archive after it.
static int seal_member(int whole) {
    unsigned char block[2 * SECTOR];
    tar_header(block, member_name, member_bytes);
    int ok = write_at((media.start + member_header) * SECTOR, block, SECTOR) == 0;
    if (whole) {
        long long end = member_header + 1 + (member_bytes + SECTOR - 1) / SECTOR;
        memset(block, 0, sizeof block);
        ok = ok && write_at((media.start + end) * SECTOR, block, sizeof block) == 0;
        if (ok) archive_end = end;
        member_header = -1;
    }
    return ok;
}

// ---------------------------------------------------------------------------------------------------
// The screen, from Orbital.

static int armed; // whether Orbital knows that its keys are kept here
static unsigned shots, records; // how many of each Orbital has counted
static unsigned char *frame, *before; // the screen now, and as it was at the last frame of a recording
static int width, height;

static int orbital(const char *command) {
    int file = open("/scheme/orbital/windows", O_WRONLY);
    if (file < 0) return 0;
    int ok = write(file, command, strlen(command)) > 0;
    close(file);
    return ok;
}

static int counts(unsigned *shot, unsigned *record) {
    char said[128];
    int file = open("/scheme/orbital/capture", O_RDONLY);
    if (file < 0) return 0;
    int length = read(file, said, sizeof said - 1);
    close(file);
    if (length <= 0) return 0;
    said[length] = 0;
    return sscanf(said, "shots %u records %u", shot, record) == 2;
}

// Fetches the screen into `frame`. Says whether it could. What Orbital gives is eight bytes of width
// and height and then the pixels: all of it is read in one piece, from the start, into `whole`, of
// which `frame` is the part after those eight bytes. The size is only known from those eight bytes, so
// the first time, and after the screen changed its size, it is fetched twice.
static unsigned char *whole;

static int grab(void) {
    for (int attempt = 0; attempt < 2; attempt++) {
        int file = open("/scheme/orbital/screen", O_RDONLY);
        if (file < 0) return 0;
        size_t all = 8 + (size_t)width * height * 4, done = 0;
        if (!whole && !(whole = malloc(8))) {
            close(file);
            return 0;
        }
        while (done < all) {
            // Where the next read starts is said each time: not every scheme keeps count by itself.
            if (done && lseek(file, done, SEEK_SET) < 0) break;
            int got = read(file, whole + done, all - done);
            if (got <= 0) break;
            done += got;
        }
        close(file);
        if (done < 8) return 0;
        int wide = whole[0] | whole[1] << 8 | whole[2] << 16, high = whole[4] | whole[5] << 8 | whole[6] << 16;
        if (wide <= 0 || high <= 0) return 0;
        if (wide == width && high == height) {
            frame = whole + 8;
            return done == all;
        }
        free(whole), free(before);
        whole = malloc(8 + (size_t)wide * high * 4), before = calloc((size_t)wide * high, 4);
        frame = NULL;
        width = height = 0;
        if (!whole || !before) return 0;
        width = wide, height = high;
    }
    return 0;
}

// A number that changes when the picture does.
static unsigned long long picture_sum(void) {
    unsigned long long sum = 1469598103934665603ULL;
    unsigned *pixels = (unsigned *)frame;
    for (size_t i = 0, all = (size_t)width * height; i < all; i++) sum = (sum ^ pixels[i]) * 1099511628211ULL;
    return sum;
}

// Draws a line of text (digits, capitals A and E, and ":.- ") in the bottom left corner of `frame`:
// the event's number and the time, so that a picture says by itself which moment of the log it is.
static void stamp(const char *words) {
    static const char known[] = "0123456789:.- AE";
    static const unsigned char dots[][7] = {
        { 14, 17, 19, 21, 25, 17, 14 }, { 4, 12, 4, 4, 4, 4, 14 }, { 14, 17, 1, 2, 4, 8, 31 }, { 31, 2, 4, 2, 1, 17, 14 },
        { 2, 6, 10, 18, 31, 2, 2 }, { 31, 16, 30, 1, 1, 17, 14 }, { 6, 8, 16, 30, 17, 17, 14 }, { 31, 1, 2, 4, 8, 8, 8 },
        { 14, 17, 17, 14, 17, 17, 14 }, { 14, 17, 17, 15, 1, 2, 12 }, { 0, 4, 4, 0, 4, 4, 0 }, { 0, 0, 0, 0, 0, 6, 6 },
        { 0, 0, 0, 31, 0, 0, 0 }, { 0, 0, 0, 0, 0, 0, 0 }, { 14, 17, 17, 31, 17, 17, 17 }, { 31, 16, 16, 30, 16, 16, 31 },
    };
    int length = strlen(words), box_width = length * 12 + 8, box_height = 20;
    if (box_width > width || box_height > height) return;
    unsigned *pixels = (unsigned *)frame;
    for (int y = height - box_height; y < height; y++)
        for (int x = 0; x < box_width; x++) pixels[(size_t)y * width + x] = 0xFF000000;
    for (int i = 0; i < length; i++) {
        const char *which = strchr(known, words[i]);
        if (!which) continue;
        const unsigned char *rows = dots[which - known];
        for (int row = 0; row < 7; row++)
            for (int column = 0; column < 5; column++) {
                if (!(rows[row] >> (4 - column) & 1)) continue;
                int x = 4 + i * 12 + column * 2, y = height - box_height + 3 + row * 2;
                pixels[(size_t)y * width + x] = pixels[(size_t)y * width + x + 1] = 0xFFFFFFFF;
                pixels[(size_t)(y + 1) * width + x] = pixels[(size_t)(y + 1) * width + x + 1] = 0xFFFFFFFF;
            }
    }
}

struct bytes { unsigned char *at; size_t length, room; };

static void png_take(png_structp png, png_bytep data, png_size_t length) {
    struct bytes *out = png_get_io_ptr(png);
    if (out->length + length > out->room) {
        out->room = (out->length + length) * 2;
        out->at = realloc(out->at, out->room);
        if (!out->at) png_error(png, "no memory");
    }
    memcpy(out->at + out->length, data, length);
    out->length += length;
}

// `frame` as a PNG file, in memory.
static int as_png(struct bytes *out) {
    png_structp png = png_create_write_struct(PNG_LIBPNG_VER_STRING, NULL, NULL, NULL);
    png_infop info = png ? png_create_info_struct(png) : NULL;
    if (!info || setjmp(png_jmpbuf(png))) {
        png_destroy_write_struct(&png, &info);
        return 0;
    }
    png_set_write_fn(png, out, png_take, NULL);
    png_set_IHDR(png, info, width, height, 8, PNG_COLOR_TYPE_RGB, PNG_INTERLACE_NONE, PNG_COMPRESSION_TYPE_DEFAULT, PNG_FILTER_TYPE_DEFAULT);
    png_set_compression_level(png, 3);
    png_write_info(png, info);
    // The rows as they are in memory: blue first, and a fourth byte that is left out.
    png_set_filler(png, 0, PNG_FILLER_AFTER);
    png_set_bgr(png);
    for (int y = 0; y < height; y++) png_write_row(png, frame + (size_t)y * width * 4);
    png_write_end(png, info);
    png_destroy_write_struct(&png, &info);
    return 1;
}

// `frame` as a JPEG file, in memory (to be freed).
static void as_jpeg(unsigned char **out, unsigned long *size) {
    struct jpeg_compress_struct picture;
    struct jpeg_error_mgr errors;
    picture.err = jpeg_std_error(&errors);
    jpeg_create_compress(&picture);
    jpeg_mem_dest(&picture, out, size);
    picture.image_width = width, picture.image_height = height;
    picture.input_components = 4, picture.in_color_space = JCS_EXT_BGRX;
    jpeg_set_defaults(&picture);
    jpeg_set_quality(&picture, 70, TRUE);
    jpeg_start_compress(&picture, TRUE);
    while (picture.next_scanline < picture.image_height) {
        JSAMPROW row = frame + (size_t)picture.next_scanline * width * 4;
        jpeg_write_scanlines(&picture, &row, 1);
    }
    jpeg_finish_compress(&picture);
    jpeg_destroy_compress(&picture);
}

// ---------------------------------------------------------------------------------------------------
// Events: screenshots, marks, recordings.

static char start_name[32]; // the start of the system, as the folder of its members is named
static int events;
static unsigned long long last_picture; // of the last screenshot kept (see picture_sum)
static long long flash_until; // when the bar that says "kept" goes away

// Who is signed in, as the session says: where that person's files go, and whose they are. Says
// whether anybody is.
static char home[200];
static int owner, owner_group;
static int english;

static int signed_in(void) {
    char name[64] = "", line[512];
    FILE *said = fopen("/tmp/helox-session-user", "r");
    if (!said) return 0;
    if (!fgets(name, sizeof name, said)) name[0] = 0;
    fclose(said);
    name[strcspn(name, "\n")] = 0;
    FILE *users = fopen("/etc/passwd", "r");
    if (!name[0] || !users) return 0;
    int found = 0;
    size_t length = strlen(name);
    // A line for each user: name;number;group's number;full name;home;shell.
    while (!found && fgets(line, sizeof line, users))
        found = strncmp(line, name, length) == 0 && line[length] == ';'
             && sscanf(line + length, ";%d;%d;%*[^;];%199[^;\n]", &owner, &owner_group, home) == 3;
    fclose(users);
    char language[16] = "";
    FILE *spoken = fopen("/etc/webdesk/language", "r");
    if (spoken) {
        if (!fgets(language, sizeof language, spoken)) language[0] = 0;
        fclose(spoken);
    }
    english = strncmp(language, "pt", 2) != 0;
    return found;
}

// The path of a new file of that person: in this folder of theirs, named after what it is and the time.
static void own_path(char *path, size_t size, const char *folder, const char *what, const char *ending) {
    struct tm *utc = utc_now();
    snprintf(path, size, "%s/%s", home, folder);
    mkdir(path, 0755);
    if (chown(path, owner, owner_group) != 0) {}
    snprintf(path, size, "%s/%s/%s %04d-%02d-%02d %02d.%02d.%02d UTC.%s", home, folder, what, utc->tm_year + 1900, utc->tm_mon + 1, utc->tm_mday,
             utc->tm_hour, utc->tm_min, utc->tm_sec, ending);
}

// helox-report says how the system stands, on the console, which the log follows. One at a time.
static pid_t reporting;

static void report(void) {
    if (reporting > 0 || stick != 1) return;
    reporting = fork();
    if (reporting == 0) {
        execl("/usr/bin/helox-report", "helox-report", "now", (char *)NULL);
        _exit(1);
    }
}

// Names what was just kept for a person, for the desktop to say so and to ask about it: its number,
// what it is, whether the log has a line for it (then a few words about it have somewhere to go), and
// the file it is in, if it is in one of the person's own.
static void tell_desktop(char letter, int number, const char *what, const char *path) {
    char line[400];
    int length = snprintf(line, sizeof line, "%c%03d %s %d %s\n", letter, number, what, stick == 1, path);
    int file = open(EVENT, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (file < 0) return;
    if (write(file, line, length) < 0) {}
    close(file);
}

static void bar(const char *colour) {
    char command[32];
    snprintf(command, sizeof command, "capture bar %s", colour);
    orbital(command);
}

// A recording: an AVI file whose frames are JPEG pictures. Its first sector is all headers, written
// again as the recording grows; the frames follow, each headed by "00dc" and its length. A frame of no
// length stands for a screen that did not change.
static struct {
    int on, number, frames, largest;
    long long started, sealed, told, bytes; // times in milliseconds; bytes of the frames with their headings
    unsigned *index; // for each frame, where it starts among the frames and how long it is
    char name[100]; // as a member of the stick's archive, when it is one
    int member;
    char path[300]; // as a file of the person signed in, when it is one
    FILE *file;
} recording;

static void say_state(void) {
    int status = open(STATUS, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (status < 0) return;
    if (write(status, recording.on ? "recording\n" : "idle\n", recording.on ? 10 : 5) < 0) {}
    close(status);
}

// Bytes of the recording, to wherever it is kept.
static int record_write(const void *bytes, size_t length) {
    int ok = 1;
    if (recording.member) ok = member_write(bytes, length);
    if (recording.file) ok = fwrite(bytes, 1, length, recording.file) == length && ok;
    return ok;
}

static void u32(unsigned char *at, unsigned value) {
    at[0] = value, at[1] = value >> 8, at[2] = value >> 16, at[3] = value >> 24;
}

static void avi_head(unsigned char *head, int with_index) {
    long long elapsed = now_ms() - recording.started;
    unsigned each = recording.frames ? (unsigned)(elapsed * 1000 / recording.frames) : 250000;
    unsigned index_bytes = with_index ? 8 + 16 * recording.frames : 0;
    memset(head, 0, SECTOR);
    memcpy(head, "RIFF", 4), u32(head + 4, SECTOR - 8 + recording.bytes + index_bytes), memcpy(head + 8, "AVI ", 4);
    memcpy(head + 12, "LIST", 4), u32(head + 16, 192), memcpy(head + 20, "hdrl", 4);
    unsigned char *main_head = head + 24;
    memcpy(main_head, "avih", 4), u32(main_head + 4, 56);
    u32(main_head + 8, each), u32(main_head + 20, with_index ? 0x10 : 0), u32(main_head + 24, recording.frames);
    u32(main_head + 32, 1), u32(main_head + 36, recording.largest), u32(main_head + 40, width), u32(main_head + 44, height);
    unsigned char *list = head + 88;
    memcpy(list, "LIST", 4), u32(list + 4, 116), memcpy(list + 8, "strl", 4);
    unsigned char *stream = list + 12;
    memcpy(stream, "strh", 4), u32(stream + 4, 56), memcpy(stream + 8, "vidsMJPG", 8);
    u32(stream + 28, each), u32(stream + 32, 1000000), u32(stream + 40, recording.frames), u32(stream + 44, recording.largest);
    u32(stream + 48, 0xFFFFFFFF);
    stream[60] = width, stream[61] = width >> 8, stream[62] = height, stream[63] = height >> 8;
    unsigned char *format = stream + 64;
    memcpy(format, "strf", 4), u32(format + 4, 40), u32(format + 8, 40), u32(format + 12, width), u32(format + 16, height);
    format[20] = 1, format[22] = 24, memcpy(format + 24, "MJPG", 4), u32(format + 28, (unsigned)width * height * 3);
    // Nothing, up to the end of the sector less the heading of the frames.
    unsigned char *junk = format + 48;
    memcpy(junk, "JUNK", 4), u32(junk + 4, (unsigned)(head + SECTOR - 12 - junk - 8));
    memcpy(head + SECTOR - 12, "LIST", 4), u32(head + SECTOR - 8, 4 + recording.bytes), memcpy(head + SECTOR - 4, "movi", 4);
}

static void seal_recording(int whole) {
    unsigned char head[SECTOR];
    if (whole) {
        // The list of the frames, which players use to go to a moment.
        unsigned char *list = malloc(8 + 16 * (size_t)recording.frames);
        if (list) {
            memcpy(list, "idx1", 4), u32(list + 4, 16 * recording.frames);
            for (int i = 0; i < recording.frames; i++) {
                unsigned char *entry = list + 8 + 16 * i;
                memcpy(entry, "00dc", 4), u32(entry + 4, 0x10), u32(entry + 8, recording.index[2 * i]), u32(entry + 12, recording.index[2 * i + 1]);
            }
            whole = record_write(list, 8 + 16 * (size_t)recording.frames) ? 2 : 1;
            free(list);
        }
    }
    avi_head(head, whole == 2);
    if (recording.member) {
        write_at((media.start + member_header + 1) * SECTOR, head, SECTOR);
        seal_member(whole);
    }
    if (recording.file) {
        // The headers are the file's first sector; then back to its end.
        if (fseek(recording.file, 0, SEEK_SET) == 0 && fwrite(head, 1, SECTOR, recording.file) == SECTOR) {}
        if (fseek(recording.file, 0, SEEK_END) != 0) {}
        fflush(recording.file);
    }
    recording.sealed = now_ms();
}

static void end_recording(const char *why) {
    if (!recording.on) return;
    long long elapsed = now_ms() - recording.started;
    seal_recording(1);
    recording.on = 0;
    free(recording.index);
    recording.index = NULL;
    if (recording.file) {
        fclose(recording.file);
        recording.file = NULL;
        if (chown(recording.path, owner, owner_group) != 0) {}
    }
    note("capture", "E%03d recording ended (%s): %lld.%lld s, %d frames, %lld KB, kept as %s", recording.number, why, elapsed / 1000,
         elapsed % 1000 / 100, recording.frames, (recording.bytes + SECTOR) / 1024, recording.member ? recording.name : recording.path);
    bar("off");
    say_state();
    // Not when the system is going down: nobody is left to ask, and nothing to say it to.
    if (strcmp(why, "the system is ending") != 0) {
        report();
        tell_desktop('E', recording.number, "recording", recording.path);
    }
}

static void begin_recording(void) {
    int member = archive_room() >= (8 << 20), person = signed_in();
    if (!member && !person) {
        note("capture", "no recording: nobody is signed in, and the archive is full or not there");
        return;
    }
    if (!grab()) {
        note("capture", "no recording: the screen could not be fetched");
        return;
    }
    struct tm *utc = utc_now();
    memset(&recording, 0, sizeof recording);
    recording.on = 1, recording.number = ++events, recording.member = member;
    recording.started = recording.sealed = recording.told = now_ms();
    snprintf(recording.name, sizeof recording.name, "%s/E%03d-recording-%02d%02d%02d.avi", start_name, recording.number, utc->tm_hour,
             utc->tm_min, utc->tm_sec);
    if (person) {
        own_path(recording.path, sizeof recording.path, "Videos", english ? "Screen recording" : "Gravação de tela", "avi");
        recording.file = fopen(recording.path, "wb");
        if (!recording.file) recording.path[0] = 0;
    }
    memset(before, 0, (size_t)width * height * 4);
    unsigned char head[SECTOR];
    avi_head(head, 0);
    if (member) begin_member(recording.name);
    record_write(head, SECTOR);
    if (member) seal_member(0);
    note("capture", "E%03d recording started, %dx%d, kept as %s", recording.number, width, height, member ? recording.name : recording.path);
    bar("e02020");
    say_state();
    report();
}

static void record_frame(void) {
    long long elapsed = now_ms() - recording.started;
    if (!grab()) return;
    unsigned char heading[8] = "00dc";
    unsigned char *picture = NULL;
    unsigned long size = 0;
    if (memcmp(frame, before, (size_t)width * height * 4) != 0) {
        memcpy(before, frame, (size_t)width * height * 4);
        struct tm *utc = utc_now();
        char words[40];
        snprintf(words, sizeof words, "E%03d %02d:%02d:%02d.%d", recording.number, utc->tm_hour, utc->tm_min, utc->tm_sec, (int)(now_ms() % 1000 / 100));
        // The number and the time in the corner are for finding the moment in the log, where one is kept.
        if (stick == 1) stamp(words);
        as_jpeg(&picture, &size);
    }
    unsigned *index = realloc(recording.index, (size_t)(recording.frames + 1) * 2 * sizeof *index);
    int ok = index != NULL;
    if (ok) {
        recording.index = index;
        index[2 * recording.frames] = 4 + recording.bytes, index[2 * recording.frames + 1] = size;
        u32(heading + 4, size);
        // Each frame takes an even number of bytes.
        ok = record_write(heading, 8) && (!size || record_write(picture, size)) && (size % 2 == 0 || record_write("", 1));
    }
    free(picture);
    if (!ok) {
        end_recording("no more could be written");
        return;
    }
    recording.frames++;
    recording.bytes += 8 + size + size % 2;
    if ((int)size > recording.largest) recording.largest = size;

    long long now = now_ms();
    if (now - recording.sealed >= 2000) seal_recording(0);
    if (now - recording.told >= 5000) {
        note("capture", "E%03d recording: %lld s in, %d frames, %lld KB", recording.number, elapsed / 1000, recording.frames, recording.bytes / 1024);
        recording.told = now;
    }
    if (elapsed > 600000) end_recording("ten minutes");
    else if (recording.member && archive_room() - recording.bytes < (4 << 20)) end_recording("the archive is full");
}

// A screenshot: a file of the person signed in, when a person asked for it and one is signed in, and a
// member of the stick's archive, with its line in the log, when there is one. `letter` is E when a
// person asked for it and A when nobody did; `why` says what it is. Leaves the file's path in `kept`
// (empty when it is in no file) and says whether the picture was kept anywhere.
static int shot(char letter, const char *kind, const char *why, char *kept, size_t kept_size) {
    if (kept_size) kept[0] = 0;
    if (recording.on) {
        // The recording has this moment already: the line in the log says where.
        note("capture", "%c%03d %s, %lld.%lld s into the recording E%03d", letter, ++events, why, (now_ms() - recording.started) / 1000,
             (now_ms() - recording.started) % 1000 / 100, recording.number);
        return 1;
    }
    int member = archive_room() >= (16 << 20), person = letter == 'E' && signed_in();
    if ((!member && !person) || !grab()) return 0;
    last_picture = picture_sum();
    struct tm *utc = utc_now();
    int number = ++events, ok = 0;
    char name[100], words[40];
    struct bytes png = { 0 };
    if (person && as_png(&png)) {
        own_path(kept, kept_size, "Pictures", english ? "Screenshot" : "Captura de tela", "png");
        FILE *file = fopen(kept, "wb");
        if (file && fwrite(png.at, 1, png.length, file) == png.length) ok = 1;
        else kept[0] = 0;
        if (file) fclose(file);
        if (ok && chown(kept, owner, owner_group) != 0) {}
    }
    if (member) {
        // For the stick, with its number and the time in the corner.
        snprintf(name, sizeof name, "%s/%c%03d-%s-%02d%02d%02d.png", start_name, letter, number, kind, utc->tm_hour, utc->tm_min, utc->tm_sec);
        snprintf(words, sizeof words, "%c%03d %02d:%02d:%02d", letter, number, utc->tm_hour, utc->tm_min, utc->tm_sec);
        stamp(words);
        png.length = 0;
        int in_archive = as_png(&png);
        if (in_archive) {
            begin_member(name);
            in_archive = member_write(png.at, png.length) && seal_member(1);
            member_header = -1;
        }
        if (in_archive) note("capture", "%c%03d %s: %dx%d, %zu KB, kept as %s", letter, number, why, width, height, png.length / 1024, name);
        else note("capture", "%c%03d %s: the picture could not be kept", letter, number, why);
        ok = ok || in_archive;
    }
    free(png.at);
    return ok;
}

static void flash(void) {
    bar("30d0ff");
    flash_until = now_ms() + 500;
}

// What Orbital counted since the last look: keys pressed, or the desktop's requests.
static void look_at_orbital(void) {
    unsigned shot_count, record_count;
    if (!armed) {
        if (!orbital("capture on") || !counts(&shots, &records)) return;
        armed = 1;
        note("capture", "Orbital is up: Ctrl+Alt+S keeps a screenshot, Ctrl+Alt+R starts and ends a recording");
        say_state();
        return;
    }
    if (!counts(&shot_count, &record_count)) return;
    if (record_count != records) {
        // An odd number of requests since the last look changes it; an even number leaves it.
        if ((record_count - records) % 2) {
            if (recording.on) end_recording("asked");
            else begin_recording();
        }
        records = record_count;
    }
    if (shot_count != shots) {
        shots = shot_count;
        int during = recording.on;
        char path[300];
        if (shot('E', "screenshot", "screenshot (Ctrl+Alt+S)", path, sizeof path)) {
            flash();
            // During a recording it is a moment of that recording, asked about when the recording ends.
            if (!during) {
                report();
                tell_desktop('E', events, "screenshot", path);
            }
        }
    }
}

// Looks for the stick's partition, or with `own` takes the file of a system installed on a disk, and,
// when it is there, makes its two streams ready to be added to. Says whether the log is kept from now on.
static int open_stick(int own) {
    char path[1024];
    if (own) {
        if (!own_record()) return 0;
        snprintf(path, sizeof path, "%s", OWN);
    } else if (!find_log_partition(path, sizeof path)) return 0;

    // The end of what earlier starts wrote: the first sector that is still all empty lines.
    long long low = 1, high = text.sectors;
    while (low < high) {
        long long middle = (low + high) / 2;
        unsigned char block[SECTOR];
        int blank = read_at((text.start + middle) * SECTOR, block, SECTOR) != 0;
        if (!blank) {
            blank = 1;
            for (int i = 0; i < SECTOR && blank; i++) blank = block[i] == '\n';
        }
        if (blank) high = middle;
        else low = middle + 1;
    }
    text.at = low;
    if (text.at > text.sectors - text.sectors / 4) {
        // Nearly full: empty lines over all of it, and from the top again.
        static unsigned char empty[64 * SECTOR];
        memset(empty, '\n', sizeof empty);
        for (long long sector = 1; sector < text.at; sector += 64) {
            long long count = text.at - sector < 64 ? text.at - sector : 64;
            if (write_at((text.start + sector) * SECTOR, empty, count * SECTOR) != 0) break;
        }
        text.at = 1;
    }
    archive = open_archive();
    printf("helox-logs: keeping the log on %s, from block %lld of %lld; %s\n", path, text.at, text.sectors,
           archive ? "screenshots and recordings too" : "no archive for screenshots there");
    fflush(stdout);

    char line[200];
    struct tm *utc = utc_now();
    snprintf(line, sizeof line, "\n======== Helox started; log kept from %04d-%02d-%02d %02d:%02d:%02d UTC; start %s ========\n", utc->tm_year + 1900,
             utc->tm_mon + 1, utc->tm_mday, utc->tm_hour, utc->tm_min, utc->tm_sec, start_name);
    if (!put(&text, (unsigned char *)line, strlen(line))) {
        // Found and read, and yet it takes nothing: said on the console, where a serial line shows it.
        printf("helox-logs: %s was found but could not be written to; no log is kept\n", path);
        fflush(stdout);
        archive = 0;
        stick = -1;
        return 0;
    }
    stick = 1;
    if (archive)
        note("capture", "pictures and recordings of this start go to media.tar, under %s/; %lld MB free there", start_name, archive_room() >> 20);
    return 1;
}

int main(int argc, char **argv) {
    if (argc > 1 && strcmp(argv[1], "flush") == 0) {
        int file = open(FLUSH, O_WRONLY | O_CREAT, 0600);
        if (file >= 0) close(file);
        for (int i = 0; i < 40 && access(FLUSH, F_OK) == 0; i++) pause_for(100);
        unlink(FLUSH);
        return 0;
    }
    unlink(FLUSH);
    unlink(STATUS);
    unlink(EVENT);

    static unsigned char now[CONSOLE], before_text[CONSOLE];
    int before_length = 0, failures = 0, tries = 0;
    struct tm *utc = utc_now();
    snprintf(start_name, sizeof start_name, "%04d%02d%02d-%02d%02d%02d", utc->tm_year + 1900, utc->tm_mon + 1, utc->tm_mday, utc->tm_hour,
             utc->tm_min, utc->tm_sec);

    long long next_text = 0, next_frame = 0, next_look = 0, last_auto = now_ms(), last_crash = 0;
    for (;;) {
        long long time_now = now_ms();
        int asked = access(FLUSH, F_OK) == 0;

        if (asked || time_now >= next_text) {
            next_text = time_now + 1000;
            int ok = 1, crash = 0;
            // The stick's driver starts when the stick is found, which may be a while after this
            // program does: it is looked for during the first minute and a half.
            // A system installed on a disk (its disk is not the copy in memory that a start from the
            // stick runs from) waits a quarter of a minute for a stick, and then keeps the record in a
            // file of its own.
            if (stick == 0) {
                if (open_stick(0)) stick = 1;
                else if (stick == 0 && ++tries >= 15 && access("/scheme/disk.live", F_OK) != 0) {
                    if (open_stick(1)) stick = 1;
                    else if (stick == 0) {
                        stick = -1;
                        printf("helox-logs: no stick, and %s could not be made; no log is kept\n", OWN);
                        fflush(stdout);
                    }
                } else if (stick == 0 && tries >= 90) {
                    stick = -1;
                    printf("helox-logs: no stick with a place for logs; no log is kept\n");
                    fflush(stdout);
                }
            }
            if (stick != 1) before_length = 0;
            // The console. The kernel keeps its last megabyte, so the text either grew at its end or,
            // when it was full, also lost its beginning.
            int length = console(now), fresh = 0, lost = 0;
            if (length >= before_length && memcmp(now, before_text, before_length) == 0) fresh = before_length;
            else {
                int tail = before_length < 256 ? before_length : 256;
                unsigned char *same = NULL, *next = now;
                while (tail && (next = find(next, now + length - next, before_text + before_length - tail, tail))) same = next++;
                if (same) fresh = same - now + tail;
                else lost = 1;
            }
            if (stick == 1 && length > fresh) {
                ok = piece("console", lost ? " (lines were lost before these)" : "", now + fresh, length - fresh);
                crash = find(now + fresh, length - fresh, (const unsigned char *)"EXCEPTION RAISED", 16)
                     || find(now + fresh, length - fresh, (const unsigned char *)"panicked at", 11);
                memcpy(before_text, now, length);
                before_length = length;
            }

            // The session's files: what was added to each; all of it again if it was started over.
            if (stick == 1) look_for_files();
            for (int i = 0; stick == 1 && ok && i < FILES && files[i].path[0]; i++) {
                static unsigned char added[1 << 18];
                int file = open(files[i].path, O_RDONLY);
                if (file < 0) continue;
                long long size = lseek(file, 0, SEEK_END);
                if (size < files[i].kept) files[i].kept = 0;
                while (ok && size > files[i].kept && lseek(file, files[i].kept, SEEK_SET) >= 0) {
                    int got = read(file, added, sizeof added);
                    if (got <= 0) break;
                    ok = piece(files[i].path, "", added, got);
                    files[i].kept += got;
                    // The desktop's window started over because its page did not come: as good as a crash.
                    crash = crash || find(added, got, (const unsigned char *)"did not load", 12) || find(added, got, (const unsigned char *)"did not start", 13);
                }
                close(file);
            }
            if (stick == 1) {
                watch_programs();
                watch_windows();
            }

            // Pictures nobody asked for: of the screen at a crash, and once a minute while it changes.
            if (archive && armed && !recording.on) {
                if (crash && time_now - last_crash >= 15000) {
                    last_crash = last_auto = time_now;
                    shot('A', "crash", "the screen as a crash was reported, or as the desktop's window was started over", NULL, 0);
                    report();
                } else if (time_now - last_auto >= 60000 && grab()) {
                    last_auto = time_now;
                    if (picture_sum() != last_picture) shot('A', "minute", "the screen, as it is each minute while it changes", NULL, 0);
                }
            }

            if (ok) failures = 0;
            else if (++failures == 5) {
                printf("helox-logs: the stick takes no more (full, or gone); no log is kept from here on\n");
                fflush(stdout);
                stick = -1, archive = 0;
                if (recording.member) end_recording("the stick took no more");
            }
            if (asked) {
                end_recording("the system is ending");
                unlink(FLUSH);
            }
        }

        if (time_now >= next_look) {
            next_look = time_now + (armed ? 200 : 1000);
            look_at_orbital();
            if (flash_until && now_ms() >= flash_until) {
                flash_until = 0;
                bar(recording.on ? "e02020" : "off");
            }
        }
        if (recording.on && time_now >= next_frame) {
            next_frame = time_now + 250;
            record_frame();
        }
        for (pid_t ended; (ended = waitpid(-1, NULL, WNOHANG)) > 0;)
            if (ended == reporting) reporting = 0;
        pause_for(recording.on ? 20 : 100);
    }
}
