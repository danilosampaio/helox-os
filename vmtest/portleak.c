// Is a TCP port free again when the program that listened on it has closed everything?
// A server listens on 127.0.0.1:PORT and takes one connection; the client's program ends without a
// word; the server writes to the dead connection (the answer is a reset), closes it and the listening
// socket, and listens on the same port again. Prints "ok" or "BAD: ..." for each of three ways the
// connection can end.   usage: portleak [PORT]
#include <arpa/inet.h>
#include <errno.h>
#include <netinet/in.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <unistd.h>
static int port;
static int listener(void) {
    int s = socket(AF_INET, SOCK_STREAM, 0);
    struct sockaddr_in a; memset(&a, 0, sizeof a); a.sin_family = AF_INET; a.sin_port = htons(port); a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (bind(s, (struct sockaddr *)&a, sizeof a) < 0 || listen(s, 4) < 0) { int e = errno; close(s); errno = e; return -1; }
    return s;
}
static void round_of(const char *name, int server_writes, int client_says_goodbye) {
    int l = listener();
    if (l < 0) { printf("%s: BAD: cannot listen at the start: %s\n", name, strerror(errno)); return; }
    pid_t child = fork();
    if (child == 0) {
        int c = socket(AF_INET, SOCK_STREAM, 0);
        struct sockaddr_in a; memset(&a, 0, sizeof a); a.sin_family = AF_INET; a.sin_port = htons(port); a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
        if (connect(c, (struct sockaddr *)&a, sizeof a) < 0) _exit(2);
        write(c, "hello", 5);
        if (client_says_goodbye) shutdown(c, SHUT_RDWR);
        usleep(300000); _exit(0);
    }
    int conn = accept(l, NULL, NULL);
    char buf[16]; read(conn, buf, sizeof buf);
    waitpid(child, NULL, 0); usleep(300000);
    if (server_writes) { for (int i = 0; i < 3; i++) { write(conn, "are you there", 13); usleep(300000); } }
    close(conn); close(l); usleep(300000);
    int again = listener();
    if (again < 0) printf("%s: BAD: the port is still taken: %s\n", name, strerror(errno));
    else { printf("%s: ok\n", name); close(again); }
    port++;
}
int main(int argc, char **argv) {
    port = argc > 1 ? atoi(argv[1]) : 7900; signal(SIGPIPE, SIG_IGN);
    round_of("client ends, server just closes", 0, 0);
    round_of("client ends, server writes to it first", 1, 0);
    round_of("client shuts the connection down and ends, server writes", 1, 1);
    return 0;
}
