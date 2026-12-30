/* `std::signal` : signaux POSIX. Unité C compagnon (nova.md §23.20),
 * déclarée côté NOVA par les `@extern("C")` du `mod.nx` voisin.
 *
 * Un signal surveillé exécute un gestionnaire minimal (async-signal-safe) :
 * il lève le drapeau du signal et écrit un octet dans un tube propre à ce
 * signal. Le drapeau se lit et se remet à zéro (`caught`, `take`) ; l'attente
 * passive (`wait`) dort dans `poll` sur le tube, sans consommer de CPU, quel
 * que soit le thread qui reçoit le signal. */

#define _XOPEN_SOURCE 700
#define _DEFAULT_SOURCE

#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define NOVA_SIGNALS 8

/* Ordre de l'enum NOVA `Signal` : Interrupt, Terminate, Hangup, User1, User2,
   Pipe, Child, Alarm. */
static const int nova_numbers[NOVA_SIGNALS] = {SIGINT,  SIGTERM, SIGHUP,  SIGUSR1,
                                               SIGUSR2, SIGPIPE, SIGCHLD, SIGALRM};

static volatile sig_atomic_t nova_flags[NOVA_SIGNALS];
/* tubes de réveil, créés à la première surveillance du signal */
static volatile int nova_pipe_read[NOVA_SIGNALS] = {-1, -1, -1, -1, -1, -1, -1, -1};
static volatile int nova_pipe_write[NOVA_SIGNALS] = {-1, -1, -1, -1, -1, -1, -1, -1};
static pthread_mutex_t nova_signal_lock = PTHREAD_MUTEX_INITIALIZER;

/* Gestionnaire : ne fait que des opérations async-signal-safe. */
static void nova_signal_handler(int signo) {
    int saved = errno;
    for (int k = 0; k < NOVA_SIGNALS; k++) {
        if (nova_numbers[k] == signo) {
            __atomic_store_n(&nova_flags[k], 1, __ATOMIC_SEQ_CST);
            int fd = nova_pipe_write[k];
            if (fd >= 0) {
                char byte = 1;
                /* tube plein ou fermé : le drapeau suffit */
                ssize_t ignored = write(fd, &byte, 1);
                (void)ignored;
            }
        }
    }
    errno = saved;
}

static int nova_valid(int32_t kind) {
    if (kind < 0 || kind >= NOVA_SIGNALS) {
        errno = EINVAL;
        return 0;
    }
    return 1;
}

/* Numéro POSIX du signal `kind` (2 pour Interrupt sous Linux), -1 si invalide. */
int32_t nova_rt_signal_number(int32_t kind) {
    if (kind < 0 || kind >= NOVA_SIGNALS) {
        return -1;
    }
    return nova_numbers[kind];
}

/* Crée le tube de réveil de `kind` s'il n'existe pas. 0 ou -1 (`errno`). */
static int nova_ensure_pipe(int32_t kind) {
    int result = 0;
    pthread_mutex_lock(&nova_signal_lock);
    if (nova_pipe_read[kind] < 0) {
        int fds[2];
        if (pipe(fds) != 0) {
            result = -1;
        } else {
            for (int i = 0; i < 2; i++) {
                fcntl(fds[i], F_SETFL, fcntl(fds[i], F_GETFL) | O_NONBLOCK);
                fcntl(fds[i], F_SETFD, fcntl(fds[i], F_GETFD) | FD_CLOEXEC);
            }
            nova_pipe_write[kind] = fds[1];
            nova_pipe_read[kind] = fds[0];
        }
    }
    pthread_mutex_unlock(&nova_signal_lock);
    return result;
}

/* Installe le gestionnaire sans SA_RESTART : un appel système bloquant du
   thread qui reçoit le signal rend EINTR (la std de `networking`, `process`
   et `threading` le reprend ; la lecture de l'entrée standard, non). */
int32_t nova_rt_signal_watch(int32_t kind) {
    if (!nova_valid(kind)) {
        return -1;
    }
    if (nova_ensure_pipe(kind) != 0) {
        return -1;
    }
    struct sigaction action;
    memset(&action, 0, sizeof action);
    action.sa_handler = nova_signal_handler;
    sigemptyset(&action.sa_mask);
    action.sa_flags = 0;
    if (nova_numbers[kind] == SIGCHLD) {
        /* seules les terminaisons comptent, pas les arrêts/reprises */
        action.sa_flags |= SA_NOCLDSTOP;
    }
    if (sigaction(nova_numbers[kind], &action, NULL) != 0) {
        return -1;
    }
    /* un signal masqué dans ce thread (hérité) ne serait jamais livré ici */
    sigset_t set;
    sigemptyset(&set);
    sigaddset(&set, nova_numbers[kind]);
    pthread_sigmask(SIG_UNBLOCK, &set, NULL);
    return 0;
}

