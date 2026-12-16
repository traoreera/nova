# Corpus de conformité

Un programme NOVA par fichier, classé par version puis par chantier
(`V0.2.md`) ou par section de `nova.md` §23. Il est exécuté par
`crates/nova-cli/tests/conformite.rs` (`cargo test -p nova-cli --test
conformite`), et les mêmes sources sont comparées entre le compilateur Rust
et `selfhost/` par `tests/selfhost.rs`.

## Format d'un cas

Le fichier commence par un commentaire qui cite ce qu'il couvre, suivi des
directives :

- `ok_*.nx` : accepté. `nova build` le compile, puis le binaire est exécuté
  dans un répertoire temporaire vide avec les arguments `arg1 arg2`.
  - `// sortie: …` : une ligne de sortie standard attendue, dans l'ordre
    (espaces finaux ignorés ; `// sortie:` seul = ligne vide). `print`
    écrit chaque argument suivi d'une espace.
  - `// code: N` : code de sortie attendu (0 par défaut ; 128 + n pour le
    signal n, donc 134 après un `panic`).
- `ko_*.nx` : rejeté. `nova build -o x.ll` (frontend complet, codegen
  compris) doit échouer sans paniquer, et chaque `// erreur: …` est un
  extrait que les diagnostics doivent contenir.

Chaque chantier V2.1 à V2.8 a au moins un cas `ok_` et un cas `ko_` (le
lanceur le vérifie).

## v0.2

| Répertoire | Couvre |
|---|---|
| `v2_1_ownership` | NLL, `&mut` unique, déplacements, origines des références retournées, drop flags |
| `v2_2_collections` | `Vec`, `VecDeque`, `HashMap`, `StringBuilder`, inférence de `T`, clés hachables |
| `v2_3_panic` | `unwrap`/`expect`/`assert`, `panic` (destructeurs, non interceptable), `raise` scalaire |
| `v2_4_systeme` | `filesystem`, `env`, `process`, `networking` (UDP local), `unsafe` autour du C, `?` |
| `v2_5_fonctions` | pointeurs de fonction, appels indirects, générique comme valeur, combinateurs, `extern fn` |
| `v2_6_threading` | `spawn`/`join`, `Shared`, `Mutex`, `AtomicI64`, `Channel`, `Send` structurel |
| `v2_7_interfaces` | interfaces, défauts, bornes, `where`, fonctions associées, ambiguïté, `dyn`, `Box<dyn>` |
| `v2_8_math_crypto` | `std::math` (libm), SHA-256 et HMAC (vecteurs FIPS/RFC) |
| `motifs` | §23.1 motifs empruntés, §23.8 imbriqués/structures/gardes, §23.18 plages |
| `texte_litteraux` | §23.5 comparaisons de textes, §23.22 littéraux préfixés, §22.5/§22.6 entiers |

## Écarts relevés en écrivant le corpus

Corrigé :

- une exception qu'aucun `except` d'un `try` n'accepte (autre type, ou
  `panic`) quittait la fonction sans détruire les locaux déclarés avant le
  `try` (`mir.rs`, bloc de propagation ; test
  `exceptions.rs::exception_non_appariee_detruit_les_locaux_d_avant_le_try`).

Ouverts (hors corpus tant qu'ils ne sont pas tranchés) :

- `print` d'une référence (`print(v.get(0))`, `print(&s)`) affiche l'adresse,
  pas la valeur : il faut écrire `*r`. Non spécifié.
- un nom de type inconnu n'est pas toujours refusé par le typage :
  `fn f(x: Inconnu)` est accepté, et `except Inconnu` n'échoue qu'au codegen
  (« type 'Inconnu' non supporté par le codegen »).
- les erreurs émises par le codegen n'ont pas de position (`1:1`), par
  exemple `print` d'un tableau.
- l'aide du diagnostic `Send` (« écrire `impl Interface for Type` ») ne
  convient pas à une interface structurelle.
