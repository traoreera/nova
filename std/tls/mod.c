/* `std::tls` : TLS 1.2/1.3 (client et serveur) au-dessus d'un socket TCP, avec
 * OpenSSL (`-lssl -lcrypto`, liés grâce aux `@link` de `mod.nx`).
 *
 * Unité C compagnon (nova.md §23.20) : compilée et liée par `nova build`,
 * déclarée côté NOVA par les `@extern("C")` du `mod.nx` voisin. Les pointeurs
 * opaques rendus à NOVA sont : un `SSL_CTX *` (config client ou serveur,
 * partageable entre fils) et une `NovaTls *` (une connexion : `SSL *` et son
 * état, utilisée par un seul fil à la fois).
 *
 * Choix de conception :
 *  - le socket est celui d'un `TcpStream` ; OpenSSL y accède par un BIO
 *    maison qui envoie avec `MSG_NOSIGNAL` (le BIO socket d'OpenSSL ferait
 *    mourir le programme par SIGPIPE sur un pair parti) et reprend les `EINTR` ;
 *  - un délai de lecture/écriture du socket (`SO_RCVTIMEO`/`SO_SNDTIMEO`)
 *    arrive d'OpenSSL comme `SSL_ERROR_WANT_READ/WRITE` : c'est `NOVA_TLS_TIMEOUT` ;
 *  - le message d'erreur d'OpenSSL est copié dans un tampon propre au fil
 *    (`nova_rt_tls_error`), lu juste après l'appel qui a échoué, comme `errno`. */

#define _POSIX_C_SOURCE 200809L

#include <arpa/inet.h>
#include <errno.h>
#include <limits.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/types.h>
#include <unistd.h>

#include <openssl/bio.h>
#include <openssl/err.h>
#include <openssl/ssl.h>
#include <openssl/x509.h>
#include <openssl/x509v3.h>

#if OPENSSL_VERSION_NUMBER < 0x30000000L
#define SSL_get1_peer_certificate SSL_get_peer_certificate
#endif

/* Résultats négatifs des opérations (lus par `std/tls/mod.nx`). */
#define NOVA_TLS_IO -1          /* erreur du socket : `errno` est positionné */
#define NOVA_TLS_TIMEOUT -2     /* délai du socket dépassé */
#define NOVA_TLS_CLOSED -3      /* le pair a fermé sans `close_notify` */
#define NOVA_TLS_CERTIFICATE -4 /* certificat refusé (message de vérification) */
#define NOVA_TLS_HANDSHAKE -5   /* échec de la poignée de main (message d'OpenSSL) */
#define NOVA_TLS_PROTOCOL -6    /* erreur TLS après la poignée de main */
#define NOVA_TLS_CONFIG -7      /* configuration refusée (message d'OpenSSL) */

typedef struct {
    SSL *ssl;
    int established;     /* poignée de main terminée */
    int shut;            /* `close_notify` déjà envoyé */
    int read_failure;    /* erreur fatale de lecture : rendue ensuite telle quelle */
    int write_failure;   /* erreur fatale d'écriture, de même */
    int saved_errno;     /* `errno` et message de la dernière erreur fatale */
    char message[256];
} NovaTls;

/* Liste ALPN du serveur, rangée dans l'`SSL_CTX` et libérée avec lui. */
typedef struct {
    unsigned char *wire;
    unsigned int len;
} NovaAlpn;

static __thread char nova_tls_message[512];

static pthread_once_t nova_tls_once = PTHREAD_ONCE_INIT;
static BIO_METHOD *nova_tls_bio_method = NULL;
static int nova_tls_alpn_index = -1;

/* ------------------------------------------------------------------------
 * BIO sur un descripteur : lecture/écriture bloquantes, sans SIGPIPE.
 * ------------------------------------------------------------------------ */

static int nova_bio_fd(BIO *bio) {
    return (int)(intptr_t)BIO_get_data(bio);
}

static int nova_bio_create(BIO *bio) {
    BIO_set_init(bio, 1);
    return 1;
}

static int nova_bio_destroy(BIO *bio) {
    return bio != NULL;
}

static int nova_bio_write(BIO *bio, const char *data, int len) {
    BIO_clear_retry_flags(bio);
    if (len <= 0) {
        return 0;
    }
    ssize_t sent;
    do {
        sent = send(nova_bio_fd(bio), data, (size_t)len, MSG_NOSIGNAL);
    } while (sent < 0 && errno == EINTR);
    if (sent < 0) {
        if (errno == EAGAIN || errno == EWOULDBLOCK) {
            BIO_set_retry_write(bio);
        }
        return -1;
    }
    return (int)sent;
}

