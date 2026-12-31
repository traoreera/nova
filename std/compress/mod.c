/* `std::compress` : compression zlib (RFC 1950), gzip (RFC 1952) et deflate
 * brut (RFC 1951) au-dessus de la bibliothèque `zlib` (`-lz`, liée grâce au
 * `@link("z")` de `mod.nx`).
 *
 * Unité C compagnon (nova.md §23.20) : compilée et liée par `nova build`,
 * déclarée côté NOVA par les `@extern("C")` du `mod.nx` voisin.
 *
 * Un contexte `NovaZ` opaque enveloppe un `z_stream` et la sortie produite
 * depuis le dernier retrait. Il sert aussi bien au calcul en une passe
 * (`deflate`, `inflate`…) qu'au flux (`Deflater`, `Inflater`). La
 * décompression est BORNÉE : la sortie totale ne dépasse jamais `max_out`
 * octets (au-delà : `TooLarge`), ce qui neutralise les bombes de
 * décompression sans jamais réserver plus que `max_out + 1` octets. */

#include <limits.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <zlib.h>

/* Résultats de `nova_rt_z_feed` (lus par `std/compress/mod.nx`). */
#define NOVA_Z_OK 0
#define NOVA_Z_ENDED 1
#define NOVA_Z_BAD_DATA -1
#define NOVA_Z_TRUNCATED -2
#define NOVA_Z_TOO_LARGE -3
#define NOVA_Z_MEMORY -4
#define NOVA_Z_TRAILING -5
#define NOVA_Z_INTERNAL -6
#define NOVA_Z_BAD_CHECKSUM -7
#define NOVA_Z_BAD_LENGTH -8

/* Formats (`mode` de `nova_rt_z_new`). */
#define NOVA_Z_ZLIB 0
#define NOVA_Z_GZIP 1
#define NOVA_Z_RAW 2
#define NOVA_Z_AUTO 3

/* Taille d'un pas de sortie, et plus gros bloc passé à zlib d'un coup
 * (`uInt` est un entier 32 bits). */
#define NOVA_Z_STEP 65536
#define NOVA_Z_MAX_BLOCK (1 << 30)
/* Au-delà de cette capacité, la sortie est rendue au système après un retrait
 * pour qu'un flux long ne garde pas un gros tampon. */
#define NOVA_Z_KEEP (1 << 20)

typedef struct {
    z_stream strm;
    int inflating;
    int format;
    int seen;     /* des octets ont été fournis (détection du format `auto`) */
    int gzip;     /* gzip : des membres peuvent se suivre (`cat a.gz b.gz`) */
    int ended;    /* fin de flux atteinte */
    int failure;  /* premier échec, rendu par tous les appels suivants */
    int64_t max_out;
    int64_t total; /* octets produits depuis le début (décompression) */
    unsigned char *out;
    int64_t out_len;
    int64_t out_cap;
    char message[128];
} NovaZ;

/* Contexte de compression (`inflating` = 0, `level` de -1 à 9) ou de
 * décompression (`inflating` = 1, sortie bornée par `max_out`). NULL si la
 * mémoire manque ou si les paramètres sont refusés par zlib. */
void *nova_rt_z_new(int32_t inflating, int32_t format, int32_t level, int64_t max_out) {
    NovaZ *z = calloc(1, sizeof(NovaZ));
    if (z == NULL) {
        return NULL;
    }
    z->inflating = inflating != 0;
    z->format = format;
    z->gzip = format == NOVA_Z_GZIP;
    z->max_out = max_out < 0 ? 0 : max_out;
    int bits = 15;
    if (format == NOVA_Z_GZIP) {
        bits = 15 + 16;
    } else if (format == NOVA_Z_RAW) {
        bits = -15;
    } else if (format == NOVA_Z_AUTO) {
        bits = 15 + 32;
    }
    int status;
    if (z->inflating) {
        status = inflateInit2(&z->strm, bits);
    } else {
        status = deflateInit2(&z->strm, level, Z_DEFLATED, bits, 8, Z_DEFAULT_STRATEGY);
    }
    if (status != Z_OK) {
        free(z);
        return NULL;
    }
    return z;
}

void nova_rt_z_free(void *handle) {
    NovaZ *z = handle;
    if (z == NULL) {
        return;
    }
    if (z->inflating) {
        inflateEnd(&z->strm);
    } else {
        deflateEnd(&z->strm);
    }
    free(z->out);
    free(z);
}

/* Garantit `want` octets libres dans la sortie ; 0, ou -1 si la mémoire manque. */
static int nova_z_room(NovaZ *z, int64_t want) {
    if (z->out_cap - z->out_len >= want) {
        return 0;
    }
    int64_t cap = z->out_cap < 4096 ? 4096 : z->out_cap;
    while (cap - z->out_len < want) {
        if (cap > INT64_MAX / 2) {
            return -1;
        }
        cap *= 2;
    }
    if ((uint64_t)cap > (uint64_t)SIZE_MAX) {
        return -1;
    }
    unsigned char *grown = realloc(z->out, (size_t)cap);
    if (grown == NULL) {
        return -1;
    }
    z->out = grown;
    z->out_cap = cap;
    return 0;
}

