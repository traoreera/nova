/* `std::uuid` : compteur monotone des UUID v7. Unité C compagnon
 * (nova.md §23.20), déclarée côté NOVA par l'`@extern("C")` du `mod.nx`
 * voisin. */

#define _XOPEN_SOURCE 700
#define _DEFAULT_SOURCE

#include <pthread.h>
#include <stdint.h>

static pthread_mutex_t nova_uuid_lock = PTHREAD_MUTEX_INITIALIZER;
static int64_t nova_uuid_ms = -1;
static int64_t nova_uuid_counter = 0;

/* Rend, dans `out[0]` et `out[1]`, l'horodatage (millisecondes Unix) et le
   compteur de 12 bits du prochain UUID v7 du processus (RFC 9562 §6.2,
   méthode 1). `now_ms` est l'heure lue par l'appelant, `seed` des bits
   aléatoires pour amorcer le compteur d'une nouvelle milliseconde. Deux
   appels, de n'importe quel thread, ne rendent jamais le même couple et
   le couple ne décroît jamais, même si l'horloge recule ; si le compteur
   déborde dans la même milliseconde, l'horodatage avance d'une unité. */
int32_t nova_rt_uuid_v7_tick(int64_t now_ms, int64_t seed, int64_t *out) {
    pthread_mutex_lock(&nova_uuid_lock);
    if (now_ms > nova_uuid_ms) {
        nova_uuid_ms = now_ms;
        nova_uuid_counter = seed & 0x7ff;
    } else {
        nova_uuid_counter += 1;
        if (nova_uuid_counter > 0xfff) {
            nova_uuid_ms += 1;
            nova_uuid_counter = seed & 0x7ff;
        }
    }
    out[0] = nova_uuid_ms;
    out[1] = nova_uuid_counter;
    pthread_mutex_unlock(&nova_uuid_lock);
    return 0;
}
