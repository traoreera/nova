#include <dirent.h>
#include <fcntl.h>
#include <sys/stat.h>
#include <sys/resource.h>

/* ---------- aides : une « future » C qui fait ce que fait une `async fn` ---------- */

typedef struct FiberFuture {
    NovaPollFn poll;
    NovaDropFn drop;
    void *fiber;
    bool done;
    void (*body)(struct FiberFuture *);
    int fd, fd2;
    int64_t arg, arg2;
    int result;
    int result2;
    int error;
} FiberFuture;

static atomic_int dropped_futures;

static void ff_entry(void *opaque) {
    FiberFuture *future = opaque;
    future->body(future);
    future->done = true;
}

static bool ff_poll(void *opaque, void *out, void *exception_out) {
    (void)exception_out;
    FiberFuture *future = opaque;
    if (!future->done) {
        if (future->fiber == NULL) {
            future->fiber = nova_rt_fiber_create(ff_entry, future);
        }
        nova_rt_fiber_resume(future->fiber);
    }
    if (!future->done) {
        return false;
    }
    if (out != NULL) {
        *(int *)out = future->result;
    }
    return true;
}

static void ff_drop(void *opaque) {
    FiberFuture *future = opaque;
    nova_rt_fiber_destroy(future->fiber);
    atomic_fetch_add(&dropped_futures, 1);
    free(future);
}

static FiberFuture *ff_new(void (*body)(FiberFuture *)) {
    FiberFuture *future = calloc(1, sizeof(*future));
    future->poll = ff_poll;
    future->drop = ff_drop;
    future->body = body;
    future->fd = future->fd2 = -1;
    return future;
}

static int fails;
#define CHECK(cond, what)                                                         \
    do {                                                                          \
        if (!(cond)) {                                                            \
            fprintf(stderr, "ECHEC %s (ligne %d)\n", what, __LINE__);             \
            fails += 1;                                                           \
        }                                                                         \
    } while (0)

static int64_t now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static int64_t cpu_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static int threads_now(void) {
    int count = 0;
    DIR *dir = opendir("/proc/self/task");
    struct dirent *entry;
    while (dir != NULL && (entry = readdir(dir)) != NULL) {
        if (entry->d_name[0] != '.') {
            count += 1;
        }
    }
    if (dir != NULL) {
        closedir(dir);
    }
    return count;
}

static void sleep_ms(int ms) {
    struct timespec t = { .tv_sec = ms / 1000, .tv_nsec = (long)(ms % 1000) * 1000000 };
    nanosleep(&t, NULL);
}

/* attend la fin d'une tâche depuis le fil principal (bloquant) et rend son résultat */
static int join_main(void *handle) {
    NovaFuture *join = handle;
    int result = -999;
    while (!join->poll(join, &result, NULL)) {
    }
    join->drop(join);
    return result;
}

/* ---------- 1. réveil par descripteur ---------- */

static void body_wait_read(FiberFuture *f) {
    f->result = nova_reactor_wait(f->fd, 1, f->arg, (int64_t)f->arg2);
}

static void test_wake_by_fd(void) {
    int fds[2];
    CHECK(pipe(fds) == 0, "pipe");
    FiberFuture *f = ff_new(body_wait_read);
    f->fd = fds[0];
    f->arg = 5000;
    int64_t cpu0 = cpu_ms();
    int64_t t0 = now_ms();
    void *handle = nova_rt_spawn(f);
    sleep_ms(80);
    CHECK(nova_reactor_pending() == 1, "une attente enregistrée pendant l'attente");
    CHECK(write(fds[1], "x", 1) == 1, "write");
    int result = join_main(handle);
    int64_t elapsed = now_ms() - t0;
    CHECK(result == 1, "réveillée par le descripteur (1)");
    CHECK(elapsed >= 70 && elapsed < 1000, "réveil au bon moment");
    CHECK(cpu_ms() - cpu0 < 40, "aucune attente active pendant 80 ms");
    CHECK(nova_reactor_pending() == 0, "plus d'attente après le réveil");
    close(fds[0]);
    close(fds[1]);
}

/* ---------- 2. minuteries, ordre, grand nombre de dormeurs, fils ---------- */

static atomic_int order_next;
static int order_seen[8];

static void body_sleep(FiberFuture *f) {
    f->result = nova_reactor_wait(-1, 0, f->arg, 0);
    int slot = atomic_fetch_add(&order_next, 1);
    if (slot < 8) {
        order_seen[slot] = (int)f->arg;
    }
}

