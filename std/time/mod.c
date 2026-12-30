/* `std::time` : horloges. Unité C compagnon (nova.md §23.20), déclarée côté
 * NOVA par les `@extern("C")` du `mod.nx` voisin. */

#define _POSIX_C_SOURCE 200809L

#include <stdint.h>
#include <time.h>

static int64_t nova_time_read(clockid_t clock) {
    struct timespec now;
    if (clock_gettime(clock, &now) != 0) {
        return 0;
    }
    return (int64_t)now.tv_sec * 1000000000LL + (int64_t)now.tv_nsec;
}

/* Nanosecondes depuis le 1er janvier 1970 UTC. */
int64_t nova_rt_time_realtime_ns(void) {
    return nova_time_read(CLOCK_REALTIME);
}

/* Nanosecondes d'une horloge qui ne recule jamais (origine quelconque). */
int64_t nova_rt_time_monotonic_ns(void) {
    return nova_time_read(CLOCK_MONOTONIC);
}
