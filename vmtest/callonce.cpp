// std::call_once inside std::call_once, with other threads that want the outer one at the same time, as
// WebKit does when it starts. libstdc++ without thread-local storage keeps a lock of its own while it
// calls pthread_once, and who found the outer one under way slept there with the lock: the first
// thread then waited for that lock to run the inner one, and neither went on, for ever.
//     callonce ROUNDS
#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <mutex>
#include <thread>
#include <unistd.h>
#include <vector>

struct Round {
    std::once_flag outer, inner[3];
    std::atomic<int> outers{0}, inners{0}, arrived{0};
};

static std::atomic<long> done{0};

static void one(Round *round) {
    round->arrived++;
    while (round->arrived < 4) { }
    std::call_once(round->outer, [round] {
        for (auto &flag : round->inner) {
            usleep(rand() % 60);
            std::call_once(flag, [round] { round->inners++; });
        }
        round->outers++;
    });
    if (round->outers != 1 || round->inners != 3) {
        printf("BAD: gone on before the first time was over (%d, %d)\n", round->outers.load(), round->inners.load());
        _exit(1);
    }
}

int main(int argc, char **argv) {
    long rounds = argc > 1 ? atol(argv[1]) : 2000;
    std::thread([rounds] {
        for (long seen = -1;;) {
            sleep(5);
            if (done == seen) {
                printf("BAD: stuck at round %ld of %ld\n", seen, rounds);
                fflush(stdout);
                _exit(1);
            }
            seen = done;
        }
    }).detach();
    for (; done < rounds; done++) {
        Round round;
        std::vector<std::thread> threads;
        for (int i = 0; i < 4; i++) threads.emplace_back(one, &round);
        for (auto &thread : threads) thread.join();
    }
    printf("call_once: %ld rounds, none stuck\n", rounds);
    return 0;
}
