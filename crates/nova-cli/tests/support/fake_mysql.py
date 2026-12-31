#!/usr/bin/env python3
"""Serveur MySQL factice pour tester std::mysql SANS serveur MySQL/MariaDB.

Parle le vrai protocole client/serveur (poignée de main v10, mysql_native_password,
COM_QUERY, COM_STMT_PREPARE/EXECUTE/CLOSE, jeux de résultats binaires et texte) pour
que la vraie libmariadb s'exécute de bout en bout ; le « moteur » est SQLite. Ce n'est
PAS MySQL : il valide l'usage de l'API cliente (liaison, troncature, fetch_column,
erreurs), pas la sémantique d'un vrai serveur.

usage : fake_mysql.py PORT [UTILISATEUR MOTDEPASSE]
"""
import hashlib, os, re, socket, sqlite3, struct, sys, threading, time

USER = sys.argv[2] if len(sys.argv) > 2 else "nova"
PASSWORD = sys.argv[3] if len(sys.argv) > 3 else "nova"
DB_PATH = os.environ.get("FAKE_MYSQL_DB", "/tmp/fake_mysql_%d.db" % os.getpid())

CAPS = 0x1 | 0x2 | 0x4 | 0x8 | 0x200 | 0x2000 | 0x8000 | 0x20000 | 0x40000 | 0x80000 | 0x100000 | 0x200000
T_TINY, T_SHORT, T_LONG, T_FLOAT, T_DOUBLE, T_NULL, T_LONGLONG = 1, 2, 3, 4, 5, 6, 8
T_BLOB, T_VAR_STRING, T_STRING = 252, 253, 254


def lenenc_int(n):
    if n < 251: return bytes([n])
    if n < 1 << 16: return b"\xfc" + struct.pack("<H", n)
    if n < 1 << 24: return b"\xfd" + struct.pack("<I", n)[:3]
    return b"\xfe" + struct.pack("<Q", n)


def lenenc_str(b):
    if isinstance(b, str): b = b.encode()
    return lenenc_int(len(b)) + b


def read_lenenc_int(buf, pos):
    first = buf[pos]
    if first < 251: return first, pos + 1
    if first == 0xfc: return struct.unpack_from("<H", buf, pos + 1)[0], pos + 3
    if first == 0xfd: return int.from_bytes(buf[pos + 1:pos + 4], "little"), pos + 4
    return struct.unpack_from("<Q", buf, pos + 1)[0], pos + 9


class Closed(Exception):
    pass


