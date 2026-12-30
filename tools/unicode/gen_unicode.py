#!/usr/bin/env python3
"""Génère `std/unicode/tables.h` à partir de la base de caractères Unicode (UCD).

Usage :
    python3 -I gen_unicode.py [--version 17.0.0] [--ucd DOSSIER] [--out tables.h]

Les fichiers officiels de l'UCD sont lus dans `--ucd` (par défaut
`./ucd/<version>`) ; s'ils manquent, ils sont téléchargés depuis
https://www.unicode.org/Public/<version>/ucd/. Aucune autre dépendance que la
bibliothèque standard de Python. La sortie est déterministe : relancer le
script avec les mêmes fichiers redonne le même `tables.h` octet pour octet.

Fichiers utilisés :
    UnicodeData.txt, SpecialCasing.txt, CaseFolding.txt, PropList.txt,
    DerivedCoreProperties.txt, DerivedNormalizationProps.txt,
    EastAsianWidth.txt, auxiliary/GraphemeBreakProperty.txt,
    auxiliary/WordBreakProperty.txt, emoji/emoji-data.txt.

Structures produites (toutes `static const`, rien n'est calculé à l'exécution) :
  * trois tries à deux niveaux (étage 1 : bloc, étage 2 : indice d'enregistrement)
    pour les propriétés, la casse et les décompositions ;
  * la table des enregistrements de propriétés (mot de 64 bits, voir PROP_*) ;
  * la table triée des compositions canoniques ;
  * la table triée des correspondances de casse « spéciales » (multi-caractères).
"""

import argparse
import os
import sys
import urllib.request

LAST = 0x10FFFF
NCP = LAST + 1

GC_ORDER = ["Lu", "Ll", "Lt", "Lm", "Lo", "Mn", "Mc", "Me", "Nd", "Nl", "No",
            "Pc", "Pd", "Ps", "Pe", "Pi", "Pf", "Po", "Sm", "Sc", "Sk", "So",
            "Zs", "Zl", "Zp", "Cc", "Cf", "Cs", "Co", "Cn"]
EAW_ORDER = ["N", "A", "F", "H", "Na", "W"]
INCB_ORDER = ["None", "Consonant", "Extend", "Linker"]
GCB_ORDER = ["Other", "CR", "LF", "Control", "Extend", "ZWJ", "Regional_Indicator",
             "Prepend", "SpacingMark", "L", "V", "T", "LV", "LVT"]
WB_ORDER = ["Other", "CR", "LF", "Newline", "Extend", "ZWJ", "Regional_Indicator",
            "Format", "Katakana", "Hebrew_Letter", "ALetter", "Single_Quote",
            "Double_Quote", "MidNumLet", "MidLetter", "MidNum", "Numeric",
            "ExtendNumLet", "WSegSpace"]

FILES = [
    "UnicodeData.txt", "SpecialCasing.txt", "CaseFolding.txt", "PropList.txt",
    "DerivedCoreProperties.txt", "DerivedNormalizationProps.txt",
    "EastAsianWidth.txt", "auxiliary/GraphemeBreakProperty.txt",
    "auxiliary/WordBreakProperty.txt", "emoji/emoji-data.txt",
]


# ----------------------------------------------------------------- lecture --

def fetch(version, ucd, name):
    path = os.path.join(ucd, name)
    if os.path.exists(path):
        return path
    os.makedirs(os.path.dirname(path), exist_ok=True)
    url = "https://www.unicode.org/Public/%s/ucd/%s" % (version, name)
    print("téléchargement", url, file=sys.stderr)
    with urllib.request.urlopen(url, timeout=120) as r, open(path, "wb") as f:
        f.write(r.read())
    return path


def parse_range(text):
    if ".." in text:
        lo, hi = text.split("..")
    else:
        lo = hi = text
    return int(lo, 16), int(hi, 16)


def data_lines(path):
    """(lo, hi, champs) pour chaque ligne de données ; champs sans commentaire."""
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.split("#", 1)[0].strip()
            if not line:
                continue
            parts = [p.strip() for p in line.split(";")]
            lo, hi = parse_range(parts[0])
            yield lo, hi, parts[1:]


