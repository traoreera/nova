/* `std::mysql` : colle C du connecteur MySQL/MariaDB (libmariadb, API
 * `mysql_*` et `mysql_stmt_*`). Unité C compagnon (nova.md §23.20), déclarée
 * côté NOVA par les `@extern("C")` du `mod.nx` voisin. Toute la manipulation
 * des `MYSQL_BIND` (structures dont la disposition dépend de la version) est
 * ici ; NOVA ne voit que des pointeurs opaques :
 *   - MyConn    : une connexion (le `MYSQL *` et l'état « connecté ») ;
 *   - MyParams  : les valeurs liées à une requête, avec leur type ;
 *   - MyResult  : le résultat complet d'une requête (ou son erreur), lu en
 *                 entier à l'exécution : les cellules sont des copies. */

#if __has_include(<mysql/mysql.h>)
#include <mysql/mysql.h>
#elif __has_include(<mariadb/mysql.h>)
#include <mariadb/mysql.h>
#else
#include <mysql.h>
#endif
#include <math.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* `my_bool` (MariaDB Connector/C, MySQL < 8) ou `bool` (MySQL >= 8). */
#ifndef MARIADB_PACKAGE_VERSION
#include <stdbool.h>
#define my_bool bool
#endif

static void *checked(void *pointer) {
    if (pointer == NULL) {
        abort();
    }
    return pointer;
}

static char *copy_text(const char *text) {
    size_t len = strlen(text);
    char *copy = checked(malloc(len + 1));
    memcpy(copy, text, len + 1);
    return copy;
}

/* NOVA n'a pas de littéral pour le pointeur nul. */
void *nova_rt_my_null(void) {
    return NULL;
}

/* ------------------------------------------------------------------------
 * Connexion.
 * ------------------------------------------------------------------------ */

typedef struct {
    MYSQL *mysql;
    int32_t connected;
} MyConn;

static pthread_once_t library_once = PTHREAD_ONCE_INIT;

/* `mysql_init` n'est pas réentrant au premier appel : on initialise la
 * bibliothèque une fois, et on la libère à la sortie du programme. */
static void library_start(void) {
    mysql_library_init(0, NULL, NULL);
    atexit(mysql_library_end);
}

static const char *or_null(const char *text) {
    return (text != NULL && text[0] != '\0') ? text : NULL;
}

/* Ouvre une connexion. Rend toujours un objet : `nova_rt_my_ok` dit si elle
 * est établie, l'erreur se lit avec `nova_rt_my_errno`/`error`/`sqlstate`, et
 * `nova_rt_my_close` libère dans tous les cas. Un délai de 0 = pas de limite.
 * Une instruction par requête (pas de CLIENT_MULTI_STATEMENTS). */
void *nova_rt_my_connect(const char *host, int32_t port, const char *user, const char *password,
                         const char *database, const char *socket, int32_t connect_timeout,
                         int32_t read_timeout, int32_t write_timeout) {
    pthread_once(&library_once, library_start);
    MyConn *conn = checked(calloc(1, sizeof(MyConn)));
    conn->mysql = checked(mysql_init(NULL));
    mysql_options(conn->mysql, MYSQL_SET_CHARSET_NAME, "utf8mb4");
    unsigned int timeout = (unsigned int)(connect_timeout > 0 ? connect_timeout : 0);
    if (timeout > 0) {
        mysql_options(conn->mysql, MYSQL_OPT_CONNECT_TIMEOUT, &timeout);
    }
    unsigned int read = (unsigned int)(read_timeout > 0 ? read_timeout : 0);
    if (read > 0) {
        mysql_options(conn->mysql, MYSQL_OPT_READ_TIMEOUT, &read);
    }
    unsigned int write = (unsigned int)(write_timeout > 0 ? write_timeout : 0);
    if (write > 0) {
        mysql_options(conn->mysql, MYSQL_OPT_WRITE_TIMEOUT, &write);
    }
    if (mysql_real_connect(conn->mysql, or_null(host), or_null(user), password,
                           or_null(database), port > 0 ? (unsigned int)port : 0, or_null(socket), 0)) {
        conn->connected = 1;
    }
    return conn;
}

