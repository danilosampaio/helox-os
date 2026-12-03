/*
 * Runs a program as another user: webdesk-as USER PROGRAM [ARGUMENTS...]
 *
 * The session is started by the system as root; what the person uses (the desktop's window, the service
 * bridge and the shells it opens) runs as the session's user through this. Redox's own `su` can only hand
 * over to an interactive shell.
 */
#include <grp.h>
#include <pwd.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc < 3) {
        fprintf(stderr, "usage: webdesk-as USER PROGRAM [ARGUMENTS...]\n");
        return 2;
    }
    struct passwd *user = getpwnam(argv[1]);
    if (!user) {
        fprintf(stderr, "webdesk-as: no user named %s\n", argv[1]);
        return 1;
    }
    /* The group first: once the user is no longer root it could not be changed. */
    if (setgid(user->pw_gid) != 0 || setuid(user->pw_uid) != 0) {
        perror("webdesk-as: cannot become that user");
        return 1;
    }
    setenv("USER", user->pw_name, 1);
    setenv("HOME", user->pw_dir, 1);
    if (chdir(user->pw_dir) != 0) perror("webdesk-as: cannot enter the home folder");
    execvp(argv[2], argv + 2);
    perror("webdesk-as: cannot run the program");
    return 127;
}
