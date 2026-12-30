/* `std::unicode` : algorithmes et tables Unicode. Unité C compagnon
 * (nova.md §23.20) du module `mod.nx` voisin, qui déclare chaque `nova_rt_unicode_*`
 * par un `@extern("C")`.
 *
 * Les données (`tables.h`) sont GÉNÉRÉES par `tools/gen_unicode.py` à partir de l'UCD :
 * ne pas les éditer. Aucune variable globale modifiable : toutes les fonctions sont
 * réentrantes et sûres entre threads.
 *
 * Conventions :
 *  - un texte est un couple (`const uint8_t *s`, `int64_t n`) ; `s` peut être NULL ou
 *    invalide si `n <= 0` ; un `n` négatif vaut 0 ;
 *  - les résultats de longueur variable sont des « poignées » `UOut` : on lit leur
 *    état, leur longueur et leurs données par `nova_rt_unicode_out_*`, puis on les
 *    libère par `nova_rt_unicode_out_free`. Une poignée NULL signale la mémoire épuisée ;
 *  - un octet invalide est traité par « sous-partie maximale » (Unicode, table 3-8) :
 *    une séquence mal formée compte pour UN point de code invalide. Les fonctions de
 *    casse et de segmentation ne plantent jamais sur une entrée mal formée. */

#define _POSIX_C_SOURCE 200809L

#if defined(__GNUC__) && !defined(__clang__)
#pragma GCC optimize("O2")
#endif

#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "tables.h"

#define BAD_CP 0x110000u /* jeton d'un octet invalide : BAD_CP + octet */

enum {
    STATUS_OK = 0,
    STATUS_INVALID_UTF8 = 1,
    STATUS_OOM = 2,
    STATUS_INVALID_CODE_POINT = 3,
    STATUS_INVALID_UTF16 = 4
};

/* ------------------------------------------------------------ propriétés -- */

static inline uint32_t clamp_cp(uint32_t cp) {
    return cp > 0x10FFFFu ? 0x10FFFFu : cp;
}

static inline uint64_t prop(uint32_t cp) {
    cp = clamp_cp(cp);
    size_t block = PROP_S1[cp >> PROP_SHIFT];
    return PROP_REC[PROP_S2[(block << PROP_SHIFT) + (cp & ((1u << PROP_SHIFT) - 1u))]];
}

#define GET(word, field) ((unsigned)(((word) >> PROP_##field##_SHIFT) & PROP_##field##_MASK))

static inline const CaseRec *case_rec(uint32_t cp) {
    cp = clamp_cp(cp);
    size_t block = CASE_S1[cp >> CASE_SHIFT];
    return &CASE_REC[CASE_S2[(block << CASE_SHIFT) + (cp & ((1u << CASE_SHIFT) - 1u))]];
}

static inline const DecompRec *decomp_rec(uint32_t cp) {
    cp = clamp_cp(cp);
    size_t block = DECOMP_S1[cp >> DECOMP_SHIFT];
    return &DECOMP_REC[DECOMP_S2[(block << DECOMP_SHIFT) + (cp & ((1u << DECOMP_SHIFT) - 1u))]];
}

static inline unsigned ccc_of(uint32_t cp) {
    return GET(prop(cp), CCC);
}

static const SpecialCase *find_special(uint32_t cp) {
    size_t lo = 0, hi = sizeof SPECIAL_CASE / sizeof SPECIAL_CASE[0];
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        if (SPECIAL_CASE[mid].cp < cp) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if (lo < sizeof SPECIAL_CASE / sizeof SPECIAL_CASE[0] && SPECIAL_CASE[lo].cp == cp) {
        return &SPECIAL_CASE[lo];
    }
    return NULL;
}

/* ----------------------------------------------------------------- UTF-8 -- */

/* Décode la séquence qui commence en `s[pos]` (`pos < n`). Séquence bien formée :
 * `*valid = 1`, `*len` octets. Sinon `*valid = 0`, rend U+FFFD et `*len` est la
 * sous-partie maximale (1 à 3 octets, jamais 0). */
static uint32_t decode_one(const uint8_t *s, size_t n, size_t pos, size_t *len, int *valid) {
    uint8_t b0 = s[pos];
    if (b0 < 0x80) {
        *len = 1;
        *valid = 1;
        return b0;
    }
    uint32_t lo = 0x80, hi = 0xBF, cp;
    size_t need;
    if (b0 >= 0xC2 && b0 <= 0xDF) {
        need = 1;
        cp = b0 & 0x1Fu;
    } else if (b0 >= 0xE0 && b0 <= 0xEF) {
        need = 2;
        cp = b0 & 0x0Fu;
        if (b0 == 0xE0) {
            lo = 0xA0;
        } else if (b0 == 0xED) {
            hi = 0x9F;
        }
    } else if (b0 >= 0xF0 && b0 <= 0xF4) {
        need = 3;
        cp = b0 & 0x07u;
        if (b0 == 0xF0) {
            lo = 0x90;
        } else if (b0 == 0xF4) {
            hi = 0x8F;
        }
    } else {
        *len = 1;
        *valid = 0;
        return 0xFFFD;
    }
    size_t avail = n - pos;
    for (size_t i = 1; i <= need; i++) {
        if (i >= avail || s[pos + i] < lo || s[pos + i] > hi) {
            *len = i;
            *valid = 0;
            return 0xFFFD;
        }
        lo = 0x80;
        hi = 0xBF;
        cp = (cp << 6) | (s[pos + i] & 0x3Fu);
    }
    *len = need + 1;
    *valid = 1;
    return cp;
}

/* Écrit `cp` (scalaire Unicode) en UTF-8 dans `dst` ; rend le nombre d'octets. */
static size_t encode_one(uint32_t cp, uint8_t *dst) {
    if (cp < 0x80) {
        dst[0] = (uint8_t)cp;
        return 1;
    }
    if (cp < 0x800) {
        dst[0] = (uint8_t)(0xC0 | (cp >> 6));
        dst[1] = (uint8_t)(0x80 | (cp & 0x3F));
        return 2;
    }
    if (cp < 0x10000) {
        dst[0] = (uint8_t)(0xE0 | (cp >> 12));
        dst[1] = (uint8_t)(0x80 | ((cp >> 6) & 0x3F));
        dst[2] = (uint8_t)(0x80 | (cp & 0x3F));
        return 3;
    }
    dst[0] = (uint8_t)(0xF0 | (cp >> 18));
    dst[1] = (uint8_t)(0x80 | ((cp >> 12) & 0x3F));
    dst[2] = (uint8_t)(0x80 | ((cp >> 6) & 0x3F));
    dst[3] = (uint8_t)(0x80 | (cp & 0x3F));
    return 4;
}

static inline int is_scalar(uint32_t cp) {
    return cp <= 0x10FFFFu && !(cp >= 0xD800u && cp <= 0xDFFFu);
}

static inline size_t text_len(int64_t n) {
    return n > 0 ? (size_t)n : 0;
}

/* Longueur du plus long préfixe de `s` en UTF-8 bien formé. */
static size_t valid_prefix(const uint8_t *s, size_t n) {
    size_t pos = 0;
    while (pos < n) {
        if (s[pos] < 0x80) {
            pos++;
            continue;
        }
        size_t len;
        int valid;
        decode_one(s, n, pos, &len, &valid);
        if (!valid) {
            return pos;
        }
        pos += len;
    }
    return n;
}

