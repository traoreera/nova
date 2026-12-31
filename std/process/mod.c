/* `std::process` : lancement et attente de processus.
 * Unité C compagnon (nova.md §23.20) : compilée et liée par `nova build`
 * dès que le module est chargé ; déclarée côté NOVA par les `@extern("C")` du
 * `mod.nx` voisin. */

#define _XOPEN_SOURCE 700
/* `posix_spawn_file_actions_addchdir_np` (glibc ≥ 2.29, macOS) */
#define _DEFAULT_SOURCE

#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <spawn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

/* ------------------------------------------------------------------------
 * Processus (`std::process`) : lancement par `posix_spawnp` (programme
 * cherché dans PATH, environnement et entrée standard hérités), attente, et
 * capture facultative des sorties standard et d'erreur.
 * ------------------------------------------------------------------------ */

typedef struct {
    pid_t pid;
    int capture;
    int out_fd;
    int err_fd;
    char *out;
    int64_t out_len;
    char *err;
    int64_t err_len;
} NovaProcess;

extern char **environ;

static void nova_process_close_pipes(int out_pipe[2], int err_pipe[2]) {
    for (int i = 0; i < 2; ++i) {
        if (out_pipe[i] >= 0) {
            close(out_pipe[i]);
        }
        if (err_pipe[i] >= 0) {
            close(err_pipe[i]);
        }
    }
}

/* Longueur de la clé d'une entrée d'environnement (`CLÉ=valeur` ou `CLÉ`). */
static size_t nova_env_key_len(const char *entry) {
    const char *equal = strchr(entry, '=');
    return equal == NULL ? strlen(entry) : (size_t)(equal - entry);
}

/* Environnement du fils : celui du programme (sauf si `clear`), puis chaque
 * modification dans l'ordre — `CLÉ=valeur` définit, `CLÉ` seule retire. */
static char **nova_process_environment(char **changes, int64_t count, int32_t clear) {
    size_t inherited = 0;
    if (!clear) {
        while (environ[inherited] != NULL) {
            inherited += 1;
        }
    }
    char **env = calloc(inherited + (size_t)count + 1, sizeof(char *));
    if (env == NULL) {
        return NULL;
    }
    size_t len = 0;
    for (size_t i = 0; i < inherited; ++i) {
        env[len++] = environ[i];
    }
    for (int64_t c = 0; c < count; ++c) {
        const char *change = changes[c];
        size_t key = nova_env_key_len(change);
        size_t kept = 0;
        for (size_t i = 0; i < len; ++i) {
            if (!(nova_env_key_len(env[i]) == key && strncmp(env[i], change, key) == 0)) {
                env[kept++] = env[i];
            }
        }
        len = kept;
        if (change[key] == '=') {
            env[len++] = changes[c];
        }
    }
    env[len] = NULL;
    return env;
}

/* Lance `argv[0]` avec les `argc` arguments de `argv`, dans le répertoire
 * `cwd` (chaîne vide : celui du programme) et l'environnement décrit par
 * `env_changes`/`env_clear` ; capture stdout et stderr si `capture` est non
 * nul. Rend un handle, ou NULL avec `errno` positionné (programme ou
 * répertoire introuvable : ENOENT). */
