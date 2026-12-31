/* `std::random` : aléa du système. Unité C compagnon (nova.md §23.20),
 * déclarée côté NOVA par les `@extern("C")` du `mod.nx` voisin. */

#define _GNU_SOURCE

#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <unistd.h>

#if defined(__linux__)
#include <sys/random.h>
#define NOVA_HAS_GETRANDOM 1
#endif

/* Remplit `out` avec `count` octets lus de `/dev/urandom` : lectures
   partielles reprises, `EINTR` réessayé. 0 ou -1 (`errno` positionné). */
int32_t nova_rt_random_fill_urandom(uint8_t *out, int64_t count) {
    int fd;
    do {
        fd = open("/dev/urandom", O_RDONLY | O_CLOEXEC);
    } while (fd < 0 && errno == EINTR);
    if (fd < 0) {
        return -1;
    }
    int64_t done = 0;
    while (done < count) {
        ssize_t got = read(fd, out + done, (size_t)(count - done));
        if (got < 0) {
            if (errno == EINTR) {
                continue;
            }
            int saved = errno;
            close(fd);
            errno = saved;
            return -1;
        }
        if (got == 0) {
            /* une source d'aléa ne s'arrête jamais : traiter comme une erreur */
            close(fd);
            errno = EIO;
            return -1;
        }
        done += got;
    }
    close(fd);
    return 0;
}

/* Remplit `out` avec `count` octets d'aléa du système : `getrandom(2)` quand
   il existe (lectures partielles reprises, `EINTR` réessayé), sinon
   `/dev/urandom`. 0 ou -1 (`errno` positionné). */
int32_t nova_rt_random_fill(uint8_t *out, int64_t count) {
#ifdef NOVA_HAS_GETRANDOM
    int64_t done = 0;
    while (done < count) {
        ssize_t got = getrandom(out + done, (size_t)(count - done), 0);
        if (got < 0) {
            if (errno == EINTR) {
                continue;
            }
            if (errno == ENOSYS || errno == EPERM) {
                /* noyau ancien ou filtre seccomp : repli sur le fichier */
                return nova_rt_random_fill_urandom(out + done, count - done);
            }
            return -1;
        }
        done += got;
    }
    return 0;
#else
    return nova_rt_random_fill_urandom(out, count);
#endif
}
