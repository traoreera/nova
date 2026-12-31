/* `std::sqlite` : colle C du connecteur SQLite. Unité C compagnon
 * (nova.md §23.20) : compilée et liée par `nova build` dès que le module est
 * chargé ; déclarée côté NOVA par les `@extern("C")` du `mod.nx` voisin.
 * Ne fait que ce que NOVA ne sait pas écrire : le pointeur nul, `NULL` comme
 * destructeur de liaison (`SQLITE_TRANSIENT`), les longueurs en `int`. */

#include <sqlite3.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

/* NOVA n'a pas de littéral pour le pointeur nul. */
void *nova_rt_sqlite_null(void) {
    return NULL;
}

/* Les fonctions qui reçoivent un texte rendent NOVA_SQLITE_NUL (-1, hors des
 * codes de SQLite) quand il contient un NUL : il serait tronqué en silence. */
#define NOVA_SQLITE_NUL (-1)

/* Ouvre `path` (terminé par NUL, `len` octets avant le NUL). Rend toujours une
 * base dans `*db` quand SQLite en a alloué une, même en cas d'erreur : à fermer. */
int32_t nova_rt_sqlite_open(const char *path, int64_t len, sqlite3 **db, int32_t flags) {
    *db = NULL;
    if (strlen(path) != (size_t)len) {
        return NOVA_SQLITE_NUL;
    }
    return sqlite3_open_v2(path, db, flags, NULL);
}

/* Exécute le texte `sql` (terminé par NUL, `len` octets avant le NUL). */
int32_t nova_rt_sqlite_exec(sqlite3 *db, const char *sql, int64_t len) {
    if (strlen(sql) != (size_t)len) {
        return NOVA_SQLITE_NUL;
    }
    return sqlite3_exec(db, sql, NULL, NULL, NULL);
}

/* Compile exactement une instruction. Rend SQLITE_MISUSE si le texte est vide
 * ou contient une seconde instruction (des espaces ou des commentaires après
 * le `;` ne comptent pas), NOVA_SQLITE_NUL s'il contient un NUL. */
int32_t nova_rt_sqlite_prepare(sqlite3 *db, const char *sql, int64_t len, sqlite3_stmt **out) {
    const char *tail = NULL;
    *out = NULL;
    if (len < 0 || len > INT32_MAX) {
        return SQLITE_TOOBIG;
    }
    if (len > 0 && memchr(sql, 0, (size_t)len) != NULL) {
        return NOVA_SQLITE_NUL;
    }
    int rc = sqlite3_prepare_v2(db, sql, (int)len, out, &tail);
    if (rc != SQLITE_OK) {
        return rc;
    }
    if (*out == NULL) {
        return SQLITE_MISUSE;
    }
    if (tail != NULL && tail < sql + len) {
        sqlite3_stmt *extra = NULL;
        rc = sqlite3_prepare_v2(db, tail, (int)(sql + len - tail), &extra, NULL);
        sqlite3_finalize(extra);
        if (rc != SQLITE_OK || extra != NULL) {
            sqlite3_finalize(*out);
            *out = NULL;
            return SQLITE_MISUSE;
        }
    }
    return SQLITE_OK;
}

/* SQLITE_TRANSIENT (SQLite copie la valeur) n'est pas exprimable en NOVA. Un
 * pointeur nul lierait NULL : une valeur vide doit rester vide. */
int32_t nova_rt_sqlite_bind_text(sqlite3_stmt *stmt, int32_t index, const char *text, int64_t len) {
    return sqlite3_bind_text64(stmt, index, len > 0 ? text : "", (sqlite3_uint64)len, SQLITE_TRANSIENT, SQLITE_UTF8);
}

int32_t nova_rt_sqlite_bind_blob(sqlite3_stmt *stmt, int32_t index, const void *data, int64_t len) {
    if (len <= 0) {
        return sqlite3_bind_zeroblob(stmt, index, 0);
    }
    return sqlite3_bind_blob64(stmt, index, data, (sqlite3_uint64)len, SQLITE_TRANSIENT);
}

/* Octets de la colonne (à appeler après `sqlite3_column_text`/`blob`). */
int64_t nova_rt_sqlite_column_size(sqlite3_stmt *stmt, int32_t index) {
    return (int64_t)sqlite3_column_bytes(stmt, index);
}

/* Copie en bloc des octets d'un blob dans un tampon NOVA. */
void nova_rt_sqlite_copy(void *dst, const void *src, int64_t len) {
    if (len > 0) {
        memcpy(dst, src, (size_t)len);
    }
}