def missing_lines(path):
    """(lo, hi, champs) pour chaque directive `# @missing:` du fichier."""
    with open(path, encoding="utf-8") as f:
        for line in f:
            if line.startswith("# @missing:"):
                parts = [p.strip() for p in line[len("# @missing:"):].split(";")]
                lo, hi = parse_range(parts[0])
                yield lo, hi, parts[1:]


def enum_property(path, order, field=0, select=None, defaults=()):
    """Tableau (liste d'indices dans `order`) d'une propriété à valeurs énumérées."""
    index = {name: i for i, name in enumerate(order)}
    out = [0] * NCP
    for lo, hi, parts in missing_lines(path):
        if select is not None and parts[0] != select:
            continue
        value = parts[-1] if select is not None else parts[field]
        if value in index:
            for cp in range(lo, hi + 1):
                out[cp] = index[value]
    for lo, hi, value in defaults:
        for cp in range(lo, hi + 1):
            out[cp] = index[value]
    for lo, hi, parts in data_lines(path):
        if select is not None:
            if parts[0] != select:
                continue
            value = parts[1]
        else:
            value = parts[field]
        for cp in range(lo, hi + 1):
            out[cp] = index[value]
    return out


def binary_properties(path):
    """dict nom -> bytearray(NCP) pour un fichier `plage ; Propriété`."""
    props = {}
    for lo, hi, parts in data_lines(path):
        arr = props.setdefault(parts[0], bytearray(NCP))
        for cp in range(lo, hi + 1):
            arr[cp] = 1
    return props


class UnicodeData:
    def __init__(self, path):
        self.gc = [GC_ORDER.index("Cn")] * NCP
        self.ccc = [0] * NCP
        self.decomp = {}      # cp -> (compat: bool, [cps])
        self.digit = [15] * NCP
        self.upper = {}
        self.lower = {}
        self.title = {}
        first = None
        with open(path, encoding="utf-8") as f:
            for line in f:
                p = line.rstrip("\n").split(";")
                cp = int(p[0], 16)
                name = p[1]
                gc = GC_ORDER.index(p[2])
                if name.endswith(", First>"):
                    first = cp
                    continue
                lo = first if name.endswith(", Last>") else cp
                first = None
                for c in range(lo, cp + 1):
                    self.gc[c] = gc
                    self.ccc[c] = int(p[3])
                if p[5]:
                    compat = p[5].startswith("<")
                    seq = [int(x, 16) for x in p[5].split() if not x.startswith("<")]
                    self.decomp[cp] = (compat, seq)
                if p[6] != "":
                    self.digit[cp] = int(p[6])
                if p[12]:
                    self.upper[cp] = int(p[12], 16)
                if p[13]:
                    self.lower[cp] = int(p[13], 16)
                if p[14]:
                    self.title[cp] = int(p[14], 16)


# ------------------------------------------------------------------- tries --

def build_trie(values):
    """Trie à deux niveaux de `values` (entiers < 65536). Retourne
    (shift, stage1, stage2) pour le décalage de taille minimale."""
    best = None
    for shift in range(3, 11):
        size = 1 << shift
        seen = {}
        stage1 = []
        stage2 = []
        for b in range(NCP >> shift if NCP % size == 0 else (NCP >> shift) + 1):
            block = tuple(values[b << shift:(b + 1) << shift])
            index = seen.get(block)
            if index is None:
                index = len(seen)
                seen[block] = index
                stage2.extend(block)
            stage1.append(index)
        width2 = 1 if max(stage2) < 256 else 2
        width1 = 1 if max(stage1) < 256 else 2
        cost = len(stage1) * width1 + len(stage2) * width2
        if best is None or cost < best[0]:
            best = (cost, shift, stage1, stage2)
    return best[1], best[2], best[3]


def c_array(ctype, name, items, per_line=16, fmt="%d"):
    lines = []
    for i in range(0, len(items), per_line):
        lines.append("    " + ", ".join(fmt % x for x in items[i:i + per_line]))
    return "static const %s %s[%d] = {\n%s\n};\n" % (ctype, name, len(items), ",\n".join(lines))


def emit_trie(prefix, values):
    shift, stage1, stage2 = build_trie(values)
    t1 = "uint8_t" if max(stage1) < 256 else "uint16_t"
    t2 = "uint8_t" if max(stage2) < 256 else "uint16_t"
    out = "#define %s_SHIFT %d\n" % (prefix, shift)
    out += c_array(t1, prefix + "_S1", stage1, 20)
    out += c_array(t2, prefix + "_S2", stage2, 20)
    return out, len(stage1) * (1 if t1 == "uint8_t" else 2) + len(stage2) * (1 if t2 == "uint8_t" else 2)


