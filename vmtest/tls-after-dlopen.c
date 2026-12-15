// dlopen two libraries that have TLS, then check their TLS in the main thread, in a thread created
// after the dlopen, and (mode "late") in a thread that already existed when the dlopen happened.
#include <stdio.h>
#include <string.h>
#include <dlfcn.h>
#include <pthread.h>
#include <unistd.h>
static long (*check_a)(void), (*check_b)(void);
static pthread_mutex_t m = PTHREAD_MUTEX_INITIALIZER; static pthread_cond_t c = PTHREAD_COND_INITIALIZER; static int go;
static void *thr(void *name) {
    long a = check_a(), b = check_b(), a2 = check_a();
    printf("%s: bad words a=%ld b=%ld, a again (40 expected: own writes)=%ld\n", (char *)name, a, b, a2);
    return (void *)(a + b);
}
static void *early(void *name) {
    pthread_mutex_lock(&m); while (!go) pthread_cond_wait(&c, &m); pthread_mutex_unlock(&m);
    return thr(name);
}
int main(int argc, char **argv) {
    pthread_t e; int late = argc > 1 && !strcmp(argv[1], "late");
    if (late) pthread_create(&e, 0, early, "thread older than dlopen");
    // The two libraries are beside the program (vmtest/suite.py builds them there).
    char a_path[512], b_path[512]; const char *slash = strrchr(argv[0], '/');
    int dir = slash ? (int)(slash - argv[0]) : 1; const char *where = slash ? argv[0] : ".";
    snprintf(a_path, sizeof a_path, "%.*s/libtlsa.so", dir, where); snprintf(b_path, sizeof b_path, "%.*s/libtlsb.so", dir, where);
    void *ha = dlopen(a_path, RTLD_NOW), *hb = dlopen(b_path, RTLD_NOW);
    if (!ha || !hb) { printf("dlopen failed: %s\n", dlerror()); return 2; }
    check_a = (long (*)(void))dlsym(ha, "check_a"); check_b = (long (*)(void))dlsym(hb, "check_b");
    long bad = (long)thr("main thread");
    pthread_t t; void *r;
    pthread_create(&t, 0, thr, "thread newer than dlopen"); pthread_join(t, &r); bad += (long)r;
    if (late) { pthread_mutex_lock(&m); go = 1; pthread_cond_signal(&c); pthread_mutex_unlock(&m); pthread_join(e, &r); bad += (long)r; }
    printf(bad ? "FAIL\n" : "PASS\n");
    return bad != 0;
}
