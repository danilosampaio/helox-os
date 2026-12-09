// Waits for keys the way a full-screen program does (poll with a limit of 1.5 s, then read), with a
// handler for the signal that says the terminal's window changed size, and writes to a file what each
// wait returned. Run it in a terminal and change the window's size: each change must give ONE wait
// ended by the signal (poll=-1 errno=4), the count of signals one higher, and the new size; q ends it.
// Before relibc/9d-wait-runs-signal-handler.patch the handler never ran and every wait after the first
// signal ended at once: 400 lines in a fraction of a second.   winch FILE [restart]
#include <errno.h>
#include <poll.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>
static volatile int got;
static void on(int s) { (void)s; got++; }
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }
int main(int argc, char **argv) {
    FILE *o = fopen(argc > 1 ? argv[1] : "wt.txt", "w");
    struct sigaction a; memset(&a, 0, sizeof a); a.sa_handler = on; sigemptyset(&a.sa_mask);
    if (argc > 2) a.sa_flags = SA_RESTART;
    sigaction(SIGWINCH, &a, NULL);
    struct termios old, raw; tcgetattr(0, &old); raw = old; cfmakeraw(&raw); raw.c_cc[VMIN] = 1; raw.c_cc[VTIME] = 0; tcsetattr(0, TCSANOW, &raw);
    double t0 = now(); int seen = 0;
    for (int i = 0; i < 400 && now() - t0 < 30; i++) {
        struct pollfd p = { 0, POLLIN, 0 };
        double a0 = now(); errno = 0; int rc = poll(&p, 1, 1500); int e = errno; double took = now() - a0;
        fprintf(o, "%6.2f poll=%d errno=%d revents=%x took=%.3f signals=%d", now() - t0, rc, e, p.revents, took, got);
        if (got != seen) { struct winsize w; memset(&w, 0, sizeof w); int r = ioctl(0, TIOCGWINSZ, &w); fprintf(o, " winsize(rc=%d)=%dx%d", r, w.ws_col, w.ws_row); seen = got; }
        if (rc > 0) { char c = 0; errno = 0; int n = read(0, &c, 1); fprintf(o, " read=%d errno=%d byte=%02x", n, errno, (unsigned char)c); if (c == 'q') { fprintf(o, "\n"); break; } }
        fprintf(o, "\n"); fflush(o);
    }
    tcsetattr(0, TCSANOW, &old); fclose(o); return 0;
}