void nova_rt_my_close(void *handle) {
    MyConn *conn = handle;
    if (conn != NULL) {
        mysql_close(conn->mysql);
        free(conn);
    }
}

int32_t nova_rt_my_ok(void *handle) {
    return ((MyConn *)handle)->connected;
}

int32_t nova_rt_my_errno(void *handle) {
    return (int32_t)mysql_errno(((MyConn *)handle)->mysql);
}

/* Texte propriété de la connexion : à copier avant tout autre appel. */
void *nova_rt_my_error(void *handle) {
    return (void *)mysql_error(((MyConn *)handle)->mysql);
}

void *nova_rt_my_sqlstate(void *handle) {
    return (void *)mysql_sqlstate(((MyConn *)handle)->mysql);
}

int64_t nova_rt_my_server_version(void *handle) {
    return (int64_t)mysql_get_server_version(((MyConn *)handle)->mysql);
}

int64_t nova_rt_my_client_version(void) {
    return (int64_t)mysql_get_client_version();
}

/* 0 si le serveur répond, sinon le numéro d'erreur. */
int32_t nova_rt_my_ping(void *handle) {
    MyConn *conn = handle;
    return mysql_ping(conn->mysql) == 0 ? 0 : (int32_t)mysql_errno(conn->mysql);
}

/* 1 si une transaction est ouverte. */
int32_t nova_rt_my_in_transaction(void *handle) {
    MyConn *conn = handle;
#ifdef MARIADB_PACKAGE_VERSION
    unsigned int status = 0;
    if (mariadb_get_infov(conn->mysql, MARIADB_CONNECTION_SERVER_STATUS, &status)) {
        return 0;
    }
    return (status & SERVER_STATUS_IN_TRANS) != 0;
#else
    (void)conn;
    return 0;
#endif
}

/* Exécute `sql` (`len` octets) par le protocole texte, sans paramètres :
 * DDL, `START TRANSACTION`, `SET`… Rend 0, ou le numéro d'erreur (-1 si le
 * client n'en donne pas). Un éventuel résultat est lu puis jeté. */
int32_t nova_rt_my_exec(void *handle, const char *sql, int64_t len) {
    MyConn *conn = handle;
    if (mysql_real_query(conn->mysql, sql, (unsigned long)len) != 0) {
        int32_t code = (int32_t)mysql_errno(conn->mysql);
        return code != 0 ? code : -1;
    }
    MYSQL_RES *result = mysql_store_result(conn->mysql);
    if (result != NULL) {
        mysql_free_result(result);
    } else if (mysql_field_count(conn->mysql) != 0) {
        int32_t code = (int32_t)mysql_errno(conn->mysql);
        return code != 0 ? code : -1;
    }
    return 0;
}

int64_t nova_rt_my_insert_id(void *handle) {
    return (int64_t)mysql_insert_id(((MyConn *)handle)->mysql);
}

/* Lignes touchées par la dernière commande de `nova_rt_my_exec` (0 si rien). */
int64_t nova_rt_my_affected(void *handle) {
    my_ulonglong rows = mysql_affected_rows(((MyConn *)handle)->mysql);
    return rows == (my_ulonglong)-1 ? 0 : (int64_t)rows;
}

/* Échappe `text` (`len` octets) pour un littéral entre apostrophes, selon le
 * jeu de caractères de la connexion. Rend un tampon NUL-terminé à libérer par
 * `nova_rt_my_free_text`, ou NULL si le texte est invalide dans ce jeu. */
void *nova_rt_my_escape(void *handle, const char *text, int64_t len) {
    MyConn *conn = handle;
    char *out = checked(malloc((size_t)len * 2 + 1));
    unsigned long written = mysql_real_escape_string(conn->mysql, out, text, (unsigned long)len);
    if (written == (unsigned long)-1) {
        free(out);
        return NULL;
    }
    return out;
}

