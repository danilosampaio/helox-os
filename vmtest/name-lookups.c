// Looks many names up, from several threads at a time as a browser does, and says how many lookups
// failed, how long they took and how many descriptors the process was left with.
// usage: dnstest [ROUNDS [THREADS]]   (each round: 8 threads unless told, 6 names each)
#include <fcntl.h>
#include <netdb.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

static const char *names[] = {
    "example.com", "example.org", "example.net", "wikipedia.org", "pt.wikipedia.org", "en.wikipedia.org",
    "upload.wikimedia.org", "www.wikimedia.org", "mozilla.org", "www.mozilla.org", "redox-os.org", "static.redox-os.org",
    "gitlab.redox-os.org", "kernel.org", "www.kernel.org", "debian.org", "www.debian.org", "fedoraproject.org",
    "python.org", "www.python.org", "rust-lang.org", "www.rust-lang.org", "crates.io", "docs.rs",
    "gnu.org", "www.gnu.org", "iana.org", "www.iana.org", "ietf.org", "www.ietf.org",
    "w3.org", "www.w3.org", "archive.org", "openstreetmap.org", "sqlite.org", "curl.se",
    "nginx.org", "apache.org", "freebsd.org", "openbsd.org", "netbsd.org", "kde.org",
    "gnome.org", "gtk.org", "freedesktop.org", "x.org", "llvm.org", "gcc.gnu.org",
};
#define NAMES (sizeof names / sizeof *names)
#define MAX_THREADS 16
static int THREADS = 8;
#define EACH 6
static int failed[MAX_THREADS];
static int round_now;

static void *look(void *arg) {
    long me = (long)arg;
    for (int i = 0; i < EACH; i++) {
        struct addrinfo hints = {0}, *found = NULL;
        hints.ai_family = AF_INET;
        hints.ai_socktype = SOCK_STREAM;
        const char *name = names[(round_now * THREADS * EACH + me * EACH + i) % NAMES];
        struct timespec before, after;
        clock_gettime(CLOCK_MONOTONIC, &before);
        int answer = getaddrinfo(name, "80", &hints, &found);
        clock_gettime(CLOCK_MONOTONIC, &after);
        if (answer != 0 || !found) {
            failed[me]++;
            if (getenv("DNSTEST_NAMES")) printf("  failed: %s (%s) after %.1f s\n", name, gai_strerror(answer), (after.tv_sec - before.tv_sec) + (after.tv_nsec - before.tv_nsec) / 1e9);
        }
        if (found) freeaddrinfo(found);
    }
    return NULL;
}

int main(int argc, char **argv) {
    int rounds = argc > 1 ? atoi(argv[1]) : 5, total = 0, bad = 0;
    if (argc > 2) THREADS = atoi(argv[2]);
    struct timespec start, end;
    clock_gettime(CLOCK_MONOTONIC, &start);
    for (round_now = 0; round_now < rounds; round_now++) {
        pthread_t threads[MAX_THREADS];
        for (long i = 0; i < THREADS; i++) pthread_create(&threads[i], NULL, look, (void *)i);
        for (int i = 0; i < THREADS; i++) pthread_join(threads[i], NULL);
        total += THREADS * EACH;
    }
    clock_gettime(CLOCK_MONOTONIC, &end);
    for (int i = 0; i < THREADS; i++) bad += failed[i];
    // The lowest free descriptor tells how many were left open.
    int fd = open("/etc/hostname", O_RDONLY);
    printf("lookups=%d failed=%d seconds=%.1f next free descriptor=%d\n", total, bad,
           (end.tv_sec - start.tv_sec) + (end.tv_nsec - start.tv_nsec) / 1e9, fd);
    return 0;
}
