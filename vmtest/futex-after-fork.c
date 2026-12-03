/* Is a thread that waits (on a semaphore, so on a futex) still woken when the process forked while it waited?
   usage: forktest ROUNDS [nofork]
   Each round: a thread waits; the main thread forks a child that lingers a moment; then the main thread
   posts the semaphore. The waiter should wake at once, with or without the fork in between. */
#include <pthread.h>
#include <semaphore.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static sem_t gate;
static volatile int woken;

static void *waiter(void *arg) {
    (void)arg;
    sem_wait(&gate);
    woken = 1;
    return NULL;
}

static void nap(long ms) {
    struct timespec t = {ms / 1000, (ms % 1000) * 1000000L};
    nanosleep(&t, NULL);
}

int main(int argc, char **argv) {
    int rounds = argc > 1 ? atoi(argv[1]) : 20;
    int with_fork = !(argc > 2 && !strcmp(argv[2], "nofork"));
    int lost = 0;
    setvbuf(stdout, NULL, _IONBF, 0);
    for (int i = 1; i <= rounds; i++) {
        pthread_t t;
        woken = 0;
        sem_init(&gate, 0, 0);
        pthread_create(&t, NULL, waiter, NULL);
        nap(100); /* the waiter is waiting by now */
        pid_t child = -1;
        if (with_fork) {
            child = fork();
            if (child == 0) { nap(400); _exit(0); }
        }
        sem_post(&gate); /* writes the semaphore's word, then wakes whoever waits on it */
        int waited = 0;
        while (!woken && waited < 2000) { nap(10); waited += 10; }
        if (!woken) {
            lost++;
            printf("round %d: NOT woken after 2 s\n", i);
            /* a second post, now that the first write has given this process its own copy of the page */
            sem_post(&gate);
            nap(200);
            printf("round %d: after a second post: %s\n", i, woken ? "woken" : "still not woken");
            if (!woken) { printf("giving up\n"); return 2; }
        }
        pthread_join(t, NULL);
        if (child > 0) waitpid(child, NULL, 0);
    }
    printf("forktest done: %d rounds, %s, wake-ups lost: %d\n", rounds, with_fork ? "with fork" : "no fork", lost);
    return lost ? 1 : 0;
}
