/* `std::text` : conversion des flottants. Unité C compagnon (nova.md §23.20),
 * déclarée côté NOVA par les `@extern("C")` du `mod.nx` voisin. */

#define _POSIX_C_SOURCE 200809L

#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* 1 si `text` (NUL final) est un nombre décimal fini en entier : pas
   d'espace, pas de reste, pas de `nan`/`inf`, pas de débordement. */
int32_t nova_rt_f64_valid(const char *text) {
    if (text == NULL || text[0] == '\0') {
        return 0;
    }
    char first = text[0];
    if (!(first == '-' || first == '+' || first == '.' || (first >= '0' && first <= '9'))) {
        return 0;
    }
    char *end = NULL;
    double value = strtod(text, &end);
    if (end == text || *end != '\0') {
        return 0;
    }
    return isfinite(value) ? 1 : 0;
}

double nova_rt_f64_parse(const char *text) {
    return strtod(text, NULL);
}

/* 1 si `value` est fini. */
int32_t nova_rt_f64_is_finite(double value) {
    return isfinite(value) ? 1 : 0;
}

/* Écrit dans `buffer` (de `capacity` octets) la plus courte écriture
   décimale de `value` qui se relit à l'identique ; rend sa longueur, ou -1
   si la valeur n'est pas finie ou ne tient pas. */
int64_t nova_rt_f64_format(double value, char *buffer, int64_t capacity) {
    if (!isfinite(value) || capacity < 32) {
        return -1;
    }
    /* une valeur entière raisonnable s'écrit en décimal (`1000`, pas `1e+03`) */
    if (value == floor(value) && fabs(value) < 1e15) {
        int written = snprintf(buffer, (size_t)capacity, "%.0f", value);
        return written > 0 && written < capacity ? written : -1;
    }
    for (int precision = 1; precision <= 17; precision++) {
        int written = snprintf(buffer, (size_t)capacity, "%.*g", precision, value);
        if (written > 0 && written < capacity && strtod(buffer, NULL) == value) {
            return written;
        }
    }
    int written = snprintf(buffer, (size_t)capacity, "%.17g", value);
    return written > 0 && written < capacity ? written : -1;
}
