# Documentation technique du langage NOVA (v0.1)

Ce document décrit le langage NOVA tel qu'implémenté par le compilateur de ce dépôt (front-end Rust + génération LLVM IR). La référence normative reste `nova.md` §22 ; en cas d'écart, la spécification prime et l'implémentation doit être alignée.

## 1. Vue d'ensemble

- Paradigme : impératif, typé statiquement, compilation ahead-of-time vers LLVM IR puis exécutable natif.
- Fichiers source : `.nx`.
- Point d'entrée : `fn main() -> ... { ... }` (le type de retour peut être absent/`void` ou un entier ; le wrapper C retourne `0` pour `void`).
- Pipeline : lexing/parsing -> résolution/imports -> typage -> ownership -> HIR -> MIR -> LLVM IR -> `llvm-as`/`llc`/`cc`.

## 2. Structure lexicale

- Encodage source : UTF-8.
- Les instructions sont terminées par fin de ligne (le lexer émet des tokens `Newline`) ; il n'y a pas de `;` terminateur.
- Commentaires : `//` (ligne) et `/* ... */` (bloc).
- Identifiants : `[A-Za-z_][A-Za-z0-9_]*` (les mots-clés sont réservés).
- Littéraux :
  - entiers : décimal, hexadécimal `0x...`, octal `0o...`, binaire `0b...` (nova.md §23.22), `_` comme séparateur, avec suffixe de type optionnel (`i8`..`i128`, `u8`..`u128`, `isize`, `usize`) ;
  - flottants : décimal, avec suffixe optionnel (`f32`, `f64`) ;
  - booléens : `true`, `false` ;
  - caractères : `'a'` ;
  - chaînes : `"..."`.
- Mots-clés principaux : `fn`, `let`, `mut`, `struct`, `enum`, `type`, `impl`, `mod`, `use`, `as`, `pub`, `unsafe`, `extern`, `return`, `if`, `else`, `match`, `while`, `for`, `in`, `break`, `continue`, `try`, `except`, `raise`, `async`, `await`, `spawn`, `true`, `false`.

## 3. Types

### 3.1 Types primitifs
- Entiers signés/non signés : `i8`, `i16`, `i32`, `i64`, `i128`, `isize`, `u8`, `u16`, `u32`, `u64`, `u128`, `usize`.
- Flottants : `f32`, `f64`.
- `bool`, `char`.
- `string` (possédé) et `&str` (vue empruntée).
- `void` (absence de valeur).

