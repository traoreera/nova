/* Runtime lié à chaque binaire NOVA : fibres, ordonnanceur des futures,
 * réacteur d'entrées-sorties, arguments de la ligne de commande. C'est l'unité
 * C compagnon de `std/mod.nx` (nova.md §23.20) : `nova build` (et le pilote
 * NOVA `selfhost/driver.nx`) la compilent et la lient comme toute autre. Son
 * contrat avec le code généré est `codegen::abi`, vérifié par
 * `nova-cli/tests/async_abi.rs`.
 *
 * Réacteur (Linux, `epoll`) : une tâche qui attend un descripteur, une
 * minuterie ou un jeton d'annulation (`nova_reactor_wait`) est *garée* : son
 * worker ne la remet pas en file, un fil réacteur unique (lancé à la première
 * attente, arrêté par `nova_rt_shutdown`) la réveille. Voir §23.NN. */

#define _XOPEN_SOURCE 700
/* `ucontext` (makecontext/swapcontext) relève de X/Open */
#define _DEFAULT_SOURCE

#include <errno.h>
#include <limits.h>
#include <poll.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#if defined(__linux__)
#include <sys/epoll.h>
#include <sys/eventfd.h>
#define NOVA_HAVE_REACTOR 1
#endif
#include <time.h>
#include <ucontext.h>
#include <unistd.h>

typedef struct NovaFiber NovaFiber;

struct NovaFiber {
    ucontext_t context;
    ucontext_t caller;
    void (*entry)(void *);
    void *argument;
    NovaFiber *parent;
    void *stack;
    int finished;
};

static _Thread_local NovaFiber *active_fiber;

typedef bool (*NovaPollFn)(void *, void *, void *);
typedef void (*NovaDropFn)(void *);

typedef struct {
    NovaPollFn poll;
    NovaDropFn drop;
} NovaFuture;

typedef struct NovaWorker NovaWorker;

typedef struct NovaTask {
    NovaFuture *future;
    pthread_mutex_t mutex;
    pthread_cond_t ready;
    atomic_uint references;
    bool done;
    bool detached;
    NovaWorker *worker;
    struct NovaTask *next;
    /* garage (réacteur et jointure) : 0 en cours ou en file, 1 se gare (une
     * attente est enregistrée, le worker n'a pas fini son `poll`), 2 garée,
     * 3 réveil reçu pendant que la tâche se garait */
    atomic_int park;
    /* posé par la fibre pendant un `poll`, lu par le worker qui l'a appelé */
    bool park_requested;
    /* tâche garée en attendant la fin de celle-ci (protégée par `mutex`) */
    struct NovaTask *joiner;
} NovaTask;

typedef struct {
    NovaPollFn poll;
    NovaDropFn drop;
    NovaTask *task;
} NovaJoinFuture;

struct NovaWorker {
    pthread_t thread;
    pthread_mutex_t mutex;
    pthread_cond_t ready;
    NovaTask *head;
    NovaTask *tail;
    bool stopping;
};

enum { NOVA_WORKER_COUNT = 2 };

static NovaWorker workers[NOVA_WORKER_COUNT];
static pthread_once_t pool_once = PTHREAD_ONCE_INIT;
static atomic_uint next_worker;
static atomic_bool pool_started;
static pthread_mutex_t scheduler_mutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t scheduler_idle = PTHREAD_COND_INITIALIZER;
static unsigned outstanding_tasks;
static bool pool_stopped;

/* tâche dont un worker exécute le `poll` (NULL hors d'un worker) */
static _Thread_local NovaTask *nova_current_task;

static void nova_queue_task(NovaTask *task);
static void nova_task_wake(NovaTask *task);
static void nova_task_release(NovaTask *task);
static void *nova_worker_main(void *opaque);
static void nova_pool_initialize(void);

static void nova_fiber_start(void) {
    NovaFiber *fiber = active_fiber;
    fiber->entry(fiber->argument);
    fiber->finished = 1;
    active_fiber = fiber->parent;
    if (setcontext(&fiber->caller) != 0) {
        abort();
    }
    abort();
}

void *nova_rt_fiber_create(void (*entry)(void *), void *argument) {
    NovaFiber *fiber = calloc(1, sizeof(*fiber));
    if (fiber == NULL) {
        abort();
    }

    fiber->stack = malloc(1024 * 1024);
    if (fiber->stack == NULL) {
        free(fiber);
        abort();
    }
    fiber->entry = entry;
    fiber->argument = argument;

    if (getcontext(&fiber->context) != 0) {
        free(fiber->stack);
        free(fiber);
        abort();
    }
    fiber->context.uc_stack.ss_sp = fiber->stack;
    fiber->context.uc_stack.ss_size = 1024 * 1024;
    fiber->context.uc_stack.ss_flags = 0;
    fiber->context.uc_link = NULL;
    makecontext(&fiber->context, nova_fiber_start, 0);
    return fiber;
}

void nova_rt_fiber_resume(void *handle) {
    NovaFiber *fiber = handle;
    if (fiber == NULL || fiber->finished) {
        return;
    }

    fiber->parent = active_fiber;
    active_fiber = fiber;
    if (swapcontext(&fiber->caller, &fiber->context) != 0) {
        abort();
    }
    active_fiber = fiber->parent;
}

void nova_rt_fiber_yield(void) {
    NovaFiber *fiber = active_fiber;
    if (fiber == NULL) {
        sched_yield();
        return;
    }

    active_fiber = fiber->parent;
    if (swapcontext(&fiber->context, &fiber->caller) != 0) {
        abort();
    }
    active_fiber = fiber;
}