static int nova_bio_read(BIO *bio, char *data, int len) {
    BIO_clear_retry_flags(bio);
    if (data == NULL || len <= 0) {
        return 0;
    }
    ssize_t got;
    do {
        got = recv(nova_bio_fd(bio), data, (size_t)len, 0);
    } while (got < 0 && errno == EINTR);
    if (got < 0) {
        if (errno == EAGAIN || errno == EWOULDBLOCK) {
            BIO_set_retry_read(bio);
        }
        return -1;
    }
    if (got == 0) {
        BIO_set_flags(bio, BIO_FLAGS_IN_EOF);
    }
    return (int)got;
}

static long nova_bio_ctrl(BIO *bio, int cmd, long num, void *ptr) {
    (void)bio;
    (void)num;
    (void)ptr;
    switch (cmd) {
    case BIO_CTRL_FLUSH:
        return 1;
    case BIO_CTRL_GET_CLOSE:
        return BIO_NOCLOSE;
    case BIO_CTRL_SET_CLOSE:
        return 1;
    default:
        return 0;
    }
}

static void nova_alpn_free(void *parent, void *ptr, CRYPTO_EX_DATA *ad, int index, long argl,
                           void *argp) {
    (void)parent;
    (void)ad;
    (void)index;
    (void)argl;
    (void)argp;
    NovaAlpn *alpn = ptr;
    if (alpn != NULL) {
        free(alpn->wire);
        free(alpn);
    }
}

/* Initialisation unique (sûre entre fils) d'OpenSSL et du BIO maison. */
static void nova_tls_init(void) {
    OPENSSL_init_ssl(0, NULL);
    BIO_METHOD *method = BIO_meth_new(BIO_TYPE_SOURCE_SINK | BIO_get_new_index(), "nova-fd");
    if (method != NULL) {
        BIO_meth_set_write(method, nova_bio_write);
        BIO_meth_set_read(method, nova_bio_read);
        BIO_meth_set_ctrl(method, nova_bio_ctrl);
        BIO_meth_set_create(method, nova_bio_create);
        BIO_meth_set_destroy(method, nova_bio_destroy);
    }
    nova_tls_bio_method = method;
    nova_tls_alpn_index = SSL_CTX_get_ex_new_index(0, NULL, NULL, NULL, nova_alpn_free);
}

static int nova_tls_ready(void) {
    pthread_once(&nova_tls_once, nova_tls_init);
    return nova_tls_bio_method != NULL && nova_tls_alpn_index >= 0;
}

/* ------------------------------------------------------------------------
 * Messages d'erreur
 * ------------------------------------------------------------------------ */

static void nova_tls_set_message(const char *text) {
    snprintf(nova_tls_message, sizeof nova_tls_message, "%s", text);
}

/* Message de la première erreur de la file d'OpenSSL (vidée), ou `fallback`. */
static void nova_tls_message_from_queue(const char *fallback) {
    unsigned long code = ERR_get_error();
    if (code == 0) {
        nova_tls_set_message(fallback);
        return;
    }
    ERR_error_string_n(code, nova_tls_message, sizeof nova_tls_message);
    ERR_clear_error();
}

/* Copie du message du fil dans `dst` (NUL final compris) ; rend sa longueur. */
int64_t nova_rt_tls_error(void *dst, int64_t capacity) {
    if (capacity <= 0) {
        return 0;
    }
    size_t len = strlen(nova_tls_message);
    if (len > (size_t)capacity - 1) {
        len = (size_t)capacity - 1;
    }
    memcpy(dst, nova_tls_message, len);
    ((char *)dst)[len] = '\0';
    return (int64_t)len;
}

/* Mémorise l'erreur fatale `code` : les appels suivants du même sens la
 * rendent telle quelle (`errno` et message compris). */
static int nova_tls_fatal(NovaTls *tls, int *slot, int code, int saved) {
    *slot = code;
    tls->saved_errno = saved;
    snprintf(tls->message, sizeof tls->message, "%s", nova_tls_message);
    return code;
}

/* Rend une erreur fatale déjà mémorisée. */
static int nova_tls_sticky(NovaTls *tls, int code) {
    errno = tls->saved_errno;
    nova_tls_set_message(tls->message);
    return code;
}

