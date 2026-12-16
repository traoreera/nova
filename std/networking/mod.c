/* `std::networking` : sockets TCP et UDP.
 * Unité C compagnon (nova.md §23.20) : compilée et liée par `nova build`
 * dès que le module est chargé ; déclarée côté NOVA par les `@extern("C")` du
 * `mod.nx` voisin. */

#define _XOPEN_SOURCE 700
#define _DEFAULT_SOURCE

#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <unistd.h>

/* Même disposition que le tampon de `std/io/mod.c`, qui le lit et le libère
 * (`nova_rt_buffer_data/len/free`) : les adresses en texte en sont un. */
typedef struct {
    char *data;
    int64_t len;
} NovaBuffer;

/* ------------------------------------------------------------------------
 * Réseau (`std::networking`, nova.md §23.17) : sockets TCP et UDP, IPv4 et
 * IPv6. Les fonctions qui rendent un descripteur ou un compte rendent -1 sur
 * erreur (`errno` positionné) et -2 si le nom d'hôte n'a pas pu être résolu.
 * Une adresse est un `NovaAddr` opaque, alloué et libéré par la std.
 * ------------------------------------------------------------------------ */

typedef struct {
    struct sockaddr_storage storage;
    socklen_t len;
} NovaAddr;

void *nova_rt_addr_new(void) {
    NovaAddr *addr = calloc(1, sizeof(NovaAddr));
    if (addr == NULL) {
        abort();
    }
    addr->len = sizeof addr->storage;
    return addr;
}

void nova_rt_addr_free(void *addr) {
    free(addr);
}

/* Port de l'adresse (0 si la famille n'est pas IP). */
int32_t nova_rt_addr_port(void *handle) {
    NovaAddr *addr = handle;
    if (addr->storage.ss_family == AF_INET) {
        return ntohs(((struct sockaddr_in *)&addr->storage)->sin_port);
    }
    if (addr->storage.ss_family == AF_INET6) {
        return ntohs(((struct sockaddr_in6 *)&addr->storage)->sin6_port);
    }
    return 0;
}

/* Adresse IP en texte (`127.0.0.1`, `::1`), dans un tampon `NovaBuffer`. */
void *nova_rt_addr_ip(void *handle) {
    NovaAddr *addr = handle;
    char text[INET6_ADDRSTRLEN] = "";
    if (addr->storage.ss_family == AF_INET) {
        inet_ntop(AF_INET, &((struct sockaddr_in *)&addr->storage)->sin_addr, text, sizeof text);
    } else if (addr->storage.ss_family == AF_INET6) {
        inet_ntop(AF_INET6, &((struct sockaddr_in6 *)&addr->storage)->sin6_addr, text, sizeof text);
    }
    NovaBuffer *buffer = calloc(1, sizeof(NovaBuffer));
    if (buffer == NULL) {
        abort();
    }
    buffer->len = (int64_t)strlen(text);
    buffer->data = malloc((size_t)buffer->len + 1);
    if (buffer->data == NULL) {
        abort();
    }
    memcpy(buffer->data, text, (size_t)buffer->len + 1);
    return buffer;
}

/* Vrai si l'adresse est IPv6. */
int32_t nova_rt_addr_is_v6(void *handle) {
    return ((NovaAddr *)handle)->storage.ss_family == AF_INET6;
}

static int nova_resolve(const char *host, int32_t port, int socktype, int passive,
                        struct addrinfo **out) {
    char service[16];
    snprintf(service, sizeof service, "%d", (int)port);
    struct addrinfo hints;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = socktype;
    hints.ai_flags = AI_NUMERICSERV | (passive ? AI_PASSIVE : 0);
    if (host[0] == '\0') {
        return EAI_NONAME;
    }
    return getaddrinfo(host, service, &hints, out);
}

static int nova_socket(int family, int socktype) {
    int fd = socket(family, socktype, 0);
    if (fd >= 0) {
        int flags = fcntl(fd, F_GETFD);
        fcntl(fd, F_SETFD, flags | FD_CLOEXEC);
    }
    return fd;
}

/* Socket connecté (TCP) ou lié (`bind`, TCP en écoute ou UDP) à la première
 * adresse de `host:port` qui convient. */
static int32_t nova_open(const char *host, int32_t port, int socktype, int listening,
                         int32_t backlog) {
    struct addrinfo *found = NULL;
    if (nova_resolve(host, port, socktype, listening || socktype == SOCK_DGRAM, &found) != 0) {
        errno = 0;
        return -2;
    }
    int failure = EADDRNOTAVAIL;
    for (struct addrinfo *ai = found; ai != NULL; ai = ai->ai_next) {
        int fd = nova_socket(ai->ai_family, ai->ai_socktype);
        if (fd < 0) {
            failure = errno;
            continue;
        }
        int ok;
        if (socktype == SOCK_STREAM && !listening) {
            do {
                ok = connect(fd, ai->ai_addr, ai->ai_addrlen) == 0;
            } while (!ok && errno == EINTR);
        } else {
            int one = 1;
            if (socktype == SOCK_STREAM) {
                setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
            }
            ok = bind(fd, ai->ai_addr, ai->ai_addrlen) == 0;
            if (ok && listening) {
                ok = listen(fd, backlog) == 0;
            }
        }
        if (ok) {
            freeaddrinfo(found);
            return fd;
        }
        failure = errno;
        close(fd);
    }
    freeaddrinfo(found);
    errno = failure;
    return -1;
}

