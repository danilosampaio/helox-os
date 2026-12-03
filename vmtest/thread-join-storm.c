/* Does a thread's end always wake whoever waits for it?
   usage: thread-join-storm SPAWNERS ROUNDS [WORK]
   SPAWNERS threads each create a thread and join it, ROUNDS times. The short-lived thread does WORK loops
   (0: ends at once). A watcher prints the counts every second; a count that stops moving is a join that
   never returned. */
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>

#define MAX 16
static volatile long done[MAX];
static int rounds, work;

static void *brief(void *arg) {
    volatile long x = 0;
    for (int i = 0; i < work; i++) x += i;
    return arg;
}

static void *spawner(void *arg) {
    long me = (long)arg;
    for (int i = 0; i < rounds; i++) {
        pthread_t t;
        if (pthread_create(&t, NULL, brief, NULL)) { perror("pthread_create"); break; }
        pthread_join(t, NULL);
        done[me] = i + 1;
    }
    return NULL;
}

int main(int argc, char **argv) {
    int spawners = argc > 1 ? atoi(argv[1]) : 4;
    rounds = argc > 2 ? atoi(argv[2]) : 5000;
    work = argc > 3 ? atoi(argv[3]) : 0;
    if (spawners > MAX) spawners = MAX;
    setvbuf(stdout, NULL, _IONBF, 0);
    pthread_t s[MAX];
    for (long i = 0; i < spawners; i++) pthread_create(&s[i], NULL, spawner, (void *)i);
    long last = -1;
    int still = 0;
    for (;;) {
        struct timespec nap = {1, 0};
        nanosleep(&nap, NULL);
        long sum = 0;
        for (int i = 0; i < spawners; i++) sum += done[i];
        printf("joined %ld of %ld\n", sum, (long)spawners * rounds);
        if (sum == (long)spawners * rounds) { printf("jointest done: no join was lost\n"); return 0; }
        still = sum == last ? still + 1 : 0;
        last = sum;
        if (still >= 5) {
            printf("jointest STUCK:");
            for (int i = 0; i < spawners; i++) printf(" %ld", done[i]);
            printf("\n");
            return 2;
        }
    }
}