class Conn:
    def __init__(self, sock):
        self.sock = sock
        self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.out = bytearray()
        self.seq = 0
        self.db = sqlite3.connect(DB_PATH, isolation_level=None, check_same_thread=False, timeout=60)
        self.stmts = {}
        self.next_id = 1

    # ---- paquets
    def recv_exact(self, n):
        data = b""
        while len(data) < n:
            chunk = self.sock.recv(n - len(data))
            if not chunk: raise Closed()
            data += chunk
        return data

    def flush(self):
        if self.out:
            self.sock.sendall(bytes(self.out))
            self.out = bytearray()

    def read_packet(self):
        self.flush()
        head = self.recv_exact(4)
        length = int.from_bytes(head[:3], "little")
        self.seq = (head[3] + 1) & 0xff
        data = self.recv_exact(length)
        if os.environ.get("FAKE_DEBUG"): print("<- seq=%d %r" % (head[3], data[:60]), file=sys.stderr, flush=True)
        return data

    def send(self, payload):
        if os.environ.get("FAKE_DEBUG"): print("  -> seq=%d %r" % (self.seq, payload[:60]), file=sys.stderr, flush=True)
        self.out += len(payload).to_bytes(3, "little") + bytes([self.seq]) + payload
        self.seq = (self.seq + 1) & 0xff

    def status(self):
        return 0x0002 | (0x0001 if self.db.in_transaction else 0)

    def ok(self, affected=0, insert_id=0):
        self.send(b"\x00" + lenenc_int(max(affected, 0)) + lenenc_int(insert_id) + struct.pack("<HH", self.status(), 0))

    def err(self, code, state, message):
        self.send(b"\xff" + struct.pack("<H", code) + b"#" + state.encode()[:5].ljust(5, b"0") + message.encode())

    def eof(self):
        self.send(b"\xfe" + struct.pack("<HH", 0, self.status()))

    # ---- poignée de main
    def handshake(self):
        scramble = os.urandom(20)
        self.seq = 0
        payload = (b"\x0a" + b"5.7.99-fake\x00" + struct.pack("<I", threading.get_ident() & 0xffff) + scramble[:8] + b"\x00"
                   + struct.pack("<H", CAPS & 0xffff) + bytes([45]) + struct.pack("<H", 2)
                   + struct.pack("<H", CAPS >> 16) + bytes([21]) + b"\x00" * 10 + scramble[8:] + b"\x00"
                   + b"mysql_native_password\x00")
        self.send(payload)
        resp = self.read_packet()
        caps, = struct.unpack_from("<I", resp, 0)
        pos = 32
        end = resp.index(b"\x00", pos)
        user = resp[pos:end].decode()
        pos = end + 1
        if caps & 0x200000:
            n, pos = read_lenenc_int(resp, pos)
        elif caps & 0x8000:
            n = resp[pos]; pos += 1
        else:
            n = 0
        auth = resp[pos:pos + n]
        pos += n
        if caps & 0x8:
            end = resp.index(b"\x00", pos)
            database = resp[pos:end].decode()
        stage1 = hashlib.sha1(PASSWORD.encode()).digest()
        expected = bytes(a ^ b for a, b in zip(stage1, hashlib.sha1(scramble + hashlib.sha1(stage1).digest()).digest()))
        if user != USER or (PASSWORD and auth != expected):
            self.err(1045, "28000", "Access denied for user '%s'@'localhost' (using password: %s)" % (user, "YES" if auth else "NO"))
            raise Closed()
        self.ok()

    # ---- SQL
    @staticmethod
    def unescape_literals(sql):
        """Les littéraux MySQL ('it\\'s', '\\n') deviennent des littéraux SQLite."""
        out, i, n = [], 0, len(sql)
        escapes = {"n": "\n", "t": "\t", "r": "\r", "0": "\x00", "Z": "\x1a", "b": "\b", "\\": "\\", '"': '"', "%": "\\%", "_": "\\_"}
        while i < n:
            ch = sql[i]
            if ch == "'":
                out.append("'")
                i += 1
                while i < n:
                    c = sql[i]
                    if c == "\\" and i + 1 < n:
                        nxt = sql[i + 1]
                        if nxt == "'": out.append("''")
                        else: out.append(escapes.get(nxt, nxt))
                        i += 2
                    elif c == "'":
                        if i + 1 < n and sql[i + 1] == "'":
                            out.append("''"); i += 2
                        else:
                            out.append("'"); i += 1; break
                    else:
                        out.append(c); i += 1
            else:
                out.append(ch); i += 1
        return "".join(out)

    @staticmethod
    def translate(sql):
        sql = Conn.unescape_literals(sql)
        sql = re.sub(r"(?i)\s+FROM\s+DUAL\b", "", sql)
        sql = re.sub(r"(?i)\b(?:big)?int\b(\s*(?:\(\d+\))?\s*(?:NOT NULL\s+)?PRIMARY\s+KEY)\s+AUTO_INCREMENT", r"INTEGER\1 AUTOINCREMENT", sql)
        sql = re.sub(r"(?i)\bAUTO_INCREMENT\b", "", sql)
        sql = re.sub(r"(?i)\bENGINE\s*=\s*\w+", "", sql)
        sql = re.sub(r"(?i)\bDEFAULT CHARSET\s*=\s*\w+", "", sql)
        sql = re.sub(r"(?i)^\s*START\s+TRANSACTION", "BEGIN IMMEDIATE", sql)
        return sql

    @staticmethod
    def count_params(sql):
        n, quote = 0, None
        for ch in sql:
            if quote:
                if ch == quote: quote = None
            elif ch in "'\"`": quote = ch
            elif ch == "?": n += 1
        return n

    def map_error(self, e):
        text = str(e)
        if isinstance(e, sqlite3.IntegrityError):
            if "UNIQUE" in text or "PRIMARY KEY" in text: return 1062, "23000", "Duplicate entry for key (%s)" % text
            if "NOT NULL" in text: return 1048, "23000", "Column cannot be null (%s)" % text
            if "FOREIGN KEY" in text: return 1452, "23000", "Cannot add or update a child row: a foreign key constraint fails"
            if "CHECK" in text: return 3819, "HY000", "Check constraint violated (%s)" % text
            return 1062, "23000", text
        if "no such table" in text: return 1146, "42S02", "Table doesn't exist (%s)" % text
        if "no such column" in text: return 1054, "42S22", "Unknown column (%s)" % text
        if "syntax error" in text or "incomplete input" in text: return 1064, "42000", "You have an error in your SQL syntax; %s" % text
        if "locked" in text: return 1205, "HY000", "Lock wait timeout exceeded; try restarting transaction"
        return 1105, "HY000", text

    def run(self, sql, params):
        """Exécute `sql`, rend (colonnes, lignes, affected, insert_id)."""
        stripped = sql.strip().rstrip(";").strip()
        upper = stripped.upper()
        if upper.startswith("SET ") or upper.startswith("USE "):
            return [], None, 0, 0
        m = re.match(r"(?is)select\s+sleep\((\d+(?:\.\d+)?)\)", stripped)
        if m:
            time.sleep(float(m.group(1)))
            return ["SLEEP(%s)" % m.group(1)], [(0,)], 0, 0
        if upper == "KILL_ME":
            raise Closed()
        sql = self.translate(stripped)
        cur = self.db.execute(sql, params)
        if cur.description is not None:
            rows = cur.fetchall()
            return [d[0] for d in cur.description], rows, 0, 0
        return [], None, max(cur.rowcount, 0), cur.lastrowid or 0

    @staticmethod
    def column_types(names, rows):
        out = []
        for c in range(len(names)):
            if names[c].endswith("_f32"):       # colonne FLOAT (4 octets) pour tester ce chemin
                out.append(T_FLOAT); continue
            kinds = set(type(r[c]) for r in rows if r[c] is not None)
            if not kinds: out.append(T_VAR_STRING)
            elif kinds <= {int}: out.append(T_LONGLONG)
            elif kinds <= {int, float}: out.append(T_DOUBLE)
            elif kinds == {bytes}: out.append(T_BLOB)
            else: out.append(T_VAR_STRING)
        return out

    def coldef(self, name, ftype):
        binary = ftype in (T_LONGLONG, T_DOUBLE, T_FLOAT, T_BLOB)
        length = {T_LONGLONG: 20, T_DOUBLE: 22, T_FLOAT: 12, T_BLOB: 65535}.get(ftype, 1024)
        flags = {T_BLOB: 144, T_LONGLONG: 128, T_DOUBLE: 128, T_FLOAT: 128}.get(ftype, 0)
        return (lenenc_str("def") + lenenc_str("") + lenenc_str("") + lenenc_str("") + lenenc_str(name) + lenenc_str("")
                + b"\x0c" + struct.pack("<H", 63 if binary else 45) + struct.pack("<I", length) + bytes([ftype])
                + struct.pack("<H", flags) + bytes([31 if ftype in (T_DOUBLE, T_FLOAT) else 0]) + b"\x00\x00")

    def send_result(self, names, rows, binary):
        types = self.column_types(names, rows)
        self.send(lenenc_int(len(names)))
        for name, ftype in zip(names, types):
            self.send(self.coldef(name, ftype))
        self.eof()
        for row in rows:
            if binary:
                bitmap = bytearray((len(names) + 7 + 2) // 8)
                body = b""
                for i, (value, ftype) in enumerate(zip(row, types)):
                    if value is None:
                        bitmap[(i + 2) // 8] |= 1 << ((i + 2) % 8)
                    elif ftype == T_LONGLONG: body += struct.pack("<q", value)
                    elif ftype == T_DOUBLE: body += struct.pack("<d", float(value))
                    elif ftype == T_FLOAT: body += struct.pack("<f", float(value))
                    elif ftype == T_BLOB: body += lenenc_str(value if isinstance(value, bytes) else str(value).encode())
                    else: body += lenenc_str(value if isinstance(value, (bytes, str)) else repr(value))
                self.send(b"\x00" + bytes(bitmap) + body)
            else:
                out = b""
                for value in row:
                    if value is None: out += b"\xfb"
                    else: out += lenenc_str(value if isinstance(value, (bytes, str)) else repr(value))
                self.send(out)
        self.eof()

    # ---- commandes
    def command(self, payload):
        cmd = payload[0]
        self.seq = 1
        if cmd == 1:
            raise Closed()
        if cmd in (2, 14, 17):          # INIT_DB, PING, CHANGE_USER (ignoré)
            return self.ok()
        if cmd == 3:                    # QUERY
            sql = payload[1:].decode("utf-8", "replace")
            try:
                names, rows, affected, insert_id = self.run(sql, [])
            except sqlite3.Error as e:
                return self.err(*self.map_error(e))
            if rows is None:
                return self.ok(affected, insert_id)
            return self.send_result(names, rows, False)
        if cmd == 0x16:                 # STMT_PREPARE
            sql = payload[1:].decode("utf-8", "replace")
            nparams = self.count_params(sql)
            ncols = 0
            colnames = []
            if re.match(r"(?is)\s*select\b", sql) and "sleep(" not in sql.lower():
                try:
                    cur = self.db.execute(self.translate(sql.strip().rstrip(";")), [None] * nparams)
                    colnames = [d[0] for d in (cur.description or [])]
                    ncols = len(colnames)
                    cur.fetchall()
                except sqlite3.Error as e:
                    return self.err(*self.map_error(e))
            else:
                try:
                    self.db.execute("EXPLAIN " + self.translate(sql.strip().rstrip(";")), [None] * nparams)
                except sqlite3.Error as e:
                    if not re.match(r"(?is)\s*(set|use|start|commit|rollback)\b", sql) and "sleep(" not in sql.lower():
                        return self.err(*self.map_error(e))
            sid = self.next_id; self.next_id += 1
            self.stmts[sid] = {"sql": sql, "nparams": nparams, "types": None}
            self.send(b"\x00" + struct.pack("<IHH", sid, ncols, nparams) + b"\x00" + struct.pack("<H", 0))
            if nparams:
                for _ in range(nparams): self.send(self.coldef("?", T_VAR_STRING))
                self.eof()
            if ncols:
                for name in colnames: self.send(self.coldef(name, T_VAR_STRING))
                self.eof()
            return
        if cmd == 0x17:                 # STMT_EXECUTE
            sid, = struct.unpack_from("<I", payload, 1)
            st = self.stmts.get(sid)
            if st is None:
                return self.err(1243, "HY000", "Unknown prepared statement handler (%d)" % sid)
            pos = 1 + 4 + 1 + 4
            n = st["nparams"]
            params = []
            if n:
                nb = (n + 7) // 8
                bitmap = payload[pos:pos + nb]; pos += nb
                bound = payload[pos]; pos += 1
                if bound:
                    st["types"] = [struct.unpack_from("<H", payload, pos + 2 * i)[0] for i in range(n)]
                    pos += 2 * n
                for i in range(n):
                    if bitmap[i // 8] & (1 << (i % 8)):
                        params.append(None); continue
                    t = st["types"][i] & 0x7fff
                    if t == T_LONGLONG: v, = struct.unpack_from("<q", payload, pos); pos += 8
                    elif t == T_LONG: v, = struct.unpack_from("<i", payload, pos); pos += 4
                    elif t == T_SHORT: v, = struct.unpack_from("<h", payload, pos); pos += 2
                    elif t == T_TINY: v, = struct.unpack_from("<b", payload, pos); pos += 1
                    elif t == T_DOUBLE: v, = struct.unpack_from("<d", payload, pos); pos += 8
                    elif t == T_FLOAT: v, = struct.unpack_from("<f", payload, pos); pos += 4
                    elif t == T_NULL: v = None
                    else:
                        ln, pos = read_lenenc_int(payload, pos)
                        raw = payload[pos:pos + ln]; pos += ln
                        if t == T_BLOB: v = bytes(raw)
                        else:
                            try: v = raw.decode("utf-8")
                            except UnicodeDecodeError: v = bytes(raw)
                    params.append(v)
            try:
                names, rows, affected, insert_id = self.run(st["sql"], params)
            except sqlite3.Error as e:
                return self.err(*self.map_error(e))
            if rows is None:
                return self.ok(affected, insert_id)
            return self.send_result(names, rows, True)
        if cmd == 0x19:                 # STMT_CLOSE : pas de réponse
            sid, = struct.unpack_from("<I", payload, 1)
            self.stmts.pop(sid, None)
            return
        if cmd == 0x1a:                 # STMT_RESET
            return self.ok()
        return self.err(1047, "08S01", "Unknown command")

    def serve(self):
        try:
            self.handshake()
            while True:
                self.seq = 0
                payload = self.read_packet()
                self.command(payload)
        except (Closed, ConnectionError, OSError):
            try: self.flush()
            except Exception: pass
        finally:
            try: self.db.close()
            except Exception: pass
            try: self.sock.close()
            except Exception: pass


def main():
    port = int(sys.argv[1])
    server = socket.socket()
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(("127.0.0.1", port))
    server.listen(32)
    print("ready", flush=True)
    while True:
        sock, _ = server.accept()
        threading.Thread(target=Conn(sock).serve, daemon=True).start()


if __name__ == "__main__":
    main()