/* Classe l'échec `ret` d'une opération SSL sur `tls` ; `saved` est l'`errno`
 * relevé juste après l'appel et `slot` la mémoire de l'erreur fatale du sens
 * concerné (`handshake` : les deux sens). Remplit le message d'erreur et rend
 * un code négatif. */
static int nova_tls_classify(NovaTls *tls, int ret, int saved, int handshake, int *slot) {
    int error = SSL_get_error(tls->ssl, ret);
    int code;
    switch (error) {
    case SSL_ERROR_WANT_READ:
    case SSL_ERROR_WANT_WRITE:
        /* socket bloquant : seul un délai (`SO_RCVTIMEO`/`SO_SNDTIMEO`) arrive là */
        ERR_clear_error();
        nova_tls_set_message("délai dépassé");
        return NOVA_TLS_TIMEOUT;
    case SSL_ERROR_SYSCALL:
        ERR_clear_error();
        if (saved == 0) {
            /* fin de connexion sans `close_notify` (OpenSSL 1.1) */
            code = NOVA_TLS_CLOSED;
            nova_tls_set_message("connexion fermée par le pair");
        } else {
            code = NOVA_TLS_IO;
            nova_tls_set_message(strerror(saved));
        }
        break;
    case SSL_ERROR_SSL: {
        unsigned long first = ERR_peek_error();
        long verify = SSL_get_verify_result(tls->ssl);
        saved = 0;
#ifdef SSL_R_UNEXPECTED_EOF_WHILE_READING
        if (first != 0 && ERR_GET_REASON(first) == SSL_R_UNEXPECTED_EOF_WHILE_READING) {
            ERR_clear_error();
            code = NOVA_TLS_CLOSED;
            nova_tls_set_message("connexion fermée par le pair");
            break;
        }
#endif
        if (verify != X509_V_OK) {
            ERR_clear_error();
            nova_tls_set_message(X509_verify_cert_error_string(verify));
            code = NOVA_TLS_CERTIFICATE;
            break;
        }
        nova_tls_message_from_queue("erreur TLS");
        code = handshake ? NOVA_TLS_HANDSHAKE : NOVA_TLS_PROTOCOL;
        break;
    }
    default:
        ERR_clear_error();
        nova_tls_set_message("erreur TLS inattendue");
        code = NOVA_TLS_PROTOCOL;
        saved = 0;
        break;
    }
    if (code == NOVA_TLS_IO) {
        errno = saved;
    }
    if (handshake) {
        nova_tls_fatal(tls, &tls->write_failure, code, saved);
    }
    return nova_tls_fatal(tls, slot, code, saved);
}

/* ------------------------------------------------------------------------
 * Configurations (`SSL_CTX`)
 * ------------------------------------------------------------------------ */

static int nova_tls_version(int32_t version) {
    return version == 13 ? TLS1_3_VERSION : TLS1_2_VERSION;
}

static int nova_tls_no_passphrase(char *buffer, int size, int rwflag, void *userdata) {
    (void)buffer;
    (void)size;
    (void)rwflag;
    (void)userdata;
    return 0; /* jamais d'invite sur le terminal : une clé chiffrée est refusée */
}

/* Réglages communs : versions, ALPN client. NULL si OpenSSL refuse. */
static SSL_CTX *nova_tls_new_ctx(const SSL_METHOD *method, int32_t min_version,
                                 int32_t max_version) {
    if (!nova_tls_ready()) {
        nova_tls_set_message("initialisation d'OpenSSL impossible");
        return NULL;
    }
    ERR_clear_error();
    SSL_CTX *ctx = SSL_CTX_new(method);
    if (ctx == NULL) {
        nova_tls_message_from_queue("SSL_CTX_new a échoué");
        return NULL;
    }
    long options = SSL_OP_NO_COMPRESSION;
#ifdef SSL_OP_NO_RENEGOTIATION
    options |= SSL_OP_NO_RENEGOTIATION;
#endif
    SSL_CTX_set_options(ctx, options);
    SSL_CTX_set_mode(ctx, SSL_MODE_AUTO_RETRY);
    if (!SSL_CTX_set_min_proto_version(ctx, nova_tls_version(min_version)) ||
        !SSL_CTX_set_max_proto_version(ctx, nova_tls_version(max_version))) {
        nova_tls_message_from_queue("versions TLS refusées");
        SSL_CTX_free(ctx);
        return NULL;
    }
    SSL_CTX_set_default_passwd_cb(ctx, nova_tls_no_passphrase);
    return ctx;
}

