// pthread_cond_timedwait on a condition variable created with pthread_condattr_setclock(CLOCK_MONOTONIC),
// the way mozglue's ConditionVariableImpl does it. Expect ETIMEDOUT after about 300 ms.
#include <stdio.h>
#include <errno.h>
#include <time.h>
#include <pthread.h>
static long ms(struct timespec a, struct timespec b) { return (b.tv_sec - a.tv_sec) * 1000 + (b.tv_nsec - a.tv_nsec) / 1000000; }
static int run(clockid_t clock, const char *name) {
    pthread_condattr_t attr; pthread_cond_t c; pthread_mutex_t m = PTHREAD_MUTEX_INITIALIZER;
    pthread_condattr_init(&attr);
    int rs = pthread_condattr_setclock(&attr, clock);
    clockid_t got = -1; pthread_condattr_getclock(&attr, &got);
    pthread_cond_init(&c, &attr);
    struct timespec t0, t1, abs;
    clock_gettime(clock, &abs); abs.tv_nsec += 300000000; if (abs.tv_nsec >= 1000000000) { abs.tv_sec++; abs.tv_nsec -= 1000000000; }
    clock_gettime(CLOCK_MONOTONIC, &t0);
    pthread_mutex_lock(&m); int r = pthread_cond_timedwait(&c, &m, &abs); pthread_mutex_unlock(&m);
    clock_gettime(CLOCK_MONOTONIC, &t1);
    long e = ms(t0, t1); int ok = r == ETIMEDOUT && e >= 290 && e < 1500 && got == clock;
    printf("%s: setclock=%d getclock=%d (want %d) timedwait=%d (ETIMEDOUT=%d) after %ld ms -> %s\n", name, rs, (int)got, (int)clock, r, ETIMEDOUT, e, ok ? "ok" : "BAD");
    return !ok;
}
int main(void) {
    int bad = run(CLOCK_REALTIME, "CLOCK_REALTIME") + run(CLOCK_MONOTONIC, "CLOCK_MONOTONIC");
    printf(bad ? "FAIL\n" : "PASS\n"); return bad;
}
