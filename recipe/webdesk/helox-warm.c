// Reads ahead of time what the web browser will need, so that its first start is as quick as the next.
//
//     helox-warm FILE...
//
// Firefox's library, its interface and what they need are some 400 MB, read from the disk when it starts.
// The file system keeps what was mapped last (recipe/redoxfs/zz-x-kept-pages.patch); this maps each file
// once, while the sign-in screen waits for the person. It does it a piece at a time, with a pause
// between them: the file system answers one request at a time, and others are waiting too. On a machine
// with little memory it does nothing: the file system would keep less than this.
#include <fcntl.h>
#include <stdio.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <unistd.h>

#define PIECE (4L << 20)

int main(int argc, char **argv) {
    if ((double)sysconf(_SC_PHYS_PAGES) * sysconf(_SC_PAGESIZE) < 6e9)
        return 0;
    setpriority(PRIO_PROCESS, 0, 10);
    long bytes = 0;
    for (int i = 1; i < argc; i++) {
        struct stat file;
        int fd = open(argv[i], O_RDONLY | O_CLOEXEC);
        if (fd < 0)
            continue;
        if (fstat(fd, &file) == 0 && file.st_size > 0) {
            // From the end to the beginning: the file system makes room for the whole file at the first.
            for (long at = (file.st_size - 1) / PIECE * PIECE; at >= 0; at -= PIECE) {
                long length = file.st_size - at < PIECE ? file.st_size - at : PIECE;
                void *piece = mmap(NULL, length, PROT_READ, MAP_PRIVATE, fd, at);
                if (piece == MAP_FAILED)
                    break;
                munmap(piece, length);
                bytes += length;
                usleep(2000);
            }
        }
        close(fd);
    }
    printf("helox-warm: %ld MB read ahead for the browser\n", bytes >> 20);
    return 0;
}
