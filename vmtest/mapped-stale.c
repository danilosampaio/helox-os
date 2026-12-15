// What a file mapped into memory shows after the file changed, after it was deleted and another made,
// and what a read of a mapped file returns at its end. Four checks of redoxfs; prints PASS or FAIL.
// usage: mmapstale [FOLDER]   (default /tmp)
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

#define SIZE 8192
static char name[256], other[256];
static int failures;

static void fill(const char *path, char letter, int size) {
    char block[SIZE];
    memset(block, letter, sizeof block);
    int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd < 0 || write(fd, block, size) != size) { perror(path); exit(2); }
    close(fd);
}

// The first byte of the file as a mapping of it shows it; the mapping may be one that can be written.
static char mapped(const char *path, int writable) {
    int fd = open(path, writable ? O_RDWR : O_RDONLY);
    if (fd < 0) { perror(path); exit(2); }
    char *at = mmap(NULL, SIZE, writable ? PROT_READ | PROT_WRITE : PROT_READ, MAP_PRIVATE, fd, 0);
    if (at == MAP_FAILED) { perror("mmap"); exit(2); }
    char first = at[0], last = at[SIZE - 1];
    munmap(at, SIZE);
    close(fd);
    return first == last ? first : '?';
}

static char stored(const char *path) {
    char block[SIZE];
    int fd = open(path, O_RDONLY);
    int count = read(fd, block, sizeof block);
    close(fd);
    return count == SIZE && block[0] == block[SIZE - 1] ? block[0] : '?';
}

static void check(const char *what, int ok, const char *detail) {
    printf("%s  %s%s\n", ok ? "ok  " : "FAIL", what, detail);
    if (!ok) failures++;
}

int main(int argc, char **argv) {
    const char *folder = argc > 1 ? argv[1] : "/tmp";
    char detail[64];
    snprintf(name, sizeof name, "%s/mmapstale-%d", folder, (int)getpid());
    snprintf(other, sizeof other, "%s/mmapstale-%d-other", folder, (int)getpid());

    // 1. Mapped, written to, mapped again while still open: the second mapping shows what was written.
    fill(name, 'A', SIZE);
    int held = open(name, O_RDONLY);
    char before = mapped(name, 0);
    fill(name, 'B', SIZE);
    char after = mapped(name, 0);
    close(held);
    snprintf(detail, sizeof detail, " (showed %c, then %c)", before, after);
    check("a file mapped again after it was written shows the new bytes", before == 'A' && after == 'B', detail);

    // 2. The same with a mapping that may be written: unmapping it must not put the old bytes back.
    fill(name, 'C', SIZE);
    held = open(name, O_RDONLY);
    mapped(name, 1);
    fill(name, 'D', SIZE);
    mapped(name, 1);
    close(held);
    snprintf(detail, sizeof detail, " (the file holds %c)", stored(name));
    check("unmapping a private mapping leaves the file as it was written", stored(name) == 'D', detail);
    unlink(name);

    // 3. A file deleted after being mapped, and a new one made: the new one is not the old one.
    int wrong = 0;
    for (int round = 0; round < 40 && !wrong; round++) {
        fill(name, 'X', SIZE);
        mapped(name, 0);
        unlink(name);
        fill(other, 'Y', SIZE);
        if (mapped(other, 0) != 'Y') wrong = round + 1;
        unlink(other);
    }
    detail[0] = 0;
    if (wrong) snprintf(detail, sizeof detail, " (round %d showed the deleted file)", wrong);
    check("a new file is never shown as a deleted one", !wrong, detail);

    // 4. A file that does not end on a page, read in small pieces while mapped: no more than its size.
    fill(name, 'E', 5000);
    int fd = open(name, O_RDONLY);
    char *at = mmap(NULL, 5000, PROT_READ, MAP_PRIVATE, fd, 0);
    int reader = open(name, O_RDONLY), total = 0, count;
    char piece[1024];
    while ((count = read(reader, piece, sizeof piece)) > 0) total += count;
    close(reader);
    if (at != MAP_FAILED) munmap(at, 5000);
    close(fd);
    unlink(name);
    snprintf(detail, sizeof detail, " (read %d of 5000 bytes)", total);
    check("a read of a mapped file stops at its end", total == 5000, detail);

    printf("%s\n", failures ? "FAIL" : "PASS");
    return failures != 0;
}
