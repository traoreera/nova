# Auto-hébergement : réécrire le compilateur NOVA en NOVA

Évaluation de décembre 2026, sur la base du compilateur Rust actuel
(~25 000 lignes dans `nova-frontend`, ~1 000 dans `nova-cli`) et de NOVA v0.1
avec les chantiers V2.1 à V2.7 de `V0.2.md`.

## Verdict

**Fait (décembre 2026)** : le compilateur NOVA écrit en NOVA (`selfhost/`)
se compile lui-même et atteint un point fixe, voir l'étape 6. L'évaluation
initiale suit.

**Pas encore, mais c'est atteignable.** Le langage sait déjà exprimer
l'essentiel d'un compilateur : enums récursifs via `Box`, `Vec`, `HashMap`,
`StringBuilder`, génériques, interfaces, exceptions, FFI vers C. La seule
fonctionnalité bloquante, les motifs empruntés, est désormais en place, ainsi
que les fichiers, les arguments et le lancement de processus : plus rien
n'empêche de commencer.

## Ce qui fonctionne déjà (vérifié)

| Besoin d'un compilateur | En NOVA aujourd'hui |
|---|---|
| AST récursif | `enum Expr { Num(i64), Add(Box<Expr>, Box<Expr>) }` compile et s'évalue |
| Tables de symboles | `HashMap<K, V>` générique (clés texte, entiers, structs) |
| Listes de nœuds, de tokens | `Vec<T>`, `VecDeque<T>` |
| Émission de l'IR textuel | `StringBuilder::push_str` |
| Lecture du source octet par octet | `mem.str_ptr` + `mem.read<u8>` (dans `unsafe`) |
| Diagnostics, échec d'une phase | exceptions `raise`/`try`/`except`, `Result` et `?` |
| Fichiers, processus (`llvm-as`, `llc`, `cc`) | possible par `@extern("C")` (`fopen`, `system`…), en attendant la std |

## Ce qui bloque

1. ~~**Motifs empruntés dans `match`.**~~ **Résolu** (nova.md §23.1) :
   `match e { Num(n) => … }` sur `e: &Expr` lie `n: &i64` sans déplacer
   l'arbre, et `&mut Expr` lie `&mut i64` pour modifier en place.
2. ~~**`std::filesystem` et arguments de la ligne de commande.**~~ **Résolu**
   (nova.md §23.2) : `std::env::args()` et `std::filesystem` (lecture,
   écriture, répertoires) sur Linux.
3. ~~**Lancement de processus.**~~ **Résolu** (nova.md §23.3) :
   `std::process::Command` lance `llvm-as`, `llc` et `cc`, rend leur code de
   sortie et capture leurs sorties.

Le lexer en NOVA (étape 2 ci-dessous) est fait.

## Ce qui ralentira sans bloquer

- **Pas de closures ni d'itérateurs** (`for x in v` absent) : boucles par
  indice et `Vec::for_each`/`map` avec pointeurs de fonction sans capture.
- **`match` et `if` sont des instructions**, pas des expressions : beaucoup de
  `let mut r = …` suivis d'affectations dans chaque bras.
- **`char` sans conversion vers les entiers** : un lexer travaillera sur des
  octets `u8` et des points de code `u32`.
- **Ownership conservateur** : déplacements partiels refusés, emprunts dans des
  conteneurs qui gèlent le conteneur entier. Manipuler un AST mutable (le
  renommage de `unique`, la normalisation des chemins de `project`) demandera de
  reconstruire des nœuds plutôt que de les modifier en place.
- **Volume** : sans `?` sur les options partout, sans closures ni dérivations
  (`Clone`, `Debug`, `PartialEq`), compter 1,5 à 2 fois plus de lignes que le
  Rust, soit 40 000 à 50 000 lignes de NOVA.

## Démarche proposée

L'amorçage se fait par étapes, le compilateur Rust restant l'« étape 0 »
jusqu'au bout :

1. **Prérequis langage** : motifs empruntés, `std::filesystem`, `argv` et
   `std::process` — faits.
2. **Lexer en NOVA** (`selfhost/lexer.nx`), compilé par le compilateur Rust.
   Critère : sur tous les fichiers de `std/` et `examples/`, il produit
   exactement les mêmes tokens que `lexer.rs` (test de comparaison dans
   `nova-cli/tests`) — **fait**. `selfhost/main.nx <entrée.nx> <sortie>`
   écrit les tokens et diagnostics dans le format de `nova tokens`, et
   `nova-cli/tests/selfhost.rs` compare les deux sorties octet pour octet sur
   `std/`, `examples/`, `selfhost/` et des sources d'erreur. Le port (environ
   1 100 lignes, contre environ 800 de Rust) a fait apparaître deux manques,
   corrigés : le réemprunt implicite d'un `&mut` passé en argument (nova.md
   §23.9) et l'ordre d'évaluation de `return` (§23.10) ; et trois fonctions de
   `std::text` (`byte_at`, `substring`, `StringBuilder::push_byte`).
   Contraintes rencontrées : pas de continuation de ligne hors parenthèses, et
   `return` interdit comme bras-expression d'un `match` (il faut un bloc).
