/* `std::filesystem` : nature d'un chemin, entrées de répertoire.
 * Unité C compagnon (nova.md §23.20) : compilée et liée par `nova build`
 * dès que le module est chargé ; déclarée côté NOVA par les `@extern("C")` du
 * `mod.nx` voisin. */

#define _XOPEN_SOURCE 700
#define _DEFAULT_SOURCE

#include <dirent.h>
#include <stdint.h>
#include <sys/stat.h>

int32_t nova_rt_path_kind(char *path) {
    struct stat info;
    if (stat(path, &info) != 0) {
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

/* Nom d'une entrée rendue par `readdir`. */
char *nova_rt_dirent_name(void *entry) {
    return ((struct dirent *)entry)->d_name;
}