static void test_timers_order(void) {
    atomic_store(&order_next, 0);
    int64_t delays[3] = { 90, 30, 60 };
    void *handles[3];
    for (int i = 0; i < 3; ++i) {
        FiberFuture *f = ff_new(body_sleep);
        f->arg = delays[i];
        handles[i] = nova_rt_spawn(f);
    }
    for (int i = 0; i < 3; ++i) {
        CHECK(join_main(handles[i]) == 2, "minuterie : délai écoulé (2)");
    }
    CHECK(order_seen[0] == 30 && order_seen[1] == 60 && order_seen[2] == 90, "minuteries dans l'ordre des échéances");
}

static void test_many_sleepers(void) {
    enum { N = 3000 };
    void **handles = calloc(N, sizeof(void *));
    int64_t cpu0 = cpu_ms();
    int64_t t0 = now_ms();
    for (int i = 0; i < N; ++i) {
        FiberFuture *f = ff_new(body_sleep);
        f->arg = 2000;
        handles[i] = nova_rt_spawn(f);
    }
    for (int waited = 0; waited < 75 && nova_reactor_pending() < N - 800; ++waited) {
        sleep_ms(20);
    }
    int threads = threads_now();
    CHECK(threads <= 5, "pas de fil par tâche (principal + 2 workers + réacteur)");
    CHECK(nova_reactor_pending() >= N - 800, "des milliers de minuteries garées en même temps");
    int ok = 0;
    for (int i = 0; i < N; ++i) {
        if (join_main(handles[i]) == 2) {
            ok += 1;
        }
    }
    int64_t elapsed = now_ms() - t0;
    CHECK(ok == N, "toutes les minuteries ont expiré");
    CHECK(elapsed < 8000, "3000 minuteries de 2 s ne se sérialisent pas");
    CHECK(cpu_ms() - cpu0 < 2500, "temps CPU raisonnable pour 3000 minuteries");
    CHECK(nova_reactor_pending() == 0, "table des attentes vide");
    free(handles);
    fprintf(stderr, "  (3000 dormeurs : %d fils, %lld ms, cpu %lld ms)\n", threads, (long long)elapsed, (long long)(cpu_ms() - cpu0));
}

/* ---------- 3. délai d'un descripteur, annulation par jeton ---------- */

static void test_fd_timeout(void) {
    int fds[2];
    CHECK(pipe(fds) == 0, "pipe");
    FiberFuture *f = ff_new(body_wait_read);
    f->fd = fds[0];
    f->arg = 40;
    int64_t t0 = now_ms();
    CHECK(join_main(nova_rt_spawn(f)) == 2, "délai d'un descripteur muet (2)");
    int64_t elapsed = now_ms() - t0;
    CHECK(elapsed >= 35 && elapsed < 400, "délai respecté");
    close(fds[0]);
    close(fds[1]);
}

static void test_cancellation(void) {
    int fds[2];
    CHECK(pipe(fds) == 0, "pipe");
    int64_t token = nova_reactor_token_new();
    CHECK(token != 0, "jeton non nul");
    /* trois tâches surveillent le même jeton : une sur un descripteur, deux minuteries */
    FiberFuture *a = ff_new(body_wait_read);
    a->fd = fds[0];
    a->arg = -1;
    a->arg2 = token;
    FiberFuture *b = ff_new(body_wait_read);
    int fds2[2];
    CHECK(pipe(fds2) == 0, "pipe2");
    b->fd = fds2[0];
    b->arg = 60000;
    b->arg2 = token;
    void *ha = nova_rt_spawn(a);
    void *hb = nova_rt_spawn(b);
    sleep_ms(50);
    CHECK(nova_reactor_pending() == 2, "deux attentes surveillent le jeton");
    int64_t t0 = now_ms();
    nova_reactor_token_fire(token);
    CHECK(join_main(ha) == 3, "annulée (3)");
    CHECK(join_main(hb) == 3, "annulée (3), même avec un long délai");
    CHECK(now_ms() - t0 < 300, "l'annulation est immédiate");
    CHECK(nova_reactor_pending() == 0, "plus d'attente");
    /* un jeton levé annule tout de suite les attentes suivantes ; remis à zéro, il laisse passer */
    CHECK(nova_reactor_wait(fds[0], 1, 1000, token) == 3, "jeton déjà levé : annulation immédiate");
    nova_reactor_token_reset(token);
    CHECK(nova_reactor_wait(fds[0], 1, 20, token) == 2, "jeton remis à zéro : le délai s'applique");
    /* un jeton libéré (périmé) annule aussi */
    nova_reactor_token_free(token);
    CHECK(nova_reactor_wait(fds[0], 1, 20, token) == 3, "jeton périmé : annulation");
    int64_t other = nova_reactor_token_new();
    CHECK(other != token, "un nouveau jeton n'a pas l'identifiant du précédent");
    nova_reactor_token_free(other);
    close(fds[0]);
    close(fds[1]);
    close(fds2[0]);
    close(fds2[1]);
}

