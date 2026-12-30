/* `std::fmt` : écriture des flottants avec précision ou en notation
 * scientifique. Unité C compagnon (nova.md §23.20), déclarée côté NOVA par
 * l'`@extern("C")` du `mod.nx` voisin. */

#define _POSIX_C_SOURCE 200809L

#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Réécrit l'exposant de `buffer` (`1.5e+03` → `1.5e3`) à la manière de Rust ;
   rend la nouvelle longueur. */
static int64_t shorten_exponent(char *buffer, int64_t length) {
    char *mark = NULL;
    for (int64_t i = 0; i < length; i++) {
        if (buffer[i] == 'e' || buffer[i] == 'E') {
            mark = buffer + i;
            break;
        }
    }
    if (mark == NULL) {
        return length;
    }
    char letter = *mark;
    long exponent = strtol(mark + 1, NULL, 10);
    int written = snprintf(mark, (size_t)(buffer + 512 - mark), "%c%ld", letter, exponent);
    if (written < 0) {
        return length;
    }
    return (int64_t)(mark - buffer) + written;
}

/* Écrit dans `buffer` (de `capacity` octets, 512 au plus attendus) la valeur
   finie `value`. `kind` : 0 notation fixe avec `precision` décimales (au moins
   0 ; une précision négative vaut 6), 1 / 2 notation scientifique `e` / `E`
   (précision négative : la plus courte écriture qui se relit à l'identique).
   Rend la longueur écrite, ou -1 si la valeur ne tient pas. */
int64_t nova_rt_f64_format_spec(double value, int64_t precision, int64_t kind, char *buffer, int64_t capacity) {
    if (!isfinite(value) || capacity < 512) {
        return -1;
    }
    int written;
    if (kind == 0) {
        int digits = precision < 0 ? 6 : (int)precision;
        written = snprintf(buffer, (size_t)capacity, "%.*f", digits, value);
        return written > 0 && written < capacity ? written : -1;
    }
    const char *shape = kind == 2 ? "%.*E" : "%.*e";
    if (precision >= 0) {
        written = snprintf(buffer, (size_t)capacity, shape, (int)precision, value);
    } else {
        written = -1;
        for (int digits = 0; digits <= 17; digits++) {
            written = snprintf(buffer, (size_t)capacity, shape, digits, value);
            if (written > 0 && written < capacity && strtod(buffer, NULL) == value) {
                break;
            }
        }
    }
    if (written <= 0 || written >= capacity) {
        return -1;
    }
    return shorten_exponent(buffer, written);
}