void nova_rt_my_free_text(void *text) {
    free(text);
}

/* ------------------------------------------------------------------------
 * Paramètres d'une requête : copiés à l'ajout, liés à l'exécution.
 * ------------------------------------------------------------------------ */

enum { PARAM_NULL = 0, PARAM_INT = 1, PARAM_DOUBLE = 2, PARAM_TEXT = 3, PARAM_BLOB = 4 };

typedef struct {
    int32_t kind;
    int64_t ival;
    double dval;
    char *data;
    unsigned long length;
    my_bool is_null;
} MyParam;

typedef struct {
    MyParam *items;
    int64_t count;
    int64_t cap;
    int32_t bad; /* une valeur non représentable a été ajoutée */
} MyParams;

void *nova_rt_my_params_new(void) {
    MyParams *params = checked(calloc(1, sizeof(MyParams)));
    params->cap = 8;
    params->items = checked(calloc((size_t)params->cap, sizeof(MyParam)));
    return params;
}

void nova_rt_my_params_free(void *handle) {
    MyParams *params = handle;
    if (params == NULL) {
        return;
    }
    for (int64_t i = 0; i < params->count; i++) {
        free(params->items[i].data);
    }
    free(params->items);
    free(params);
}

int64_t nova_rt_my_params_count(void *handle) {
    return ((MyParams *)handle)->count;
}

/* Marque la liste comme invalide (ex. NaN, que MySQL ne sait pas stocker) :
 * NOVA refuse alors d'envoyer la requête. */
void nova_rt_my_params_poison(void *handle) {
    ((MyParams *)handle)->bad = 1;
}

int32_t nova_rt_my_params_bad(void *handle) {
    return ((MyParams *)handle)->bad;
}

/* Copie en bloc d'une cellule vers un tampon NOVA. */
void nova_rt_my_copy(void *dst, const void *src, int64_t len) {
    if (len > 0) {
        memcpy(dst, src, (size_t)len);
    }
}

static MyParam *params_next(MyParams *params, int32_t kind) {
    if (params->count == params->cap) {
        int64_t cap = params->cap * 2;
        params->items = checked(realloc(params->items, (size_t)cap * sizeof(MyParam)));
        params->cap = cap;
    }
    MyParam *item = &params->items[params->count++];
    memset(item, 0, sizeof *item);
    item->kind = kind;
    return item;
}

void nova_rt_my_params_push_null(void *handle) {
    params_next(handle, PARAM_NULL)->is_null = 1;
}

void nova_rt_my_params_push_int(void *handle, int64_t value) {
    params_next(handle, PARAM_INT)->ival = value;
}

void nova_rt_my_params_push_double(void *handle, double value) {
    params_next(handle, PARAM_DOUBLE)->dval = value;
}

/* Texte (`blob` = 0) ou octets (`blob` = 1) : copie de `len` octets. Un NUL
 * dans les données est permis, la longueur est envoyée avec. */
void nova_rt_my_params_push_bytes(void *handle, const char *data, int64_t len, int32_t blob) {
    MyParam *item = params_next(handle, blob ? PARAM_BLOB : PARAM_TEXT);
    item->data = checked(malloc((size_t)len + 1));
    if (len > 0) {
        memcpy(item->data, data, (size_t)len);
    }
    item->data[len] = '\0';
    item->length = (unsigned long)len;
}

/* ------------------------------------------------------------------------
 * Résultat d'une requête préparée : lu en entier, cellules copiées.
 * ------------------------------------------------------------------------ */

typedef struct {
    char *data; /* NULL : valeur SQL NULL ; sinon NUL-terminé */
    int64_t len;
} MyCell;

typedef struct {
    int32_t err; /* 0, ou numéro d'erreur MySQL (-1 : erreur du client) */
    char sqlstate[8];
    char *message;
    int64_t ncols;
    int64_t nrows;
    char **names;
    int32_t *types;
    MyCell *cells;
    int64_t cells_cap;
    int64_t affected;
    int64_t insert_id;
} MyResult;