/* ---------- 4. tâche abandonnée (détachée) avec un descripteur en attente ---------- */

static atomic_int abandoned_done;

static void body_abandoned(FiberFuture *f) {
    f->result = nova_reactor_wait(f->fd, 1, f->arg, 0);
    atomic_fetch_add(&abandoned_done, 1);
}

static void test_abandoned_task(void) {
    int fds[2];
    CHECK(pipe(fds) == 0, "pipe");
    atomic_store(&abandoned_done, 0);
    int before = atomic_load(&dropped_futures);
    FiberFuture *f = ff_new(body_abandoned);
    f->fd = fds[0];
    f->arg = 10000;
    NovaFuture *handle = nova_rt_spawn(f);
    handle->drop(handle); /* détachée : continue sans personne pour la joindre */
    sleep_ms(50);
    CHECK(nova_reactor_pending() == 1, "la tâche abandonnée reste garée");
    CHECK(atomic_load(&abandoned_done) == 0, "pas finie avant l'événement");
    CHECK(write(fds[1], "!", 1) == 1, "write");
    for (int i = 0; i < 200 && atomic_load(&abandoned_done) == 0; ++i) {
        sleep_ms(5);
    }
    CHECK(atomic_load(&abandoned_done) == 1, "la tâche abandonnée termine à l'événement");
    for (int i = 0; i < 200 && atomic_load(&dropped_futures) == before; ++i) {
        sleep_ms(5);
    }
    CHECK(atomic_load(&dropped_futures) == before + 1, "sa future est détruite par le runtime");
    /* abandonnée avec un délai : termine seule */
    FiberFuture *g = ff_new(body_abandoned);
    g->fd = fds[0];
    g->arg = 30;
    handle = nova_rt_spawn(g);
    handle->drop(handle);
    for (int i = 0; i < 200 && atomic_load(&abandoned_done) < 2; ++i) {
        sleep_ms(5);
    }
    CHECK(atomic_load(&abandoned_done) == 2, "la tâche abandonnée expire seule");
    close(fds[0]);
    close(fds[1]);
}

/* ---------- 5. une tâche qui en attend une autre se gare (pas de boucle) ---------- */

static void body_join_inner(FiberFuture *f) {
    nova_reactor_wait(-1, 0, 150, 0);
    f->result = 42;
}

static void body_join_outer(FiberFuture *f) {
    NovaFuture *inner = nova_rt_spawn(ff_new(body_join_inner));
    int value = -1;
    while (!inner->poll(inner, &value, NULL)) {
        nova_rt_fiber_yield();
    }
    inner->drop(inner);
    f->result = value + 1;
}

static void test_join_parks(void) {
    int64_t cpu0 = cpu_ms();
    int64_t t0 = now_ms();
    int result = join_main(nova_rt_spawn(ff_new(body_join_outer)));
    int64_t elapsed = now_ms() - t0;
    CHECK(result == 43, "résultat de la tâche jointe");
    CHECK(elapsed >= 140 && elapsed < 1000, "durée de la jointure");
    CHECK(cpu_ms() - cpu0 < 60, "la jointure ne brûle pas de CPU (tâche garée)");
}

/* ---------- 6. attente bloquante (hors tâche) ---------- */

static void *fire_later(void *arg) {
    sleep_ms(40);
    nova_reactor_token_fire((int64_t)(intptr_t)arg);
    return NULL;
}

static void test_blocking_wait(void) {
    int fds[2];
    CHECK(pipe(fds) == 0, "pipe");
    int64_t t0 = now_ms();
    CHECK(nova_reactor_wait(fds[0], 1, 30, 0) == 2, "attente bloquante : délai");
    CHECK(now_ms() - t0 >= 25, "délai bloquant respecté");
    CHECK(nova_reactor_wait(-1, 0, 20, 0) == 2, "minuterie bloquante");
    int64_t token = nova_reactor_token_new();
    pthread_t thread;
    pthread_create(&thread, NULL, fire_later, (void *)(intptr_t)token);
    t0 = now_ms();
    CHECK(nova_reactor_wait(fds[0], 1, -1, token) == 3, "attente bloquante annulée par un autre fil");
    CHECK(now_ms() - t0 < 500, "annulation rapide");
    pthread_join(thread, NULL);
    nova_reactor_token_free(token);
    CHECK(write(fds[1], "z", 1) == 1, "write");
    CHECK(nova_reactor_wait(fds[0], 1, 1000, 0) == 1, "descripteur déjà prêt");
    close(fds[0]);
    close(fds[1]);
    CHECK(nova_reactor_wait(-1, 0, -1, 0) == -1 && errno == EINVAL, "attente sans cause : EINVAL");
}

/* ---------- 7. erreurs : fichier ordinaire, descripteur déjà attendu ---------- */

