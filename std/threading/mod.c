/* `std::threading` : threads, mutex, conditions, atomiques.
 * Unité C compagnon (nova.md §23.20) : compilée et liée par `nova build`
 * dès que le module est chargé ; déclarée côté NOVA par les `@extern("C")` du
 * `mod.nx` voisin. */

#define _XOPEN_SOURCE 700
#define _DEFAULT_SOURCE

#include <errno.h>
#include <pthread.h>
#include <sched.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>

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
