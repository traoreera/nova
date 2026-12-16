# NOVA

NOVA est un compilateur expérimental écrit en Rust. Le workspace contient une
CLI, un front-end et une chaîne de génération LLVM. Le langage et le compilateur
ne sont pas encore conformes à toutes les garanties décrites dans
[`nova.md`](nova.md).

## Utilisation

```sh
cargo build -p nova-cli
cargo run -p nova-cli -- check examples/hello.nx
cargo run -p nova-cli -- build examples/hello.nx -o /tmp/hello
cargo run -p nova-cli -- build examples/ffi/with_c.nx -o /tmp/with_c --link examples/ffi/support.c
cargo run -p nova-cli -- build examples/hello.nx -o /tmp/hello_arm --target aarch64-unknown-linux-gnu --cc aarch64-linux-gnu-gcc
cargo run -p nova-cli -- header examples/ffi/library.nx -o library.h
cargo run -p nova-cli -- tokens examples/hello.nx
cargo run -p nova-cli -- ast examples/hello.nx
cargo run -p nova-cli -- resolve examples/hello.nx
cargo run -p nova-cli -- parsed examples/interfaces.nx
cargo run -p nova-cli -- project examples/hello.nx
```

`check` exécute les phases lexicales, syntaxiques et sémantiques. `build` émet
du LLVM IR lorsque la sortie demandée se termine par `.ll`; sinon il tente
d'assembler et de lier un exécutable avec `llvm-as`, `llc` et `cc`.
Lors d'une sortie binaire, `--link` peut être répété pour ajouter des fichiers
C (`.c`), objets (`.o`) ou archives (`.a`). `header` vérifie la source et
génère les déclarations C des fonctions `@export("C")` ainsi que les
structures `@repr(C)` compatibles ; les structures `@align(N)` conservent leur
alignement dans l'en-tête. Les types et champs non représentables en C sont
rejetés avec un diagnostic. Un rappel C se type `extern fn(A) -> R` : la
valeur d'une fonction `@export("C")` (ou `@extern("C")`) en est un, qu'on
passe au C (`qsort(base, n, 8, compare)`) ou qu'on appelle en `unsafe` ;
l'en-tête l'écrit `R (*nom)(A)`. `@link("m")` sur une fonction `@extern`
fait lier `-lm`. `tokens` imprime les tokens du lexer (un par
ligne : genre, début et fin en octets) puis ses diagnostics ; c'est la
référence du lexer écrit en NOVA (`selfhost/lexer.nx`, voir
`docs/auto-hebergement.md`) ; `ast` imprime de même l'arbre syntaxique (un nœud par ligne,
indenté, avec ses positions) puis les diagnostics, référence de
`selfhost/parser.nx` ; `resolve` imprime la table des symboles du fichier
(structures, enums, interfaces, `impl`, signatures), référence de
`selfhost/resolve.nx` ; `parsed` imprime l'arbre après renommage des liaisons
et recopie des méthodes par défaut (`selfhost/unique.nx`,
`selfhost/interfaces.nx`) ; `project` charge le projet entier (modules, std)
et imprime chaque fichier aux chemins qualifiés, ses interfaces visibles et
les diagnostics de chargement et d'import (`selfhost/project.nx`) ; `decls`
fusionne les tables de tous les fichiers du projet et imprime le programme
obtenu puis les diagnostics de vérification des déclarations
(`selfhost/types.nx`).

### Cibles

`--target <triple>` choisit la cible LLVM (`llc -mtriple`) et est écrit dans
l'IR (`target triple`). En v0.1, seules les architectures **64 bits** sont
acceptées (`x86_64`, `aarch64`/`arm64`, `riscv64`, `ppc64`, `s390x`, `wasm64`,
etc.) : `usize`/`isize`, les longueurs de `string`/`&str` et les tags d'enum
sont codés sur 64 bits, donc les triples 32 bits et inconnus sont rejetés
avec un diagnostic. `--cc <commande>` remplace `cc` pour assembler le runtime
async et lier. Le drapeau `--target` n'est transmis à `cc` que pour les
compilateurs compatibles clang ; avec gcc, la cible est déterminée par
l'outilchaîne (préfixe, ex. `aarch64-linux-gnu-gcc`). Sans toolchain croisée
installée, la génération d'objet fonctionne mais la liaison échoue avec le
`.ll` conservé à côté de la sortie.

