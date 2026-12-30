/* `std::http` : fichiers servis par `Server::serve_dir` (ouverture, nature,
 * taille, date, lecture par blocs) et journal d'accès.
 * Unité C compagnon (nova.md §23.20) : compilée et liée par `nova build` dès
 * que le module est chargé ; déclarée côté NOVA par les `@extern("C")` du
 * `mod.nx` voisin. */

#define _XOPEN_SOURCE 700
#define _DEFAULT_SOURCE

#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <sys/stat.h>
#include <unistd.h>

/* Ouvre `path` en lecture seule, sans suivre un lien symbolique final (le
   serveur n'ouvre que des chemins déjà canoniques : c'est une seconde barrière
   contre un lien posé entre la vérification et l'ouverture) ; rend le
   descripteur, ou -1 (`errno` est posé). */
int32_t nova_rt_http_open(char *path) {
    int flags = O_RDONLY;
#ifdef O_CLOEXEC
    flags |= O_CLOEXEC;
#endif
#ifdef O_NOFOLLOW
    flags |= O_NOFOLLOW;
#endif
    return open(path, flags);
}

/* Nature du descripteur : 1 fichier ordinaire, 2 répertoire, 3 autre,
   0 en cas d'erreur. */
int32_t nova_rt_http_kind(int32_t fd) {
    struct stat info;
    if (fstat(fd, &info) != 0) {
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

/* Taille en octets, -1 en cas d'erreur. */
int64_t nova_rt_http_size(int32_t fd) {
    struct stat info;
    if (fstat(fd, &info) != 0) {
        return -1;
    }
    return (int64_t)info.st_size;
}

/* Date de dernière modification en nanosecondes depuis l'epoch, -1 en cas
   d'erreur. */
int64_t nova_rt_http_mtime_ns(int32_t fd) {
    struct stat info;
    if (fstat(fd, &info) != 0) {
        return -1;
    }
    return (int64_t)info.st_mtim.tv_sec * 1000000000LL + (int64_t)info.st_mtim.tv_nsec;
}

/* Lit au plus `length` octets à partir de `offset` (sans déplacer la position
   du descripteur) ; rend le nombre d'octets lus (0 : fin du fichier), -1 en
   cas d'erreur. */
int64_t nova_rt_http_read(int32_t fd, char *buffer, int64_t offset, int64_t length) {
    if (length <= 0) {
        return 0;
    }
    for (;;) {
        ssize_t got = pread(fd, buffer, (size_t)length, (off_t)offset);
        if (got >= 0) {
            return (int64_t)got;
        }
        if (errno == EINTR) {
            continue;
        }
        return -1;
    }
}

void nova_rt_http_close(int32_t fd) {
    if (fd >= 0) {
        close(fd);
    }
}

/* Écrit `length` octets de `line` sur la sortie d'erreur, en un seul appel
   (les lignes de journal de plusieurs threads ne se mélangent pas). */
void nova_rt_http_log(char *line, int64_t length) {
    if (length > 0) {
        ssize_t written = write(2, line, (size_t)length);
        (void)written;
    }
}