/* ------------------------------------------------------ tampons de travail -- */

typedef struct {
    uint8_t *p;
    size_t len, cap;
    int oom;
} Buf;

static int buf_need(Buf *b, size_t extra) {
    if (b->oom) {
        return 0;
    }
    if (extra <= b->cap - b->len) {
        return 1;
    }
    if (extra > SIZE_MAX / 2 - b->len) {
        b->oom = 1;
        return 0;
    }
    size_t want = b->len + extra;
    size_t cap = b->cap ? b->cap : 64;
    while (cap < want) {
        cap *= 2;
    }
    uint8_t *p = realloc(b->p, cap);
    if (p == NULL) {
        b->oom = 1;
        return 0;
    }
    b->p = p;
    b->cap = cap;
    return 1;
}

static void buf_bytes(Buf *b, const uint8_t *s, size_t n) {
    if (n > 0 && buf_need(b, n)) {
        memcpy(b->p + b->len, s, n);
        b->len += n;
    }
}

static void buf_cp(Buf *b, uint32_t cp) {
    if (buf_need(b, 4)) {
        b->len += encode_one(cp, b->p + b->len);
    }
}

typedef struct {
    uint32_t *p;
    size_t len, cap;
    int oom;
} V32;

static int v32_need(V32 *v, size_t extra) {
    if (v->oom) {
        return 0;
    }
    if (extra <= v->cap - v->len) {
        return 1;
    }
    if (extra > SIZE_MAX / 16 - v->len) {
        v->oom = 1;
        return 0;
    }
    size_t want = v->len + extra;
    size_t cap = v->cap ? v->cap : 64;
    while (cap < want) {
        cap *= 2;
    }
    uint32_t *p = realloc(v->p, cap * sizeof *p);
    if (p == NULL) {
        v->oom = 1;
        return 0;
    }
    v->p = p;
    v->cap = cap;
    return 1;
}

static inline void v32_push(V32 *v, uint32_t x) {
    if (v32_need(v, 1)) {
        v->p[v->len++] = x;
    }
}

/* ------------------------------------------------------- poignées de sortie -- */

typedef struct {
    uint8_t *data;
    int64_t len; /* octets pour un texte, éléments pour un tableau */
    int32_t status;
    int32_t esize; /* taille d'un élément en octets */
} UOut;

static UOut *out_status(int status) {
    UOut *o = calloc(1, sizeof *o);
    if (o != NULL) {
        o->status = status;
        o->esize = 1;
    }
    return o;
}

/* Prend possession de `p` (alloué par malloc, `count` éléments de `esize` octets). */
static UOut *out_take_buffer(uint8_t *p, size_t count, int esize) {
    UOut *o = calloc(1, sizeof *o);
    if (o == NULL) {
        free(p);
        return NULL;
    }
    o->data = p;
    o->len = (int64_t)count;
    o->esize = esize;
    return o;
}

/* Un octet de plus que nécessaire : un texte reste lisible comme chaîne C. */
static UOut *out_from_buf(Buf *b) {
    if (b->oom) {
        free(b->p);
        return out_status(STATUS_OOM);
    }
    size_t len = b->len;
    if (!buf_need(b, 1)) {
        free(b->p);
        return out_status(STATUS_OOM);
    }
    b->p[len] = 0;
    return out_take_buffer(b->p, len, 1);
}

int32_t nova_rt_unicode_out_status(uint8_t *handle) {
    return handle == NULL ? STATUS_OOM : ((UOut *)handle)->status;
}

int64_t nova_rt_unicode_out_len(uint8_t *handle) {
    return handle == NULL ? 0 : ((UOut *)handle)->len;
}

uint8_t *nova_rt_unicode_out_data(uint8_t *handle) {
    return handle == NULL ? NULL : ((UOut *)handle)->data;
}

/* Copie les données dans `dst` (qui doit contenir `len * esize` octets). */
void nova_rt_unicode_out_copy(uint8_t *handle, uint8_t *dst) {
    if (handle != NULL && dst != NULL) {
        UOut *o = (UOut *)handle;
        if (o->data != NULL && o->len > 0) {
            memcpy(dst, o->data, (size_t)o->len * (size_t)o->esize);
        }
    }
}

void nova_rt_unicode_out_free(uint8_t *handle) {
    if (handle != NULL) {
        free(((UOut *)handle)->data);
        free(handle);
    }
}

/* ------------------------------------------------------ décodage, UTF-8/16 -- */

/* Version de la base : majeur * 10000 + mineur * 100 + correctif. */
int64_t nova_rt_unicode_version(void) {
    return NOVA_UNICODE_VERSION_MAJOR * 10000 + NOVA_UNICODE_VERSION_MINOR * 100 + NOVA_UNICODE_VERSION_PATCH;
}

/* Décode à `pos` : `cp | len << 32 | valid << 40`. `len` vaut 0 si `pos` n'est pas
 * dans le texte ; une séquence mal formée rend U+FFFD et sa sous-partie maximale. */
int64_t nova_rt_unicode_decode(const uint8_t *s, int64_t n, int64_t pos) {
    size_t len_n = text_len(n);
    if (s == NULL || pos < 0 || (uint64_t)pos >= len_n) {
        return 0;
    }
    size_t len;
    int valid;
    uint32_t cp = decode_one(s, len_n, (size_t)pos, &len, &valid);
    return (int64_t)cp | ((int64_t)len << 32) | ((int64_t)valid << 40);
}

/* Indice du premier octet d'une séquence mal formée, ou `n`. */
int64_t nova_rt_unicode_valid_up_to(const uint8_t *s, int64_t n) {
    size_t len = text_len(n);
    return len == 0 || s == NULL ? 0 : (int64_t)valid_prefix(s, len);
}

/* Nombre de points de code (une séquence mal formée en compte un). */
int64_t nova_rt_unicode_count(const uint8_t *s, int64_t n) {
    size_t len = text_len(n), pos = 0;
    int64_t count = 0;
    if (s == NULL) {
        return 0;
    }
    while (pos < len) {
        if (s[pos] < 0x80) {
            pos++;
        } else {
            size_t l;
            int valid;
            decode_one(s, len, pos, &l, &valid);
            pos += l;
        }
        count++;
    }
    return count;
}

/* Longueur UTF-16 (en unités de 16 bits) d'un texte, séquences mal formées comme U+FFFD. */
int64_t nova_rt_unicode_utf16_len(const uint8_t *s, int64_t n) {
    size_t len = text_len(n), pos = 0;
    int64_t count = 0;
    if (s == NULL) {
        return 0;
    }
    while (pos < len) {
        size_t l;
        int valid;
        uint32_t cp = decode_one(s, len, pos, &l, &valid);
        pos += l;
        count += cp >= 0x10000 ? 2 : 1;
    }
    return count;
}

/* Écrit l'UTF-8 de `cp` dans `dst` (4 octets) ; rend la longueur, 0 si `cp` n'est
 * pas un scalaire Unicode. */