void nova_rt_fiber_destroy(void *handle) {
    NovaFiber *fiber = handle;
    if (fiber == NULL) {
        return;
    }
    if (fiber == active_fiber) {
        abort();
    }
    free(fiber->stack);
    free(fiber);
}

static void nova_queue_task(NovaTask *task) {
    NovaWorker *worker = task->worker;
    pthread_mutex_lock(&worker->mutex);
    if (worker->stopping) {
        abort();
    }
    task->next = NULL;
    if (worker->tail == NULL) {
        worker->head = task;
    } else {
        worker->tail->next = task;
    }
    worker->tail = task;
    pthread_cond_signal(&worker->ready);
    pthread_mutex_unlock(&worker->mutex);
}

static void nova_task_release(NovaTask *task) {
    if (atomic_fetch_sub_explicit(&task->references, 1, memory_order_acq_rel) != 1) {
        return;
    }
    pthread_cond_destroy(&task->ready);
    pthread_mutex_destroy(&task->mutex);
    free(task);
}

/* Réveille une tâche garée (réacteur ou fin d'une tâche attendue) : la remet
 * en file si elle est déjà garée, sinon note le réveil pour le worker qui est
 * en train de la garer. Appelable depuis n'importe quel fil. */
static void nova_task_wake(NovaTask *task) {
    for (;;) {
        int state = atomic_load(&task->park);
        if (state == 2) {
            if (atomic_compare_exchange_weak(&task->park, &state, 0)) {
                nova_queue_task(task);
                return;
            }
        } else if (state == 1) {
            if (atomic_compare_exchange_weak(&task->park, &state, 3)) {
                return;
            }
        } else {
            return;
        }
    }
}

/* Fin du `poll` d'une tâche qui a demandé à être garée : si le réveil est déjà
 * arrivé (état 3) elle repart aussitôt, sinon elle reste garée jusqu'à lui. */
static void nova_task_park_commit(NovaTask *task) {
    int expected = 1;
    if (atomic_compare_exchange_strong(&task->park, &expected, 2)) {
        return;
    }
    atomic_store(&task->park, 0);
    nova_queue_task(task);
}

static void nova_task_completed(NovaTask *task) {
    NovaFuture *drop_future = NULL;
    NovaTask *joiner = NULL;
    pthread_mutex_lock(&task->mutex);
    task->done = true;
    joiner = task->joiner;
    task->joiner = NULL;
    if (task->detached) {
        drop_future = task->future;
        task->future = NULL;
    }
    pthread_cond_broadcast(&task->ready);
    pthread_mutex_unlock(&task->mutex);

    if (joiner != NULL) {
        nova_task_wake(joiner);
    }
    if (drop_future != NULL) {
        drop_future->drop(drop_future);
    }
    nova_task_release(task);

    pthread_mutex_lock(&scheduler_mutex);
    outstanding_tasks -= 1;
    if (outstanding_tasks == 0) {
        pthread_cond_broadcast(&scheduler_idle);
    }
    pthread_mutex_unlock(&scheduler_mutex);
}

static void *nova_worker_main(void *opaque) {
    NovaWorker *worker = opaque;
    for (;;) {
        pthread_mutex_lock(&worker->mutex);
        while (worker->head == NULL && !worker->stopping) {
            pthread_cond_wait(&worker->ready, &worker->mutex);
        }
        if (worker->head == NULL && worker->stopping) {
            pthread_mutex_unlock(&worker->mutex);
            return NULL;
        }
        NovaTask *task = worker->head;
        worker->head = task->next;
        if (worker->head == NULL) {
            worker->tail = NULL;
        }
        pthread_mutex_unlock(&worker->mutex);

        nova_current_task = task;
        bool finished = task->future->poll(task->future, NULL, NULL);
        nova_current_task = NULL;
        if (finished) {
            nova_task_completed(task);
        } else if (task->park_requested) {
            task->park_requested = false;
            nova_task_park_commit(task);
        } else {
            nova_queue_task(task);
        }
    }
}

static void nova_pool_initialize(void) {
    for (unsigned index = 0; index < NOVA_WORKER_COUNT; ++index) {
        if (pthread_mutex_init(&workers[index].mutex, NULL) != 0
            || pthread_cond_init(&workers[index].ready, NULL) != 0) {
            abort();
        }
    }
    for (unsigned index = 0; index < NOVA_WORKER_COUNT; ++index) {
        if (pthread_create(&workers[index].thread, NULL, nova_worker_main, &workers[index]) != 0) {
            abort();
        }
    }
    atomic_store_explicit(&pool_started, true, memory_order_release);
}

#ifdef NOVA_HAVE_REACTOR