static int nova_set_disposition(int32_t kind, void (*handler)(int)) {
    struct sigaction action;
    memset(&action, 0, sizeof action);
    action.sa_handler = handler;
    sigemptyset(&action.sa_mask);
    return sigaction(nova_numbers[kind], &action, NULL);
}

/* Vide le tube de réveil (lecture non bloquante). */
static void nova_drain(int fd) {
    char chunk[64];
    while (read(fd, chunk, sizeof chunk) > 0) {
    }
}

/* Ignore le signal ; un éventuel drapeau levé reste lisible. */
int32_t nova_rt_signal_ignore(int32_t kind) {
    if (!nova_valid(kind)) {
        return -1;
    }
    return nova_set_disposition(kind, SIG_IGN) == 0 ? 0 : -1;
}

/* Rétablit le comportement par défaut du système et efface le drapeau. */
int32_t nova_rt_signal_reset(int32_t kind) {
    if (!nova_valid(kind)) {
        return -1;
    }
    if (nova_set_disposition(kind, SIG_DFL) != 0) {
        return -1;
    }
    __atomic_store_n(&nova_flags[kind], 0, __ATOMIC_SEQ_CST);
    int fd = nova_pipe_read[kind];
    if (fd >= 0) {
        nova_drain(fd);
    }
    return 0;
}

/* 1 si le signal a été reçu depuis la dernière remise à zéro, 0 sinon. */
int32_t nova_rt_signal_caught(int32_t kind) {
    if (kind < 0 || kind >= NOVA_SIGNALS) {
        return 0;
    }
    return __atomic_load_n(&nova_flags[kind], __ATOMIC_SEQ_CST) != 0 ? 1 : 0;
}

/* Lit et remet à zéro le drapeau : 1 s'il était levé. */
int32_t nova_rt_signal_take(int32_t kind) {
    if (kind < 0 || kind >= NOVA_SIGNALS) {
        return 0;
    }
    return __atomic_exchange_n(&nova_flags[kind], 0, __ATOMIC_SEQ_CST) != 0 ? 1 : 0;
}

/* Envoie le signal au thread appelant (`raise`) : si le gestionnaire est
   installé, il a fini de s'exécuter au retour. */
int32_t nova_rt_signal_send_self(int32_t kind) {
    if (!nova_valid(kind)) {
        return -1;
    }
    return raise(nova_numbers[kind]) == 0 ? 0 : -1;
}

/* Envoie le signal au processus (`kill(getpid())`), comme le ferait un autre
   processus : le noyau choisit le thread, le gestionnaire s'exécute de façon
   asynchrone. */
int32_t nova_rt_signal_send_process(int32_t kind) {
    if (!nova_valid(kind)) {
        return -1;
    }
    return kill(getpid(), nova_numbers[kind]) == 0 ? 0 : -1;
}

static int64_t nova_now_ms(void) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (int64_t)now.tv_sec * 1000 + (int64_t)now.tv_nsec / 1000000;
}

/* Attend (passivement) l'un des signaux de `mask` (bit `k` = signal `k`),
   au plus `timeout_ms` millisecondes (< 0 : sans limite). Rend le numéro
   du signal reçu, dont le drapeau est remis à zéro ; -1 si le délai
   expire ; -2 sur une erreur (`errno`). Un signal non surveillé n'arrive
   jamais : l'attente dure alors tout le délai. */
int32_t nova_rt_signal_wait(int32_t mask, int64_t timeout_ms) {
    int64_t deadline = timeout_ms < 0 ? 0 : nova_now_ms() + timeout_ms;
    for (;;) {
        for (int k = 0; k < NOVA_SIGNALS; k++) {
            if ((mask & (1 << k)) && nova_rt_signal_take(k)) {
                return k;
            }
        }
        int64_t remaining = -1;
        if (timeout_ms >= 0) {
            remaining = deadline - nova_now_ms();
            if (remaining <= 0) {
                return -1;
            }
            if (remaining > INT_MAX) {
                remaining = INT_MAX;
            }
        }
        struct pollfd fds[NOVA_SIGNALS];
        nfds_t count = 0;
        for (int k = 0; k < NOVA_SIGNALS; k++) {
            int fd = nova_pipe_read[k];
            if ((mask & (1 << k)) && fd >= 0) {
                fds[count].fd = fd;
                fds[count].events = POLLIN;
                fds[count].revents = 0;
                count++;
            }
        }
        /* aucun tube : simple sommeil (interrompu par un autre signal) */
        int ready = poll(fds, count, remaining < 0 ? -1 : (int)remaining);
        if (ready < 0) {
            if (errno == EINTR) {
                continue;
            }
            return -2;
        }
        for (nfds_t i = 0; i < count; i++) {
            if (fds[i].revents & POLLIN) {
                nova_drain(fds[i].fd);
            }
        }
    }
}