int32_t nova_rt_unicode_encode(int64_t cp, uint8_t *dst) {
    if (cp < 0 || cp > 0x10FFFF || !is_scalar((uint32_t)cp) || dst == NULL) {
        return 0;
    }
    return (int32_t)encode_one((uint32_t)cp, dst);
}

/* Copie de `s` où chaque séquence mal formée est remplacée par U+FFFD. */
uint8_t *nova_rt_unicode_lossy(const uint8_t *s, int64_t n) {
    size_t len = text_len(n), pos = 0;
    Buf b = {0};
    while (s != NULL && pos < len) {
        size_t l;
        int valid;
        uint32_t cp = decode_one(s, len, pos, &l, &valid);
        if (valid) {
            buf_bytes(&b, s + pos, l);
        } else {
            buf_cp(&b, cp);
        }
        pos += l;
    }
    return (uint8_t *)out_from_buf(&b);
}

/* Tableau de `uint32_t` des points de code. `strict` : une séquence mal formée
 * donne l'état INVALID_UTF8 ; sinon elle devient U+FFFD. */
uint8_t *nova_rt_unicode_code_points(const uint8_t *s, int64_t n, int32_t strict) {
    size_t len = text_len(n), pos = 0;
    V32 v = {0};
    while (s != NULL && pos < len) {
        size_t l;
        int valid;
        uint32_t cp = decode_one(s, len, pos, &l, &valid);
        if (!valid && strict) {
            free(v.p);
            return (uint8_t *)out_status(STATUS_INVALID_UTF8);
        }
        v32_push(&v, cp);
        pos += l;
    }
    if (v.oom) {
        free(v.p);
        return (uint8_t *)out_status(STATUS_OOM);
    }
    if (v.len == 0) {
        free(v.p);
        v.p = malloc(4);
        if (v.p == NULL) {
            return (uint8_t *)out_status(STATUS_OOM);
        }
    }
    return (uint8_t *)out_take_buffer((uint8_t *)v.p, v.len, 4);
}

/* UTF-8 d'un tableau de `count` `uint32_t` ; INVALID_CODE_POINT si l'un n'est pas un scalaire. */
uint8_t *nova_rt_unicode_from_code_points(const uint8_t *cps, int64_t count) {
    Buf b = {0};
    const uint32_t *a = (const uint32_t *)(const void *)cps;
    for (int64_t i = 0; cps != NULL && i < count; i++) {
        if (!is_scalar(a[i])) {
            free(b.p);
            return (uint8_t *)out_status(STATUS_INVALID_CODE_POINT);
        }
        buf_cp(&b, a[i]);
    }
    return (uint8_t *)out_from_buf(&b);
}

/* Tableau de `uint16_t` ; INVALID_UTF8 si `s` est mal formé. */
uint8_t *nova_rt_unicode_to_utf16(const uint8_t *s, int64_t n) {
    size_t len = text_len(n), pos = 0;
    size_t cap = (size_t)nova_rt_unicode_utf16_len(s, n) + 1;
    uint16_t *out = malloc(cap * sizeof *out);
    size_t k = 0;
    if (out == NULL) {
        return (uint8_t *)out_status(STATUS_OOM);
    }
    while (s != NULL && pos < len) {
        size_t l;
        int valid;
        uint32_t cp = decode_one(s, len, pos, &l, &valid);
        if (!valid) {
            free(out);
            return (uint8_t *)out_status(STATUS_INVALID_UTF8);
        }
        pos += l;
        if (cp >= 0x10000) {
            cp -= 0x10000;
            out[k++] = (uint16_t)(0xD800 + (cp >> 10));
            out[k++] = (uint16_t)(0xDC00 + (cp & 0x3FF));
        } else {
            out[k++] = (uint16_t)cp;
        }
    }
    return (uint8_t *)out_take_buffer((uint8_t *)out, k, 2);
}

/* UTF-8 d'un tableau de `count` `uint16_t` ; INVALID_UTF16 sur un substitut isolé. */
uint8_t *nova_rt_unicode_from_utf16(const uint8_t *units, int64_t count) {
    const uint16_t *u = (const uint16_t *)(const void *)units;
    Buf b = {0};
    int64_t i = 0;
    while (units != NULL && i < count) {
        uint32_t c = u[i++];
        if (c >= 0xD800 && c <= 0xDBFF) {
            if (i < count && u[i] >= 0xDC00 && u[i] <= 0xDFFF) {
                c = 0x10000 + ((c - 0xD800) << 10) + (u[i] - 0xDC00u);
                i++;
            } else {
                free(b.p);
                return (uint8_t *)out_status(STATUS_INVALID_UTF16);
            }
        } else if (c >= 0xDC00 && c <= 0xDFFF) {
            free(b.p);
            return (uint8_t *)out_status(STATUS_INVALID_UTF16);
        }
        buf_cp(&b, c);
    }
    return (uint8_t *)out_from_buf(&b);
}

/* ---------------------------------------------------------- propriétés (API) -- */

int32_t nova_rt_unicode_category(int64_t cp) {
    return (int32_t)GET(prop(cp < 0 || cp > 0x10FFFF ? 0x10FFFFu : (uint32_t)cp), GC);
}

int32_t nova_rt_unicode_ccc(int64_t cp) {
    return (int32_t)GET(prop(cp < 0 || cp > 0x10FFFF ? 0x10FFFFu : (uint32_t)cp), CCC);
}

/* Masque : 1 Alphabetic, 2 Lowercase, 4 Uppercase, 8 White_Space, 16 Default_Ignorable,
 * 32 Cased, 64 Case_Ignorable, 128 Extended_Pictographic. */
int32_t nova_rt_unicode_flags(int64_t cp) {
    uint64_t w = prop(cp < 0 || cp > 0x10FFFF ? 0x10FFFFu : (uint32_t)cp);
    return (int32_t)(GET(w, ALPHA) | (GET(w, LOWER) << 1) | (GET(w, UPPER) << 2) | (GET(w, SPACE) << 3) |
                     (GET(w, IGNORABLE) << 4) | (GET(w, CASED) << 5) | (GET(w, CASEIGN) << 6) |
                     (GET(w, EXTPICT) << 7));
}

/* Valeur décimale (0..9) d'un chiffre décimal (Nd), ou -1. */
int32_t nova_rt_unicode_digit(int64_t cp) {
    unsigned d = GET(prop(cp < 0 || cp > 0x10FFFF ? 0x10FFFFu : (uint32_t)cp), DIGIT);
    return d <= 9 ? (int32_t)d : -1;
}

int32_t nova_rt_unicode_eaw(int64_t cp) {
    return (int32_t)GET(prop(cp < 0 || cp > 0x10FFFF ? 0x10FFFFu : (uint32_t)cp), EAW);
}

/* ----------------------------------------------------------------- largeur -- */

/* Colonnes d'un point de code : 0 (contrôles, marques, invisibles), 1 ou 2. Les
 * caractères d'East Asian Width « A » valent 2 si `cjk`. */
