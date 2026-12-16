/* `std::sys` : classement portable de `errno`.
 * Unité C compagnon (nova.md §23.20) : compilée et liée par `nova build`
 * dès que le module est chargé ; déclarée côté NOVA dans `std::sys`. */

#define _XOPEN_SOURCE 700
#define _DEFAULT_SOURCE

#include <errno.h>
#include <stdint.h>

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