## Bibliothèque standard

`std/` est chargé automatiquement (module `std`, surchargeable via
`NOVA_STDLIB`) : les `impl` de la std sont enregistrés globalement, donc les
méthodes de `Option`/`Result` sont utilisables sans `use` ; les fonctions
libres s'importent par `use std::<module>` ou chemin qualifié.

```
std/
├── core/         option, result, prelude — types fondamentaux
├── math/         libm (sqrt, sin, exp, ln, pow, floor…) + abs, min, max, clamp, powi
├── collections/  vec (`Vec<T>`), vec_deque (`VecDeque<T>`), hash_map (`HashMap<K, V>`)
├── env/          args() — arguments de la ligne de commande
├── io/           IoError, Done, read_line, read_all — entrée standard et erreurs
├── filesystem/   exists, read_to_string, write, append, create_dir, read_dir… (POSIX)
├── process/      Command (status, output, current_dir, env), exit — lancer des programmes
├── networking/   TcpListener, TcpStream, UdpSocket, SocketAddr — sockets bloquants
├── threading/    threads système : spawn/join, Send, Shared, Mutex, Condition, AtomicI64, Channel
├── crypto/       SHA-224/256/384/512, HMAC-SHA-256/512, to_hex, equal — NOVA pur
└── text/         StringBuilder — chaîne UTF-8 extensible
```

- `std::core::option` — `is_some`, `is_none`, `unwrap_or`, `unwrap`,
  `expect`, `or` sur `Option<T>` ; `flatten` (`Option<Option<T>>` →
  `Option<T>`) ; `transpose` (`Option<Result<T, E>>` → `Result<Option<T>, E>`).
- `std::core::result` — `is_ok`, `is_err`, `unwrap_or`, `unwrap`,
  `expect`, `or`, `ok`, `err` sur `Result<T, E>` ; `transpose`
  (`Result<Option<T>, E>` → `Option<Result<T, E>>`).
- `std::core` — `assert(cond)`, `assert_msg(cond, msg)`.
- `panic(msg)` / `panic()` est un builtin : abandon immédiat
  (`NOVA panic: <msg>` puis abort), les destructeurs du chemin sont
  exécutés et **aucun `except` ne peut l'intercepter**, même sans type.
- `std::math` — sur `f64` : `abs`, `min`, `max`, `clamp`, `powi`, et par la
  libm (`@link("m")`) `sqrt`, `cbrt`, `pow`, `hypot`, `exp`, `exp2`, `ln`,
  `log2`, `log10`, `sin`/`cos`/`tan` et leurs inverses et hyperboliques,
  `floor`, `ceil`, `round`, `trunc`, `fmod` ; constantes `pi()`, `tau()`,
  `e()` ; `is_nan`, `is_finite`
  (NOVA pur, pas de libm ; convertir `f32` via `as`).

- `std::collections::vec::Vec<T>` — `new`, `with_capacity`, `reserve`,
  `push`, `pop`, `len`, `capacity`, `is_empty`, `get`, `get_mut`, `set`,
  `clear`. Le vecteur possède ses éléments (chaque destructeur s'exécute
  une fois) ; `get`/`get_mut`/`set` font `panic` hors bornes. `Vec::new()`
  infère `T` du type attendu : `let v: Vec<i64> = Vec::new()`.
  Exemple : `examples/vec.nx` (`make demo-vec`).