static int char_width(uint32_t cp, int cjk) {
    if (cp > 0x10FFFFu) {
        return 1;
    }
    uint64_t w = prop(cp);
    unsigned gc = GET(w, GC);
    if (gc == GC_CC || gc == GC_ZL || gc == GC_ZP) {
        return 0;
    }
    if (cp == 0xAD) {
        return 1; /* trait d'union conditionnel : un terminal le montre */
    }
    if (gc == GC_MN || gc == GC_ME || gc == GC_CF) {
        return 0;
    }
    if (GET(w, IGNORABLE) && gc != GC_LO) {
        return 0;
    }
    if ((cp >= 0x1160 && cp <= 0x11FF) || (cp >= 0xD7B0 && cp <= 0xD7FF)) {
        return 0; /* voyelles et finales Hangul : elles s'ajoutent à l'initiale */
    }
    switch (GET(w, EAW)) {
    case 2: /* F */
    case 5: /* W */
        return 2;
    case 1: /* A */
        return cjk ? 2 : 1;
    default:
        return 1;
    }
}

int32_t nova_rt_unicode_char_width(int64_t cp, int32_t cjk) {
    return cp < 0 ? 1 : char_width(cp > 0x10FFFF ? 0x110000u : (uint32_t)cp, cjk != 0);
}

/* ---------------------------------------------------- segmentation en graphèmes -- */

typedef struct {
    int started;
    unsigned prev;  /* classe GCB du précédent */
    unsigned ri;    /* indicateurs régionaux consécutifs avant le courant */
    int ep;         /* 0 rien ; 1 ExtPict Extend* ; 2 ExtPict Extend* ZWJ */
    int incb;       /* 0 rien ; 1 consonne [Extend Linker]* ; 2 … avec un Linker */
} GState;

/* Faut-il couper avant `cp` (UAX #29, GB1–GB13) ? Met à jour l'état. */
static int g_step(GState *g, uint32_t cp) {
    uint64_t w = prop(cp);
    unsigned c = GET(w, GCB), ib = GET(w, INCB), ext = GET(w, EXTPICT);
    int brk;
    if (!g->started) {
        brk = 1;
    } else {
        unsigned p = g->prev;
        if (p == GCB_CR && c == GCB_LF) {
            brk = 0;
        } else if (p == GCB_CONTROL || p == GCB_CR || p == GCB_LF) {
            brk = 1;
        } else if (c == GCB_CONTROL || c == GCB_CR || c == GCB_LF) {
            brk = 1;
        } else if (p == GCB_L && (c == GCB_L || c == GCB_V || c == GCB_LV || c == GCB_LVT)) {
            brk = 0;
        } else if ((p == GCB_LV || p == GCB_V) && (c == GCB_V || c == GCB_T)) {
            brk = 0;
        } else if ((p == GCB_LVT || p == GCB_T) && c == GCB_T) {
            brk = 0;
        } else if (c == GCB_EXTEND || c == GCB_ZWJ || c == GCB_SPACINGMARK) {
            brk = 0;
        } else if (p == GCB_PREPEND) {
            brk = 0;
        } else if (ib == INCB_CONSONANT && g->incb == 2) {
            brk = 0;
        } else if (ext && g->ep == 2) {
            brk = 0;
        } else if (p == GCB_REGIONALINDICATOR && c == GCB_REGIONALINDICATOR && (g->ri & 1u)) {
            brk = 0;
        } else {
            brk = 1;
        }
    }
    g->started = 1;
    g->prev = c;
    g->ri = c == GCB_REGIONALINDICATOR ? g->ri + 1 : 0;
    if (ext) {
        g->ep = 1;
    } else if (g->ep == 1 && c == GCB_EXTEND) {
        /* ExtPict Extend* : on reste dans la séquence */
    } else if (g->ep == 1 && c == GCB_ZWJ) {
        g->ep = 2;
    } else {
        g->ep = 0;
    }
    if (ib == INCB_CONSONANT) {
        g->incb = 1;
    } else if (g->incb != 0 && ib == INCB_LINKER) {
        g->incb = 2;
    } else if (g->incb != 0 && ib == INCB_EXTEND) {
        /* [Extend Linker]* : état inchangé */
    } else {
        g->incb = 0;
    }
    return brk;
}

/* Largeur d'un amas de graphèmes. */
typedef struct {
    int width;  /* maximum des largeurs des points de code */
    int ri;     /* indicateurs régionaux */
    int first_extpict, vs16;
    int any;
} Cluster;

static void cluster_add(Cluster *c, uint32_t cp, int cjk) {
    int w = char_width(cp, cjk);
    if (!c->any) {
        c->first_extpict = GET(prop(cp), EXTPICT) != 0;
        c->any = 1;
    }
    if (w > c->width) {
        c->width = w;
    }
    if (cp > 0x10FFFFu) {
        return;
    }
    if (GET(prop(cp), GCB) == GCB_REGIONALINDICATOR) {
        c->ri++;
    }
    if (cp == 0xFE0F) {
        c->vs16 = 1;
    }
}

static int cluster_width(const Cluster *c) {
    if (c->ri >= 2 || (c->vs16 && c->first_extpict)) {
        return 2;
    }
    return c->width;
}

/* Largeur d'affichage d'un texte : somme des largeurs de ses amas de graphèmes.
 * Une séquence mal formée compte comme U+FFFD (largeur 1). */
int64_t nova_rt_unicode_string_width(const uint8_t *s, int64_t n, int32_t cjk) {
    size_t len = text_len(n), pos = 0;
    int64_t total = 0;
    GState g = {0};
    Cluster c = {0};
    while (s != NULL && pos < len) {
        size_t l;
        int valid;
        uint32_t cp = decode_one(s, len, pos, &l, &valid);
        pos += l;
        if (!valid) {
            cp = BAD_CP;
        }
        if (g_step(&g, cp) && c.any) {
            total += cluster_width(&c);
            memset(&c, 0, sizeof c);
        }
        cluster_add(&c, cp, cjk != 0);
    }
    if (c.any) {
        total += cluster_width(&c);
    }
    return total;
}

/* --------------------------------------------- décodage complet pour segmenter -- */

/* Points de code d'un texte et leurs positions (`offs[i]` = octet de départ du i-ème,
 * `offs[n]` = longueur). Une séquence mal formée devient UN jeton BAD_CP. */
typedef struct {
    V32 cps;
    size_t *offs;
    size_t n;
} Decoded;

static int decode_all(const uint8_t *s, size_t len, Decoded *d) {
    memset(d, 0, sizeof *d);
    size_t count = 0, pos = 0;
    while (s != NULL && pos < len) {
        size_t l;
        int valid;
        decode_one(s, len, pos, &l, &valid);
        pos += l;
        count++;
    }
    if (count > SIZE_MAX / 16) {
        return 0;
    }
    d->cps.p = malloc((count ? count : 1) * sizeof(uint32_t));
    d->offs = malloc((count + 1) * sizeof(size_t));
    if (d->cps.p == NULL || d->offs == NULL) {
        free(d->cps.p);
        free(d->offs);
        memset(d, 0, sizeof *d);
        return 0;
    }
    pos = 0;
    for (size_t i = 0; i < count; i++) {
        size_t l;
        int valid;
        uint32_t cp = decode_one(s, len, pos, &l, &valid);
        d->cps.p[i] = valid ? cp : BAD_CP;
        d->offs[i] = pos;
        pos += l;
    }
    d->offs[count] = pos;
    d->n = count;
    d->cps.len = count;
    return 1;
}