/* ------------------------------------------------------------------------
 * Réacteur d'entrées-sorties (Linux : `epoll`).
 *
 * `nova_reactor_wait(fd, événements, délai, jeton)` suspend l'appelant jusqu'à
 * l'une de ces causes (la première gagne) :
 *   - le descripteur est prêt (lecture et/ou écriture) ;
 *   - le délai en millisecondes est écoulé (`fd` < 0 : une simple minuterie) ;
 *   - le jeton d'annulation est levé (`nova_reactor_token_fire`).
 * Dans une fibre d'une tâche d'un worker, la *tâche* est garée : sa fibre cède,
 * le `poll` rend « pas prête » et le worker ne la remet PAS en file ; le fil
 * réacteur la réveille. Les deux workers restent donc libres pendant que des
 * milliers de tâches attendent. Ailleurs (fil principal sous `block_on`, fil
 * `std::threading`), c'est le fil qui attend, sur une condition que le
 * réacteur signale : aucune boucle active dans les deux cas.
 *
 * Choix : un fil réacteur dédié, lancé à la première attente, qui dort dans
 * `epoll_wait` (délai = prochaine minuterie du tas) et que `nova_rt_shutdown`
 * arrête et joint une fois les tâches finies. Les attentes vivent dans une
 * table protégée par un seul verrou ; un `epoll_event` porte `génération|index`,
 * donc un événement tardif d'une attente déjà terminée est ignoré. Un
 * descripteur est enregistré en `EPOLLONESHOT` pour la durée d'une attente
 * (une seule attente à la fois par descripteur).
 * ------------------------------------------------------------------------ */

enum { NOVA_EVENT_READ = 1, NOVA_EVENT_WRITE = 2 };
enum { NOVA_WAIT_READY = 1, NOVA_WAIT_TIMEOUT = 2, NOVA_WAIT_CANCELLED = 3 };
enum { NOVA_WAIT_FREE = 0, NOVA_WAIT_PENDING = 1, NOVA_WAIT_FIRED = 2 };

/* attendeur qui n'est pas une tâche : un fil qui dort sur `cond` */
typedef struct {
    pthread_mutex_t mutex;
    pthread_cond_t cond;
    bool fired;
} NovaThreadWaiter;

typedef struct {
    uint32_t generation;
    int state;
    int32_t result;
    int32_t fd;            /* -1 : minuterie seule */
    int64_t deadline;      /* ns de CLOCK_MONOTONIC, -1 : aucune */
    int32_t heap_pos;      /* position dans le tas des minuteries, -1 : hors tas */
    int32_t token;         /* index du jeton surveillé, -1 : aucun */
    int32_t token_prev;
    int32_t token_next;
    int32_t next_free;
    NovaTask *task;        /* attendeur : une tâche garée… */
    NovaThreadWaiter *thread; /* … ou un fil */
} NovaWait;

typedef struct {
    uint32_t generation;
    bool used;
    bool fired;
    int32_t head;          /* première attente surveillant ce jeton */
    int32_t next_free;
} NovaToken;

#define NOVA_WAKE_TAG UINT64_MAX

static struct {
    pthread_mutex_t mutex;
    atomic_bool started;
    bool stopping;
    bool stopped;
    int epoll_fd;
    int wake_fd;
    pthread_t thread;
    NovaWait *waits;
    size_t wait_count;
    size_t wait_capacity;
    int32_t free_wait;
    int32_t *heap;
    size_t heap_size;
    size_t heap_capacity;
    NovaToken *tokens;
    size_t token_count;
    size_t token_capacity;
    int32_t free_token;
    int64_t pending;
} nova_reactor = {
    .mutex = PTHREAD_MUTEX_INITIALIZER,
    .free_wait = -1,
    .free_token = -1,
};

static int64_t nova_now_ns(void) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (int64_t)now.tv_sec * 1000000000 + now.tv_nsec;
}

/* --- tas binaire des minuteries (indices de `waits`, clé `deadline`) --- */

static void nova_heap_place(size_t position, int32_t index) {
    nova_reactor.heap[position] = index;
    nova_reactor.waits[index].heap_pos = (int32_t)position;
}

static void nova_heap_up(size_t position) {
    int32_t index = nova_reactor.heap[position];
    int64_t key = nova_reactor.waits[index].deadline;
    while (position > 0) {
        size_t parent = (position - 1) / 2;
        int32_t up = nova_reactor.heap[parent];
        if (nova_reactor.waits[up].deadline <= key) {
            break;
        }
        nova_heap_place(position, up);
        position = parent;
    }
    nova_heap_place(position, index);
}

static void nova_heap_down(size_t position) {
    int32_t index = nova_reactor.heap[position];
    int64_t key = nova_reactor.waits[index].deadline;
    for (;;) {
        size_t child = position * 2 + 1;
        if (child >= nova_reactor.heap_size) {
            break;
        }
        if (child + 1 < nova_reactor.heap_size
            && nova_reactor.waits[nova_reactor.heap[child + 1]].deadline
                   < nova_reactor.waits[nova_reactor.heap[child]].deadline) {
            child += 1;
        }
        if (nova_reactor.waits[nova_reactor.heap[child]].deadline >= key) {
            break;
        }
        nova_heap_place(position, nova_reactor.heap[child]);
        position = child;
    }
    nova_heap_place(position, index);
}

static void nova_heap_push(int32_t index) {
    if (nova_reactor.heap_size == nova_reactor.heap_capacity) {
        size_t capacity = nova_reactor.heap_capacity == 0 ? 64 : nova_reactor.heap_capacity * 2;
        int32_t *grown = realloc(nova_reactor.heap, capacity * sizeof(int32_t));
        if (grown == NULL) {
            abort();
        }
        nova_reactor.heap = grown;
        nova_reactor.heap_capacity = capacity;
    }
    size_t position = nova_reactor.heap_size++;
    nova_heap_place(position, index);
    nova_heap_up(position);
}

