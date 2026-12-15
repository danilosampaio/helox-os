// pthread_attr_setstacksize(32 KiB), what Rust std does for WebRender's SwComposite thread
#include <stdio.h>
#include <pthread.h>
static void *f(void *a) { return a; }
int main(void) {
    pthread_attr_t at; pthread_attr_init(&at);
    int r = pthread_attr_setstacksize(&at, 32 * 1024); size_t got = 0; pthread_attr_getstacksize(&at, &got);
    pthread_t t; void *res = 0; int c = r ? -1 : pthread_create(&t, &at, f, (void *)42); if (!c) pthread_join(t, &res);
    printf("setstacksize(32768)=%d stacksize=%zu create=%d result=%ld -> %s\n", r, got, c, (long)res, (!r && !c && res == (void *)42) ? "PASS" : "FAIL");
    return 0;
}
