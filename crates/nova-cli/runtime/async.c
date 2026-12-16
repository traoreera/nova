#define _XOPEN_SOURCE 700
/* `posix_spawn_file_actions_addchdir_np` (glibc ≥ 2.29, macOS) */
#define _DEFAULT_SOURCE

#include <arpa/inet.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <poll.h>
#include <pthread.h>
#include <sched.h>
#include <spawn.h>
#include <stdbool.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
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

/* Classement d'un `errno` pour `std::io::IoError`, avec les constantes de
 * la plateforme : 1 NotFound, 2 PermissionDenied, 3 AlreadyExists,
 * 4 NotADirectory, 5 IsADirectory, 6 DirectoryNotEmpty, 0 autre. */
int32_t nova_rt_errno_kind(int32_t code) {
    switch (code) {
    case ENOENT:
        return 1;
    case EACCES:
    case EPERM:
        return 2;
    case EEXIST:
        return 3;
    case ENOTDIR:
        return 4;
    case EISDIR:
        return 5;
    case ENOTEMPTY:
        return 6;
    case ECONNREFUSED:
        return 7;
    case ECONNRESET:
        return 8;
    case EPIPE:
        return 9;
    case EADDRINUSE:
        return 10;
    case EADDRNOTAVAIL:
        return 11;
    case ETIMEDOUT:
        return 12;
    case ENOTCONN:
        return 14;
    default:
        /* délai d'un socket (`SO_RCVTIMEO`) ; EAGAIN et EWOULDBLOCK peuvent
           être égaux, d'où le test hors du `switch` */
        if (code == EAGAIN || code == EWOULDBLOCK) {
            return 12;
        }
        return 0;
    }
}