3. **Parseur** (`selfhost/parser.nx`), même critère sur l'AST — **fait**.
   `nova ast <fichier>` (module `ast_dump`, sur `parser::parse_raw`, donc
   avant renommage des liaisons et expansion des interfaces) imprime l'arbre
   un nœud par ligne avec ses positions, puis les diagnostics ;
   `selfhost/main.nx ast <entrée.nx> <sortie>` écrit le même texte. Le test
   compare les deux sur `std/`, `examples/`, `selfhost/`, une source riche en
   erreurs et plus de 500 extraits de source pris dans les tests Rust. Le
   parseur NOVA (environ 2 500 lignes, contre 2 100 de Rust) range l'AST dans
   une arène de nœuds génériques (nom, positions, attributs, enfants). Le
   port a révélé cinq défauts du compilateur, corrigés (nova.md §23.11) : un
   déplacement dans une branche terminée par `return` comptait encore après
   le `if` ; `String.from(&s)` sur un `&string` mesurait la chaîne avec
   `strlen` ; une liaison possédée déclarée hors d'un bras de `match` puis
   affectée dans le bras était détruite à la fin du bras ; le retour anticipé
   de `?` ne détruisait pas les locales ; un motif de structure dans une
   variante sur un sujet temporaire générique (`match v.pop()`) n'extrayait
   pas ses champs.
