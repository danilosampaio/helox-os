// Is a UDP port the system chose given back when its socket closes, and are the ports nobody asked for free?
// Redox's network stack counted the ports it chose from 0 and gave them back by their real number, from
// 49152: none ever came back. The 69th name looked up took "68", the port the DHCP client needs, and a
// cable put back got no address for as long as the system ran; after 16384 no socket could be opened at all.
// Prints "ok" or "BAD: ..." for each.   usage: udp-ports [SOCKETS]   (as root: it binds port 68)
#include <arpa/inet.h>
#include <errno.h>
#include <netinet/in.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>
static struct sockaddr_in at(int port) {
    struct sockaddr_in a; memset(&a, 0, sizeof a);
    a.sin_family = AF_INET; a.sin_port = htons(port); a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    return a;
}
// A socket as a name lookup opens one: on a port of the system's choice.
static int chosen(void) {
    struct sockaddr_in a = at(9);
    int s = socket(AF_INET, SOCK_DGRAM, 0);
    if (s >= 0 && connect(s, (struct sockaddr *)&a, sizeof a) < 0) { int e = errno; close(s); errno = e; return -1; }
    return s;
}
int main(int argc, char **argv) {
    int many = argc > 1 ? atoi(argv[1]) : 17000, i, s, taken = 0, first = 0;
    for (i = 0; i < 200 && i < many; i++) { s = chosen(); if (s >= 0) close(s); }
    for (i = 1; i < 200; i++) {
        struct sockaddr_in a = at(i); a.sin_addr.s_addr = INADDR_ANY;
        s = socket(AF_INET, SOCK_DGRAM, 0);
        if (bind(s, (struct sockaddr *)&a, sizeof a) < 0 && errno == EADDRINUSE) { if (!taken++) first = i; }
        close(s);
    }
    if (taken > 5) printf("ports nobody has: BAD: %d of 199 are taken, from %d on\n", taken, first);
    else printf("ports nobody has: ok\n");
    for (i = 200; i < many; i++) {
        s = chosen();
        if (s < 0) { printf("one socket after another: BAD: number %d: %s\n", i, strerror(errno)); return 1; }
        close(s);
    }
    printf("one socket after another: ok, %d\n", many);
    return taken > 5;
}
