// One thread waits on a condition variable with a 4 ms limit, over and over (nobody signals it, except
// itself now and then before it waits); another takes and gives back the same mutex at odd moments.
// Each round of the waiter must take a few milliseconds. Prints, per second, rounds and the longest round.
#include <pthread.h>
#include <stdio.h>
#include <time.h>
static pthread_mutex_t m = PTHREAD_MUTEX_INITIALIZER; static pthread_cond_t c = PTHREAD_COND_INITIALIZER;
static volatile int stop; static volatile long rounds; static volatile double worst, last_round;
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }
static void *waiter(void *arg) {
    (void)arg; pthread_mutex_lock(&m);
    while (!stop) {
        if (rounds % 5 == 0) pthread_cond_signal(&c);
        struct timespec t; clock_gettime(CLOCK_REALTIME, &t);
        long ns = t.tv_nsec + 4000000L; t.tv_sec += ns / 1000000000L; t.tv_nsec = ns % 1000000000L;
        double a = now(); pthread_cond_timedwait(&c, &m, &t); double took = now() - a;
        if (took > worst) worst = took;
        rounds++; last_round = now();
    }
    pthread_mutex_unlock(&m); return NULL;
}
int main(void) {
    pthread_t t; pthread_create(&t, NULL, waiter, NULL);
    double start = now(); long last = 0, takes = 0;
    for (int second = 1; second <= 8; second++) {
        while (now() - start < second) {
            pthread_mutex_lock(&m); takes++; if (takes % 3 == 0) { struct timespec hold = { 0, 500000 }; nanosleep(&hold, NULL); } pthread_mutex_unlock(&m);
            struct timespec nap = { 0, 200000 + (takes % 7) * 400000 }; nanosleep(&nap, NULL);
        }
        printf("second %d: %ld rounds (%ld in this second), longest round so far %.1f ms, last round %.0f ms ago, mutex taken %ld times\n", second, rounds, rounds - last, worst * 1000, (now() - last_round) * 1000, takes); fflush(stdout); last = rounds;
    }
    stop = 1; return 0;
}