### 3.2 Types composés
- Références : `&T`, `&mut T`.
- Pointeur brut : `*T` (usage restreint/FFI).
- Tableaux : `[T; N]`.
- Tuple/unit : `()` (support interne selon contexte).
- Types nommés/ADT : structures et enums (`Nom`, `Nom<T, ...>`).
- Type futur : `Future<T>` (résultat d'une fonction `async` / `spawn`).

### 3.3 Alias et génériques
- Alias : `type Nom = T;`.
- Paramètres génériques sur structs, enums, fonctions, impl et méthodes : `fn f<T>(x: T) -> T`.
- Les génériques sont monomorphisés. Il n'y a pas de bornes de traits ni de traits.

### 3.4 Conversions
- `as` : conversion explicite entre types numériques compatibles.
- `try_as<T>(expr)` (builtin) : conversion numérique avec vérification d'exactitude/représentabilité.
  - Couverture v0.1 : int↔int, int→float, float→int (jusqu'à 128 bits), float↔float.
  - Retour : `Result<T, ConversionError>`.
  - `ConversionError` : `OutOfRange | Inexact`.
  - Exige un argument de type explicite et une source numérique.
  - La représentabilité exacte est requise (ex. flottant vers entier : valeur finie, dans la plage, sans perte fractionnaire).

## 4. Déclarations

### 4.1 Fonctions
```nova
fn add(a: i64, b: i64) -> i64 {
    return a + b
}
```
- Paramètres typés ; type de retour optionnel (`void` implicite si absent).
- Fonctions `async fn` : retournent une valeur attendable (`Future<T>` au niveau sémantique/runtime).
- Attributs supportés (selon contexte) : `@export("C")`, `@repr(C)`, `@align(N)`.

### 4.2 Variables
```nova
let x: i64 = 1
let mut y = 2
y = y + 1
```
- `let` immutable par défaut ; `let mut` mutable.
- Annotation de type optionnelle quand inférable.

### 4.3 Structures
```nova
struct Point {
    x: i64
    y: i64
}
```
- Littéral : `Point { x: 1, y: 2 }`.
- Accès champ : `p.x`.

### 4.4 Enums
```nova
enum Couleur {
    Rouge
    Rgb(i64, i64, i64)
}
```
- Variantes sans payload ou avec payload positionnel.
- Construction : `Couleur::Rouge`, `Couleur::Rgb(1, 2, 3)`.
- `Option<T>` et `Result<T, E>` sont des enums prédéfinis du cœur (`Some`/`None`, `Ok`/`Err`).

### 4.5 Implémentations et méthodes
```nova
impl Point {
    fn sum(&self) -> i64 {
        return self.x + self.y
    }
}
```
- Receveur : `self`, `&self` ou `&mut self`.
- Appel méthode : `p.sum()`.

## 5. Expressions et instructions

### 5.1 Expressions
- Littéraux, chemins (`nom`, `Type::Variante`, chemins qualifiés).
- Appels : `f(x)`, `obj.m(x)`.
- Opérateurs arithmétiques/logiques/comparaison/affectation : `+ - * / %`, `== != < <= > >=`, `&& || !`, `=`.
- Indexation : `tab[i]`.
- Référence/déréférencement : `&x`, `&mut x`, `*p` (selon règles de type).
- `await expr` dans une fonction `async`.

### 5.2 Contrôle de flux
```nova
if cond { ... } else { ... }

while cond { ... }

for x in iter { ... }

match valeur {
    Some(v) => { print(v) }
    None => { print(0) }
}
```
- `match` est une instruction (pas une expression).
- `break` / `continue` dans les boucles.
- `return expr`.

## 6. Modules et imports

- Déclaration de module : `mod foo;` (résolu vers `foo.nx` ou `foo/mod.nx` selon le chargeur de projet).
- Import : `use chemin::vers::symbole;` et alias `use chemin::vers::symbole as Alias;`.
- Les chemins sont normalisés en chemins qualifiés après résolution.
- La bibliothèque standard `std/` est chargée automatiquement (module `std`, surchargeable via `NOVA_STDLIB`). Les `impl` de `std` sont enregistrées globalement ; les fonctions libres s'importent explicitement (`use std::core::option::flatten;`).

## 7. Ownership, emprunts et destructions

- Modèle : ownership affine avec moves pour les valeurs non `Copy`.
- Une valeur non `Copy` déplacée ne peut plus être utilisée.
- Emprunts : `&T` (partagé) et `&mut T` (exclusif), vérifiés lexicalement.
  - pas d'emprunt mutable simultané avec un autre emprunt actif du même chemin ;
  - un emprunt reste actif jusqu'à la fin de sa portée lexicale (pas de NLL).
- Les destructeurs (`drop`) sont insérés sur les sorties de portée (chemins normaux et de propagation d'exception).
- `panic(...)` provoque un abandon immédiat (pas interceptable par `except`).

Limites connues (v0.1) : analyse conservative (résumés d'appels approximatifs, certains alias/agrégats/indirections non suivis finement, moves partiels/génériques limités). Le compilateur ne constitue pas une preuve formelle de sûreté mémoire.

## 8. Erreurs et exceptions

- `raise expr` lève une exception typée.
- `try { ... } except T as e { ... }` capture par type.
- La propagation traverse les fonctions NOVA (sync/async) avec exécution des destructions le long du chemin.
- Les exceptions sont représentées/propagées explicitement par le compilateur/runtime (pas d'unwinding LLVM natif).
- `panic` est distinct des exceptions : il termine l'exécution.

## 9. Asynchronisme

- `async fn` produit une future paresseuse ; le corps s'exécute lors du sondage/attente.
- `await` attend une future (et cède au runtime selon le modèle de fibres).
- `spawn(future)` planifie une future.
- `block_on(future)` exécute jusqu'à complétion.
- Le runtime async (fibres, ordonnanceur, arguments) est fourni par `std/mod.c`, compagnon C de `std/mod.nx`, et lié aux binaires.

## 10. FFI C et interop

- Export C : `@export("C") fn ...` ou méthode `@export("C")` (nom C non manglé selon la génération d'en-tête/binaire ; les méthodes exportées utilisent `Type_method`, avec receveur pointeur pour `&self`/`&mut self` et valeur pour `self`).
- Représentation/layout : `@repr(C)`, `@align(N)` pour les structures compatibles.
- Génération d'en-tête : `nova header fichier.nx -o fichier.h`.
- Liaison d'unités C/objets/archives : `nova build fichier.nx -o app --link support.c`.
- Unité C compagnon (nova.md §23.20) : `foo.c` (ou `foo/mod.c`) à côté du module `foo.nx` (ou `foo/mod.nx`) est compilé et lié automatiquement ; la std place ainsi son C système dans `std/<module>/mod.c`.
- Les types exposés à l'ABI C doivent être représentables en C ; les cas non supportés sont diagnostiqués.

## 11. Bibliothèque standard (état v0.1)

- `std::core::option` / `std::core::result` : `Option`/`Result` + méthodes (`is_some`, `unwrap_or`, `map` non disponible, etc.) et utilitaires (`flatten`, `transpose`, `ok`/`err`).
- `std::core` : `assert`, `assert_msg`.
- `std::math` : fonctions numériques de base (`abs`, `min`, `max`, `clamp`, `sqrt`, `powi`).
- `panic(msg)` : builtin.
- Modules `collections`, `filesystem`, `networking`, `threading` : implémentés (voir nova.md §23) ; `crypto` : SHA-2 et HMAC en NOVA pur (§23.21).

Exemple (`examples/std.nx`, extrait) :
```nova
use std::core::option::flatten;

fn divide(a: i64, b: i64) -> Result<i64, i64> {
    if b == 0 { return Err(1i64) }
    return Ok(a / b)
}
```

## 12. Compilation et cibles

```sh
nova check fichier.nx
nova build fichier.nx -o sortie.ll
nova build fichier.nx -o programme [--target <triple>] [--cc <cmd>] [--link fichier.c|.o|.a]
nova header fichier.nx -o sortie.h
```
- Sortie `.ll` : émission LLVM IR uniquement.
- Sortie binaire : nécessite `llvm-as`, `llc`, `cc`.
- Cibles : triple LLVM propagé au codegen/`llc`/`cc` (quand compatible). Une `target datalayout` est émise automatiquement pour x86_64, aarch64/arm64, riscv64 et wasm64. v0.1 vise les architectures 64 bits ; les cibles 32 bits/inconnues sont refusées.

## 13. Limites v0.1 (résumé)

- Pas de traits, pas de bornes génériques, pas de closures, pas de collections dynamiques standard.
- `match` instruction uniquement ; motifs limités.
- Ownership/emprunts conservateurs (lexical, pas NLL).
- Certaines formes sont encore diagnostiquées tardivement (codegen) ou incomplètes selon les cas.
- Plugins dynamiques, blocs C++ `.nx`, intégration xcoreRuntime : hors périmètre v0.1 (voir `DYNAMIC_MODULES_CPP.md`).