static void nova_heap_remove(int32_t index) {
    size_t position = (size_t)nova_reactor.waits[index].heap_pos;
    nova_reactor.waits[index].heap_pos = -1;
    nova_reactor.heap_size -= 1;
    if (position == nova_reactor.heap_size) {
        return;
    }
    int32_t moved = nova_reactor.heap[nova_reactor.heap_size];
    nova_heap_place(position, moved);
    nova_heap_up(position);
    nova_heap_down((size_t)nova_reactor.waits[moved].heap_pos);
}

/* --- table des attentes --- */

static int32_t nova_wait_alloc(void) {
    if (nova_reactor.free_wait < 0) {
        if (nova_reactor.wait_count == nova_reactor.wait_capacity) {
            size_t capacity = nova_reactor.wait_capacity == 0 ? 256 : nova_reactor.wait_capacity * 2;
            NovaWait *grown = realloc(nova_reactor.waits, capacity * sizeof(NovaWait));
            if (grown == NULL) {
                abort();
            }
            nova_reactor.waits = grown;
            nova_reactor.wait_capacity = capacity;
        }
        int32_t fresh = (int32_t)nova_reactor.wait_count++;
        memset(&nova_reactor.waits[fresh], 0, sizeof(NovaWait));
        nova_reactor.waits[fresh].generation = 1;
        nova_reactor.waits[fresh].next_free = -1;
        nova_reactor.free_wait = fresh;
    }
    int32_t index = nova_reactor.free_wait;
    NovaWait *wait = &nova_reactor.waits[index];
    nova_reactor.free_wait = wait->next_free;
    uint32_t generation = wait->generation;
    memset(wait, 0, sizeof(*wait));
    wait->generation = generation;
    wait->state = NOVA_WAIT_PENDING;
    wait->fd = -1;
    wait->deadline = -1;
    wait->heap_pos = -1;
    wait->token = -1;
    wait->token_prev = -1;
    wait->token_next = -1;
    wait->next_free = -1;
    return index;
}

static void nova_wait_free(int32_t index) {
    NovaWait *wait = &nova_reactor.waits[index];
    wait->state = NOVA_WAIT_FREE;
    wait->generation += 1;
    if (wait->generation == 0) {
        wait->generation = 1;
    }
    wait->task = NULL;
    wait->thread = NULL;
    wait->next_free = nova_reactor.free_wait;
    nova_reactor.free_wait = index;
}

static void nova_token_unlink(int32_t index) {
    NovaWait *wait = &nova_reactor.waits[index];
    if (wait->token < 0) {
        return;
    }
    if (wait->token_prev >= 0) {
        nova_reactor.waits[wait->token_prev].token_next = wait->token_next;
    } else {
        nova_reactor.tokens[wait->token].head = wait->token_next;
    }
    if (wait->token_next >= 0) {
        nova_reactor.waits[wait->token_next].token_prev = wait->token_prev;
    }
    wait->token = -1;
    wait->token_prev = -1;
    wait->token_next = -1;
}

/* Termine l'attente `index` (verrou pris) : la retire d'epoll, du tas et de
 * son jeton, note le résultat, puis réveille son attendeur. Sans effet si elle
 * est déjà terminée : la première cause gagne. */
static void nova_wait_fire(int32_t index, int32_t result) {
    NovaWait *wait = &nova_reactor.waits[index];
    if (wait->state != NOVA_WAIT_PENDING) {
        return;
    }
    wait->state = NOVA_WAIT_FIRED;
    wait->result = result;
    if (wait->fd >= 0) {
        epoll_ctl(nova_reactor.epoll_fd, EPOLL_CTL_DEL, wait->fd, NULL);
    }
    if (wait->heap_pos >= 0) {
        nova_heap_remove(index);
    }
    nova_token_unlink(index);
    nova_reactor.pending -= 1;
    if (wait->task != NULL) {
        nova_task_wake(wait->task);
    } else if (wait->thread != NULL) {
        NovaThreadWaiter *waiter = wait->thread;
        pthread_mutex_lock(&waiter->mutex);
        waiter->fired = true;
        pthread_cond_signal(&waiter->cond);
        pthread_mutex_unlock(&waiter->mutex);
    }
}

/* --- fil réacteur --- */

static void nova_reactor_wake(void) {
    uint64_t one = 1;
    ssize_t written = write(nova_reactor.wake_fd, &one, sizeof one);
    (void)written;
}

static void *nova_reactor_main(void *opaque) {
    (void)opaque;
    struct epoll_event events[256];
    for (;;) {
        pthread_mutex_lock(&nova_reactor.mutex);
        bool stopping = nova_reactor.stopping;
        int timeout = -1;
        if (nova_reactor.heap_size > 0) {
            int64_t left = nova_reactor.waits[nova_reactor.heap[0]].deadline - nova_now_ns();
            if (left <= 0) {
                timeout = 0;
            } else {
                int64_t ms = (left + 999999) / 1000000;
                timeout = ms > INT_MAX / 2 ? INT_MAX / 2 : (int)ms;
            }
        }
        pthread_mutex_unlock(&nova_reactor.mutex);
        if (stopping) {
            break;
        }

        int count = epoll_wait(nova_reactor.epoll_fd, events, 256, timeout);
        if (count < 0 && errno != EINTR) {
            abort();
        }
        pthread_mutex_lock(&nova_reactor.mutex);
        for (int at = 0; at < count; ++at) {
            uint64_t tag = events[at].data.u64;
            if (tag == NOVA_WAKE_TAG) {
                uint64_t drained;
                ssize_t got = read(nova_reactor.wake_fd, &drained, sizeof drained);
                (void)got;
                continue;
            }
            uint32_t index = (uint32_t)(tag & 0xffffffffu);
            uint32_t generation = (uint32_t)(tag >> 32);
            if (index < nova_reactor.wait_count
                && nova_reactor.waits[index].generation == generation) {
                nova_wait_fire((int32_t)index, NOVA_WAIT_READY);
            }
        }
        int64_t now = nova_now_ns();
        while (nova_reactor.heap_size > 0
               && nova_reactor.waits[nova_reactor.heap[0]].deadline <= now) {
            nova_wait_fire(nova_reactor.heap[0], NOVA_WAIT_TIMEOUT);
        }
        pthread_mutex_unlock(&nova_reactor.mutex);
    }
    return NULL;
}