static void decoded_free(Decoded *d) {
    free(d->cps.p);
    free(d->offs);
    memset(d, 0, sizeof *d);
}

/* Tableau d'`int64` des positions (octets) de coupure `0 = b0 < … < n`. */
static UOut *boundaries_out(const Decoded *d, const uint8_t *brk) {
    size_t count = 0;
    for (size_t i = 0; i <= d->n; i++) {
        count += brk[i] != 0;
    }
    int64_t *out = malloc((count ? count : 1) * sizeof *out);
    if (out == NULL) {
        return out_status(STATUS_OOM);
    }
    size_t k = 0;
    for (size_t i = 0; i <= d->n; i++) {
        if (brk[i]) {
            out[k++] = (int64_t)d->offs[i];
        }
    }
    return out_take_buffer((uint8_t *)out, k, 8);
}

/* Coupures de graphèmes : `brk[i]` vaut 1 s'il y a une frontière avant le i-ème point de code ;
 * `brk[0]` et `brk[n]` valent 1. */
static void grapheme_breaks(const uint32_t *cps, size_t n, uint8_t *brk) {
    GState g = {0};
    for (size_t i = 0; i < n; i++) {
        brk[i] = (uint8_t)g_step(&g, cps[i]);
    }
    brk[n] = 1;
}

uint8_t *nova_rt_unicode_graphemes(const uint8_t *s, int64_t n) {
    Decoded d;
    if (!decode_all(s, text_len(n), &d)) {
        return (uint8_t *)out_status(STATUS_OOM);
    }
    uint8_t *brk = malloc(d.n + 1);
    if (brk == NULL) {
        decoded_free(&d);
        return (uint8_t *)out_status(STATUS_OOM);
    }
    grapheme_breaks(d.cps.p, d.n, brk);
    UOut *o = boundaries_out(&d, brk);
    free(brk);
    decoded_free(&d);
    return (uint8_t *)o;
}

/* ------------------------------------------------- segmentation en mots (WB) -- */

#define IS_AHLETTER(c) ((c) == WB_ALETTER || (c) == WB_HEBREWLETTER)
#define IS_MIDNUMLETQ(c) ((c) == WB_MIDNUMLET || (c) == WB_SINGLEQUOTE)
#define IS_NEWLINE(c) ((c) == WB_NEWLINE || (c) == WB_CR || (c) == WB_LF)

/* Coupures de mots (UAX #29, WB1–WB999), même convention que `grapheme_breaks`.
 * Les Extend/Format/ZWJ se rattachent au caractère précédent (WB4) : le texte est
 * d'abord découpé en « unités », puis les règles s'appliquent aux classes des unités. */
static int word_breaks(const uint32_t *cps, size_t n, uint8_t *brk) {
    memset(brk, 0, n + 1);
    if (n == 0) {
        brk[0] = 1;
        return 1;
    }
    size_t *start = malloc((n + 1) * sizeof *start);
    uint8_t *cls = malloc(n + 1);
    if (start == NULL || cls == NULL) {
        free(start);
        free(cls);
        return 0;
    }
    size_t units = 0, i = 0;
    while (i < n) {
        unsigned base = GET(prop(cps[i]), WB);
        start[units] = i;
        cls[units] = (uint8_t)base;
        units++;
        i++;
        if (!IS_NEWLINE(base)) {
            while (i < n) {
                unsigned c = GET(prop(cps[i]), WB);
                if (c != WB_EXTEND && c != WB_FORMAT && c != WB_ZWJ) {
                    break;
                }
                i++;
            }
        }
    }
    start[units] = n;
    brk[0] = 1;
    brk[n] = 1;
    unsigned ri_run = 0;
    for (size_t u = 0; u + 1 < units; u++) {
        unsigned a = cls[u], b = cls[u + 1];
        unsigned pp = u > 0 ? cls[u - 1] : 255, nn = u + 2 < units ? cls[u + 2] : 255;
        size_t vstart = start[u + 1];
        size_t ulast = start[u + 1] - 1;
        uint32_t last_cp = cps[ulast];
        int no_break = 0;
        ri_run = a == WB_REGIONALINDICATOR ? ri_run + 1 : 0;
        if (a == WB_CR && b == WB_LF) {
            no_break = 1;
        } else if (IS_NEWLINE(a) || IS_NEWLINE(b)) {
            no_break = 0;
        } else if (GET(prop(last_cp), WB) == WB_ZWJ && GET(prop(cps[vstart]), EXTPICT)) {
            no_break = 1;
        } else if (a == WB_WSEGSPACE && b == WB_WSEGSPACE && ulast == start[u]) {
            no_break = 1;
        } else if (IS_AHLETTER(a) && IS_AHLETTER(b)) {
            no_break = 1;
        } else if (IS_AHLETTER(a) && (b == WB_MIDLETTER || IS_MIDNUMLETQ(b)) && IS_AHLETTER(nn)) {
            no_break = 1;
        } else if (IS_AHLETTER(pp) && (a == WB_MIDLETTER || IS_MIDNUMLETQ(a)) && IS_AHLETTER(b)) {
            no_break = 1;
        } else if (a == WB_HEBREWLETTER && b == WB_SINGLEQUOTE) {
            no_break = 1;
        } else if (a == WB_HEBREWLETTER && b == WB_DOUBLEQUOTE && nn == WB_HEBREWLETTER) {
            no_break = 1;
        } else if (pp == WB_HEBREWLETTER && a == WB_DOUBLEQUOTE && b == WB_HEBREWLETTER) {
            no_break = 1;
        } else if (a == WB_NUMERIC && b == WB_NUMERIC) {
            no_break = 1;
        } else if (IS_AHLETTER(a) && b == WB_NUMERIC) {
            no_break = 1;
        } else if (a == WB_NUMERIC && IS_AHLETTER(b)) {
            no_break = 1;
        } else if (pp == WB_NUMERIC && (a == WB_MIDNUM || IS_MIDNUMLETQ(a)) && b == WB_NUMERIC) {
            no_break = 1;
        } else if (a == WB_NUMERIC && (b == WB_MIDNUM || IS_MIDNUMLETQ(b)) && nn == WB_NUMERIC) {
            no_break = 1;
        } else if (a == WB_KATAKANA && b == WB_KATAKANA) {
            no_break = 1;
        } else if ((IS_AHLETTER(a) || a == WB_NUMERIC || a == WB_KATAKANA || a == WB_EXTENDNUMLET) &&
                   b == WB_EXTENDNUMLET) {
            no_break = 1;
        } else if (a == WB_EXTENDNUMLET && (IS_AHLETTER(b) || b == WB_NUMERIC || b == WB_KATAKANA)) {
            no_break = 1;
        } else if (a == WB_REGIONALINDICATOR && b == WB_REGIONALINDICATOR && (ri_run & 1u)) {
            no_break = 1;
        }
        brk[vstart] = no_break ? 0 : 1;
    }
    free(start);
    free(cls);
    return 1;
}

/* Sans `only_words` : positions des frontières (comme les graphèmes). Avec : couples
 * (début, fin) des seuls segments qui contiennent un caractère alphabétique ou numérique. */