int32_t nova_rt_tcp_connect(char *host, int32_t port) {
    return nova_open(host, port, SOCK_STREAM, 0, 0);
}

int32_t nova_rt_tcp_listen(char *host, int32_t port, int32_t backlog) {
    return nova_open(host, port, SOCK_STREAM, 1, backlog);
}

int32_t nova_rt_udp_bind(char *host, int32_t port) {
    return nova_open(host, port, SOCK_DGRAM, 0, 0);
}

/* Connexion entrante ; `peer` reçoit l'adresse du client. */
int32_t nova_rt_tcp_accept(int32_t fd, void *peer) {
    NovaAddr *addr = peer;
    int client;
    do {
        addr->len = sizeof addr->storage;
        client = accept(fd, (struct sockaddr *)&addr->storage, &addr->len);
    } while (client < 0 && errno == EINTR);
    if (client >= 0) {
        int flags = fcntl(client, F_GETFD);
        fcntl(client, F_SETFD, flags | FD_CLOEXEC);
    }
    return client;
}

/* Adresse locale (`peer` = 0) ou distante (`peer` = 1) ; 0 ou -1. */
int32_t nova_rt_socket_addr(int32_t fd, int32_t peer, void *out) {
    NovaAddr *addr = out;
    addr->len = sizeof addr->storage;
    if (peer) {
        return getpeername(fd, (struct sockaddr *)&addr->storage, &addr->len);
    }
    return getsockname(fd, (struct sockaddr *)&addr->storage, &addr->len);
}

/* Lit au plus `len` octets : leur nombre, 0 en fin de flux, -1 sur erreur. */
int64_t nova_rt_socket_recv(int32_t fd, char *data, int64_t len) {
    ssize_t got;
    do {
        got = recv(fd, data, (size_t)len, 0);
    } while (got < 0 && errno == EINTR);
    return got;
}

#ifdef MSG_NOSIGNAL
#define NOVA_SEND_FLAGS MSG_NOSIGNAL
#else
#define NOVA_SEND_FLAGS 0
#endif

/* Écrit les `len` octets (TCP) : 0, ou -1 sur erreur. Un pair parti donne
 * EPIPE, jamais SIGPIPE. */
int32_t nova_rt_socket_send_all(int32_t fd, char *data, int64_t len) {
    int64_t done = 0;
    while (done < len) {
        ssize_t sent = send(fd, data + done, (size_t)(len - done), NOVA_SEND_FLAGS);
        if (sent < 0) {
            if (errno == EINTR) {
                continue;
            }
            return -1;
        }
        done += sent;
    }
    return 0;
}

/* Datagramme vers `host:port` (adresse de même famille que le socket) :
 * octets envoyés, -1 ou -2. */
int64_t nova_rt_udp_send_to(int32_t fd, char *data, int64_t len, char *host, int32_t port) {
    struct sockaddr_storage local;
    socklen_t local_len = sizeof local;
    if (getsockname(fd, (struct sockaddr *)&local, &local_len) != 0) {
        return -1;
    }
    struct addrinfo *found = NULL;
    if (nova_resolve(host, port, SOCK_DGRAM, 0, &found) != 0) {
        errno = 0;
        return -2;
    }
    int64_t result = -2;
    for (struct addrinfo *ai = found; ai != NULL; ai = ai->ai_next) {
        if (ai->ai_family != local.ss_family) {
            continue;
        }
        ssize_t sent;
        do {
            sent = sendto(fd, data, (size_t)len, NOVA_SEND_FLAGS, ai->ai_addr, ai->ai_addrlen);
        } while (sent < 0 && errno == EINTR);
        result = sent;
        break;
    }
    freeaddrinfo(found);
    if (result == -2) {
        /* aucune adresse de la famille du socket */
        errno = EAFNOSUPPORT;
        return -1;
    }
    return result;
}

/* Datagramme reçu (au plus `len` octets, le reste est perdu) ; `from`
 * reçoit l'expéditeur. */
int64_t nova_rt_udp_recv_from(int32_t fd, char *data, int64_t len, void *from) {
    NovaAddr *addr = from;
    ssize_t got;
    do {
        addr->len = sizeof addr->storage;
        got = recvfrom(fd, data, (size_t)len, 0, (struct sockaddr *)&addr->storage, &addr->len);
    } while (got < 0 && errno == EINTR);
    return got;
}

/* Délai de lecture (`write` = 0) ou d'écriture (1) en millisecondes ;
 * 0 ou moins : attente illimitée. 0 ou -1. */
int32_t nova_rt_socket_timeout(int32_t fd, int32_t write, int64_t ms) {
    struct timeval delay;
    memset(&delay, 0, sizeof delay);
    if (ms > 0) {
        delay.tv_sec = (time_t)(ms / 1000);
        delay.tv_usec = (suseconds_t)((ms % 1000) * 1000);
    }
    return setsockopt(fd, SOL_SOCKET, write ? SO_SNDTIMEO : SO_RCVTIMEO, &delay, sizeof delay);
}

/* Ferme la lecture (0), l'écriture (1) ou les deux (2). 0 ou -1. */
int32_t nova_rt_socket_shutdown(int32_t fd, int32_t how) {
    int mode = how == 0 ? SHUT_RD : how == 1 ? SHUT_WR : SHUT_RDWR;
    return shutdown(fd, mode);
}

void nova_rt_socket_close(int32_t fd) {
    close(fd);
}
