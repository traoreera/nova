# Auto-hébergement : réécrire le compilateur NOVA en NOVA

Évaluation de décembre 2026, sur la base du compilateur Rust actuel
(~25 000 lignes dans `nova-frontend`, ~1 000 dans `nova-cli`) et de NOVA v0.1
avec les chantiers V2.1 à V2.7 de `V0.2.md`.

## Verdict

**Pas encore, mais c'est atteignable.** Le langage sait déjà exprimer
l'essentiel d'un compilateur : enums récursifs via `Box`, `Vec`, `HashMap`,
`StringBuilder`, génériques, interfaces, exceptions, FFI vers C. Il manque une
fonctionnalité bloquante (les motifs empruntés) et quelques briques de std ;
sans elles, une réécriture serait soit impossible, soit bien plus longue et
fragile que le code Rust qu'elle remplace.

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

1. **Motifs empruntés dans `match` (bloquant).** `match` ne peut pas inspecter
   une valeur derrière `&` : `match *e { … }` est refusé (« déplacement à travers
   une référence »), et `match e { Expr::Num(n) => … }` sur `e: &Expr` ne lie
   rien. `std/core/option.nx` le documente : toutes ses méthodes consomment
   `self`. Un compilateur parcourt ses arbres par référence en permanence ; sans
   motifs empruntés, chaque inspection détruit l'arbre. Il faut :
   `match e { Num(n) => … }` avec `e: &Expr` liant `n: &i64` (modes de liaison
   par défaut, comme Rust), et l'équivalent `&mut`. Cela touche le typage des
   motifs, l'ownership (les liaisons deviennent des emprunts du sujet) et le
   codegen (adresse du champ au lieu d'une copie).
2. **`std::filesystem` et arguments de la ligne de commande.** V2.4 est prévu
   mais vide ; `main` ne reçoit pas `argv`. Contournable par FFI, mais à faire
   proprement avant d'écrire la CLI.
3. **Lancement de processus.** La CLI appelle `llvm-as`, `llc` et `cc` ;
   `system()` via FFI suffit au début, `std::process` ensuite.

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

1. **Prérequis langage** : motifs empruntés (point 1), puis `std::filesystem`,
   `argv` et `std::process`. Sans eux, ne pas commencer.
2. **Lexer en NOVA** (`selfhost/lexer.nx`), compilé par le compilateur Rust.
   Critère : sur tous les fichiers de `std/` et `examples/`, il produit
   exactement les mêmes tokens que `lexer.rs` (test de comparaison dans
   `nova-cli/tests`).
3. **Parseur**, même critère sur l'AST (sérialisé en texte des deux côtés).
4. **Phases sémantiques** une à une (`resolve`, `types`, `ownership`, HIR, MIR),
   chacune comparée à la version Rust ; c'est le gros du travail.
5. **Codegen** : critère « IR LLVM identique à l'octet près », la méthode déjà
   utilisée pour valider les refactorisations.
6. **Amorçage** : le compilateur NOVA, compilé par le compilateur Rust, se
   compile lui-même ; la seconde génération doit produire un binaire identique
   à la première. Le code Rust passe alors en maintenance.

Chaque étape apporte une valeur même si la suite est reportée : l'étape 2 à
elle seule est le meilleur banc d'essai du langage sur un vrai programme.