uint8_t *nova_rt_unicode_words(const uint8_t *s, int64_t n, int32_t only_words) {
    Decoded d;
    if (!decode_all(s, text_len(n), &d)) {
        return (uint8_t *)out_status(STATUS_OOM);
    }
    uint8_t *brk = malloc(d.n + 1);
    if (brk == NULL || !word_breaks(d.cps.p, d.n, brk)) {
        free(brk);
        decoded_free(&d);
        return (uint8_t *)out_status(STATUS_OOM);
    }
    UOut *o;
    if (!only_words) {
        o = boundaries_out(&d, brk);
    } else {
        int64_t *pairs = malloc((d.n * 2 + 2) * sizeof *pairs); /* au plus un mot par point de code */
        if (pairs == NULL) {
            o = out_status(STATUS_OOM);
        } else {
            size_t k = 0, seg = 0;
            int wordlike = 0;
            for (size_t i = 0; i < d.n; i++) {
                if (brk[i]) {
                    seg = i;
                    wordlike = 0;
                }
                uint64_t w = prop(d.cps.p[i]);
                unsigned gc = GET(w, GC);
                if (GET(w, ALPHA) || (gc >= GC_ND && gc <= GC_NO)) {
                    wordlike = 1;
                }
                if (brk[i + 1] && wordlike) {
                    pairs[k++] = (int64_t)d.offs[seg];
                    pairs[k++] = (int64_t)d.offs[i + 1];
                }
            }
            o = out_take_buffer((uint8_t *)pairs, k, 8);
        }
    }
    free(brk);
    decoded_free(&d);
    return (uint8_t *)o;
}

/* ------------------------------------------------------------------ casse -- */

enum { CASE_LOWER = 0, CASE_UPPER = 1, CASE_TITLE = 2, CASE_FOLD = 3 };

static inline int is_cased(uint32_t c) {
    return GET(prop(c), CASED) != 0;
}

static inline int is_case_ignorable(uint32_t c) {
    return GET(prop(c), CASEIGN) != 0;
}

/* Sigma final (Unicode, table 3-17) : précédé d'une lettre « cased » (à des
 * Case_Ignorable près) et non suivi d'une lettre « cased ». */
static int final_sigma(const uint32_t *c, size_t n, size_t i) {
    int before = 0;
    for (size_t j = i; j > 0;) {
        j--;
        if (is_case_ignorable(c[j])) {
            continue;
        }
        before = is_cased(c[j]);
        break;
    }
    if (!before) {
        return 0;
    }
    for (size_t j = i + 1; j < n; j++) {
        if (is_case_ignorable(c[j])) {
            continue;
        }
        return !is_cased(c[j]);
    }
    return 1;
}

/* Turc, After_I : précédé d'un « I » sans caractère de classe 0 ou 230 entre eux. */
static int after_capital_i(const uint32_t *c, size_t i) {
    for (size_t j = i; j > 0;) {
        j--;
        if (c[j] == 0x49) {
            return 1;
        }
        unsigned cc = ccc_of(c[j]);
        if (cc == 0 || cc == 230) {
            return 0;
        }
    }
    return 0;
}

/* Turc, Before_Dot : suivi d'un U+0307 sans caractère de classe 0 ou 230 entre eux. */
static int before_dot_above(const uint32_t *c, size_t n, size_t i) {
    for (size_t j = i + 1; j < n; j++) {
        if (c[j] == 0x307) {
            return 1;
        }
        unsigned cc = ccc_of(c[j]);
        if (cc == 0 || cc == 230) {
            return 0;
        }
    }
    return 0;
}

/* Applique la correspondance de casse de `cp` (sans contexte). */
static void map_plain(Buf *b, uint32_t cp, int mode) {
    const CaseRec *r = case_rec(cp);
    if (r->special) {
        const SpecialCase *sp = find_special(cp);
        if (sp != NULL) {
            const uint32_t *seq = NULL;
            unsigned count = 0;
            switch (mode) {
            case CASE_LOWER: seq = sp->lower; count = sp->n_lower; break;
            case CASE_UPPER: seq = sp->upper; count = sp->n_upper; break;
            case CASE_TITLE: seq = sp->title; count = sp->n_title; break;
            default: seq = sp->fold; count = sp->n_fold; break;
            }
            if (count > 0) {
                for (unsigned i = 0; i < count; i++) {
                    buf_cp(b, seq[i]);
                }
                return;
            }
        }
    }
    int32_t d = mode == CASE_LOWER ? r->lower : mode == CASE_UPPER ? r->upper : mode == CASE_TITLE ? r->title : r->fold;
    buf_cp(b, (uint32_t)((int32_t)cp + d));
}

/* Minuscule d'un point de code dans son contexte (sigma final, turc). */
static void map_lower_ctx(Buf *b, const uint32_t *c, size_t n, size_t i, int turkic) {
    uint32_t cp = c[i];
    if (turkic) {
        if (cp == 0x130) {
            buf_cp(b, 0x69);
            return;
        }
        if (cp == 0x49) {
            buf_cp(b, before_dot_above(c, n, i) ? 0x69 : 0x131);
            return;
        }
        if (cp == 0x307 && after_capital_i(c, i)) {
            return; /* le point est absorbé par le « i » */
        }
    }
    if (cp == 0x3A3) {
        buf_cp(b, final_sigma(c, n, i) ? 0x3C2 : 0x3C3);
        return;
    }
    map_plain(b, cp, CASE_LOWER);
}

static void map_raw(Buf *b, const uint8_t *s, const Decoded *d, size_t i) {
    buf_bytes(b, s + d->offs[i], d->offs[i + 1] - d->offs[i]);
}

/* Casse d'un texte. `mode` : CASE_*, `locale` : 0 neutre, 1 turc/azéri. Les séquences
 * mal formées sont recopiées telles quelles. */
uint8_t *nova_rt_unicode_case_map(const uint8_t *s, int64_t n, int32_t mode, int32_t locale) {
    size_t len = text_len(n);
    Buf b = {0};
    if (s == NULL) {
        len = 0;
    }
    /* chemin rapide : texte ASCII, casse neutre ou sans lettre turque */
    int ascii = 1;
    for (size_t i = 0; i < len; i++) {
        if (s[i] >= 0x80) {
            ascii = 0;
            break;
        }
    }
    if (ascii && !locale && mode != CASE_TITLE) {
        if (buf_need(&b, len)) {
            for (size_t i = 0; i < len; i++) {
                uint8_t ch = s[i];
                if (mode == CASE_UPPER) {
                    ch = (ch >= 'a' && ch <= 'z') ? (uint8_t)(ch - 32) : ch;
                } else {
                    ch = (ch >= 'A' && ch <= 'Z') ? (uint8_t)(ch + 32) : ch;
                }
                b.p[b.len++] = ch;
            }
        }
        return (uint8_t *)out_from_buf(&b);
    }
    Decoded d;
    if (!decode_all(s, len, &d)) {
        return (uint8_t *)out_status(STATUS_OOM);
    }
    const uint32_t *c = d.cps.p;
    int turkic = locale == 1;
    uint8_t *wbrk = NULL;
    if (mode == CASE_TITLE) {
        wbrk = malloc(d.n + 1);
        if (wbrk == NULL || !word_breaks(c, d.n, wbrk)) {
            free(wbrk);
            decoded_free(&d);
            return (uint8_t *)out_status(STATUS_OOM);
        }
    }
    int seen_cased = 0; /* titre : une lettre « cased » a-t-elle déjà ouvert le mot ? */
    for (size_t i = 0; i < d.n; i++) {
        uint32_t cp = c[i];
        if (cp >= BAD_CP) {
            map_raw(&b, s, &d, i);
            continue;
        }
        switch (mode) {
        case CASE_LOWER:
            map_lower_ctx(&b, c, d.n, i, turkic);
            break;
        case CASE_UPPER:
            if (turkic && cp == 0x69) {
                buf_cp(&b, 0x130);
            } else {
                map_plain(&b, cp, CASE_UPPER);
            }
            break;
        case CASE_TITLE:
            if (wbrk[i]) {
                seen_cased = 0;
            }
            if (!seen_cased) {
                if (is_cased(cp)) {
                    seen_cased = 1;
                    if (turkic && cp == 0x69) {
                        buf_cp(&b, 0x130);
                    } else {
                        map_plain(&b, cp, CASE_TITLE);
                    }
                } else {
                    buf_cp(&b, cp);
                }
            } else {
                map_lower_ctx(&b, c, d.n, i, turkic);
            }
            break;
        default:
            if (turkic && cp == 0x49) {
                buf_cp(&b, 0x131);
            } else if (turkic && cp == 0x130) {
                buf_cp(&b, 0x69);
            } else {
                map_plain(&b, cp, CASE_FOLD);
            }
            break;
        }
    }
    free(wbrk);
    decoded_free(&d);
    return (uint8_t *)out_from_buf(&b);
}