/* Configuration client : `ca_file` (chemin d'un fichier PEM, ou "" pour les
 * autorités du système), vérification de la chaîne si `verify`, versions
 * 12/13 (TLS 1.2/1.3) et protocoles ALPN au format « longueur + octets ». */
void *nova_rt_tls_client_ctx(char *ca_file, int32_t verify, int32_t min_version,
                             int32_t max_version, char *alpn, int64_t alpn_len) {
    SSL_CTX *ctx = nova_tls_new_ctx(TLS_client_method(), min_version, max_version);
    if (ctx == NULL) {
        return NULL;
    }
    SSL_CTX_set_verify(ctx, verify ? SSL_VERIFY_PEER : SSL_VERIFY_NONE, NULL);
    if (verify) {
        int loaded;
        if (ca_file[0] != '\0') {
            loaded = SSL_CTX_load_verify_locations(ctx, ca_file, NULL);
        } else {
            loaded = SSL_CTX_set_default_verify_paths(ctx);
        }
        if (loaded != 1) {
            nova_tls_message_from_queue("autorités de certification illisibles");
            SSL_CTX_free(ctx);
            return NULL;
        }
    }
    if (alpn_len > 0 && SSL_CTX_set_alpn_protos(ctx, (unsigned char *)alpn, (unsigned)alpn_len) != 0) {
        nova_tls_message_from_queue("liste ALPN refusée");
        SSL_CTX_free(ctx);
        return NULL;
    }
    return ctx;
}

static int nova_alpn_select(SSL *ssl, const unsigned char **out, unsigned char *outlen,
                            const unsigned char *in, unsigned int inlen, void *arg) {
    (void)ssl;
    NovaAlpn *alpn = arg;
    unsigned char *chosen = NULL;
    if (SSL_select_next_proto(&chosen, outlen, alpn->wire, alpn->len, in, inlen) !=
        OPENSSL_NPN_NEGOTIATED) {
        return SSL_TLSEXT_ERR_NOACK; /* aucun protocole commun : pas d'ALPN */
    }
    *out = chosen;
    return SSL_TLSEXT_ERR_OK;
}

/* Configuration serveur : certificat (chaîne PEM) et clé privée PEM non
 * chiffrée, versions et protocoles ALPN acceptés (par ordre de préférence). */
void *nova_rt_tls_server_ctx(char *cert_file, char *key_file, int32_t min_version,
                             int32_t max_version, char *alpn, int64_t alpn_len) {
    SSL_CTX *ctx = nova_tls_new_ctx(TLS_server_method(), min_version, max_version);
    if (ctx == NULL) {
        return NULL;
    }
    if (SSL_CTX_use_certificate_chain_file(ctx, cert_file) != 1) {
        nova_tls_message_from_queue("certificat illisible");
        SSL_CTX_free(ctx);
        return NULL;
    }
    if (SSL_CTX_use_PrivateKey_file(ctx, key_file, SSL_FILETYPE_PEM) != 1) {
        nova_tls_message_from_queue("clé privée illisible");
        SSL_CTX_free(ctx);
        return NULL;
    }
    if (SSL_CTX_check_private_key(ctx) != 1) {
        nova_tls_message_from_queue("la clé privée ne correspond pas au certificat");
        SSL_CTX_free(ctx);
        return NULL;
    }
    SSL_CTX_set_options(ctx, SSL_OP_CIPHER_SERVER_PREFERENCE);
    if (alpn_len > 0) {
        NovaAlpn *block = calloc(1, sizeof(NovaAlpn));
        unsigned char *copy = malloc((size_t)alpn_len);
        if (block == NULL || copy == NULL) {
            free(block);
            free(copy);
            nova_tls_set_message("mémoire épuisée");
            SSL_CTX_free(ctx);
            return NULL;
        }
        memcpy(copy, alpn, (size_t)alpn_len);
        block->wire = copy;
        block->len = (unsigned)alpn_len;
        if (SSL_CTX_set_ex_data(ctx, nova_tls_alpn_index, block) != 1) {
            nova_alpn_free(NULL, block, NULL, 0, 0, NULL);
            nova_tls_set_message("configuration ALPN refusée");
            SSL_CTX_free(ctx);
            return NULL;
        }
        SSL_CTX_set_alpn_select_cb(ctx, nova_alpn_select, block);
    }
    return ctx;
}

void nova_rt_tls_ctx_free(void *ctx) {
    if (ctx != NULL) {
        SSL_CTX_free(ctx);
    }
}

