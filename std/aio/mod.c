/* `std::aio` : sockets non bloquants au-dessus du réacteur de `std/mod.c`
 * (`nova_reactor_wait`, jetons d'annulation).
 * Unité C compagnon (nova.md §23.20) : compilée et liée par `nova build`
 * dès que le module est chargé ; déclarée côté NOVA par les `@extern("C")` du
 * `mod.nx` voisin.
 *
 * Linux seulement (`accept4`, `epoll` côté runtime). Les fonctions de lecture
 * et d'écriture ne bloquent jamais : « il faudrait attendre » (`EAGAIN`) est
 * rendu par -2 et `std::aio` attend alors le descripteur auprès du réacteur ;
 * les autres échecs sont -1 avec `errno` positionné, comme `std::networking`. */

#define _GNU_SOURCE

#include <arpa/inet.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

/* Réacteur du runtime (`std/mod.c`) : ses fonctions ne portent pas le préfixe
 * `nova_rt_` (elles ne font pas partie du contrat avec le code généré,
 * `codegen::abi`) ; ce compagnon les expose à `std::aio` sous les noms que
 * son `mod.nx` déclare. */
extern int32_t nova_reactor_wait(int32_t fd, int32_t events, int64_t timeout_ms, int64_t token);
extern int64_t nova_reactor_token_new(void);
extern void nova_reactor_token_fire(int64_t token);
extern void nova_reactor_token_reset(int64_t token);
extern void nova_reactor_token_free(int64_t token);
extern int64_t nova_reactor_pending(void);

/* Attend `fd` (1 lecture, 2 écriture ; `fd < 0` : minuterie seule) au plus
 * `timeout_ms` (< 0 : sans limite, 0 : sonde), sauf annulation par `token`
 * (0 : aucun). Rend 1 prêt, 2 délai écoulé, 3 annulé, -1 erreur (`errno`). La
 * tâche appelante est garée ; hors d'une tâche, le fil attend. */
int32_t nova_rt_wait(int32_t fd, int32_t events, int64_t timeout_ms, int64_t token) {
    return nova_reactor_wait(fd, events, timeout_ms, token);
}

int64_t nova_rt_token_new(void) {
    return nova_reactor_token_new();
}

void nova_rt_token_fire(int64_t token) {
    nova_reactor_token_fire(token);
}

void nova_rt_token_reset(int64_t token) {
    nova_reactor_token_reset(token);
}

void nova_rt_token_free(int64_t token) {
    nova_reactor_token_free(token);
}

/* Attentes en cours dans le réacteur (diagnostic et tests). */
int64_t nova_rt_reactor_pending(void) {
    return nova_reactor_pending();
}

/* Rend le descripteur non bloquant. 0 ou -1. */
int32_t nova_rt_aio_nonblock(int32_t fd) {
    int flags = fcntl(fd, F_GETFL);
    if (flags < 0) {
        return -1;
    }
    return fcntl(fd, F_SETFL, flags | O_NONBLOCK) == 0 ? 0 : -1;
}

/* Rend le descripteur bloquant de nouveau (pour le confier à du code bloquant). */
int32_t nova_rt_aio_blocking(int32_t fd) {
    int flags = fcntl(fd, F_GETFL);
    if (flags < 0) {
        return -1;
    }
    return fcntl(fd, F_SETFL, flags & ~O_NONBLOCK) == 0 ? 0 : -1;
}

/* Duplique un descripteur (même description de fichier : l'état non bloquant
 * est partagé). -1 + errno en cas d'échec. */
int32_t nova_rt_aio_dup(int32_t fd) {
    return fcntl(fd, F_DUPFD_CLOEXEC, 0);
}

/* Fixe la longueur de la file d'attente d'un socket déjà en écoute (le
 * noyau la borne par `net.core.somaxconn`). 0 ou -1. */
int32_t nova_rt_aio_listen(int32_t fd, int32_t backlog) {
    return listen(fd, backlog) == 0 ? 0 : -1;
}

/* Connexion entrante d'un socket d'écoute non bloquant : le descripteur (non
 * bloquant, `TCP_NODELAY`), -2 s'il n'y en a pas encore, -1 sur erreur. Les
 * erreurs transitoires d'une connexion déjà avortée sont absorbées. */