static int nova_z_fail(NovaZ *z, int code) {
    z->failure = code;
    return code;
}

/* Compression de `len` octets ; `mode` : 0 = sans vidage, 1 = fin du flux,
 * 2 = vidage synchronisé (le pair peut tout décoder jusqu'ici). */
static int nova_z_deflate(NovaZ *z, const unsigned char *data, int64_t len, int32_t mode) {
    if (z->ended) {
        return NOVA_Z_INTERNAL;
    }
    if (len == 0 && mode == 0) {
        return NOVA_Z_OK;
    }
    do {
        uInt chunk = len > NOVA_Z_MAX_BLOCK ? NOVA_Z_MAX_BLOCK : (uInt)len;
        int last = (int64_t)chunk == len;
        int flush = Z_NO_FLUSH;
        if (last) {
            flush = mode == 1 ? Z_FINISH : mode == 2 ? Z_SYNC_FLUSH : Z_NO_FLUSH;
        }
        z->strm.next_in = (Bytef *)data;
        z->strm.avail_in = chunk;
        int status;
        do {
            if (nova_z_room(z, NOVA_Z_STEP) != 0) {
                return nova_z_fail(z, NOVA_Z_MEMORY);
            }
            z->strm.next_out = z->out + z->out_len;
            z->strm.avail_out = NOVA_Z_STEP;
            status = deflate(&z->strm, flush);
            if (status == Z_STREAM_ERROR) {
                return nova_z_fail(z, NOVA_Z_INTERNAL);
            }
            z->out_len += NOVA_Z_STEP - z->strm.avail_out;
        } while (z->strm.avail_out == 0);
        if (flush == Z_FINISH && status != Z_STREAM_END) {
            return nova_z_fail(z, NOVA_Z_INTERNAL);
        }
        data += chunk;
        len -= chunk;
    } while (len > 0);
    if (mode == 1) {
        z->ended = 1;
        return NOVA_Z_ENDED;
    }
    return NOVA_Z_OK;
}

/* Classe l'échec `status` de zlib en copiant son message. */
static int nova_z_inflate_failure(NovaZ *z, int status) {
    const char *msg = z->strm.msg;
    if (status == Z_MEM_ERROR) {
        return nova_z_fail(z, NOVA_Z_MEMORY);
    }
    if (status == Z_NEED_DICT) {
        msg = "dictionnaire prédéfini requis";
    }
    if (msg == NULL) {
        msg = "données invalides";
    }
    strncpy(z->message, msg, sizeof z->message - 1);
    z->message[sizeof z->message - 1] = '\0';
    if (strcmp(msg, "incorrect data check") == 0) {
        return nova_z_fail(z, NOVA_Z_BAD_CHECKSUM);
    }
    if (strcmp(msg, "incorrect length check") == 0) {
        return nova_z_fail(z, NOVA_Z_BAD_LENGTH);
    }
    if (status == Z_DATA_ERROR || status == Z_NEED_DICT) {
        return nova_z_fail(z, NOVA_Z_BAD_DATA);
    }
    return nova_z_fail(z, NOVA_Z_INTERNAL);
}

/* Décompression de `len` octets ; `mode` 1 : c'est la fin de l'entrée (un
 * flux inachevé est alors `TRUNCATED`). */