void *nova_rt_process_spawn(char **argv, int64_t argc, int32_t capture, char *cwd,
                            char **env_changes, int64_t env_count, int32_t env_clear) {
    if (argc < 1) {
        errno = EINVAL;
        return NULL;
    }
    char **args = calloc((size_t)argc + 1, sizeof(char *));
    NovaProcess *process = calloc(1, sizeof(NovaProcess));
    if (args == NULL || process == NULL) {
        free(args);
        free(process);
        errno = ENOMEM;
        return NULL;
    }
    memcpy(args, argv, (size_t)argc * sizeof(char *));
    char **env = nova_process_environment(env_changes, env_count, env_clear);
    if (env == NULL) {
        free(args);
        free(process);
        errno = ENOMEM;
        return NULL;
    }
    /* ce que `print` a mis en tampon sort avant tout ce qu'écrira le fils */
    fflush(NULL);
    int out_pipe[2] = {-1, -1};
    int err_pipe[2] = {-1, -1};
    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    int status = 0;
    if (capture) {
        if (pipe(out_pipe) != 0 || pipe(err_pipe) != 0) {
            status = errno;
        } else {
            posix_spawn_file_actions_adddup2(&actions, out_pipe[1], 1);
            posix_spawn_file_actions_adddup2(&actions, err_pipe[1], 2);
            posix_spawn_file_actions_addclose(&actions, out_pipe[0]);
            posix_spawn_file_actions_addclose(&actions, err_pipe[0]);
            posix_spawn_file_actions_addclose(&actions, out_pipe[1]);
            posix_spawn_file_actions_addclose(&actions, err_pipe[1]);
        }
    }
    if (status == 0 && cwd[0] != '\0') {
        status = posix_spawn_file_actions_addchdir_np(&actions, cwd);
    }
    if (status == 0) {
        status = posix_spawnp(&process->pid, args[0], &actions, NULL, args, env);
    }
    posix_spawn_file_actions_destroy(&actions);
    free(args);
    free(env);
    if (status != 0) {
        nova_process_close_pipes(out_pipe, err_pipe);
        free(process);
        errno = status;
        return NULL;
    }
    process->capture = capture != 0;
    if (process->capture) {
        close(out_pipe[1]);
        close(err_pipe[1]);
        process->out_fd = out_pipe[0];
        process->err_fd = err_pipe[0];
    }
    return process;
}

/* Ajoute ce qui est lisible sur `fd` au tampon ; 0 à la fin du flux. */
static int nova_process_drain(int fd, char **buffer, int64_t *len) {
    char chunk[4096];
    ssize_t got = read(fd, chunk, sizeof chunk);
    if (got < 0 && errno == EINTR) {
        return 1;
    }
    if (got <= 0) {
        return 0;
    }
    char *grown = realloc(*buffer, (size_t)(*len + got));
    if (grown == NULL) {
        abort();
    }
    memcpy(grown + *len, chunk, (size_t)got);
    *buffer = grown;
    *len += got;
    return 1;
}

/* Attend la fin du processus (après avoir lu toutes ses sorties capturées).
 * Rend son code de sortie, 128 + n s'il a été tué par le signal n. */
int32_t nova_rt_process_wait(void *handle) {
    NovaProcess *process = handle;
    if (process->capture) {
        struct pollfd fds[2] = {{process->out_fd, POLLIN, 0}, {process->err_fd, POLLIN, 0}};
        int open_count = 2;
        while (open_count > 0) {
            if (poll(fds, 2, -1) < 0) {
                if (errno == EINTR) {
                    continue;
                }
                break;
            }
            for (int i = 0; i < 2; ++i) {
                if (fds[i].fd < 0 || fds[i].revents == 0) {
                    continue;
                }
                char **buffer = i == 0 ? &process->out : &process->err;
                int64_t *len = i == 0 ? &process->out_len : &process->err_len;
                if (!nova_process_drain(fds[i].fd, buffer, len)) {
                    close(fds[i].fd);
                    fds[i].fd = -1;
                    open_count -= 1;
                }
            }
        }
        for (int i = 0; i < 2; ++i) {
            if (fds[i].fd >= 0) {
                close(fds[i].fd);
            }
        }
    }
    int status = 0;
    while (waitpid(process->pid, &status, 0) < 0) {
        if (errno != EINTR) {
            return -1;
        }
    }
    if (WIFSIGNALED(status)) {
        return 128 + WTERMSIG(status);
    }
    return WEXITSTATUS(status);
}

/* Sortie standard capturée (pointeur NULL si vide). */
char *nova_rt_process_stdout(void *handle) {
    return ((NovaProcess *)handle)->out;
}

int64_t nova_rt_process_stdout_len(void *handle) {
    return ((NovaProcess *)handle)->out_len;
}

/* Sortie d'erreur capturée (pointeur NULL si vide). */
char *nova_rt_process_stderr(void *handle) {
    return ((NovaProcess *)handle)->err;
}

int64_t nova_rt_process_stderr_len(void *handle) {
    return ((NovaProcess *)handle)->err_len;
}

void nova_rt_process_free(void *handle) {
    NovaProcess *process = handle;
    free(process->out);
    free(process->err);
    free(process);
}