/* Lance le réacteur (une fois) : 1 s'il tourne, 0 s'il est arrêté, -1 s'il
 * n'a pas pu démarrer (`errno`). */
static int nova_reactor_ensure(void) {
    if (atomic_load_explicit(&nova_reactor.started, memory_order_acquire)) {
        return 1;
    }
    pthread_mutex_lock(&nova_reactor.mutex);
    if (nova_reactor.stopped) {
        pthread_mutex_unlock(&nova_reactor.mutex);
        return 0;
    }
    if (!atomic_load(&nova_reactor.started)) {
        int epoll_fd = epoll_create1(EPOLL_CLOEXEC);
        int wake_fd = eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC);
        struct epoll_event wake = { .events = EPOLLIN, .data.u64 = NOVA_WAKE_TAG };
        if (epoll_fd < 0 || wake_fd < 0
            || epoll_ctl(epoll_fd, EPOLL_CTL_ADD, wake_fd, &wake) != 0) {
            int failure = errno;
            if (epoll_fd >= 0) {
                close(epoll_fd);
            }
            if (wake_fd >= 0) {
                close(wake_fd);
            }
            pthread_mutex_unlock(&nova_reactor.mutex);
            errno = failure;
            return -1;
        }
        nova_reactor.epoll_fd = epoll_fd;
        nova_reactor.wake_fd = wake_fd;
        if (pthread_create(&nova_reactor.thread, NULL, nova_reactor_main, NULL) != 0) {
            close(epoll_fd);
            close(wake_fd);
            pthread_mutex_unlock(&nova_reactor.mutex);
            errno = EAGAIN;
            return -1;
        }
        atomic_store_explicit(&nova_reactor.started, true, memory_order_release);
    }
    pthread_mutex_unlock(&nova_reactor.mutex);
    return 1;
}

/* Arrête et joint le réacteur ; les attentes encore en cours sont annulées. */
static void nova_reactor_stop(void) {
    pthread_mutex_lock(&nova_reactor.mutex);
    if (nova_reactor.stopped) {
        pthread_mutex_unlock(&nova_reactor.mutex);
        return;
    }
    nova_reactor.stopped = true;
    if (!atomic_load(&nova_reactor.started)) {
        pthread_mutex_unlock(&nova_reactor.mutex);
        return;
    }
    nova_reactor.stopping = true;
    for (size_t index = 0; index < nova_reactor.wait_count; ++index) {
        nova_wait_fire((int32_t)index, NOVA_WAIT_CANCELLED);
    }
    pthread_mutex_unlock(&nova_reactor.mutex);
    nova_reactor_wake();
    pthread_join(nova_reactor.thread, NULL);
    pthread_mutex_lock(&nova_reactor.mutex);
    close(nova_reactor.epoll_fd);
    close(nova_reactor.wake_fd);
    atomic_store(&nova_reactor.started, false);
    pthread_mutex_unlock(&nova_reactor.mutex);
}

/* Index du jeton `token` (verrou pris), -1 s'il n'existe plus. */
static int32_t nova_token_index(int64_t token) {
    if (token <= 0) {
        return -1;
    }
    uint32_t slot = (uint32_t)(token & 0xffffffff);
    uint32_t generation = (uint32_t)((uint64_t)token >> 32);
    if (slot == 0 || slot > nova_reactor.token_count) {
        return -1;
    }
    NovaToken *entry = &nova_reactor.tokens[slot - 1];
    if (!entry->used || entry->generation != generation) {
        return -1;
    }
    return (int32_t)(slot - 1);
}

/* Le jeton `token` est-il levé (ou inconnu : même réponse que le chemin
 * normal) ? Prend le verrou du réacteur. */
static bool nova_token_cancelled(int64_t token) {
    pthread_mutex_lock(&nova_reactor.mutex);
    int32_t index = nova_token_index(token);
    bool cancelled = index < 0 || nova_reactor.tokens[index].fired;
    pthread_mutex_unlock(&nova_reactor.mutex);
    return cancelled;
}

/* Attente sans réacteur (arrêté) : bloque ce fil sur `poll`. Plus personne ne
 * réveille : une attente sur un jeton relit son état toutes les 20 ms (un jeton
 * levé donne 3), et un délai plus long que `poll` n'accepte est repris par
 * morceaux au lieu de devenir infini. */
