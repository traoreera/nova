/* `std::postgres` : colle C du connecteur PostgreSQL (libpq). Unité C
 * compagnon (nova.md §23.20), déclarée côté NOVA par les `@extern("C")` du
 * `mod.nx` voisin. Les appels directs à libpq sont déclarés dans `sys.nx` ;
 * ce fichier ne fait que ce que NOVA ne sait pas écrire : le pointeur nul, les
 * tableaux de `char *` (paramètres d'une requête, couples clé/valeur de
 * connexion), et la sortie d'un état COPY. */

#include <libpq-fe.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* NOVA n'a pas de littéral pour le pointeur nul. */
void *nova_rt_pg_null(void) {
    return NULL;
}

/* ------------------------------------------------------------------------
 * Liste de textes : paramètres de requête ou couples clé/valeur. Chaque texte
 * est copié ; une valeur peut être NULL (paramètre SQL NULL). `values` garde
 * toujours une case nulle après le dernier élément (tableau terminé par NULL,
 * comme `PQconnectdbParams` l'exige). Un texte contenant un octet NUL serait
 * tronqué par libpq : la liste le retient dans `bad` et la requête n'est pas
 * envoyée.
 * ------------------------------------------------------------------------ */

typedef struct {
    char **values;
    int64_t count;
    int64_t cap;
    int32_t bad;
} PgArgs;

void *nova_rt_pg_args_new(void) {
    PgArgs *args = calloc(1, sizeof(PgArgs));
    if (args == NULL) {
        abort();
    }
    args->cap = 8;
    args->values = calloc((size_t)args->cap + 1, sizeof(char *));
    if (args->values == NULL) {
        abort();
    }
    return args;
}

void nova_rt_pg_args_free(void *handle) {
    PgArgs *args = handle;
    if (args == NULL) {
        return;
    }
    for (int64_t i = 0; i < args->count; i++) {
        free(args->values[i]);
    }
    free(args->values);
    free(args);
}

/* Ajoute une copie de `text` (`len` octets). */
void nova_rt_pg_args_push(void *handle, const char *text, int64_t len, int32_t is_null) {
    PgArgs *args = handle;
    if (args->count == args->cap) {
        int64_t cap = args->cap * 2;
        char **grown = realloc(args->values, ((size_t)cap + 1) * sizeof(char *));
        if (grown == NULL) {
            abort();
        }
        args->values = grown;
        args->cap = cap;
    }
    char *copy = NULL;
    if (!is_null) {
        if (len < 0 || (len > 0 && memchr(text, 0, (size_t)len) != NULL)) {
            args->bad = 1;
            len = 0;
        }
        copy = malloc((size_t)len + 1);
        if (copy == NULL) {
            abort();
        }
        if (len > 0) {
            memcpy(copy, text, (size_t)len);
        }
        copy[len] = '\0';
    }
    args->values[args->count] = copy;
    args->count++;
    args->values[args->count] = NULL;
}

int64_t nova_rt_pg_args_count(void *handle) {
    return ((PgArgs *)handle)->count;
}

/* 1 si un texte contenait un NUL. */
int32_t nova_rt_pg_args_bad(void *handle) {
    return ((PgArgs *)handle)->bad;
}

/* ------------------------------------------------------------------------
 * Connexion et exécution.
 * ------------------------------------------------------------------------ */

/* Les NOTICE du serveur (« la table n'existe pas, ignorée ») ne sont pas des
 * erreurs : on ne les écrit pas sur stderr. */
static void ignore_notice(void *arg, const PGresult *result) {
    (void)arg;
    (void)result;
}

/* Un octet NUL dans `text` (de `len` octets, terminé par NUL) ? */
int32_t nova_rt_pg_has_nul(const char *text, int64_t len) {
    return strlen(text) != (size_t)len;
}

/* Ouvre une connexion (conninfo ou URL). Rend toujours un objet (même en cas
 * d'échec : lire `PQstatus`), à fermer par `PQfinish`. Le texte client est
 * UTF-8 quoi que dise l'environnement. */
void *nova_rt_pg_connect(const char *conninfo) {
    PGconn *conn = PQconnectdb(conninfo);
    if (conn != NULL && PQstatus(conn) == CONNECTION_OK) {
        PQsetNoticeReceiver(conn, ignore_notice, NULL);
        PQsetClientEncoding(conn, "UTF8");
    }
    return conn;
}

/* Même chose, avec des couples clé/valeur (aucune citation à faire : une
 * valeur ne peut pas ajouter d'autres options). */
void *nova_rt_pg_connect_params(void *keys, void *values) {
    PGconn *conn = PQconnectdbParams((const char *const *)((PgArgs *)keys)->values,
                                     (const char *const *)((PgArgs *)values)->values, 0);
    if (conn != NULL && PQstatus(conn) == CONNECTION_OK) {
        PQsetNoticeReceiver(conn, ignore_notice, NULL);
        PQsetClientEncoding(conn, "UTF8");
    }
    return conn;
}

/* Exécute `sql` avec des paramètres textes ; les types sont déduits par le
 * serveur, le résultat est en texte. */
void *nova_rt_pg_exec_params(void *conn, const char *sql, void *handle) {
    PgArgs *args = handle;
    return PQexecParams(conn, sql, (int)args->count, NULL, (const char *const *)args->values,
                        NULL, NULL, 0);
}

/* Si `result` ouvre un transfert COPY, le termine pour que la connexion soit
 * de nouveau utilisable (NOVA n'offre pas COPY). Rend 1 dans ce cas. */
int32_t nova_rt_pg_end_copy(void *conn, void *result) {
    ExecStatusType status = PQresultStatus(result);
    if (status == PGRES_COPY_IN) {
        PQputCopyEnd(conn, "COPY non pris en charge par std::postgres");
    } else if (status == PGRES_COPY_OUT) {
        char *row = NULL;
        while (PQgetCopyData(conn, &row, 0) > 0) {
            PQfreemem(row);
        }
    } else {
        return 0;
    }
    PQclear(result);
    PGresult *rest;
    while ((rest = PQgetResult(conn)) != NULL) {
        PQclear(rest);
    }
    return 1;
}