/* Correspondance simple (un point de code) : `mode` CASE_*. */
int64_t nova_rt_unicode_simple_case(int64_t cp, int32_t mode) {
    if (cp < 0 || cp > 0x10FFFF) {
        return cp;
    }
    const CaseRec *r = case_rec((uint32_t)cp);
    int32_t d = mode == CASE_LOWER ? r->lower : mode == CASE_UPPER ? r->upper : mode == CASE_TITLE ? r->title : r->fold;
    return cp + d;
}

/* Flux de points de code repliés (casefold complet) ; un octet mal formé donne le
 * jeton BAD_CP + octet, de sorte que des textes mal formés ne sont égaux que s'ils
 * le sont octet pour octet. */
typedef struct {
    const uint8_t *s;
    size_t n, pos;
    uint32_t buf[3];
    unsigned bn, bi;
} FoldIter;

static int64_t fold_next(FoldIter *it) {
    if (it->bi < it->bn) {
        return it->buf[it->bi++];
    }
    if (it->pos >= it->n) {
        return -1;
    }
    uint8_t b = it->s[it->pos];
    if (b < 0x80) {
        it->pos++;
        return (b >= 'A' && b <= 'Z') ? b + 32 : b;
    }
    size_t l;
    int valid;
    uint32_t cp = decode_one(it->s, it->n, it->pos, &l, &valid);
    if (!valid) {
        it->pos++;
        return (int64_t)BAD_CP + b;
    }
    it->pos += l;
    const CaseRec *r = case_rec(cp);
    if (r->special) {
        const SpecialCase *sp = find_special(cp);
        if (sp != NULL && sp->n_fold > 0) {
            it->bn = sp->n_fold;
            it->bi = 1;
            for (unsigned i = 0; i < sp->n_fold; i++) {
                it->buf[i] = sp->fold[i];
            }
            return it->buf[0];
        }
    }
    return (int64_t)((int32_t)cp + r->fold);
}

/* -1, 0 ou 1 : ordre des textes repliés, point de code par point de code. */
int32_t nova_rt_unicode_compare_ci(const uint8_t *a, int64_t na, const uint8_t *b, int64_t nb) {
    FoldIter x = {a, a == NULL ? 0 : text_len(na), 0, {0, 0, 0}, 0, 0};
    FoldIter y = {b, b == NULL ? 0 : text_len(nb), 0, {0, 0, 0}, 0, 0};
    for (;;) {
        int64_t u = fold_next(&x), v = fold_next(&y);
        if (u != v) {
            return u < v ? -1 : 1;
        }
        if (u < 0) {
            return 0;
        }
    }
}

/* ---------------------------------------------------------- normalisation -- */

#define FORM_NFC 0
#define FORM_NFD 1
#define FORM_NFKC 2
#define FORM_NFKD 3

#define S_BASE 0xAC00u
#define L_BASE 0x1100u
#define V_BASE 0x1161u
#define T_BASE 0x11A7u
#define L_COUNT 19u
#define V_COUNT 21u
#define T_COUNT 28u
#define N_COUNT (V_COUNT * T_COUNT)
#define S_COUNT (L_COUNT * N_COUNT)

/* Ajoute la décomposition complète de `cp` (canonique, ou de compatibilité). */
static void append_decomposition(V32 *out, uint32_t cp, int compat) {
    if (cp >= S_BASE && cp < S_BASE + S_COUNT) {
        uint32_t s = cp - S_BASE;
        v32_push(out, L_BASE + s / N_COUNT);
        v32_push(out, V_BASE + (s % N_COUNT) / T_COUNT);
        if (s % T_COUNT != 0) {
            v32_push(out, T_BASE + s % T_COUNT);
        }
        return;
    }
    const DecompRec *r = decomp_rec(cp);
    unsigned off = compat ? r->compat_off : r->canon_off;
    unsigned count = compat ? r->compat_len : r->canon_len;
    if (count == 0) {
        v32_push(out, cp);
        return;
    }
    if (v32_need(out, count)) {
        memcpy(out->p + out->len, DECOMP_POOL + off, count * sizeof(uint32_t));
        out->len += count;
    }
}

/* Ordre canonique : tri stable par classe de combinaison de chaque suite de marques.
 * Rend 0 si la mémoire manque. */
static int canonical_order(V32 *v) {
    uint32_t *tmp = NULL;
    uint8_t *cc = NULL;
    size_t tmp_cap = 0;
    size_t n = v->len, i = 0;
    while (i < n) {
        if (ccc_of(v->p[i]) == 0) {
            i++;
            continue;
        }
        size_t j = i + 1;
        while (j < n && ccc_of(v->p[j]) != 0) {
            j++;
        }
        size_t run = j - i;
        if (run <= 32) {
            for (size_t k = i + 1; k < j; k++) {
                uint32_t x = v->p[k];
                unsigned cx = ccc_of(x);
                size_t m = k;
                while (m > i && ccc_of(v->p[m - 1]) > cx) {
                    v->p[m] = v->p[m - 1];
                    m--;
                }
                v->p[m] = x;
            }
        } else {
            /* tri par comptage (stable) : linéaire même sur une entrée hostile */
            if (run > tmp_cap) {
                free(tmp);
                free(cc);
                tmp = malloc(run * sizeof *tmp);
                cc = malloc(run);
                tmp_cap = run;
                if (tmp == NULL || cc == NULL) {
                    free(tmp);
                    free(cc);
                    return 0;
                }
            }
            size_t count[257];
            memset(count, 0, sizeof count);
            for (size_t k = 0; k < run; k++) {
                cc[k] = (uint8_t)ccc_of(v->p[i + k]);
                count[cc[k] + 1]++;
            }
            for (size_t k = 1; k < 257; k++) {
                count[k] += count[k - 1];
            }
            for (size_t k = 0; k < run; k++) {
                tmp[count[cc[k]]++] = v->p[i + k];
            }
            memcpy(v->p + i, tmp, run * sizeof *tmp);
        }
        i = j;
    }
    free(tmp);
    free(cc);
    return 1;
}