static void fail_with(MyResult *result, int32_t code, const char *state, const char *message) {
    result->err = code != 0 ? code : -1;
    snprintf(result->sqlstate, sizeof result->sqlstate, "%s", state != NULL && state[0] ? state : "HY000");
    free(result->message);
    result->message = copy_text(message != NULL ? message : "erreur inconnue");
}

static void fail_stmt(MyResult *result, MYSQL_STMT *stmt) {
    fail_with(result, (int32_t)mysql_stmt_errno(stmt), mysql_stmt_sqlstate(stmt), mysql_stmt_error(stmt));
}

/* Écrit dans `out` (>= 40 octets) la plus courte écriture décimale de `value`
 * qui se relit à l'identique (en `float` si `single`). */
static void format_real(double value, int single, char *out) {
    if (isnan(value)) {
        strcpy(out, "NaN");
        return;
    }
    if (isinf(value)) {
        strcpy(out, value > 0 ? "Infinity" : "-Infinity");
        return;
    }
    int maximum = single ? 9 : 17;
    for (int precision = 1; precision <= maximum; precision++) {
        snprintf(out, 40, "%.*g", precision, value);
        double back = strtod(out, NULL);
        if (single ? (float)back == (float)value : back == value) {
            return;
        }
    }
}

enum { FIRST_CAP = 256 };

/* Un tampon de lecture par colonne. */
typedef struct {
    unsigned long length;
    my_bool is_null;
    my_bool error;
    int kind; /* 0 texte/octets, 1 float, 2 double */
    union {
        float single;
        double real;
    } number;
    char text[FIRST_CAP];
} Column;

static MyCell *cell_slot(MyResult *result, int64_t row, int64_t col) {
    int64_t index = row * result->ncols + col;
    if (index >= result->cells_cap) {
        int64_t cap = result->cells_cap == 0 ? 64 : result->cells_cap * 2;
        while (cap <= index) {
            cap *= 2;
        }
        result->cells = checked(realloc(result->cells, (size_t)cap * sizeof(MyCell)));
        memset(result->cells + result->cells_cap, 0, (size_t)(cap - result->cells_cap) * sizeof(MyCell));
        result->cells_cap = cap;
    }
    return &result->cells[index];
}