int32_t nova_rt_aio_accept(int32_t fd) {
    for (;;) {
        int client = accept4(fd, NULL, NULL, SOCK_NONBLOCK | SOCK_CLOEXEC);
        if (client >= 0) {
            int one = 1;
            setsockopt(client, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
            return client;
        }
        if (errno == EINTR || errno == ECONNABORTED) {
            continue;
        }
        if (errno == EAGAIN || errno == EWOULDBLOCK) {
            return -2;
        }
        return -1;
    }
}

/* Au plus `len` octets : leur nombre, 0 en fin de flux, -2 s'il faut attendre,
 * -1 sur erreur. */
int64_t nova_rt_aio_recv(int32_t fd, char *data, int64_t len) {
    for (;;) {
        ssize_t got = recv(fd, data, (size_t)len, 0);
        if (got >= 0) {
            return got;
        }
        if (errno == EINTR) {
            continue;
        }
        if (errno == EAGAIN || errno == EWOULDBLOCK) {
            return -2;
        }
        return -1;
    }
}

/* Vrai (1) si une lecture ne bloquerait pas (octets, fin de flux ou erreur
 * en attente), faux (0) sinon : sonde sans consommer, pour attendre sans
 * avoir encore alloué de tampon. */
int32_t nova_rt_aio_ready(int32_t fd) {
    char probe;
    for (;;) {
        ssize_t got = recv(fd, &probe, 1, MSG_PEEK | MSG_DONTWAIT);
        if (got >= 0) {
            return 1;
        }
        if (errno == EINTR) {
            continue;
        }
        return (errno == EAGAIN || errno == EWOULDBLOCK) ? 0 : 1;
    }
}

/* Écrit au plus `len` octets : leur nombre (peut être inférieur), -2 s'il faut
 * attendre, -1 sur erreur (`EPIPE` si le pair est parti : jamais `SIGPIPE`). */
int64_t nova_rt_aio_send(int32_t fd, char *data, int64_t len) {
    for (;;) {
        ssize_t sent = send(fd, data, (size_t)len, MSG_NOSIGNAL);
        if (sent >= 0) {
            return sent;
        }
        if (errno == EINTR) {
            continue;
        }
        if (errno == EAGAIN || errno == EWOULDBLOCK) {
            return -2;
        }
        return -1;
    }
}

/* Démarre une connexion TCP vers `host:port` : un socket non bloquant dont le
 * `connect` est lancé (terminé ou en cours), -2 si le nom d'hôte est introuvable
 * (sans `errno`), -1 sur erreur. Le nom est résolu ici, de façon bloquante (une
 * adresse numérique ne coûte rien ; un vrai nom interroge le résolveur). */
int32_t nova_rt_aio_connect(char *host, int32_t port) {
    char service[16];
    snprintf(service, sizeof service, "%d", (int)port);
    struct addrinfo hints;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    hints.ai_flags = AI_NUMERICSERV;
    struct addrinfo *found = NULL;
    if (host[0] == '\0' || getaddrinfo(host, service, &hints, &found) != 0) {
        errno = 0;
        return -2;
    }
    int failure = EADDRNOTAVAIL;
    for (struct addrinfo *ai = found; ai != NULL; ai = ai->ai_next) {
        int fd = socket(ai->ai_family, ai->ai_socktype | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
        if (fd < 0) {
            failure = errno;
            continue;
        }
        int one = 1;
        setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
        int status;
        do {
            status = connect(fd, ai->ai_addr, ai->ai_addrlen);
        } while (status != 0 && errno == EINTR);
        if (status == 0 || errno == EINPROGRESS) {
            freeaddrinfo(found);
            return fd;
        }
        failure = errno;
        close(fd);
    }
    freeaddrinfo(found);
    errno = failure;
    return -1;
}

/* Issue d'un `connect` lancé par `nova_rt_aio_connect`, à lire quand le
 * descripteur est devenu écrivable : 0 (connecté) ou -1 (`errno` = la cause). */
int32_t nova_rt_aio_connect_done(int32_t fd) {
    int error = 0;
    socklen_t size = sizeof error;
    if (getsockopt(fd, SOL_SOCKET, SO_ERROR, &error, &size) != 0) {
        return -1;
    }
    if (error != 0) {
        errno = error;
        return -1;
    }
    return 0;
}

/* ------------------------------------------------------------------------
 * Contextes : de petits blocs mémoire désignés par un entier. Une `async fn`
 * ne reçoit ni pointeur ni référence (nova.md §22.8) ; le serveur y range donc
 * son état sous un identifiant (un `i64`, transférable) et la tâche le retrouve.
 * ------------------------------------------------------------------------ */

typedef struct {
    void *block;
    uint32_t generation;
    int32_t next_free;
} NovaCtxSlot;

static pthread_mutex_t ctx_mutex = PTHREAD_MUTEX_INITIALIZER;
static NovaCtxSlot *ctx_slots;
static size_t ctx_count;
static size_t ctx_capacity;
static int32_t ctx_free_list = -1;

/* Bloc zéro de `size` octets ; rend son identifiant (> 0). */
int64_t nova_rt_aio_ctx_new(int64_t size) {
    void *block = calloc(1, size > 0 ? (size_t)size : 1);
    if (block == NULL) {
        abort();
    }
    pthread_mutex_lock(&ctx_mutex);
    int32_t index = ctx_free_list;
    if (index >= 0) {
        ctx_free_list = ctx_slots[index].next_free;
    } else {
        if (ctx_count == ctx_capacity) {
            size_t capacity = ctx_capacity == 0 ? 16 : ctx_capacity * 2;
            NovaCtxSlot *grown = realloc(ctx_slots, capacity * sizeof(NovaCtxSlot));
            if (grown == NULL) {
                abort();
            }
            ctx_slots = grown;
            ctx_capacity = capacity;
        }
        index = (int32_t)ctx_count++;
        ctx_slots[index].generation = 1;
    }
    ctx_slots[index].block = block;
    ctx_slots[index].next_free = -1;
    int64_t id = ((int64_t)ctx_slots[index].generation << 32) | (int64_t)(index + 1);
    pthread_mutex_unlock(&ctx_mutex);
    return id;
}

/* Le bloc de l'identifiant, NULL s'il est inconnu ou libéré. */
void *nova_rt_aio_ctx_ptr(int64_t id) {
    uint32_t slot = (uint32_t)(id & 0xffffffff);
    uint32_t generation = (uint32_t)((uint64_t)id >> 32);
    void *block = NULL;
    pthread_mutex_lock(&ctx_mutex);
    if (id > 0 && slot >= 1 && slot <= ctx_count && ctx_slots[slot - 1].generation == generation) {
        block = ctx_slots[slot - 1].block;
    }
    pthread_mutex_unlock(&ctx_mutex);
    return block;
}

/* Libère le bloc ; l'identifiant devient invalide. */
void nova_rt_aio_ctx_free(int64_t id) {
    uint32_t slot = (uint32_t)(id & 0xffffffff);
    uint32_t generation = (uint32_t)((uint64_t)id >> 32);
    void *block = NULL;
    pthread_mutex_lock(&ctx_mutex);
    if (id > 0 && slot >= 1 && slot <= ctx_count && ctx_slots[slot - 1].generation == generation
        && ctx_slots[slot - 1].block != NULL) {
        block = ctx_slots[slot - 1].block;
        ctx_slots[slot - 1].block = NULL;
        ctx_slots[slot - 1].generation += 1;
        if (ctx_slots[slot - 1].generation == 0) {
            ctx_slots[slot - 1].generation = 1;
        }
        ctx_slots[slot - 1].next_free = ctx_free_list;
        ctx_free_list = (int32_t)(slot - 1);
    }
    pthread_mutex_unlock(&ctx_mutex);
    free(block);
}

/* ------------------------------------------------------------------------
 * Mesures et limites système, pour les tests et les serveurs.
 * ------------------------------------------------------------------------ */

/* Temps CPU consommé par le processus (nanosecondes). */
int64_t nova_rt_aio_cpu_ns(void) {
    struct timespec now;
    clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &now);
    return (int64_t)now.tv_sec * 1000000000 + now.tv_nsec;
}

/* Nombre de fils du processus (`/proc/self/task`), -1 si illisible. */
int64_t nova_rt_aio_thread_count(void) {
    DIR *dir = opendir("/proc/self/task");
    if (dir == NULL) {
        return -1;
    }
    int64_t count = 0;
    struct dirent *entry;
    while ((entry = readdir(dir)) != NULL) {
        if (entry->d_name[0] != '.') {
            count += 1;
        }
    }
    closedir(dir);
    return count;
}

/* Remonte la limite de descripteurs ouverts à son maximum ; rend la limite
 * obtenue (-1 sur erreur). */
int64_t nova_rt_aio_raise_fd_limit(void) {
    struct rlimit limit;
    if (getrlimit(RLIMIT_NOFILE, &limit) != 0) {
        return -1;
    }
    limit.rlim_cur = limit.rlim_max;
    if (setrlimit(RLIMIT_NOFILE, &limit) != 0) {
        return -1;
    }
    return (int64_t)limit.rlim_cur;
}