/* ------------------------------------------------------------------------
 * Connexions
 * ------------------------------------------------------------------------ */

/* Connexion sur le socket `fd` (qui reste à l'appelant, jamais fermé ici) ;
 * `server` non nul : côté serveur. NULL si la mémoire manque. */
void *nova_rt_tls_new(void *ctx, int32_t fd, int32_t server) {
    if (!nova_tls_ready()) {
        nova_tls_set_message("initialisation d'OpenSSL impossible");
        return NULL;
    }
    ERR_clear_error();
    NovaTls *tls = calloc(1, sizeof(NovaTls));
    if (tls == NULL) {
        nova_tls_set_message("mémoire épuisée");
        return NULL;
    }
    tls->ssl = SSL_new(ctx);
    BIO *bio = BIO_new(nova_tls_bio_method);
    if (tls->ssl == NULL || bio == NULL) {
        nova_tls_message_from_queue("SSL_new a échoué");
        if (bio != NULL) {
            BIO_free(bio);
        }
        if (tls->ssl != NULL) {
            SSL_free(tls->ssl);
        }
        free(tls);
        return NULL;
    }
    BIO_set_data(bio, (void *)(intptr_t)fd);
    SSL_set_bio(tls->ssl, bio, bio); /* le même BIO en lecture et en écriture */
    if (server) {
        SSL_set_accept_state(tls->ssl);
    } else {
        SSL_set_connect_state(tls->ssl);
    }
    return tls;
}

/* Vrai (1) si `name` est une adresse IP littérale (IPv4 ou IPv6). */
static int nova_tls_is_ip(const char *name) {
    unsigned char buffer[sizeof(struct in6_addr)];
    return inet_pton(AF_INET, name, buffer) == 1 || inet_pton(AF_INET6, name, buffer) == 1;
}

/* Côté client : nom du serveur visé. Un nom DNS part en SNI ; si `verify`, le
 * certificat doit couvrir ce nom (DNS ou IP). 0, ou NOVA_TLS_CONFIG. */
int32_t nova_rt_tls_set_peer(void *handle, char *name, int32_t verify) {
    NovaTls *tls = handle;
    int is_ip = nova_tls_is_ip(name);
    ERR_clear_error();
    if (verify) {
        X509_VERIFY_PARAM *param = SSL_get0_param(tls->ssl);
        int accepted;
        if (is_ip) {
            accepted = X509_VERIFY_PARAM_set1_ip_asc(param, name);
        } else {
            X509_VERIFY_PARAM_set_hostflags(param, X509_CHECK_FLAG_NO_PARTIAL_WILDCARDS);
            accepted = X509_VERIFY_PARAM_set1_host(param, name, 0);
        }
        if (accepted != 1) {
            nova_tls_set_message("nom d'hôte invalide pour la vérification du certificat");
            return NOVA_TLS_CONFIG;
        }
    }
    if (!is_ip && SSL_set_tlsext_host_name(tls->ssl, name) != 1) {
        nova_tls_set_message("nom d'hôte invalide pour SNI");
        return NOVA_TLS_CONFIG;
    }
    return 0;
}

/* Poignée de main (client ou serveur selon `nova_rt_tls_new`) : 0, ou un code
 * négatif. */
int32_t nova_rt_tls_handshake(void *handle) {
    NovaTls *tls = handle;
    ERR_clear_error();
    errno = 0;
    int ret = SSL_do_handshake(tls->ssl);
    int saved = errno;
    if (ret == 1) {
        tls->established = 1;
        return 0;
    }
    return nova_tls_classify(tls, ret, saved, 1, &tls->read_failure);
}

/* Lit au plus `max` octets : leur nombre, 0 si le pair a fermé proprement
 * (`close_notify`), ou un code négatif. */
int64_t nova_rt_tls_read(void *handle, void *data, int64_t max) {
    NovaTls *tls = handle;
    if (tls->read_failure != 0) {
        return nova_tls_sticky(tls, tls->read_failure);
    }
    if (max <= 0) {
        return 0;
    }
    if (max > (1 << 30)) {
        max = 1 << 30;
    }
    ERR_clear_error();
    errno = 0;
    int ret = SSL_read(tls->ssl, data, (int)max);
    int saved = errno;
    if (ret > 0) {
        return ret;
    }
    if (SSL_get_error(tls->ssl, ret) == SSL_ERROR_ZERO_RETURN) {
        return 0;
    }
    return nova_tls_classify(tls, ret, saved, 0, &tls->read_failure);
}