/* Composition canonique primaire de (a, b), ou 0xFFFFFFFF. */
static uint32_t compose_pair(uint32_t a, uint32_t b) {
    if (a >= L_BASE && a < L_BASE + L_COUNT && b >= V_BASE && b < V_BASE + V_COUNT) {
        return S_BASE + ((a - L_BASE) * V_COUNT + (b - V_BASE)) * T_COUNT;
    }
    if (a >= S_BASE && a < S_BASE + S_COUNT && (a - S_BASE) % T_COUNT == 0 && b > T_BASE && b < T_BASE + T_COUNT) {
        return a + (b - T_BASE);
    }
    if (GET(prop(b), NFC_QC) != 1) {
        return 0xFFFFFFFFu; /* seuls les « Maybe » peuvent suivre dans une paire */
    }
    size_t lo = 0, hi = sizeof COMPOSE / sizeof COMPOSE[0];
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        const ComposePair *p = &COMPOSE[mid];
        if (p->first < a || (p->first == a && p->second < b)) {
            lo = mid + 1;
        } else if (p->first == a && p->second == b) {
            return p->composite;
        } else {
            hi = mid;
        }
    }
    return 0xFFFFFFFFu;
}

/* Composition en place d'une suite décomposée et ordonnée. */
static void compose_all(V32 *v) {
    size_t n = v->len;
    if (n == 0) {
        return;
    }
    size_t starter = 0, w = 1;
    uint32_t starter_ch = v->p[0];
    unsigned last = ccc_of(starter_ch);
    if (last != 0) {
        last = 256;
    }
    for (size_t r = 1; r < n; r++) {
        uint32_t ch = v->p[r];
        unsigned cc = ccc_of(ch);
        uint32_t comp = 0xFFFFFFFFu;
        if (last == 0 || last < cc) {
            comp = compose_pair(starter_ch, ch);
        }
        if (comp != 0xFFFFFFFFu) {
            v->p[starter] = comp;
            starter_ch = comp;
        } else {
            if (cc == 0) {
                starter = w;
                starter_ch = ch;
            }
            last = cc;
            v->p[w++] = ch;
        }
    }
    v->len = w;
}

/* Normalise `s` vers `v` (points de code). Statut : OK, INVALID_UTF8 ou OOM. */
static int normalize_cps(const uint8_t *s, size_t len, int form, V32 *v) {
    int compat = form == FORM_NFKC || form == FORM_NFKD;
    size_t pos = 0;
    while (s != NULL && pos < len) {
        uint8_t b = s[pos];
        if (b < 0x80) {
            v32_push(v, b);
            pos++;
            continue;
        }
        size_t l;
        int valid;
        uint32_t cp = decode_one(s, len, pos, &l, &valid);
        if (!valid) {
            return STATUS_INVALID_UTF8;
        }
        pos += l;
        append_decomposition(v, cp, compat);
    }
    if (v->oom) {
        return STATUS_OOM;
    }
    if (!canonical_order(v)) {
        return STATUS_OOM;
    }
    if (form == FORM_NFC || form == FORM_NFKC) {
        compose_all(v);
    }
    return v->oom ? STATUS_OOM : STATUS_OK;
}

static int normalize_buf(const uint8_t *s, size_t len, int form, Buf *out) {
    V32 v = {0};
    int status = normalize_cps(s, len, form, &v);
    if (status == STATUS_OK) {
        if (buf_need(out, v.len)) {
            for (size_t i = 0; i < v.len; i++) {
                buf_cp(out, v.p[i]);
            }
        }
        if (out->oom) {
            status = STATUS_OOM;
        }
    }
    free(v.p);
    return status;
}

uint8_t *nova_rt_unicode_normalize(const uint8_t *s, int64_t n, int32_t form) {
    size_t len = s == NULL ? 0 : text_len(n);
    Buf out = {0};
    int status = normalize_buf(s, len, form, &out);
    if (status != STATUS_OK) {
        free(out.p);
        return (uint8_t *)out_status(status);
    }
    return (uint8_t *)out_from_buf(&out);
}

/* 1 normalisé, 0 non, -1 UTF-8 mal formé, -2 mémoire. Contrôle rapide d'abord
 * (propriétés *_QC et ordre canonique), puis comparaison avec la forme calculée
 * quand le contrôle répond « peut-être ». */
int32_t nova_rt_unicode_is_normalized(const uint8_t *s, int64_t n, int32_t form) {
    size_t len = s == NULL ? 0 : text_len(n), pos = 0;
    unsigned last_ccc = 0;
    int maybe = 0;
    while (pos < len) {
        if (s[pos] < 0x80) {
            last_ccc = 0;
            pos++;
            continue;
        }
        size_t l;
        int valid;
        uint32_t cp = decode_one(s, len, pos, &l, &valid);
        if (!valid) {
            return -1;
        }
        pos += l;
        uint64_t w = prop(cp);
        unsigned cc = GET(w, CCC);
        if (cc != 0 && last_ccc > cc) {
            return 0;
        }
        last_ccc = cc;
        unsigned qc = form == FORM_NFC ? GET(w, NFC_QC)
                      : form == FORM_NFD ? GET(w, NFD_QC)
                      : form == FORM_NFKC ? GET(w, NFKC_QC)
                                          : GET(w, NFKD_QC);
        if (qc == 2) {
            return 0;
        }
        if (qc == 1) {
            maybe = 1;
        }
    }
    if (!maybe) {
        return 1;
    }
    Buf out = {0};
    int status = normalize_buf(s, len, form, &out);
    int32_t result;
    if (status != STATUS_OK) {
        result = status == STATUS_INVALID_UTF8 ? -1 : -2;
    } else {
        result = out.len == len && (len == 0 || memcmp(out.p, s, len) == 0);
    }
    free(out.p);
    return result;
}

/* 1 si les deux textes ont la même forme `form` ; 0 sinon ; -1 mal formé ; -2 mémoire. */
int32_t nova_rt_unicode_eq_normalized(const uint8_t *a, int64_t na, const uint8_t *b, int64_t nb, int32_t form) {
    size_t la = a == NULL ? 0 : text_len(na), lb = b == NULL ? 0 : text_len(nb);
    if (la == lb && (la == 0 || memcmp(a, b, la) == 0)) {
        return valid_prefix(a, la) == la ? 1 : -1;
    }
    Buf x = {0}, y = {0};
    int sx = normalize_buf(a, la, form, &x);
    int sy = sx == STATUS_OK ? normalize_buf(b, lb, form, &y) : sx;
    int32_t result;
    if (sx != STATUS_OK || sy != STATUS_OK) {
        int bad = sx != STATUS_OK ? sx : sy;
        result = bad == STATUS_INVALID_UTF8 ? -1 : -2;
    } else {
        result = x.len == y.len && (x.len == 0 || memcmp(x.p, y.p, x.len) == 0);
    }
    free(x.p);
    free(y.p);
    return result;
}