/* Lit toutes les lignes de `stmt` (déjà exécuté, `nfields` colonnes). */
static void read_rows(MyResult *result, MYSQL_STMT *stmt, unsigned int nfields) {
    MYSQL_RES *meta = mysql_stmt_result_metadata(stmt);
    if (meta == NULL) {
        fail_stmt(result, stmt);
        return;
    }
    MYSQL_FIELD *fields = mysql_fetch_fields(meta);
    result->ncols = (int64_t)nfields;
    result->names = checked(calloc(nfields, sizeof(char *)));
    result->types = checked(calloc(nfields, sizeof(int32_t)));
    Column *columns = checked(calloc(nfields, sizeof(Column)));
    MYSQL_BIND *binds = checked(calloc(nfields, sizeof(MYSQL_BIND)));
    for (unsigned int i = 0; i < nfields; i++) {
        result->names[i] = copy_text(fields[i].name != NULL ? fields[i].name : "");
        result->types[i] = (int32_t)fields[i].type;
        Column *column = &columns[i];
        MYSQL_BIND *bind = &binds[i];
        if (fields[i].type == MYSQL_TYPE_FLOAT) {
            column->kind = 1;
            bind->buffer_type = MYSQL_TYPE_FLOAT;
            bind->buffer = &column->number.single;
            bind->buffer_length = sizeof column->number.single;
        } else if (fields[i].type == MYSQL_TYPE_DOUBLE) {
            column->kind = 2;
            bind->buffer_type = MYSQL_TYPE_DOUBLE;
            bind->buffer = &column->number.real;
            bind->buffer_length = sizeof column->number.real;
        } else {
            /* tout le reste est lu en texte (entiers, décimaux, dates) ou en octets */
            bind->buffer_type = MYSQL_TYPE_STRING;
            bind->buffer = column->text;
            bind->buffer_length = FIRST_CAP;
        }
        bind->length = &column->length;
        bind->is_null = &column->is_null;
        bind->error = &column->error;
    }
    mysql_free_result(meta);
    if (mysql_stmt_bind_result(stmt, binds) != 0 || mysql_stmt_store_result(stmt) != 0) {
        fail_stmt(result, stmt);
    }
    while (result->err == 0) {
        int status = mysql_stmt_fetch(stmt);
        if (status == MYSQL_NO_DATA) {
            break;
        }
        if (status == 1) {
            fail_stmt(result, stmt);
            break;
        }
        /* 0 ou MYSQL_DATA_TRUNCATED : les colonnes plus longues que leur tampon
         * sont relues en entier avec `mysql_stmt_fetch_column`. */
        for (unsigned int i = 0; i < nfields && result->err == 0; i++) {
            Column *column = &columns[i];
            MyCell *cell = cell_slot(result, result->nrows, (int64_t)i);
            if (column->is_null) {
                continue;
            }
            char number[48];
            if (column->kind == 1) {
                format_real((double)column->number.single, 1, number);
                cell->data = copy_text(number);
                cell->len = (int64_t)strlen(number);
            } else if (column->kind == 2) {
                format_real(column->number.real, 0, number);
                cell->data = copy_text(number);
                cell->len = (int64_t)strlen(number);
            } else if (column->length <= FIRST_CAP) {
                cell->data = checked(malloc(column->length + 1));
                memcpy(cell->data, column->text, column->length);
                cell->data[column->length] = '\0';
                cell->len = (int64_t)column->length;
            } else {
                unsigned long wanted = column->length;
                unsigned long again = 0;
                my_bool again_null = 0;
                my_bool again_error = 0;
                char *big = checked(malloc(wanted + 1));
                MYSQL_BIND one;
                memset(&one, 0, sizeof one);
                one.buffer_type = MYSQL_TYPE_STRING;
                one.buffer = big;
                one.buffer_length = wanted;
                one.length = &again;
                one.is_null = &again_null;
                one.error = &again_error;
                if (mysql_stmt_fetch_column(stmt, &one, i, 0) != 0 || again != wanted) {
                    free(big);
                    fail_stmt(result, stmt);
                    break;
                }
                big[wanted] = '\0';
                cell->data = big;
                cell->len = (int64_t)wanted;
            }
        }
        if (result->err == 0) {
            result->nrows++;
        }
    }
    free(columns);
    free(binds);
}

/* Exécute `sql` (`len` octets) avec ses paramètres : requête préparée, valeurs
 * liées par type (`MYSQL_BIND`), résultat lu en entier. Toujours un objet : si
 * `err` n'est pas nul, c'est l'erreur (le reste est vide). */
