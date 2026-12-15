// Threads that open, duplicate and close files and allocate, while the main thread forks.
// Two defects of relibc show here: threads spinning for ever on the locks of the file descriptor
// table (dup2 took them in the opposite order of open), and children of fork that never get to exit
// (a lock held by another thread at the moment of the fork is held in the child by nobody).
// usage: forktest [SECONDS]   prints PASS or FAIL
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define THREADS 6
static atomic_long turns[THREADS];
static atomic_int stop;

static void *worker(void *arg) {
    long me = (long)arg;
    while (!stop) {
        int fd = open("/etc/hostname", O_RDONLY);
        if (fd >= 0) {
            int other = dup2(fd, 300 + (int)me);
            if (other >= 0) close(other);
            close(fd);
        }
        void *block = malloc(64 + (turns[me] & 1023));
        free(block);
        turns[me]++;
    }
    return NULL;
}

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec / 1e9;
}

int main(int argc, char **argv) {
    double seconds = argc > 1 ? atof(argv[1]) : 10;
    pthread_t threads[THREADS];
    for (long i = 0; i < THREADS; i++) pthread_create(&threads[i], NULL, worker, (void *)i);

    int forks = 0, stuck_children = 0, stalls = 0;
    long before[THREADS] = {0};
    double start = now(), checked = start;
    while (now() - start < seconds) {
        pid_t child = fork();
        if (child == 0) {
            void *block = malloc(1000);
            int fd = open("/etc/hostname", O_RDONLY);
            if (fd >= 0) close(fd);
            free(block);
            _exit(0);
        }
        if (child > 0) {
            forks++;
            double since = now();
            int status;
            while (waitpid(child, &status, WNOHANG) == 0) {
                if (now() - since > 3) {
                    stuck_children++;
                    kill(child, SIGKILL);
                    waitpid(child, &status, 0);
                    break;
                }
                usleep(1000);
            }
        }
        if (now() - checked > 2) {
            checked = now();
            for (int i = 0; i < THREADS; i++) {
                if (turns[i] == before[i]) stalls++;
                before[i] = turns[i];
            }
        }
    }
    long total = 0;
    for (int i = 0; i < THREADS; i++) total += turns[i];
    printf("forks=%d children that never ended=%d threads found standing still=%d turns=%ld\n",
           forks, stuck_children, stalls, total);
    printf("%s\n", stuck_children == 0 && stalls == 0 ? "PASS" : "FAIL");
    fflush(stdout);
    _exit(0);
}