static int32_t nova_wait_without_reactor(int32_t fd, int32_t events, int64_t timeout_ms,
                                         int64_t token) {
    struct pollfd probe = { .fd = fd, .events = 0, .revents = 0 };
    if (events & NOVA_EVENT_READ) {
        probe.events |= POLLIN;
    }
    if (events & NOVA_EVENT_WRITE) {
        probe.events |= POLLOUT;
    }
    int64_t remaining = timeout_ms; /* < 0 : sans délai */
    for (;;) {
        if (token != 0 && nova_token_cancelled(token)) {
            return NOVA_WAIT_CANCELLED;
        }
        int64_t step = remaining;
        if (token != 0 && (step < 0 || step > 20)) {
            step = 20;
        }
        if (step < 0 || step > INT_MAX / 2) {
            step = step < 0 ? -1 : INT_MAX / 2;
        }
        int got;
        if (fd < 0) {
            got = poll(NULL, 0, (int)step);
        } else {
            do {
                got = poll(&probe, 1, (int)step);
            } while (got < 0 && errno == EINTR);
            if (got < 0) {
                return -1;
            }
        }
        if (got > 0) {
            return NOVA_WAIT_READY;
        }
        if (remaining >= 0) {
            remaining -= step;
            if (remaining <= 0) {
                return NOVA_WAIT_TIMEOUT;
            }
        }
    }
}

/* Attend `fd` (`events` : 1 lecture, 2 écriture ; `fd` < 0 : minuterie seule),
 * au plus `timeout_ms` millisecondes (< 0 : sans délai) et tant que le jeton
 * `token` (0 : aucun) n'est pas levé. Rend 1 (prêt : `EPOLLERR`/`EPOLLHUP`
 * comptent, l'appel système suivant dira l'erreur), 2 (délai écoulé), 3
 * (annulé, ou jeton inconnu) ou -1 (`errno` : par exemple `EPERM` pour un
 * fichier ordinaire, `EEXIST` si le descripteur est déjà attendu). Un délai
 * de 0 sonde sans attendre. */
int32_t nova_reactor_wait(int32_t fd, int32_t events, int64_t timeout_ms, int64_t token) {
    if ((fd < 0 && timeout_ms < 0 && token == 0)
        || (fd >= 0 && (events & (NOVA_EVENT_READ | NOVA_EVENT_WRITE)) == 0)) {
        errno = EINVAL;
        return -1;
    }
    if (timeout_ms > 4000000000000LL) {
        timeout_ms = 4000000000000LL;
    }
    int running = nova_reactor_ensure();
    if (running < 0) {
        return -1;
    }
    if (running == 0) {
        return nova_wait_without_reactor(fd, events, timeout_ms, token);
    }

    NovaTask *task = nova_current_task;
    bool park = task != NULL && active_fiber != NULL;
    NovaThreadWaiter waiter;
    if (!park) {
        pthread_mutex_init(&waiter.mutex, NULL);
        pthread_cond_init(&waiter.cond, NULL);
        waiter.fired = false;
    }

    pthread_mutex_lock(&nova_reactor.mutex);
    if (nova_reactor.stopping) {
        /* arrêt en cours : plus personne pour réveiller, on bloque sur `poll` */
        pthread_mutex_unlock(&nova_reactor.mutex);
        if (!park) {
            pthread_cond_destroy(&waiter.cond);
            pthread_mutex_destroy(&waiter.mutex);
        }
        return nova_wait_without_reactor(fd, events, timeout_ms, token);
    }
    int32_t token_index = -1;
    if (token != 0) {
        token_index = nova_token_index(token);
        if (token_index < 0 || nova_reactor.tokens[token_index].fired) {
            pthread_mutex_unlock(&nova_reactor.mutex);
            if (!park) {
                pthread_cond_destroy(&waiter.cond);
                pthread_mutex_destroy(&waiter.mutex);
            }
            return NOVA_WAIT_CANCELLED;
        }
    }
    if (timeout_ms == 0) {
        /* sonde : prêt tout de suite ou non, sans rien enregistrer */
        pthread_mutex_unlock(&nova_reactor.mutex);
        if (!park) {
            pthread_cond_destroy(&waiter.cond);
            pthread_mutex_destroy(&waiter.mutex);
        }
        return fd < 0 ? NOVA_WAIT_TIMEOUT : nova_wait_without_reactor(fd, events, 0, 0);
    }

    int32_t index = nova_wait_alloc();
    NovaWait *wait = &nova_reactor.waits[index];
    wait->fd = fd;
    if (fd >= 0) {
        struct epoll_event event;
        memset(&event, 0, sizeof event);
        event.events = EPOLLONESHOT;
        if (events & NOVA_EVENT_READ) {
            event.events |= EPOLLIN;
        }
        if (events & NOVA_EVENT_WRITE) {
            event.events |= EPOLLOUT;
        }
        event.data.u64 = ((uint64_t)wait->generation << 32) | (uint32_t)index;
        if (epoll_ctl(nova_reactor.epoll_fd, EPOLL_CTL_ADD, fd, &event) != 0) {
            int failure = errno;
            wait->fd = -1;
            nova_wait_free(index);
            pthread_mutex_unlock(&nova_reactor.mutex);
            if (!park) {
                pthread_cond_destroy(&waiter.cond);
                pthread_mutex_destroy(&waiter.mutex);
            }
            errno = failure;
            return -1;
        }
    }
    bool earliest = false;
    if (timeout_ms > 0) {
        wait->deadline = nova_now_ns() + timeout_ms * 1000000;
        nova_heap_push(index);
        earliest = wait->heap_pos == 0;
    }
    if (token_index >= 0) {
        wait->token = token_index;
        wait->token_next = nova_reactor.tokens[token_index].head;
        if (wait->token_next >= 0) {
            nova_reactor.waits[wait->token_next].token_prev = index;
        }
        nova_reactor.tokens[token_index].head = index;
    }
    nova_reactor.pending += 1;
    if (park) {
        wait->task = task;
        task->park_requested = true;
        atomic_store(&task->park, 1);
    } else {
        wait->thread = &waiter;
    }
    pthread_mutex_unlock(&nova_reactor.mutex);
    if (earliest) {
        nova_reactor_wake();
    }

    if (park) {
        for (;;) {
            nova_rt_fiber_yield();
            pthread_mutex_lock(&nova_reactor.mutex);
            bool done = nova_reactor.waits[index].state == NOVA_WAIT_FIRED;
            if (!done) {
                /* réveil sans cause (jamais en pratique) : se garer à nouveau */
                task->park_requested = true;
                atomic_store(&task->park, 1);
            }
            pthread_mutex_unlock(&nova_reactor.mutex);
            if (done) {
                break;
            }
        }
    } else {
        pthread_mutex_lock(&waiter.mutex);
        while (!waiter.fired) {
            pthread_cond_wait(&waiter.cond, &waiter.mutex);
        }
        pthread_mutex_unlock(&waiter.mutex);
        pthread_cond_destroy(&waiter.cond);
        pthread_mutex_destroy(&waiter.mutex);
    }

    pthread_mutex_lock(&nova_reactor.mutex);
    int32_t result = nova_reactor.waits[index].result;
    nova_wait_free(index);
    pthread_mutex_unlock(&nova_reactor.mutex);
    return result;
}