void *nova_rt_my_query(void *handle, const char *sql, int64_t len, void *params_handle) {
    MyConn *conn = handle;
    MyParams *params = params_handle;
    MyResult *result = checked(calloc(1, sizeof(MyResult)));
    MYSQL_STMT *stmt = mysql_stmt_init(conn->mysql);
    if (stmt == NULL) {
        fail_with(result, (int32_t)mysql_errno(conn->mysql), mysql_sqlstate(conn->mysql), mysql_error(conn->mysql));
        return result;
    }
    if (mysql_stmt_prepare(stmt, sql, (unsigned long)len) != 0) {
        fail_stmt(result, stmt);
        mysql_stmt_close(stmt);
        return result;
    }
    unsigned long expected = mysql_stmt_param_count(stmt);
    if (expected != (unsigned long)params->count) {
        char message[128];
        snprintf(message, sizeof message, "la requête attend %lu paramètre(s), %lld fourni(s)", expected,
                 (long long)params->count);
        fail_with(result, -1, "HY000", message);
        mysql_stmt_close(stmt);
        return result;
    }
    MYSQL_BIND *binds = NULL;
    if (params->count > 0) {
        binds = checked(calloc((size_t)params->count, sizeof(MYSQL_BIND)));
        for (int64_t i = 0; i < params->count; i++) {
            MyParam *item = &params->items[i];
            MYSQL_BIND *bind = &binds[i];
            bind->is_null = &item->is_null;
            switch (item->kind) {
            case PARAM_INT:
                bind->buffer_type = MYSQL_TYPE_LONGLONG;
                bind->buffer = &item->ival;
                break;
            case PARAM_DOUBLE:
                bind->buffer_type = MYSQL_TYPE_DOUBLE;
                bind->buffer = &item->dval;
                break;
            case PARAM_TEXT:
            case PARAM_BLOB:
                bind->buffer_type = item->kind == PARAM_TEXT ? MYSQL_TYPE_STRING : MYSQL_TYPE_BLOB;
                bind->buffer = item->data;
                bind->buffer_length = item->length;
                bind->length = &item->length;
                break;
            default:
                bind->buffer_type = MYSQL_TYPE_NULL;
                break;
            }
        }
        if (mysql_stmt_bind_param(stmt, binds) != 0) {
            fail_stmt(result, stmt);
            free(binds);
            mysql_stmt_close(stmt);
            return result;
        }
    }
    int executed = mysql_stmt_execute(stmt);
    free(binds);
    if (executed != 0) {
        fail_stmt(result, stmt);
        mysql_stmt_close(stmt);
        return result;
    }
    unsigned int nfields = mysql_stmt_field_count(stmt);
    if (nfields == 0) {
        my_ulonglong rows = mysql_stmt_affected_rows(stmt);
        result->affected = rows == (my_ulonglong)-1 ? 0 : (int64_t)rows;
        result->insert_id = (int64_t)mysql_stmt_insert_id(stmt);
    } else {
        read_rows(result, stmt, nfields);
    }
    mysql_stmt_close(stmt);
    return result;
}

void nova_rt_my_result_free(void *handle) {
    MyResult *result = handle;
    if (result == NULL) {
        return;
    }
    /* toutes les cases allouées, y compris celles d'une ligne lue à moitié
     * quand une erreur a interrompu la lecture (les cases neuves sont nulles) */
    for (int64_t i = 0; i < result->cells_cap; i++) {
        free(result->cells[i].data);
    }
    for (int64_t i = 0; result->names != NULL && i < result->ncols; i++) {
        free(result->names[i]);
    }
    free(result->cells);
    free(result->names);
    free(result->types);
    free(result->message);
    free(result);
}

int32_t nova_rt_my_result_err(void *handle) {
    return ((MyResult *)handle)->err;
}
void *nova_rt_my_result_state(void *handle) {
    return ((MyResult *)handle)->sqlstate;
}
void *nova_rt_my_result_message(void *handle) {
    MyResult *result = handle;
    return result->message != NULL ? result->message : (void *)"";
}
int64_t nova_rt_my_result_rows(void *handle) {
    return ((MyResult *)handle)->nrows;
}
int64_t nova_rt_my_result_cols(void *handle) {
    return ((MyResult *)handle)->ncols;
}
int64_t nova_rt_my_result_affected(void *handle) {
    return ((MyResult *)handle)->affected;
}
int64_t nova_rt_my_result_insert_id(void *handle) {
    return ((MyResult *)handle)->insert_id;
}

void *nova_rt_my_result_name(void *handle, int64_t col) {
    return ((MyResult *)handle)->names[col];
}

int32_t nova_rt_my_result_type(void *handle, int64_t col) {
    return ((MyResult *)handle)->types[col];
}

/* Valeur de la cellule ; NULL pour une valeur SQL NULL. Les indices sont
 * vérifiés côté NOVA. */
void *nova_rt_my_result_cell(void *handle, int64_t row, int64_t col) {
    MyResult *result = handle;
    return result->cells[row * result->ncols + col].data;
}

int64_t nova_rt_my_result_cell_len(void *handle, int64_t row, int64_t col) {
    MyResult *result = handle;
    return result->cells[row * result->ncols + col].len;
}