static int nova_z_inflate(NovaZ *z, const unsigned char *data, int64_t len, int32_t mode) {
    if (len > 0 && !z->seen) {
        z->seen = 1;
        if (z->format == NOVA_Z_AUTO) {
            /* 0x1f ne peut pas ouvrir un flux zlib (méthode 8 attendue) : c'est du gzip */
            z->gzip = data[0] == 0x1f;
        }
    }
    for (;;) {
        if (z->ended) {
            if (len == 0) {
                break;
            }
            /* après la fin : un autre membre gzip, sinon des octets en trop */
            if (z->gzip && data[0] == 0x1f && inflateReset(&z->strm) == Z_OK) {
                z->ended = 0;
            } else {
                return nova_z_fail(z, NOVA_Z_TRAILING);
            }
        }
        if (len == 0) {
            break;
        }
        uInt chunk = len > NOVA_Z_MAX_BLOCK ? NOVA_Z_MAX_BLOCK : (uInt)len;
        z->strm.next_in = (Bytef *)data;
        z->strm.avail_in = chunk;
        int64_t before = z->total;
        for (;;) {
            /* au plus un octet de plus que la borne : il suffit à la franchir */
            int64_t room = z->max_out - z->total;
            int64_t want = room < NOVA_Z_STEP ? room + 1 : NOVA_Z_STEP;
            if (nova_z_room(z, want) != 0) {
                return nova_z_fail(z, NOVA_Z_MEMORY);
            }
            z->strm.next_out = z->out + z->out_len;
            z->strm.avail_out = (uInt)want;
            int status = inflate(&z->strm, Z_NO_FLUSH);
            int64_t produced = want - (int64_t)z->strm.avail_out;
            z->out_len += produced;
            z->total += produced;
            if (z->total > z->max_out) {
                return nova_z_fail(z, NOVA_Z_TOO_LARGE);
            }
            if (status == Z_STREAM_END) {
                z->ended = 1;
                break;
            }
            if (status != Z_OK && status != Z_BUF_ERROR) {
                return nova_z_inflate_failure(z, status);
            }
            if (z->strm.avail_in == 0 && z->strm.avail_out != 0) {
                break;
            }
            if (status == Z_BUF_ERROR && z->strm.avail_out != 0) {
                break;
            }
        }
        int64_t used = (int64_t)chunk - (int64_t)z->strm.avail_in;
        if (used == 0 && z->total == before && !z->ended) {
            /* aucun progrès : ne devrait pas arriver, mais jamais de boucle sans fin */
            return nova_z_fail(z, NOVA_Z_INTERNAL);
        }
        data += used;
        len -= used;
    }
    if (z->ended) {
        return NOVA_Z_ENDED;
    }
    return mode == 1 ? nova_z_fail(z, NOVA_Z_TRUNCATED) : NOVA_Z_OK;
}

/* Fournit `len` octets au contexte (`mode` : 0, 1 = dernière entrée, 2 =
 * vidage synchronisé pour la compression). La sortie s'accumule dans le
 * contexte : `nova_rt_z_out_len` / `nova_rt_z_out_take`. Rend `NOVA_Z_OK`,
 * `NOVA_Z_ENDED` (fin de flux atteinte) ou un code d'échec négatif, qui reste
 * celui de tous les appels suivants. */
int32_t nova_rt_z_feed(void *handle, void *data, int64_t len, int32_t mode) {
    NovaZ *z = handle;
    if (z->failure != 0) {
        return z->failure;
    }
    if (len < 0) {
        return nova_z_fail(z, NOVA_Z_INTERNAL);
    }
    if (z->inflating) {
        return nova_z_inflate(z, data, len, mode);
    }
    return nova_z_deflate(z, data, len, mode);
}

/* Octets de sortie en attente. */
int64_t nova_rt_z_out_len(void *handle) {
    return ((NovaZ *)handle)->out_len;
}

/* Copie la sortie en attente dans `dst` (au moins `out_len` octets) et la
 * vide. */
void nova_rt_z_out_take(void *handle, void *dst) {
    NovaZ *z = handle;
    if (z->out_len > 0) {
        memcpy(dst, z->out, (size_t)z->out_len);
    }
    z->out_len = 0;
    if (z->out_cap > NOVA_Z_KEEP) {
        free(z->out);
        z->out = NULL;
        z->out_cap = 0;
    }
}

/* Vrai (1) si la fin du flux a été lue (ou écrite). */
int32_t nova_rt_z_ended(void *handle) {
    return ((NovaZ *)handle)->ended;
}

/* Octets produits depuis le début (décompression). */
int64_t nova_rt_z_total(void *handle) {
    return ((NovaZ *)handle)->total;
}

/* Copie dans `dst` (`capacity` octets, NUL final compris) le message de
 * zlib sur la donnée invalide ; rend sa longueur. */
int64_t nova_rt_z_message(void *handle, void *dst, int64_t capacity) {
    NovaZ *z = handle;
    if (capacity <= 0) {
        return 0;
    }
    size_t len = strlen(z->message);
    if (len > (size_t)capacity - 1) {
        len = (size_t)capacity - 1;
    }
    memcpy(dst, z->message, len);
    ((char *)dst)[len] = '\0';
    return (int64_t)len;
}

/* Sommes de contrôle, par blocs : `start` est la valeur déjà calculée
 * (1 pour Adler-32 et 0 pour CRC-32 au départ). */
int64_t nova_rt_crc32(int64_t start, void *data, int64_t len) {
    uLong crc = (uLong)(uint32_t)start;
    const unsigned char *p = data;
    while (len > 0) {
        uInt chunk = len > NOVA_Z_MAX_BLOCK ? NOVA_Z_MAX_BLOCK : (uInt)len;
        crc = crc32(crc, p, chunk);
        p += chunk;
        len -= chunk;
    }
    return (int64_t)crc;
}

int64_t nova_rt_adler32(int64_t start, void *data, int64_t len) {
    uLong sum = (uLong)(uint32_t)start;
    const unsigned char *p = data;
    while (len > 0) {
        uInt chunk = len > NOVA_Z_MAX_BLOCK ? NOVA_Z_MAX_BLOCK : (uInt)len;
        sum = adler32(sum, p, chunk);
        p += chunk;
        len -= chunk;
    }
    return (int64_t)sum;
}