/* `errno` représentatif d'une classe de `nova_rt_errno_kind` (0 si aucune). */
int32_t nova_rt_errno_of_kind(int32_t kind) {
    /* 13 : nom d'hôte introuvable, sans `errno` */
    static const int32_t codes[] = {0,          ENOENT,       EACCES,     EEXIST,     ENOTDIR,
                                    EISDIR,     ENOTEMPTY,    ECONNREFUSED, ECONNRESET, EPIPE,
                                    EADDRINUSE, EADDRNOTAVAIL, ETIMEDOUT,  0,
                                    ENOTCONN};
    if (kind < 0 || kind > 14) {
        return 0;
    }
    return codes[kind];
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

/* ------------------------------------------------------------------------
 * Processus (`std::process`) : lancement par `posix_spawnp` (programme
 * cherché dans PATH, environnement et entrée standard hérités), attente, et
 * capture facultative des sorties standard et d'erreur.
 * ------------------------------------------------------------------------ */

typedef struct {
    pid_t pid;
    int capture;
    int out_fd;
    int err_fd;
    char *out;
    int64_t out_len;
    char *err;
    int64_t err_len;
} NovaProcess;

extern char **environ;

static void nova_process_close_pipes(int out_pipe[2], int err_pipe[2]) {
    for (int i = 0; i < 2; ++i) {
        if (out_pipe[i] >= 0) {
            close(out_pipe[i]);
        }
        if (err_pipe[i] >= 0) {
            close(err_pipe[i]);
        }
    }
}

/* Longueur de la clé d'une entrée d'environnement (`CLÉ=valeur` ou `CLÉ`). */
static size_t nova_env_key_len(const char *entry) {
    const char *equal = strchr(entry, '=');
    return equal == NULL ? strlen(entry) : (size_t)(equal - entry);
}

/* Environnement du fils : celui du programme (sauf si `clear`), puis chaque
 * modification dans l'ordre — `CLÉ=valeur` définit, `CLÉ` seule retire. */
static char **nova_process_environment(char **changes, int64_t count, int32_t clear) {
    size_t inherited = 0;
    if (!clear) {
        while (environ[inherited] != NULL) {
            inherited += 1;
        }
    }
    char **env = calloc(inherited + (size_t)count + 1, sizeof(char *));
    if (env == NULL) {
        return NULL;
    }
    size_t len = 0;
    for (size_t i = 0; i < inherited; ++i) {
        env[len++] = environ[i];
    }
    for (int64_t c = 0; c < count; ++c) {
        const char *change = changes[c];
        size_t key = nova_env_key_len(change);
        size_t kept = 0;
        for (size_t i = 0; i < len; ++i) {
            if (!(nova_env_key_len(env[i]) == key && strncmp(env[i], change, key) == 0)) {
                env[kept++] = env[i];
            }
        }
        len = kept;
        if (change[key] == '=') {
            env[len++] = changes[c];
        }
    }
    env[len] = NULL;
    return env;
}

/* Lance `argv[0]` avec les `argc` arguments de `argv`, dans le répertoire
 * `cwd` (chaîne vide : celui du programme) et l'environnement décrit par
 * `env_changes`/`env_clear` ; capture stdout et stderr si `capture` est non
 * nul. Rend un handle, ou NULL avec `errno` positionné (programme ou
 * répertoire introuvable : ENOENT). */
void *nova_rt_process_spawn(char **argv, int64_t argc, int32_t capture, char *cwd,
                            char **env_changes, int64_t env_count, int32_t env_clear) {
    if (argc < 1) {
        errno = EINVAL;
        return NULL;
    }
    char **args = calloc((size_t)argc + 1, sizeof(char *));
    NovaProcess *process = calloc(1, sizeof(NovaProcess));
    if (args == NULL || process == NULL) {
        free(args);
        free(process);
        errno = ENOMEM;
        return NULL;
    }
    memcpy(args, argv, (size_t)argc * sizeof(char *));
    char **env = nova_process_environment(env_changes, env_count, env_clear);
    if (env == NULL) {
        free(args);
        free(process);
        errno = ENOMEM;
        return NULL;
    }
    /* ce que `print` a mis en tampon sort avant tout ce qu'écrira le fils */
    fflush(NULL);
    int out_pipe[2] = {-1, -1};
    int err_pipe[2] = {-1, -1};
    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    int status = 0;
    if (capture) {
        if (pipe(out_pipe) != 0 || pipe(err_pipe) != 0) {
            status = errno;
        } else {
            posix_spawn_file_actions_adddup2(&actions, out_pipe[1], 1);
            posix_spawn_file_actions_adddup2(&actions, err_pipe[1], 2);
            posix_spawn_file_actions_addclose(&actions, out_pipe[0]);
            posix_spawn_file_actions_addclose(&actions, err_pipe[0]);
            posix_spawn_file_actions_addclose(&actions, out_pipe[1]);
            posix_spawn_file_actions_addclose(&actions, err_pipe[1]);
        }
    }
    if (status == 0 && cwd[0] != '\0') {
        status = posix_spawn_file_actions_addchdir_np(&actions, cwd);
    }
    if (status == 0) {
        status = posix_spawnp(&process->pid, args[0], &actions, NULL, args, env);
    }
    posix_spawn_file_actions_destroy(&actions);
    free(args);
    free(env);
    if (status != 0) {
        nova_process_close_pipes(out_pipe, err_pipe);
        free(process);
        errno = status;
        return NULL;
    }
    process->capture = capture != 0;
    if (process->capture) {
        close(out_pipe[1]);
        close(err_pipe[1]);
        process->out_fd = out_pipe[0];
        process->err_fd = err_pipe[0];
    }
    return process;
}

/* Ajoute ce qui est lisible sur `fd` au tampon ; 0 à la fin du flux. */
static int nova_process_drain(int fd, char **buffer, int64_t *len) {
    char chunk[4096];
    ssize_t got = read(fd, chunk, sizeof chunk);
    if (got < 0 && errno == EINTR) {
        return 1;
    }
    if (got <= 0) {
        return 0;
    }
    char *grown = realloc(*buffer, (size_t)(*len + got));
    if (grown == NULL) {
        abort();
    }
    memcpy(grown + *len, chunk, (size_t)got);
    *buffer = grown;
    *len += got;
    return 1;
}

/* Attend la fin du processus (après avoir lu toutes ses sorties capturées).
 * Rend son code de sortie, 128 + n s'il a été tué par le signal n. */
int32_t nova_rt_process_wait(void *handle) {
    NovaProcess *process = handle;
    if (process->capture) {
        struct pollfd fds[2] = {{process->out_fd, POLLIN, 0}, {process->err_fd, POLLIN, 0}};
        int open_count = 2;
        while (open_count > 0) {
            if (poll(fds, 2, -1) < 0) {
                if (errno == EINTR) {
                    continue;
                }
                break;
            }
            for (int i = 0; i < 2; ++i) {
                if (fds[i].fd < 0 || fds[i].revents == 0) {
                    continue;
                }
                char **buffer = i == 0 ? &process->out : &process->err;
                int64_t *len = i == 0 ? &process->out_len : &process->err_len;
                if (!nova_process_drain(fds[i].fd, buffer, len)) {
                    close(fds[i].fd);
                    fds[i].fd = -1;
                    open_count -= 1;
                }
            }
        }
        for (int i = 0; i < 2; ++i) {
            if (fds[i].fd >= 0) {
                close(fds[i].fd);
            }
        }
    }
    int status = 0;
    while (waitpid(process->pid, &status, 0) < 0) {
        if (errno != EINTR) {
            return -1;
        }
    }
    if (WIFSIGNALED(status)) {
        return 128 + WTERMSIG(status);
    }
    return WEXITSTATUS(status);
}

/* Sortie standard capturée (pointeur NULL si vide). */
char *nova_rt_process_stdout(void *handle) {
    return ((NovaProcess *)handle)->out;
}

int64_t nova_rt_process_stdout_len(void *handle) {
    return ((NovaProcess *)handle)->out_len;
}

/* Sortie d'erreur capturée (pointeur NULL si vide). */
char *nova_rt_process_stderr(void *handle) {
    return ((NovaProcess *)handle)->err;
}

int64_t nova_rt_process_stderr_len(void *handle) {
    return ((NovaProcess *)handle)->err_len;
}

void nova_rt_process_free(void *handle) {
    NovaProcess *process = handle;
    free(process->out);
    free(process->err);
    free(process);
}

/* ------------------------------------------------------------------------
 * Entrée standard (`std::io`) : un tampon opaque rendu à la std, qui en lit
 * les octets puis le libère.
 * ------------------------------------------------------------------------ */

typedef struct {
    char *data;
    int64_t len;
} NovaBuffer;

/* Ligne suivante de l'entrée standard, sans `\n` ni `\r\n` final. NULL en
 * fin d'entrée (`errno` = 0) ou sur erreur (`errno` positionné). */
void *nova_rt_stdin_line(void) {
    /* une invite écrite par `print` doit paraître avant d'attendre */
    fflush(stdout);
    NovaBuffer *buffer = calloc(1, sizeof(NovaBuffer));
    if (buffer == NULL) {
        errno = ENOMEM;
        return NULL;
    }
    size_t capacity = 0;
    errno = 0;
    ssize_t got = getline(&buffer->data, &capacity, stdin);
    if (got < 0) {
        int failure = ferror(stdin) ? errno : 0;
        free(buffer->data);
        free(buffer);
        errno = failure;
        return NULL;
    }
    if (got > 0 && buffer->data[got - 1] == '\n') {
        got -= 1;
        if (got > 0 && buffer->data[got - 1] == '\r') {
            got -= 1;
        }
    }
    buffer->len = got;
    return buffer;
}

/* Tout le reste de l'entrée standard ; NULL sur erreur (`errno`). */
void *nova_rt_stdin_all(void) {
    fflush(stdout);
    NovaBuffer *buffer = calloc(1, sizeof(NovaBuffer));
    if (buffer == NULL) {
        errno = ENOMEM;
        return NULL;
    }
    char chunk[4096];
    size_t got;
    while ((got = fread(chunk, 1, sizeof chunk, stdin)) > 0) {
        char *grown = realloc(buffer->data, (size_t)buffer->len + got);
        if (grown == NULL) {
            abort();
        }
        memcpy(grown + buffer->len, chunk, got);
        buffer->data = grown;
        buffer->len += (int64_t)got;
    }
    if (ferror(stdin)) {
        int failure = errno;
        free(buffer->data);
        free(buffer);
        errno = failure;
        return NULL;
    }
    return buffer;
}

/* Octets d'un tampon (NULL s'il est vide). */
char *nova_rt_buffer_data(void *handle) {
    return ((NovaBuffer *)handle)->data;
}

int64_t nova_rt_buffer_len(void *handle) {
    return ((NovaBuffer *)handle)->len;
}

void nova_rt_buffer_free(void *handle) {
    NovaBuffer *buffer = handle;
    free(buffer->data);
    free(buffer);
}

/* ----- threads système (`std::threading`, nova.md §23.16) ----- */

/* Défini par le préambule IR : message de l'exception ou du panic, puis
   arrêt du programme. Faible : un harnais C lié sans IR n'en a pas
   besoin tant qu'aucun thread NOVA ne lève. */
extern void nova_rt_unhandled(void *tag, int64_t payload) __attribute__((weak));

typedef struct {
    void *tag;
    int64_t payload;
} NovaThreadException;

/* Point d'entrée NOVA d'un thread : fonction ordinaire `fn(*mut Start<T, R>)`
   (bloc de démarrage, puis slot d'exception). */
typedef void (*NovaThreadEntry)(void *block, void *exception_out);

/* Le premier mot du bloc de démarrage est le point d'entrée ; une exception
   ou un panic qui sort du thread termine le programme, comme dans `main`. */
static void *nova_thread_main(void *block) {
    NovaThreadEntry entry = *(NovaThreadEntry *)block;
    NovaThreadException exception = {NULL, 0};
    entry(block, &exception);
    if (exception.tag != NULL) {
        if (nova_rt_unhandled != NULL) {
            nova_rt_unhandled(exception.tag, exception.payload);
        }
        abort();
    }
    return NULL;
}

/* Lance un thread sur `block` ; NULL (errno positionné) en cas d'échec. */
void *nova_rt_thread_spawn(void *block) {
    pthread_t *thread = malloc(sizeof(pthread_t));
    if (thread == NULL) {
        errno = ENOMEM;
        return NULL;
    }
    int failure = pthread_create(thread, NULL, nova_thread_main, block);
    if (failure != 0) {
        free(thread);
        errno = failure;
        return NULL;
    }
    return thread;
}

/* Attend la fin du thread et libère sa poignée ; 0 si tout va bien. */
int32_t nova_rt_thread_join(void *handle) {
    pthread_t *thread = handle;
    int failure = pthread_join(*thread, NULL);
    free(thread);
    return failure;
}

/* Nombre de processeurs en ligne (au moins 1). */
int64_t nova_rt_available_parallelism(void) {
    long count = sysconf(_SC_NPROCESSORS_ONLN);
    return count > 0 ? (int64_t)count : 1;
}

/* Suspend le thread appelant pendant `nanoseconds`. */
void nova_rt_sleep_ns(int64_t nanoseconds) {
    if (nanoseconds <= 0) {
        return;
    }
    struct timespec remaining = {
        .tv_sec = nanoseconds / 1000000000,
        .tv_nsec = nanoseconds % 1000000000,
    };
    while (nanosleep(&remaining, &remaining) != 0 && errno == EINTR) {
    }
}

void *nova_rt_mutex_new(void) {
    pthread_mutex_t *mutex = malloc(sizeof(pthread_mutex_t));
    if (mutex == NULL || pthread_mutex_init(mutex, NULL) != 0) {
        abort();
    }
    return mutex;
}

void nova_rt_mutex_lock(void *mutex) {
    if (pthread_mutex_lock(mutex) != 0) {
        abort();
    }
}

void nova_rt_mutex_unlock(void *mutex) {
    pthread_mutex_unlock(mutex);
}

void nova_rt_mutex_free(void *mutex) {
    pthread_mutex_destroy(mutex);
    free(mutex);
}

void *nova_rt_cond_new(void) {
    pthread_cond_t *cond = malloc(sizeof(pthread_cond_t));
    if (cond == NULL || pthread_cond_init(cond, NULL) != 0) {
        abort();
    }
    return cond;
}

/* Libère `mutex` (verrouillé par l'appelant), attend un signal, le reprend. */
void nova_rt_cond_wait(void *cond, void *mutex) {
    pthread_cond_wait(cond, mutex);
}

void nova_rt_cond_signal(void *cond) {
    pthread_cond_signal(cond);
}

void nova_rt_cond_broadcast(void *cond) {
    pthread_cond_broadcast(cond);
}

void nova_rt_cond_free(void *cond) {
    pthread_cond_destroy(cond);
    free(cond);
}

/* Atomiques séquentiellement cohérents sur un `i64` aligné. */
int64_t nova_rt_atomic_add(void *cell, int64_t delta) {
    return __atomic_fetch_add((int64_t *)cell, delta, __ATOMIC_SEQ_CST);
}

int64_t nova_rt_atomic_load(void *cell) {
    return __atomic_load_n((int64_t *)cell, __ATOMIC_SEQ_CST);
}

void nova_rt_atomic_store(void *cell, int64_t value) {
    __atomic_store_n((int64_t *)cell, value, __ATOMIC_SEQ_CST);
}

/* Remplace `expected` par `desired` ; rend la valeur trouvée. */
int64_t nova_rt_atomic_compare_swap(void *cell, int64_t expected, int64_t desired) {
    __atomic_compare_exchange_n((int64_t *)cell, &expected, desired, false, __ATOMIC_SEQ_CST,
                                __ATOMIC_SEQ_CST);
    return expected;
}

/* ------------------------------------------------------------------------
 * Réseau (`std::networking`, nova.md §23.17) : sockets TCP et UDP, IPv4 et
 * IPv6. Les fonctions qui rendent un descripteur ou un compte rendent -1 sur
 * erreur (`errno` positionné) et -2 si le nom d'hôte n'a pas pu être résolu.
 * Une adresse est un `NovaAddr` opaque, alloué et libéré par la std.
 * ------------------------------------------------------------------------ */

typedef struct {
    struct sockaddr_storage storage;
    socklen_t len;
} NovaAddr;

void *nova_rt_addr_new(void) {
    NovaAddr *addr = calloc(1, sizeof(NovaAddr));
    if (addr == NULL) {
        abort();
    }
    addr->len = sizeof addr->storage;
    return addr;
}

void nova_rt_addr_free(void *addr) {
    free(addr);
}

/* Port de l'adresse (0 si la famille n'est pas IP). */
int32_t nova_rt_addr_port(void *handle) {
    NovaAddr *addr = handle;
    if (addr->storage.ss_family == AF_INET) {
        return ntohs(((struct sockaddr_in *)&addr->storage)->sin_port);
    }
    if (addr->storage.ss_family == AF_INET6) {
        return ntohs(((struct sockaddr_in6 *)&addr->storage)->sin6_port);
    }
    return 0;
}

/* Adresse IP en texte (`127.0.0.1`, `::1`), dans un tampon `NovaBuffer`. */
void *nova_rt_addr_ip(void *handle) {
    NovaAddr *addr = handle;
    char text[INET6_ADDRSTRLEN] = "";
    if (addr->storage.ss_family == AF_INET) {
        inet_ntop(AF_INET, &((struct sockaddr_in *)&addr->storage)->sin_addr, text, sizeof text);
    } else if (addr->storage.ss_family == AF_INET6) {
        inet_ntop(AF_INET6, &((struct sockaddr_in6 *)&addr->storage)->sin6_addr, text, sizeof text);
    }
    NovaBuffer *buffer = calloc(1, sizeof(NovaBuffer));
    if (buffer == NULL) {
        abort();
    }
    buffer->len = (int64_t)strlen(text);
    buffer->data = malloc((size_t)buffer->len + 1);
    if (buffer->data == NULL) {
        abort();
    }
    memcpy(buffer->data, text, (size_t)buffer->len + 1);
    return buffer;
}

/* Vrai si l'adresse est IPv6. */
int32_t nova_rt_addr_is_v6(void *handle) {
    return ((NovaAddr *)handle)->storage.ss_family == AF_INET6;
}

static int nova_resolve(const char *host, int32_t port, int socktype, int passive,
                        struct addrinfo **out) {
    char service[16];
    snprintf(service, sizeof service, "%d", (int)port);
    struct addrinfo hints;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = socktype;
    hints.ai_flags = AI_NUMERICSERV | (passive ? AI_PASSIVE : 0);
    if (host[0] == '\0') {
        return EAI_NONAME;
    }
    return getaddrinfo(host, service, &hints, out);
}

static int nova_socket(int family, int socktype) {
    int fd = socket(family, socktype, 0);
    if (fd >= 0) {
        int flags = fcntl(fd, F_GETFD);
        fcntl(fd, F_SETFD, flags | FD_CLOEXEC);
    }
    return fd;
}

/* Socket connecté (TCP) ou lié (`bind`, TCP en écoute ou UDP) à la première
 * adresse de `host:port` qui convient. */
static int32_t nova_open(const char *host, int32_t port, int socktype, int listening,
                         int32_t backlog) {
    struct addrinfo *found = NULL;
    if (nova_resolve(host, port, socktype, listening || socktype == SOCK_DGRAM, &found) != 0) {
        errno = 0;
        return -2;
    }
    int failure = EADDRNOTAVAIL;
    for (struct addrinfo *ai = found; ai != NULL; ai = ai->ai_next) {
        int fd = nova_socket(ai->ai_family, ai->ai_socktype);
        if (fd < 0) {
            failure = errno;
            continue;
        }
        int ok;
        if (socktype == SOCK_STREAM && !listening) {
            do {
                ok = connect(fd, ai->ai_addr, ai->ai_addrlen) == 0;
            } while (!ok && errno == EINTR);
        } else {
            int one = 1;
            if (socktype == SOCK_STREAM) {
                setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
            }
            ok = bind(fd, ai->ai_addr, ai->ai_addrlen) == 0;
            if (ok && listening) {
                ok = listen(fd, backlog) == 0;
            }
        }
        if (ok) {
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

int32_t nova_rt_tcp_connect(char *host, int32_t port) {
    return nova_open(host, port, SOCK_STREAM, 0, 0);
}

int32_t nova_rt_tcp_listen(char *host, int32_t port, int32_t backlog) {
    return nova_open(host, port, SOCK_STREAM, 1, backlog);
}

int32_t nova_rt_udp_bind(char *host, int32_t port) {
    return nova_open(host, port, SOCK_DGRAM, 0, 0);
}

/* Connexion entrante ; `peer` reçoit l'adresse du client. */
int32_t nova_rt_tcp_accept(int32_t fd, void *peer) {
    NovaAddr *addr = peer;
    int client;
    do {
        addr->len = sizeof addr->storage;
        client = accept(fd, (struct sockaddr *)&addr->storage, &addr->len);
    } while (client < 0 && errno == EINTR);
    if (client >= 0) {
        int flags = fcntl(client, F_GETFD);
        fcntl(client, F_SETFD, flags | FD_CLOEXEC);
    }
    return client;
}

/* Adresse locale (`peer` = 0) ou distante (`peer` = 1) ; 0 ou -1. */
int32_t nova_rt_socket_addr(int32_t fd, int32_t peer, void *out) {
    NovaAddr *addr = out;
    addr->len = sizeof addr->storage;
    if (peer) {
        return getpeername(fd, (struct sockaddr *)&addr->storage, &addr->len);
    }
    return getsockname(fd, (struct sockaddr *)&addr->storage, &addr->len);
}

/* Lit au plus `len` octets : leur nombre, 0 en fin de flux, -1 sur erreur. */
int64_t nova_rt_socket_recv(int32_t fd, char *data, int64_t len) {
    ssize_t got;
    do {
        got = recv(fd, data, (size_t)len, 0);
    } while (got < 0 && errno == EINTR);
    return got;
}

#ifdef MSG_NOSIGNAL
#define NOVA_SEND_FLAGS MSG_NOSIGNAL
#else
#define NOVA_SEND_FLAGS 0
#endif

/* Écrit les `len` octets (TCP) : 0, ou -1 sur erreur. Un pair parti donne
 * EPIPE, jamais SIGPIPE. */
int32_t nova_rt_socket_send_all(int32_t fd, char *data, int64_t len) {
    int64_t done = 0;
    while (done < len) {
        ssize_t sent = send(fd, data + done, (size_t)(len - done), NOVA_SEND_FLAGS);
        if (sent < 0) {
            if (errno == EINTR) {
                continue;
            }
            return -1;
        }
        done += sent;
    }
    return 0;
}

/* Datagramme vers `host:port` (adresse de même famille que le socket) :
 * octets envoyés, -1 ou -2. */
int64_t nova_rt_udp_send_to(int32_t fd, char *data, int64_t len, char *host, int32_t port) {
    struct sockaddr_storage local;
    socklen_t local_len = sizeof local;
    if (getsockname(fd, (struct sockaddr *)&local, &local_len) != 0) {
        return -1;
    }
    struct addrinfo *found = NULL;
    if (nova_resolve(host, port, SOCK_DGRAM, 0, &found) != 0) {
        errno = 0;
        return -2;
    }
    int64_t result = -2;
    for (struct addrinfo *ai = found; ai != NULL; ai = ai->ai_next) {
        if (ai->ai_family != local.ss_family) {
            continue;
        }
        ssize_t sent;
        do {
            sent = sendto(fd, data, (size_t)len, NOVA_SEND_FLAGS, ai->ai_addr, ai->ai_addrlen);
        } while (sent < 0 && errno == EINTR);
        result = sent;
        break;
    }
    freeaddrinfo(found);
    if (result == -2) {
        /* aucune adresse de la famille du socket */
        errno = EAFNOSUPPORT;
        return -1;
    }
    return result;
}

/* Datagramme reçu (au plus `len` octets, le reste est perdu) ; `from`
 * reçoit l'expéditeur. */
int64_t nova_rt_udp_recv_from(int32_t fd, char *data, int64_t len, void *from) {
    NovaAddr *addr = from;
    ssize_t got;
    do {
        addr->len = sizeof addr->storage;
        got = recvfrom(fd, data, (size_t)len, 0, (struct sockaddr *)&addr->storage, &addr->len);
    } while (got < 0 && errno == EINTR);
    return got;
}

/* Délai de lecture (`write` = 0) ou d'écriture (1) en millisecondes ;
 * 0 ou moins : attente illimitée. 0 ou -1. */
int32_t nova_rt_socket_timeout(int32_t fd, int32_t write, int64_t ms) {
    struct timeval delay;
    memset(&delay, 0, sizeof delay);
    if (ms > 0) {
        delay.tv_sec = (time_t)(ms / 1000);
        delay.tv_usec = (suseconds_t)((ms % 1000) * 1000);
    }
    return setsockopt(fd, SOL_SOCKET, write ? SO_SNDTIMEO : SO_RCVTIMEO, &delay, sizeof delay);
}

/* Ferme la lecture (0), l'écriture (1) ou les deux (2). 0 ou -1. */
int32_t nova_rt_socket_shutdown(int32_t fd, int32_t how) {
    int mode = how == 0 ? SHUT_RD : how == 1 ? SHUT_WR : SHUT_RDWR;
    return shutdown(fd, mode);
}

void nova_rt_socket_close(int32_t fd) {
    close(fd);
}