def intern(rows):
    """rows : liste de tuples (un par point de code) -> (indices, enregistrements)."""
    table = {}
    records = []
    indices = []
    for row in rows:
        i = table.get(row)
        if i is None:
            i = len(records)
            table[row] = i
            records.append(row)
        indices.append(i)
    return indices, records


# --------------------------------------------------------------------- main --

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--version", default="17.0.0")
    ap.add_argument("--ucd", default=None)
    ap.add_argument("--out", default="tables.h")
    args = ap.parse_args()
    ucd = args.ucd or os.path.join("ucd", args.version)
    path = {name: fetch(args.version, ucd, name) for name in FILES}

    ud = UnicodeData(path["UnicodeData.txt"])
    # EastAsianWidth.txt : les points de code non désignés de ces plages valent « W »
    # (la règle est écrite dans l'en-tête du fichier, pas dans un `@missing`).
    eaw_wide = [(0x3400, 0x4DBF, "W"), (0x4E00, 0x9FFF, "W"), (0xF900, 0xFAFF, "W"),
                (0x20000, 0x2FFFD, "W"), (0x30000, 0x3FFFD, "W")]
    eaw = enum_property(path["EastAsianWidth.txt"], EAW_ORDER, defaults=eaw_wide)
    gcb = enum_property(path["auxiliary/GraphemeBreakProperty.txt"], GCB_ORDER)
    wb = enum_property(path["auxiliary/WordBreakProperty.txt"], WB_ORDER)
    core = binary_properties(path["DerivedCoreProperties.txt"])
    plist = binary_properties(path["PropList.txt"])
    emoji = binary_properties(path["emoji/emoji-data.txt"])
    incb = enum_property(path["DerivedCoreProperties.txt"], INCB_ORDER, select="InCB")
    # DerivedNormalizationProps : NFx_QC (Yes par défaut ; N / M)
    nprops = {}
    for lo, hi, parts in data_lines(path["DerivedNormalizationProps.txt"]):
        if parts[0] in ("NFD_QC", "NFC_QC", "NFKD_QC", "NFKC_QC"):
            arr = nprops.setdefault(parts[0], bytearray(NCP))
            for cp in range(lo, hi + 1):
                arr[cp] = 2 if parts[1] == "N" else 1
        elif parts[0] == "Full_Composition_Exclusion":
            arr = nprops.setdefault(parts[0], bytearray(NCP))
            for cp in range(lo, hi + 1):
                arr[cp] = 1
    for name in ("NFD_QC", "NFC_QC", "NFKD_QC", "NFKC_QC", "Full_Composition_Exclusion"):
        nprops.setdefault(name, bytearray(NCP))

    # ---- enregistrements de propriétés (mot de 64 bits) ----
    layout = [
        ("GC", 0, 5), ("CCC", 5, 8), ("EAW", 13, 3), ("GCB", 16, 4), ("INCB", 20, 2),
        ("EXTPICT", 22, 1), ("ALPHA", 23, 1), ("LOWER", 24, 1), ("UPPER", 25, 1),
        ("SPACE", 26, 1), ("IGNORABLE", 27, 1), ("CASED", 28, 1), ("CASEIGN", 29, 1),
        ("WB", 30, 5), ("DIGIT", 35, 4), ("NFC_QC", 39, 2), ("NFD_QC", 41, 2),
        ("NFKD_QC", 43, 2), ("NFKC_QC", 45, 2),
    ]
    bit = {name: (shift, width) for name, shift, width in layout}

    def prop_word(cp):
        w = 0
        def put(name, value):
            nonlocal w
            shift, width = bit[name]
            assert 0 <= value < (1 << width), (name, value)
            w |= value << shift
        put("GC", ud.gc[cp]); put("CCC", ud.ccc[cp]); put("EAW", eaw[cp])
        put("GCB", gcb[cp]); put("INCB", incb[cp])
        put("EXTPICT", emoji["Extended_Pictographic"][cp])
        put("ALPHA", core["Alphabetic"][cp]); put("LOWER", core["Lowercase"][cp])
        put("UPPER", core["Uppercase"][cp]); put("SPACE", plist["White_Space"][cp])
        put("IGNORABLE", core["Default_Ignorable_Code_Point"][cp])
        put("CASED", core["Cased"][cp]); put("CASEIGN", core["Case_Ignorable"][cp])
        put("WB", wb[cp]); put("DIGIT", ud.digit[cp])
        put("NFC_QC", nprops["NFC_QC"][cp]); put("NFD_QC", nprops["NFD_QC"][cp])
        put("NFKD_QC", nprops["NFKD_QC"][cp]); put("NFKC_QC", nprops["NFKC_QC"][cp])
        return (w,)

    prop_idx, prop_rec = intern([prop_word(cp) for cp in range(NCP)])

    # ---- casse ----
    special = {}   # cp -> {"lower": [...], "title": [...], "upper": [...], "fold": [...]}
    for lo, hi, parts in data_lines(path["SpecialCasing.txt"]):
        # champs : lower; title; upper; [condition]
        if len(parts) > 3 and parts[3]:
            continue   # conditionnel : traité dans le code (sigma final, turc)
        entry = special.setdefault(lo, {})
        entry["lower"] = [int(x, 16) for x in parts[0].split()]
        entry["title"] = [int(x, 16) for x in parts[1].split()]
        entry["upper"] = [int(x, 16) for x in parts[2].split()]
    simple_fold = {}
    for lo, hi, parts in data_lines(path["CaseFolding.txt"]):
        status = parts[0]
        seq = [int(x, 16) for x in parts[1].split()]
        if status in ("C", "S"):
            simple_fold[lo] = seq[0]
        elif status == "F":
            special.setdefault(lo, {})["fold"] = seq
        # T (turc) : traité dans le code

    def case_row(cp):
        up, lo_, ti, fo = ud.upper.get(cp, cp), ud.lower.get(cp, cp), ud.title.get(cp, cp), simple_fold.get(cp, cp)
        return (lo_ - cp, up - cp, ti - cp, fo - cp, 1 if cp in special else 0)

    case_idx, case_rec = intern([case_row(cp) for cp in range(NCP)])

    # ---- décompositions (complètes, récursives) ----
    canon_full = {}
    compat_full = {}

    def full(cp, with_compat):
        d = ud.decomp.get(cp)
        if d is None or (d[0] and not with_compat):
            return [cp]
        out = []
        for c in d[1]:
            out.extend(full(c, with_compat))
        return out

    for cp in ud.decomp:
        if not ud.decomp[cp][0]:
            canon_full[cp] = full(cp, False)
        compat_full[cp] = full(cp, True)
    pool = []
    pool_index = {}

    def pool_add(seq):
        key = tuple(seq)
        if key in pool_index:
            return pool_index[key]
        off = len(pool)
        pool.extend(seq)
        pool_index[key] = off
        return off

    def dec_row(cp):
        if cp not in ud.decomp:
            return (0, 0, 0, 0)
        c = canon_full.get(cp)
        k = compat_full[cp]
        oc, lc = (pool_add(c), len(c)) if c else (0, 0)
        return (oc, lc, pool_add(k), len(k))

    dec_idx, dec_rec = intern([dec_row(cp) for cp in range(NCP)])
    assert dec_rec[0] == (0, 0, 0, 0)
    assert dec_idx[0] == 0
    max_canon = max(r[1] for r in dec_rec)
    max_compat = max(r[3] for r in dec_rec)

    # ---- compositions canoniques primaires ----
    excluded = nprops["Full_Composition_Exclusion"]
    pairs = []
    for cp, (compat, seq) in ud.decomp.items():
        if not compat and len(seq) == 2 and not excluded[cp]:
            pairs.append((seq[0], seq[1], cp))
    pairs.sort()
    # invariant utilisé par la composition du C : tout second élément d'une paire
    # primaire a NFC_QC = Maybe (il peut se combiner avec ce qui précède)
    for _, second, _ in pairs:
        assert nprops["NFC_QC"][second] == 1, hex(second)

    # ---- sortie ----
    out = []
    out.append("/* GÉNÉRÉ par tools/gen_unicode.py à partir de l'UCD %s : ne pas éditer. */\n" % args.version)
    major, minor, patch = (int(x) for x in args.version.split("."))
    out.append("#define NOVA_UNICODE_VERSION_MAJOR %d\n#define NOVA_UNICODE_VERSION_MINOR %d\n"
               "#define NOVA_UNICODE_VERSION_PATCH %d\n\n" % (major, minor, patch))

    def defs(prefix, order):
        return "".join("#define %s_%s %d\n" % (prefix, n.upper().replace("_", ""), i) for i, n in enumerate(order))

    out.append("/* disposition du mot de propriétés */\n")
    for name, shift, width in layout:
        out.append("#define PROP_%s_SHIFT %d\n#define PROP_%s_MASK %du\n" % (name, shift, name, (1 << width) - 1))
    out.append("\n")
    out.append(defs("GCB", GCB_ORDER) + "\n" + defs("WB", WB_ORDER) + "\n" + defs("INCB", INCB_ORDER) + "\n")
    out.append("".join("#define GC_%s %d\n" % (n.upper(), i) for i, n in enumerate(GC_ORDER)) + "\n")
    out.append("#define MAX_CANON_DECOMP %d\n#define MAX_COMPAT_DECOMP %d\n\n" % (max_canon, max_compat))

    sizes = {}
    t, sizes["prop"] = emit_trie("PROP", prop_idx)
    out.append(t)
    out.append(c_array("uint64_t", "PROP_REC", [r[0] for r in prop_rec], 4, "0x%xULL"))
    t, sizes["case"] = emit_trie("CASE", case_idx)
    out.append(t)
    out.append("typedef struct { int32_t lower, upper, title, fold; int32_t special; } CaseRec;\n")
    out.append("static const CaseRec CASE_REC[%d] = {\n%s\n};\n" % (
        len(case_rec), ",\n".join("    {%d, %d, %d, %d, %d}" % r for r in case_rec)))
    # correspondances multi-caractères
    out.append("typedef struct {\n    uint32_t cp;\n    uint8_t n_lower, n_title, n_upper, n_fold;\n"
               "    uint32_t lower[3], title[3], upper[3], fold[3];\n} SpecialCase;\n")
    rows = []
    for cp in sorted(special):
        e = special[cp]
        def seqs(name):
            s = e.get(name, [])
            assert len(s) <= 3
            return len(s), (s + [0, 0, 0])[:3]
        nl, l = seqs("lower"); nt, t_ = seqs("title"); nu, u = seqs("upper"); nf, f = seqs("fold")
        rows.append("    {0x%X, %d, %d, %d, %d, {%s}, {%s}, {%s}, {%s}}" % (
            cp, nl, nt, nu, nf, ", ".join("0x%X" % x for x in l), ", ".join("0x%X" % x for x in t_),
            ", ".join("0x%X" % x for x in u), ", ".join("0x%X" % x for x in f)))
    out.append("static const SpecialCase SPECIAL_CASE[%d] = {\n%s\n};\n" % (len(rows), ",\n".join(rows)))
    t, sizes["decomp"] = emit_trie("DECOMP", dec_idx)
    out.append(t)
    out.append("typedef struct { uint16_t canon_off; uint8_t canon_len; uint16_t compat_off; uint8_t compat_len; } DecompRec;\n")
    assert len(pool) < 65536
    out.append("static const DecompRec DECOMP_REC[%d] = {\n%s\n};\n" % (
        len(dec_rec), ",\n".join("    {%d, %d, %d, %d}" % r for r in dec_rec)))
    out.append(c_array("uint32_t", "DECOMP_POOL", pool, 10, "0x%X"))
    out.append("typedef struct { uint32_t first, second, composite; } ComposePair;\n")
    out.append("static const ComposePair COMPOSE[%d] = {\n%s\n};\n" % (
        len(pairs), ",\n".join("    {0x%X, 0x%X, 0x%X}" % p for p in pairs)))

    text = "".join(out)
    with open(args.out, "w", encoding="utf-8") as f:
        f.write(text)
    print("Unicode %s : %d enregistrements de propriétés, %d de casse, %d de décomposition, "
          "%d paires de composition, %d casses spéciales ; %d octets de C" % (
              args.version, len(prop_rec), len(case_rec), len(dec_rec), len(pairs), len(special), len(text)),
          file=sys.stderr)
    print("tries (octets) :", sizes, "; pool :", len(pool), file=sys.stderr)


if __name__ == "__main__":
    main()
