/* `std::io` : lecture de l'entrée standard.
 * Unité C compagnon (nova.md §23.20) : compilée et liée par `nova build`
 * dès que le module est chargé ; déclarée côté NOVA dans `std::sys`. */

#define _XOPEN_SOURCE 700
#define _DEFAULT_SOURCE

#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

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
