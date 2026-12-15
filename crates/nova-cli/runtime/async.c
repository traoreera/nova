#define _XOPEN_SOURCE 700

#include <dirent.h>
#include <errno.h>
#include <pthread.h>
#include <sched.h>
#include <stdbool.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <ucontext.h>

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

static void nova_queue_task(NovaTask *task);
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

static void nova_task_completed(NovaTask *task) {
    NovaFuture *drop_future = NULL;
    pthread_mutex_lock(&task->mutex);
    task->done = true;
    if (task->detached) {
        drop_future = task->future;
        task->future = NULL;
    }
    pthread_cond_broadcast(&task->ready);
    pthread_mutex_unlock(&task->mutex);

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

        if (task->future->poll(task->future, NULL, NULL)) {
            nova_task_completed(task);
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

static bool nova_join_poll(void *opaque, void *out, void *exception_out) {
    NovaJoinFuture *join = opaque;
    NovaTask *task = join->task;
    pthread_mutex_lock(&task->mutex);
    while (!task->done && active_fiber == NULL) {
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

void nova_rt_shutdown(void) {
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

/* ------------------------------------------------------------------------
 * Système : arguments de la ligne de commande, errno, nature d'un chemin.
 * Lu par `std::env` et `std::filesystem` (déclarations `@extern("C")`) ;
 * `nova_rt_set_args` est appelé par le `main` C généré.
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

int32_t nova_rt_errno(void) {
    return errno;
}

/* Nature d'un chemin, liens suivis : 0 absent, 1 fichier, 2 répertoire,
 * 3 autre (périphérique, tube…). */
int32_t nova_rt_path_kind(char *path) {
    struct stat info;
    if (stat(path, &info) != 0) {
        return 0;
    }
    if (S_ISREG(info.st_mode)) {
        return 1;
    }
    if (S_ISDIR(info.st_mode)) {
        return 2;
    }
    return 3;
}

/* Nom d'une entrée rendue par `readdir`. */
char *nova_rt_dirent_name(void *entry) {
    return ((struct dirent *)entry)->d_name;
}