/* Nombre d'attentes enregistrées auprès du réacteur (tâches garées, fils en
 * attente) : de quoi vérifier qu'on ne boucle pas et qu'on ne fuit pas. */
int64_t nova_reactor_pending(void) {
    pthread_mutex_lock(&nova_reactor.mutex);
    int64_t pending = nova_reactor.pending;
    pthread_mutex_unlock(&nova_reactor.mutex);
    return pending;
}

/* Jeton d'annulation : levé, il réveille (code 3) toutes les attentes qui le
 * surveillent et fait échouer les suivantes tant qu'il n'est pas remis à zéro.
 * Rend un identifiant non nul. */
int64_t nova_reactor_token_new(void) {
    pthread_mutex_lock(&nova_reactor.mutex);
    int32_t index = nova_reactor.free_token;
    if (index >= 0) {
        nova_reactor.free_token = nova_reactor.tokens[index].next_free;
    } else {
        if (nova_reactor.token_count == nova_reactor.token_capacity) {
            size_t capacity = nova_reactor.token_capacity == 0 ? 16 : nova_reactor.token_capacity * 2;
            NovaToken *grown = realloc(nova_reactor.tokens, capacity * sizeof(NovaToken));
            if (grown == NULL) {
                abort();
            }
            nova_reactor.tokens = grown;
            nova_reactor.token_capacity = capacity;
        }
        index = (int32_t)nova_reactor.token_count++;
        nova_reactor.tokens[index].generation = 1;
    }
    NovaToken *entry = &nova_reactor.tokens[index];
    entry->used = true;
    entry->fired = false;
    entry->head = -1;
    entry->next_free = -1;
    int64_t id = ((int64_t)entry->generation << 32) | (int64_t)(index + 1);
    pthread_mutex_unlock(&nova_reactor.mutex);
    return id;
}

void nova_reactor_token_fire(int64_t token) {
    pthread_mutex_lock(&nova_reactor.mutex);
    int32_t index = nova_token_index(token);
    if (index >= 0) {
        nova_reactor.tokens[index].fired = true;
        while (nova_reactor.tokens[index].head >= 0) {
            nova_wait_fire(nova_reactor.tokens[index].head, NOVA_WAIT_CANCELLED);
        }
    }
    pthread_mutex_unlock(&nova_reactor.mutex);
}

void nova_reactor_token_reset(int64_t token) {
    pthread_mutex_lock(&nova_reactor.mutex);
    int32_t index = nova_token_index(token);
    if (index >= 0) {
        nova_reactor.tokens[index].fired = false;
    }
    pthread_mutex_unlock(&nova_reactor.mutex);
}

void nova_reactor_token_free(int64_t token) {
    pthread_mutex_lock(&nova_reactor.mutex);
    int32_t index = nova_token_index(token);
    if (index >= 0) {
        while (nova_reactor.tokens[index].head >= 0) {
            nova_wait_fire(nova_reactor.tokens[index].head, NOVA_WAIT_CANCELLED);
        }
        NovaToken *entry = &nova_reactor.tokens[index];
        entry->used = false;
        entry->generation += 1;
        if (entry->generation == 0) {
            entry->generation = 1;
        }
        entry->next_free = nova_reactor.free_token;
        nova_reactor.free_token = index;
    }
    pthread_mutex_unlock(&nova_reactor.mutex);
}

#else /* !NOVA_HAVE_REACTOR */

/* ------------------------------------------------------------------------
 * Hors Linux il n'y a pas de réacteur (`epoll`) : les programmes qui
 * n'utilisent pas `std::aio` se compilent et tournent comme avant ; ceux qui
 * l'utilisent reçoivent `ENOSYS` (`nova_reactor_wait` rend -1, un jeton n'est
 * jamais créé).
 * ------------------------------------------------------------------------ */

static void nova_reactor_stop(void) {}

int32_t nova_reactor_wait(int32_t fd, int32_t events, int64_t timeout_ms, int64_t token) {
    (void)fd;
    (void)events;
    (void)timeout_ms;
    (void)token;
    errno = ENOSYS;
    return -1;
}

int64_t nova_reactor_pending(void) {
    return 0;
}