4. **Phases sémantiques** une à une (`resolve`, `types`, `ownership`, HIR, MIR),
   chacune comparée à la version Rust ; c'est le gros du travail.
   - **`resolve`** (`selfhost/resolve.nx`, environ 1 900 lignes) — **fait**.
     `nova resolve <fichier>` (module `resolve_dump`) écrit la table des
     symboles que `resolve::collect` construit sur l'AST brut d'un fichier :
     structures, enums, interfaces, `impl`, fonctions, méthodes et leur index,
     chaque table triée, puis les diagnostics (sans les résumés d'origine,
     qui relèvent de l'ownership). `selfhost/main.nx resolve` écrit le même
     texte ; le test le compare sur les mêmes sources que le parseur, plus un
     cas riche en diagnostics. Les types sémantiques vivent dans une seconde
     arène (`Ty`), réutilisable par `types`. Le port a révélé un défaut :
     `x.a < y.a` libérait les champs comparés, car `x.a` arrive comme un
     chemin à deux segments et n'était pas reconnu comme un emplacement
     (`types::is_place_expr_with` sait maintenant quelles têtes de chemin
     sont des liaisons).
   - **`unique` et `interfaces`** (`selfhost/unique.nx`,
     `selfhost/interfaces.nx`, sur les outils d'arène de `selfhost/tree.nx`)
     — **faits**. `nova parsed <fichier>` écrit l'arbre que rend
     `parser::parse` pour un fichier seul : liaisons renommées (`x`, `x·2`…),
     méthodes par défaut recopiées dans chaque `impl`, appels
     `Interface::m(x)` et appels sur `self` des copies qualifiés
     (`x.m@Interface`). `selfhost/main.nx parsed` écrit le même texte. Le port
     a révélé deux défauts du générateur : `&&` et `||` évaluaient toujours
     leur opérande droit (`nova.md` §23.12), et le résultat possédé d'un
     appel ignoré en instruction n'était jamais détruit.
   - **`project`** (`selfhost/project.nx`, environ 1 400 lignes) — **fait**.
     `nova project <racine>` charge le projet comme `analyze_project` (fichier
     racine, modules `foo.nx`/`foo/mod.nx`, std), résout les `use` et écrit,
     pour chaque fichier, son chemin et son module, l'AST aux chemins
     qualifiés et ses interfaces visibles, puis les diagnostics de chargement
     et d'import. `selfhost/main.nx project` écrit le même texte ; le test le
     compare sur chaque fichier du dépôt pris comme racine et sur un projet
     de plusieurs fichiers riche en erreurs (module en double, ambigu,
     introuvable, ancienne extension, fichier déjà chargé, import
     introuvable, alias déjà pris). La std est cherchée par `NOVA_STDLIB`
     puis `./std` (pas encore à côté de l'exécutable). Le catalogue des
     symboles s'appuie sur `std::collections::HashMap`, et la std a gagné
     `env::var` et `filesystem::canonicalize` pour l'occasion.
   - **`types`, première partie : programme fusionné et déclarations**
     (`selfhost/types.nx`, environ 1 000 lignes) — **faite**. `nova decls
     <racine>` charge le projet, rassemble la table de chaque fichier
     (`resolve::collect`), les fusionne en un seul programme
     (`Program::merge_file`, avec ses diagnostics de doublons entre modules)
     et écrit ce programme comme `nova resolve`, puis les diagnostics de
     `types::check_declarations` : récursion des valeurs, champs `dyn` par
     valeur, `@repr(C)`, ABI des `@extern`/`@export`, signature de `drop`,
     conformité des `impl Interface`. `selfhost/main.nx decls` écrit le même
     texte. Le port a révélé deux conservatismes de l'ownership (`nova.md`
     §23.13) : une liaison de motif dont le type ne peut contenir de
     référence n'hérite plus des origines du sujet (`v.pop()` rangé dans un
     autre conteneur), et un sujet de `match` sans référence libère ses
     emprunts temporaires avant les bras.
   - **`types`, deuxième partie : corps de fonction** (`selfhost/check.nx`)
     — **fait**. `nova typed <racine>` écrit, pour chaque fichier hors
     `std`, l'environnement de types de `types::check_typed` (une ligne
     `fn clé` par fonction, puis `  liaison : type` triées, clés `@…`
     comprises) puis les diagnostics, déclarations et corps. Le portage du
     `FnChecker` couvre les instructions (`let`, affectations, `if`,
     `while`, `for`, `try`/`except`, `raise`, `unsafe`, `return` et la
     garantie de retour), les littéraux et leur type par défaut, les
     opérateurs, `unify` (adresse → pointeur brut, `&string` → `&str`,
     `&T` → `&dyn I` et `Box<T>` → `Box<dyn I>`, enregistrés `@coerce`),
     les structures, champs, indices, `?`, `as`, les appels de fonctions et
     de variantes, les fonctions comme valeurs, les méthodes (choix du
     créneau inhérent ou d'interface visible `@slot`, appel sur un `T` borné
     `@bound`, fonctions associées, `Box` auto-déréférencée `@autoderef`,
     receveur temporaire, méthodes de `dyn I`), les appels génériques
     (arguments explicites, inférence par les arguments puis le type
     attendu, littéraux différés, instanciation `@inst`, vérification des
     bornes et de `Send`), `match` (motifs imbriqués, de structure, à
     travers une référence, gardes, exhaustivité par l'algorithme d'utilité
     avec témoin) et les builtins `mem.*`. Le test compare, comme les étapes
     précédentes, `std/`, `examples/`, `selfhost/`, les extraits des tests
     Rust et un corpus dédié (`TYPED_CAS`). Le port a révélé trois bugs :
     une comparaison de textes `v.get(i).nom < w.get(j).nom` détruisait les
     chaînes lues à travers une référence (`owned_text_temporary`) ; le
     codegen émettait des `alloca` dans les blocs de boucle, si bien que la
     pile grandissait à chaque tour jusqu'au débordement (`hoist_allocas`
     les remonte tous dans le bloc d'entrée) ; et `parser.nx` ne gardait pas
     le texte des littéraux, si bien que `1i64` était typé `i32`.
   - **`ownership`** (`selfhost/ownership.nx`, environ 4 400 lignes) —
     **fait**. `nova owned <racine>` type d'abord chaque fichier hors `std`
     (s'il y a des diagnostics de types, il n'écrit qu'eux, comme
     `analyze_project` qui s'arrête à cette étape), puis écrit pour chacun
     ses résumés d'origine d'appel triés (`origine clé connu|inconnu
     statique|- args[..] stockés[..]`), ses sites de destruction (`drop
     début fin noms…`, dans l'ordre de destruction) et enfin tous les
     diagnostics d'ownership. Le port reprend l'analyseur complet : états
     des liaisons et leur fusion entre branches, emprunts temporaires et
     persistés avec leurs porteurs (NLL, pré-passe du dernier usage,
     porteurs factices des sujets de `match`), provenance des références
     (paramètre, local, statique, inconnue) et durées de vie de retour,
     résumés d'appel de tous les fichiers (`std` comprise, comme
     `Program::call_origins`), réemprunt implicite, rangement d'un argument
     dans le receveur, gardes et `try`. Les types viennent du `TypeEnv`
     produit par `check.nx`, dont le `Checker` est réutilisé
     (`check::new_checker`). Le test compare `std/`, `examples/`,
     `selfhost/`, les extraits des tests Rust (tout le corpus négatif
     d'ownership compris) et `OWNED_CAS` ; il est passé sans écart, sans
     révéler de bug du compilateur Rust.
   - **HIR et MIR** (`selfhost/hir.nx`, `selfhost/mir.nx`, environ
     2 800 lignes) — **fait**. `nova mir <racine>` (`mir_dump.rs`) écrit,
     pour chaque fichier hors `std` dont le typage et l'ownership passent
     (sinon leurs seuls diagnostics), chaque fonction du HIR (nom MIR,
     `Type::slot` pour une méthode, paramètres) et son MIR : blocs de base
     (` mort` pour un bloc inatteignable), instructions précédées de leur
     contexte d'unwind (`~ drops | cible | return_drops`), terminateurs et
     liaisons à drop flag ; expressions, motifs et types sont écrits comme
     par `nova ast`. Côté NOVA, le HIR est la liste des fonctions sur
     l'arène du parseur ; le MIR abaisse directement les nœuds et ajoute
     dans une copie de l'arène ceux qu'il synthétise (chemins vers les
     liaisons cachées `__nova_*`, emprunts et déréférencements des motifs en
     cascade, désucrage du `for`, opérateurs composés). Le test compare les
     mêmes sources que l'ownership plus `MIR_CAS` (boucles et drop flags,
     motifs gardés, imbriqués et empruntés, `try` imbriqués) ; il est passé
     sans écart. L'étape 4 est terminée.
5. **Codegen** (`selfhost/codegen/`, environ 9 500 lignes en quinze
   modules calqués sur `codegen/*.rs`, et `selfhost/prelude.nx`, le texte du
   préambule IR et du runtime généré) — **fait**. Critère « IR LLVM
   identique à l'octet près » : `nova ir <racine>` écrit l'IR que
   `nova build` passerait à `llvm-as` (ou les diagnostics de la première
   étape qui échoue), `selfhost/main.nx ir` écrit le même texte. Les types
   LLVM sont internés dans une table (`LTy` → indice), les types
   sémantiques restent dans l'arène du `Checker`, et la première erreur de
   codegen arrête la génération comme le `?` côté Rust. Le test
   (`ir_nova_identique_au_rust`) compare les mêmes sources que le MIR plus
   `IR_CAS` (`try_as` de toutes les familles, 128 bits compris, futures
   `async`). Jalon : `selfhost/main.nx` lui-même, compilé par le
   `selfhost`, donne un IR identique à celui du compilateur Rust
   (1,17 million de lignes). Le port a révélé un conservatisme de
   l'ownership, corrigé (`nova.md` §23.19) : une liaison empruntante
   déclarée dans le corps d'une boucle restait vivante jusqu'à la fin de la
   fonction, ce qui interdisait tout `self.x.get(i)` suivi d'une mutation
   de `self` dans un `while` ; un usage dans une boucle ne prolonge plus
   l'emprunt que jusqu'à la fin de cette boucle. Il a aussi fait ajouter
   `Vec::replace`. Contraintes de langage rencontrées : un argument
   `&temporaire` est refusé (d'où `fmt(modèle, Vec<string>)` par valeur et
   des `let` intermédiaires), et `self.a.f(self.b…)` emprunte `self` en
   entier.
6. **Amorçage** (`selfhost/driver.nx`) — **fait**. `selfhost build
   <racine.nx> <sortie>` enchaîne comme `nova build` : IR, `llvm-as`, `llc`,
   puis `cc` pour chaque unité C compagnon du projet (nova.md §23.20) et pour
   la liaison avec les bibliothèques `@link`. Le runtime des futures est
   devenu le compagnon de `std/mod.nx` (`std/mod.c`), si bien que les deux
   pilotes le trouvent par la même règle, sans copie embarquée. Les
   intermédiaires portent le nom du source (`main.ll`) dans un répertoire
   privé : llvm-as inscrit ce nom dans l'objet, et le binaire ne dépend plus
   du nom de la sortie. Résultat : la génération 1 (le compilateur NOVA
   construit par le compilateur Rust), la génération 2 (construite par la
   génération 1) et la génération 3 sont **identiques à l'octet près**
   (environ 7,7 Mo, une quarantaine de secondes par génération). Le test
   `selfhost.rs::amorcage_point_fixe` vérifie le point fixe, puis fait
   construire par la génération 1 un programme avec compagnon C, libm et
   `async`, et un programme invalide. Le compilateur Rust reste la référence
   de chaque étape (les comparaisons `nova tokens` … `nova ir`) ; il peut
   passer en maintenance.

Chaque étape apporte une valeur même si la suite est reportée : l'étape 2 à
elle seule est le meilleur banc d'essai du langage sur un vrai programme.