- Pointeurs de fonction `fn(A) -> R` : une fonction nommée est une valeur
  (`let f: fn(i64) -> i64 = double`), appelée par `f(x)`, `(s.op)(x)` ou
  `table[i](x)`. Sans capture ; pas de fonctions génériques, async, extern ni
  unsafe comme valeurs ; pas de callbacks vers C. `Option`/`Result` :
  `map`, `and_then`, `filter`, `map_err`, `unwrap_or_else`, `ok_or` ;
  `Vec` : `for_each`, `map`, `fold`, `any`, `all`, `position`, `retain`,
  `sort_by` (tri stable). Exemple : `examples/fnptr.nx` (`make demo-fnptr`).
- Interfaces (V2.7) : `interface Shape { fn area(&self) -> f64 }`,
  `impl Shape for Circle { … }` et bornes `fn f<T: Shape + Autre>(x: &T)`.
  Dispatch **statique** (monomorphisation, pas de vtable ni de `dyn`) ; une
  interface peut avoir des méthodes par défaut, des paramètres de type
  (`Convert<i64>`), et être implémentée pour un type primitif
  (`impl Ord for i64`) ou de façon conditionnelle (`impl<T: Shape> Shape for
  Pair<T>`). `std::cmp::Ord` (`less` + `greater`, `less_eq`, `greater_eq`,
  `min`, `max` par défaut) est implémentée pour les entiers, flottants et
  `char` ; `Vec<T: Ord>` gagne `sort`, `min`, `max`. Exemple :
  `examples/interfaces.nx` (`make demo-interfaces`).
- Objets-interface (`dyn`) : `&dyn I`, `&mut dyn I`, `Box<dyn I>` (dispatch par
  vtable). `&c` devient `&dyn Shape` là où le type est attendu ; `Box::new(c)`
  devient `Box<dyn Shape>` ; `b.area()` appelle la méthode de l'objet. Seules les
  méthodes `&self`/`&mut self` sans paramètre de type ni `Self` dans la signature
  sont appelables (objet-sûreté) ; un `dyn I` nu (sans `&` ni `Box`) n'a pas de
  taille. `std::boxed::Box<T>` : `new`, `as_ref`, `as_mut`, destructeur ;
  `Vec<Box<dyn Shape>>` range des types différents. Exemple :
  `examples/dyn.nx` (`make demo-dyn`).
- Clause `where` : `fn f<T>(x: &T) where T: A + B`, `impl<T> I for P<T> where T: A`
  (sucre pour les bornes `T: A + B`).
- `std::collections::vec_deque::VecDeque<T>` — file à double entrée (tampon
  circulaire) : `push_back`/`push_front`, `pop_back`/`pop_front`, `get`,
  `get_mut`, `set`, `front`/`back` (+ `_mut`), `clear`, `len`, `capacity`.
  Exemple : `examples/deque.nx` (`make demo-deque`, BFS).
- `std::collections::hash_map::HashMap<K, V>` — `new`, `with_capacity`,
  `insert`, `get`, `get_mut`, `get_or_insert`, `contains_key`, `remove`,
  `clear`, `len`, parcours par cases (`slots`/`occupied`/`key_at`/
  `value_at`). Clés : entiers, bool, char, chaînes (par contenu) et
  structs/enums/tableaux de ces types — hachage et égalité structurels du
  compilateur (`mem.hash<K>`, `mem.equal<K>`), flottants refusés. Exemple :
  `examples/hashmap.nx` (`make demo-hashmap`).
- `std::text::StringBuilder` — `new`, `with_capacity`, `from`, `push_str`,
  `push_code_point` (UTF-8), `len`, `is_empty`, `clear`, `as_str` (vue
  `&str`), `to_string` (copie), `push_byte` ; fonctions `byte_at` (octet
  d'un texte, panique hors limites) et `substring` (copie d'une plage
  d'octets). Exemple : `examples/text.nx` (`make demo-text`).
- Mémoire brute : `mem.alloc/realloc/free/cast/read/write/addr/
  drop_in_place/size_of/align_of` (`unsafe`, index en éléments), et les
  ponts de chaînes `mem.str_ptr/str_len/str_from_raw/string_from_raw`, plus
  le hachage/égalité structurels `mem.hash/equal` (sûrs, par référence).

Les méthodes d'`Option`/`Result` consomment `self` (en v0.1, `match` ne
peut pas inspecter une valeur derrière `&`) ; `map`/`and_then` sont
sans capture (pointeurs de fonction seulement). Une méthode s'appelle sur une liaison, un
champ (`s.items.push(x)`), un indice ou un résultat d'appel
(`v.pop().unwrap_or(0)`). Exemple : `examples/std.nx` (`make demo-std`).
Une référence rendue par une collection (`v.get(0)`, `m.get(&k)`) l'emprunte :
la modifier est refusé tant que la référence est utilisée.