int64_t nova_reactor_token_new(void) {
    errno = ENOSYS;
    return 0;
}

void nova_reactor_token_fire(int64_t token) {
    (void)token;
}

void nova_reactor_token_reset(int64_t token) {
    (void)token;
}

void nova_reactor_token_free(int64_t token) {
    (void)token;
}

#endif /* NOVA_HAVE_REACTOR */

static bool nova_join_poll(void *opaque, void *out, void *exception_out) {
    NovaJoinFuture *join = opaque;
    NovaTask *task = join->task;
    pthread_mutex_lock(&task->mutex);
    if (!task->done && nova_current_task != NULL && active_fiber != NULL) {
        /* une tâche attend une autre tâche : elle se gare jusqu'à sa fin au
         * lieu de se remettre en file en boucle */
        NovaTask *self = nova_current_task;
        task->joiner = self;
        self->park_requested = true;
        atomic_store(&self->park, 1);
        pthread_mutex_unlock(&task->mutex);
        return false;
    }
    /* hors d'une tâche (le fil principal, un fil `std::threading`), attendre
     * bloque ce fil, ce qui est le sens de `block_on` */
    while (!task->done) {
        pthread_cond_wait(&task->ready, &task->mutex);
    }
    bool done = task->done;
    NovaFuture *future = task->future;
    pthread_mutex_unlock(&task->mutex);

    if (!done) {
        return false;
    }
    if (future == NULL) {
        abort();
    }
    return future->poll(future, out, exception_out);
}

static void nova_join_drop(void *opaque) {
    NovaJoinFuture *join = opaque;
    if (join == NULL) {
        return;
    }
    NovaTask *task = join->task;
    NovaFuture *drop_future = NULL;
    pthread_mutex_lock(&task->mutex);
    task->detached = true;
    if (task->done) {
        drop_future = task->future;
        task->future = NULL;
    }
    pthread_mutex_unlock(&task->mutex);

    if (drop_future != NULL) {
        drop_future->drop(drop_future);
    }
    nova_task_release(task);
    free(join);
}

void *nova_rt_spawn(void *future_handle) {
    NovaFuture *future = future_handle;
    if (future == NULL || future->poll == NULL || future->drop == NULL) {
        abort();
    }
    if (pthread_once(&pool_once, nova_pool_initialize) != 0) {
        abort();
    }

    NovaTask *task = calloc(1, sizeof(*task));
    NovaJoinFuture *join = calloc(1, sizeof(*join));
    if (task == NULL || join == NULL) {
        abort();
    }
    if (pthread_mutex_init(&task->mutex, NULL) != 0
        || pthread_cond_init(&task->ready, NULL) != 0) {
        abort();
    }
    task->future = future;
    task->worker = &workers[atomic_fetch_add_explicit(&next_worker, 1, memory_order_relaxed)
        % NOVA_WORKER_COUNT];
    atomic_init(&task->references, 2);
    join->poll = nova_join_poll;
    join->drop = nova_join_drop;
    join->task = task;

    pthread_mutex_lock(&scheduler_mutex);
    if (pool_stopped) {
        pthread_mutex_unlock(&scheduler_mutex);
        abort();
    }
    outstanding_tasks += 1;
    pthread_mutex_unlock(&scheduler_mutex);
    nova_queue_task(task);
    return join;
}

static void nova_pool_shutdown(void) {
    if (!atomic_load_explicit(&pool_started, memory_order_acquire)) {
        return;
    }
    pthread_mutex_lock(&scheduler_mutex);
    if (pool_stopped) {
        pthread_mutex_unlock(&scheduler_mutex);
        return;
    }
    while (outstanding_tasks != 0) {
        pthread_cond_wait(&scheduler_idle, &scheduler_mutex);
    }
    pool_stopped = true;
    pthread_mutex_unlock(&scheduler_mutex);

    for (unsigned index = 0; index < NOVA_WORKER_COUNT; ++index) {
        pthread_mutex_lock(&workers[index].mutex);
        workers[index].stopping = true;
        pthread_cond_broadcast(&workers[index].ready);
        pthread_mutex_unlock(&workers[index].mutex);
    }
    for (unsigned index = 0; index < NOVA_WORKER_COUNT; ++index) {
        pthread_join(workers[index].thread, NULL);
        pthread_cond_destroy(&workers[index].ready);
        pthread_mutex_destroy(&workers[index].mutex);
    }
}

/* Attend la fin de toutes les tâches (y compris celles que le réacteur garde :
 * il tourne jusque-là), arrête les workers, puis le réacteur. */
void nova_rt_shutdown(void) {
    nova_pool_shutdown();
    nova_reactor_stop();
}

/* ------------------------------------------------------------------------
 * Arguments de la ligne de commande : `nova_rt_set_args` est appelé par le
 * `main` C généré, les deux autres sont lus par `std::env`. Le reste des
 * services système vit dans les unités C compagnons de la std
 * (`std/<module>/mod.c`, nova.md §23.20).
 * ------------------------------------------------------------------------ */

static int32_t process_argc;
static char **process_argv;

void nova_rt_set_args(int32_t argc, char **argv) {
    process_argc = argc;
    process_argv = argv;
}

int64_t nova_rt_arg_count(void) {
    return process_argc;
}

/* Argument `index` (0 = nom du programme), NULL hors bornes. */
char *nova_rt_arg(int64_t index) {
    if (index < 0 || index >= process_argc) {
        return NULL;
    }
    return process_argv[index];
}
