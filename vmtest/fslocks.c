// fslocks: three things a database (SQLite) needs from files, each said as "ok" or "BAD".
//   1. a lock dies with the program that held it, also when that program made other calls on the file
//      after locking it and ended without unlocking;
//   2. a lock refused because another program holds it says EAGAIN or EACCES, as POSIX has it;
//   3. fsync on a directory succeeds (it is how the removal of a file is made to last).
// fslocks [DIRECTORY]     (default /tmp); ends with 0 when everything is ok
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

static int lock(int fd, short type) {
    struct flock l = { .l_type = type, .l_whence = SEEK_SET, .l_start = 0x40000002, .l_len = 510 };
    return fcntl(fd, F_SETLK, &l) == 0 ? 0 : errno;
}

static int bad;
static void say(const char *what, int ok, int error) {
    printf("%-78s %s", what, ok ? "ok" : "BAD");
    if (error) printf(" (%d, %s)", error, strerror(error));
    printf("\n");
    fflush(stdout);
    if (!ok) bad = 1;
}

// A child locks the file, does `after` to it, and ends without unlocking or closing.
static void dies_holding(const char *dir, const char *what, void (*after)(int)) {
    static int count;
    char path[512];
    snprintf(path, sizeof path, "%s/fslocks-%d.dat", dir, ++count);  // a file of its own: a lock left behind stays
    int made = open(path, O_RDWR | O_CREAT, 0644);
    if (made < 0 || write(made, "0123456789abcdef", 16) != 16) perror(path);
    close(made);
    pid_t child = fork();
    if (child == 0) {
        int fd = open(path, O_RDWR);
        if (lock(fd, F_WRLCK)) _exit(1);
        if (after) after(fd);
        _exit(0);
    }
    int status = 0;
    waitpid(child, &status, 0);
    int fd = open(path, O_RDWR);
    int error = lock(fd, F_WRLCK);
    say(what, error == 0 && status == 0, error);
    lock(fd, F_UNLCK);
    close(fd);
    unlink(path);
}
static void stats(int fd) { struct stat st; fstat(fd, &st); }
static void unlocks_other_bytes(int fd) {
    struct flock l = { .l_type = F_UNLCK, .l_whence = SEEK_SET, .l_start = 0x40000000, .l_len = 1 };
    fcntl(fd, F_SETLK, &l);
}
static void reads(int fd) { char c; if (pread(fd, &c, 1, 0) < 0) perror("pread"); }

int main(int argc, char **argv) {
    const char *dir = argc > 1 ? argv[1] : "/tmp";
    char path[512];
    snprintf(path, sizeof path, "%s/fslocks.dat", dir);
    dies_holding(dir, "1. lock gone after its holder ended (nothing else done to the file)", NULL);
    dies_holding(dir, "1. lock gone after its holder ended (holder called fstat after locking)", stats);
    dies_holding(dir, "1. lock gone after its holder ended (holder unlocked other bytes)", unlocks_other_bytes);
    dies_holding(dir, "1. lock gone after its holder ended (holder read from the file)", reads);

    int fd = open(path, O_RDWR | O_CREAT, 0644);
    if (fd < 0 || write(fd, "0123456789abcdef", 16) != 16) { perror(path); return 2; }
    lock(fd, F_WRLCK);
    int report[2];
    if (pipe(report)) return 2;
    pid_t child = fork();
    if (child == 0) {
        int other = open(path, O_RDWR), error = lock(other, F_WRLCK);
        if (write(report[1], &error, sizeof error) < 0) _exit(1);
        _exit(0);
    }
    int error = 0;
    if (read(report[0], &error, sizeof error) < 0) return 2;
    waitpid(child, NULL, 0);
    say("2. a lock held by another program is refused with EAGAIN or EACCES", error == EAGAIN || error == EACCES, error);
    close(fd);

    int d = open(dir, O_RDONLY);
    error = d < 0 ? errno : (fsync(d) ? errno : 0);
    say("3. fsync on a directory", error == 0, error);
    unlink(path);
    return bad;
}