## État et limites connues

- L'analyse ownership utilise NLL : un emprunt `&x`/`&mut x` vit
  jusqu'au dernier usage de la liaison qui le porte (propagé à
  travers les copies de références, les appels résumés, les bras de
  `match` et les conteneurs de références : `v.push(&x)` retient `x`
  tant que `v` vit). Elle reste conservative : les usages en corps de
  boucle et les références à provenance opaque prolongent les emprunts
  jusqu'à la fin du scope. Les résumés d'appels sont approximatifs et
  ce n'est pas une preuve de sûreté mémoire complète — ne pas utiliser
  le compilateur comme telle. Une liaison `&mut T` passée en argument est
  réempruntée et reste utilisable après l'appel quand le résultat ne peut
  pas contenir de référence (nova.md §23.9).
- `match` est une instruction (pas une expression). Les motifs s'imbriquent
  dans les champs de variante (`Ok(Some(x))`, `Some(0)`), filtrent les
  structures (`Point { x, .. }`) et traversent les références ; un sujet
  `&Enum` lie ses champs par référence ; les bras acceptent une garde
  (`Some(x) if x > 0 =>`).
  Les types récursifs par valeur sont rejetés.
- Les génériques utilisateur (`struct Box<T>`, `impl<T>`, `f<T>`) sont
  monomorphisés. Un paramètre de type n'a de méthodes que par ses bornes
  (`T: Interface`) ; sans borne, un `&self` ne peut ni lire ni déplacer un
  champ de type paramètre. Pas de types associés, pas d'héritage d'interface
  (`interface A: B`), pas de `dyn A + B` ni de conversion entre objets-interface. Plusieurs
  interfaces peuvent fournir le même nom de méthode à un type (`Display::fmt`,
  `Debug::fmt`) : `x.m()` vise la méthode inhérente, sinon l'unique interface
  *visible* (déclarée ou importée par `use`) ; en cas d'ambiguïté, appeler
  `Interface::m(x, …)`. Les méthodes de `std::cmp::Ord` (`less`, `min`,
  `max`…) ne sont donc appelables sur un `i64` qu'après `use std::cmp::Ord;`.
  Une interface peut aussi déclarer des **fonctions associées** sans receveur
  (`fn zero() -> Self`, appelées `T::zero()` ou `Type::zero()`), et `impl i64 { … }`
  ajoute des méthodes inhérentes à un type primitif. Un littéral numérique
  passé à un paramètre générique adopte le type attendu (`let b: Box<i64> =
  Box::new(5)`).
- `async`/`await`/`spawn`/`block_on` et les exceptions (`try`/`except`/`raise`)
  sont implémentés via un runtime de fibres ; les fonctions `async` génériques
  sont rejetées (§1650).

## Corpus de conformité

[`conformite/`](conformite/README.md) rassemble un programme accepté ou rejeté
par fichier, pour chaque chantier de la v0.2 (`cargo test -p nova-cli --test
conformite`) ; le compilateur auto-hébergé est comparé au compilateur Rust
sur les mêmes sources.

## Reportés (§22.9)

Les plugins dynamiques, les blocs C++ dans les sources `.nx` et l'intégration
à xcoreRuntime sont explicitement hors du périmètre v0.1 et reportés après la
conformité. Leur statut est documenté dans
[`DYNAMIC_MODULES_CPP.md`](DYNAMIC_MODULES_CPP.md).
