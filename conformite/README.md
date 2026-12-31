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
| `v2_13_iterateurs` | §23.47 `Iterator<T>`, adaptateurs, `for x in iterateur`, itérateur du programme, déduction depuis les bornes |
| `v2_14_format` | §23.48 `format(…)` : `{}`, `{:?}`, largeur/précision/bases, `{nom}`, `Display` du programme |
| `motifs` | §23.1 motifs empruntés, §23.8 imbriqués/structures/gardes, §23.18 plages |
| `declarations` | §23.24 types inconnus, §23.25 position des erreurs du codegen, §23.53 littéral de structure générique attendu, méthodes sur `&&T` |
| `texte_litteraux` | §23.5 comparaisons de textes, §23.22 littéraux préfixés, §23.23 `print`, §22.5/§22.6 entiers, §23.53 littéral à gauche d'un opérateur, conversions `char` ↔ entiers |

## Écarts relevés en écrivant le corpus

Corrigés :

- une exception qu'aucun `except` d'un `try` n'accepte (autre type, ou
  `panic`) quittait la fonction sans détruire les locaux déclarés avant le
  `try` (`mir.rs`, bloc de propagation ; test
  `exceptions.rs::exception_non_appariee_detruit_les_locaux_d_avant_le_try`).
- `print` d'une référence affichait l'adresse, et un `char` non ASCII
  n'était pas affiché (`%lc` sans locale) : §23.23
  (`texte_litteraux/ok_print_references_et_caracteres.nx`).
- un nom de type inconnu n'était pas toujours refusé par le typage
  (`fn f(x: Inconnu)` accepté, `except Inconnu` refusé au seul codegen) :
  §23.24 (`declarations/`).
- les erreurs émises par le codegen n'avaient pas de position (`1:1`) :
  §23.25 (`declarations/ko_erreur_du_codegen_situee.nx`).
- l'aide du diagnostic `Send` (« écrire `impl Interface for Type` ») ne
  convenait pas à une interface structurelle : elle explique maintenant la
  règle (aucune référence dans le type).

Limite restante : une erreur du codegen dans une instance générique est
située dans le gabarit (souvent la std, par exemple `hash_map.nx` pour une
clé `f64`), pas à l'appel qui l'a instanciée.
