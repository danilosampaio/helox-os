/*
 * The shell of the terminal app: bash, started the way bash needs on Redox.
 *
 * COSMIC Term starts the shell on a new pseudo-terminal, and on Redox such a terminal has no foreground
 * group until a program names one. Bash then finds itself "in the background", gives up job control, and
 * Ctrl+C no longer stops what it runs. This names the shell's own group as the foreground one, which is
 * what a terminal does elsewhere when a session takes it, and becomes bash.
 *
 * It also says which terminal this is, in TTY: Redox's programs that ask for a password (sudo, su,
 * passwd) open the terminal named there, and without it sudo said "a terminal is required to
 * authenticate". Redox's own terminal sets it; COSMIC Term, made for Linux, does not.
 */
#include <stdlib.h>
#include <unistd.h>

int main(void) {
    tcsetpgrp(0, getpgrp());
    const char *terminal = ttyname(0);
    if (terminal) setenv("TTY", terminal, 1);
    setenv("SHELL", "/usr/bin/bash", 1);
    execl("/usr/bin/bash", "bash", (char *)NULL);
    return 127;
}