/* Écrit les `len` octets : 0, ou un code négatif. */
int32_t nova_rt_tls_write_all(void *handle, void *data, int64_t len) {
    NovaTls *tls = handle;
    if (tls->write_failure != 0) {
        return nova_tls_sticky(tls, tls->write_failure);
    }
    const char *p = data;
    while (len > 0) {
        int chunk = len > (1 << 30) ? (1 << 30) : (int)len;
        ERR_clear_error();
        errno = 0;
        int ret = SSL_write(tls->ssl, p, chunk);
        int saved = errno;
        if (ret <= 0) {
            return nova_tls_classify(tls, ret, saved, 0, &tls->write_failure);
        }
        p += ret;
        len -= ret;
    }
    return 0;
}

/* Envoie `close_notify` (une seule fois ; n'attend pas celui du pair). */
int32_t nova_rt_tls_shutdown(void *handle) {
    NovaTls *tls = handle;
    if (tls->read_failure != 0 || tls->write_failure != 0 || !tls->established || tls->shut) {
        return 0;
    }
    tls->shut = 1;
    ERR_clear_error();
    errno = 0;
    int ret = SSL_shutdown(tls->ssl);
    int saved = errno;
    if (ret < 0) {
        return nova_tls_classify(tls, ret, saved, 0, &tls->write_failure);
    }
    return 0;
}

void nova_rt_tls_free(void *handle) {
    NovaTls *tls = handle;
    if (tls == NULL) {
        return;
    }
    if (tls->established && !tls->shut && tls->read_failure == 0 && tls->write_failure == 0) {
        ERR_clear_error();
        SSL_shutdown(tls->ssl);
    }
    SSL_free(tls->ssl); /* libère aussi le BIO ; le socket reste à `TcpStream` */
    ERR_clear_error();
    free(tls);
}

/* Copie `len` octets de `text` dans `dst` (au plus `capacity - 1`, NUL
 * final) ; rend le nombre d'octets copiés. */
static int64_t nova_tls_copy(const char *text, size_t len, void *dst, int64_t capacity) {
    if (capacity <= 0) {
        return 0;
    }
    if (len > (size_t)capacity - 1) {
        len = (size_t)capacity - 1;
    }
    memcpy(dst, text, len);
    ((char *)dst)[len] = '\0';
    return (int64_t)len;
}

/* Sujet (RFC 2253, `CN=localhost`) du certificat du pair ; -1 s'il n'en a pas
 * présenté. */
int64_t nova_rt_tls_peer_subject(void *handle, void *dst, int64_t capacity) {
    NovaTls *tls = handle;
    X509 *cert = SSL_get1_peer_certificate(tls->ssl);
    if (cert == NULL) {
        return -1;
    }
    int64_t result = -1;
    BIO *memory = BIO_new(BIO_s_mem());
    if (memory != NULL) {
        if (X509_NAME_print_ex(memory, X509_get_subject_name(cert), 0, XN_FLAG_RFC2253) >= 0) {
            char *text = NULL;
            long len = BIO_get_mem_data(memory, &text);
            result = nova_tls_copy(text, len > 0 ? (size_t)len : 0, dst, capacity);
        }
        BIO_free(memory);
    }
    X509_free(cert);
    ERR_clear_error();
    return result;
}

/* Protocole ALPN négocié ; -1 s'il n'y en a pas. */
int64_t nova_rt_tls_alpn(void *handle, void *dst, int64_t capacity) {
    NovaTls *tls = handle;
    const unsigned char *proto = NULL;
    unsigned int len = 0;
    SSL_get0_alpn_selected(tls->ssl, &proto, &len);
    if (proto == NULL || len == 0) {
        return -1;
    }
    return nova_tls_copy((const char *)proto, len, dst, capacity);
}

/* Version négociée (`TLSv1.3`) et suite de chiffrement. */
int64_t nova_rt_tls_version(void *handle, void *dst, int64_t capacity) {
    NovaTls *tls = handle;
    const char *name = SSL_get_version(tls->ssl);
    return nova_tls_copy(name, strlen(name), dst, capacity);
}

int64_t nova_rt_tls_cipher(void *handle, void *dst, int64_t capacity) {
    NovaTls *tls = handle;
    const char *name = SSL_get_cipher_name(tls->ssl);
    if (name == NULL) {
        return -1;
    }
    return nova_tls_copy(name, strlen(name), dst, capacity);
}
