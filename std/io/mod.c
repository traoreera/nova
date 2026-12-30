/* `std::io` : classement de `errno`, lecture de l'entrée standard.
 * Unité C compagnon (nova.md §23.20) : compilée et liée par `nova build`
 * dès que le module est chargé ; déclarée côté NOVA par les `@extern("C")` du
 * `mod.nx` voisin. */

#define _XOPEN_SOURCE 700
#define _DEFAULT_SOURCE

#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ------------------------------------------------------------------------
 * `errno` et son classement portable (`IoError`).
 * ------------------------------------------------------------------------ */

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
    clearerr(stdin);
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
    clearerr(stdin);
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
