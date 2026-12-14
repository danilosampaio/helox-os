/* The file system keeps the pages of files that were mapped, for the next program that maps them. Whatever
 * is done to a file meanwhile, who reads it or maps it must get what it holds now: this does to a few
 * files, in no order, all that can be done to one, deletes them and makes others (which may be given a
 * deleted one's number), and compares each with a copy kept here.
 *     keptpages FOLDER ROUNDS [SEED]  */
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

#define FILES 12
#define MOST (900 * 1024)

static unsigned char *want[FILES];
static long size[FILES];
static int there[FILES];
static char folder[200];
static long round_, checks;

static void name(char *into, int i) { sprintf(into, "%s/kept%d", folder, i); }

static void bad(const char *what, int i, long at) {
    printf("BAD: round %ld, file %d (%ld bytes): %s at %ld (%s)\n", round_, i, size[i], what, at, strerror(errno));
    exit(1);
}

static int opened(int i, int flags) {
    char path[256];
    name(path, i);
    int fd = open(path, flags, 0600);
    if (fd < 0) bad("open", i, flags);
    return fd;
}

static void fill(unsigned char *at, long length) {
    int kind = rand() % 3, byte = rand();
    for (long k = 0; k < length; k++) at[k] = kind == 0 ? byte : kind == 1 ? byte + k / 700 : rand() >> 7;
}

static void check(int i) {
    static unsigned char read_back[MOST + 4096];
    struct stat st;
    int fd = opened(i, O_RDONLY);
    checks++;
    if (fstat(fd, &st) != 0 || st.st_size != size[i]) bad("size", i, st.st_size);
    if (size[i] > 0 && rand() % 3) {
        /* Mapped, whole or from a page on, privately or shared, to be read. */
        long from = rand() % 2 ? 0 : rand() % size[i] / 4096 * 4096, length = size[i] - from;
        unsigned char *map = mmap(NULL, length, PROT_READ, rand() % 2 ? MAP_PRIVATE : MAP_SHARED, fd, from);
        if (map == MAP_FAILED) bad("mmap", i, from);
        if (rand() % 2) close(fd), fd = -1;
        for (long k = 0; k < length; k++) if (map[k] != want[i][from + k]) bad("mapped bytes differ", i, from + k);
        long end = (length + 4095) / 4096 * 4096;
        for (long k = length; k < end; k++) if (map[k] != 0) bad("bytes past the end of the file", i, from + k);
        if (munmap(map, length) != 0) bad("munmap", i, from);
    }
    if (fd < 0) fd = opened(i, O_RDONLY);
    long got = pread(fd, read_back, sizeof read_back, 0);
    if (got != size[i]) bad("read", i, got);
    for (long k = 0; k < got; k++) if (read_back[k] != want[i][k]) bad("read bytes differ", i, k);
    close(fd);
}

int main(int argc, char **argv) {
    snprintf(folder, sizeof folder, "%s", argv[1]);
    long rounds = atol(argv[2]);
    srand(argc > 3 ? atoi(argv[3]) : 1);
    for (int i = 0; i < FILES; i++) want[i] = calloc(1, MOST + 4096);
    char path[256], other[256];
    for (round_ = 0; round_ < rounds; round_++) {
        int i = rand() % FILES, fd;
        name(path, i);
        if (!there[i]) {
            size[i] = rand() % 4 ? rand() % MOST : rand() % 300;
            fill(want[i], size[i]);
            fd = opened(i, O_RDWR | O_CREAT | O_EXCL);
            if (write(fd, want[i], size[i]) != size[i]) bad("write", i, 0);
            close(fd);
            there[i] = 1;
        } else switch (rand() % 8) {
            case 0: /* deleted; perhaps while it is mapped and read */
                if (rand() % 2 && size[i] > 0) {
                    fd = opened(i, O_RDONLY);
                    unsigned char *map = mmap(NULL, size[i], PROT_READ, MAP_PRIVATE, fd, 0);
                    close(fd);
                    if (map == MAP_FAILED || unlink(path) != 0) bad("unlink", i, 0);
                    if (memcmp(map, want[i], size[i]) != 0) bad("bytes of a deleted file still mapped", i, 0);
                    munmap(map, size[i]);
                } else if (unlink(path) != 0) bad("unlink", i, 1);
                there[i] = 0;
                break;
            case 1: { /* written over in the middle or past the end */
                long at = rand() % (size[i] + 1), length = rand() % (MOST - at) / (rand() % 20 + 1);
                fill(want[i] + at, length);
                fd = opened(i, O_WRONLY);
                if (pwrite(fd, want[i] + at, length, at) != length) bad("pwrite", i, at);
                close(fd);
                if (at + length > size[i]) size[i] = at + length;
                break;
            }
            case 2: { /* cut short or made longer, with zeros */
                long now = rand() % MOST;
                fd = opened(i, O_WRONLY);
                if (ftruncate(fd, now) != 0) bad("ftruncate", i, now);
                close(fd);
                if (now > size[i]) memset(want[i] + size[i], 0, now - size[i]);
                size[i] = now;
                break;
            }
            case 3: /* emptied as it is opened, and written again */
                size[i] = rand() % MOST;
                fill(want[i], size[i]);
                fd = opened(i, O_WRONLY | O_TRUNC);
                if (write(fd, want[i], size[i]) != size[i]) bad("write after O_TRUNC", i, 0);
                close(fd);
                break;
            case 4: { /* put in the place of another */
                int j = rand() % FILES;
                if (j == i) break;
                name(other, j);
                if (rename(path, other) != 0) bad("rename", i, j);
                unsigned char *was = want[j];
                want[j] = want[i], size[j] = size[i], there[j] = 1;
                want[i] = was, there[i] = 0;
                check(j);
                break;
            }
            case 5: { /* written through a mapping */
                if (size[i] == 0) break;
                fd = opened(i, O_RDWR);
                unsigned char *map = mmap(NULL, size[i], PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
                if (map == MAP_FAILED) bad("mmap to write", i, 0);
                long at = rand() % size[i], length = rand() % (size[i] - at) + 1;
                fill(want[i] + at, length);
                memcpy(map + at, want[i] + at, length);
                munmap(map, size[i]);
                close(fd);
                break;
            }
            default: break; /* only looked at again */
        }
        if (there[i]) check(i), check(i);
    }
    for (int i = 0; i < FILES; i++) if (there[i]) name(path, i), check(i), unlink(path);
    printf("kept pages: %ld rounds, %ld checks, all as they should be\n", rounds, checks);
    return 0;
}