static void test_errors(void) {
    int file = open("/dev/null", O_RDONLY);
    CHECK(nova_reactor_wait(file, 1, 50, 0) == -1 && errno == EPERM, "fichier ordinaire : EPERM");
    close(file);
    int fds[2];
    CHECK(pipe(fds) == 0, "pipe");
    FiberFuture *f = ff_new(body_wait_read);
    f->fd = fds[0];
    f->arg = 200;
    void *handle = nova_rt_spawn(f);
    sleep_ms(40);
    CHECK(nova_reactor_wait(fds[0], 1, 50, 0) == -1 && errno == EEXIST, "second attente du même descripteur : EEXIST");
    CHECK(join_main(handle) == 2, "la première attente expire normalement");
    close(fds[0]);
    close(fds[1]);
}

/* ---------- 8. beaucoup de descripteurs à la fois ---------- */

static void test_many_fds(void) {
    enum { N = 1500 };
    int (*pairs)[2] = calloc(N, sizeof(int[2]));
    void **handles = calloc(N, sizeof(void *));
    for (int i = 0; i < N; ++i) {
        CHECK(pipe(pairs[i]) == 0, "pipe");
        FiberFuture *f = ff_new(body_wait_read);
        f->fd = pairs[i][0];
        f->arg = 20000;
        handles[i] = nova_rt_spawn(f);
    }
    for (int waited = 0; waited < 200 && nova_reactor_pending() < N; ++waited) {
        sleep_ms(25);
    }
    CHECK(nova_reactor_pending() == N, "1500 descripteurs attendus à la fois");
    CHECK(threads_now() <= 5, "toujours aucun fil par tâche");
    for (int i = N - 1; i >= 0; --i) {
        if (write(pairs[i][1], "x", 1) != 1) {
            fails += 1;
        }
    }
    int ready = 0;
    for (int i = 0; i < N; ++i) {
        if (join_main(handles[i]) == 1) {
            ready += 1;
        }
    }
    CHECK(ready == N, "les 1500 tâches sont réveillées");
    CHECK(nova_reactor_pending() == 0, "table vide");
    for (int i = 0; i < N; ++i) {
        close(pairs[i][0]);
        close(pairs[i][1]);
    }
    free(pairs);
    free(handles);
}

static void *fire_token_late(void *opaque) {
    int64_t token = *(int64_t *)opaque;
    usleep(60 * 1000);
    nova_reactor_token_fire(token);
    return NULL;
}

/* Après l'arrêt du réacteur, l'attente de repli (`poll`) respecte les jetons
 * et les délais : un jeton levé est vu comme levé, et une attente sans délai
 * sur un jeton dure jusqu'à ce qu'un autre fil le lève. */
static void test_after_shutdown(void) {
    int64_t token = nova_reactor_token_new();
    CHECK(token != 0, "jeton créé après l'arrêt");
    CHECK(nova_reactor_wait(-1, 0, 0, token) == 2, "jeton non levé : la sonde rend le délai");
    int64_t t1 = now_ms();
    CHECK(nova_reactor_wait(-1, 0, 100, token) == 2, "jeton non levé : l'attente rend le délai");
    CHECK(now_ms() - t1 >= 90, "jeton non levé : l'attente dure jusqu'au délai");
    pthread_t thread;
    pthread_create(&thread, NULL, fire_token_late, &token);
    int64_t t2 = now_ms();
    CHECK(nova_reactor_wait(-1, 0, -1, token) == 3, "attente sans délai : réveillée par le jeton");
    CHECK(now_ms() - t2 >= 40, "attente sans délai : pas avant que le jeton soit levé");
    pthread_join(thread, NULL);
    CHECK(nova_reactor_wait(-1, 0, 0, token) == 3, "jeton levé : la sonde le voit");
    nova_reactor_token_free(token);
}

int main(void) {
    test_wake_by_fd();
    test_timers_order();
    test_many_sleepers();
    test_fd_timeout();
    test_cancellation();
    test_abandoned_task();
    test_join_parks();
    test_blocking_wait();
    test_errors();
    test_many_fds();
    int64_t t0 = now_ms();
    nova_rt_shutdown();
    CHECK(now_ms() - t0 < 500, "nova_rt_shutdown ne bloque pas à cause du réacteur");
    nova_rt_shutdown();
    /* après l'arrêt : l'attente retombe sur `poll` et ne bloque pas indéfiniment */
    CHECK(nova_reactor_wait(-1, 0, 20, 0) == 2, "attente après l'arrêt du réacteur");
    test_after_shutdown();
    CHECK(threads_now() == 1, "plus aucun fil après l'arrêt");
    if (fails == 0) {
        printf("tout passe\n");
        return 0;
    }
    return 1;
}
