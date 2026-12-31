# **NOVA — Spécification technique fondatrice**

Architecture validée

Draft v0.1

Langage compilé natif

**NOVA — Native Optimized Versatile Architecture**

L'objectif est de définir un langage de programmation généraliste, capable de rivaliser avec C++ en performances, tout en étant plus simple à apprendre, à maintenir et à générer avec les LLM.

Les quatre décisions architecturales sont désormais fixées.

| Décision          | Spécification                  |
| ----------------- | ------------------------------ |
| Gestion mémoire   | Hybride : ownership + manuel   |
| Typage            | Statique strict avec inférence |
| Backend           | LLVM                           |
| Cible             | Universelle                    |
| Garbage collector | Aucun                          |
| Runtime           | Minimal et optionnel           |
| Compilation       | Native AOT                     |
| Paradigme         | Multi-paradigme                |

**Principe directeur :** le développeur doit pouvoir écrire du code de haut niveau sans sacrifier le contrôle de bas niveau.

NOVA ne sera ni un Python compilé, ni une copie de Rust avec une syntaxe différente. Il doit avoir son propre modèle de programmation.

## **1. Objectifs et exigences non négociables**

Le langage doit satisfaire les exigences suivantes :

1. Produire du code machine natif.
2. Ne jamais imposer de garbage collector.
3. Garantir une gestion déterministe des ressources.
4. Permettre l'accès direct à la mémoire.
5. Autoriser les optimisations sans coût abstrait.
6. Supporter la programmation système et applicative.
7. Être portable entre architectures matérielles.
8. Avoir une grammaire simple, régulière et prévisible.
9. Être facilement analysable et générable par les LLM.
10. Disposer d'un compilateur capable de détecter les erreurs mémoire à la compilation lorsque c'est possible.

### **Cibles matérielles et logicielles**

- x86-64
- ARM64 / AArch64
- RISC-V
- Linux
- Windows
- macOS
- systèmes embarqués
- bare-metal
- WebAssembly en cible secondaire

La disponibilité réelle de chaque cible dépendra des capacités de LLVM, de la plateforme et des bibliothèques système.

## **2. Principes de conception du langage**

NOVA adopte les conventions suivantes :

| Élément             | Convention          |
| ------------------- | ------------------- |
| Déclaration         | `let`               |
| Variable mutable    | `let mut`           |
| Fonction            | `fn` / `async fn`   |
| Structure           | `struct`            |
| Interface           | `interface`         |
| Implémentation      | `impl`              |
| Module              | `mod`               |
| Import              | `use`               |
| Condition           | `if / else`         |
| Boucle              | `for / while`       |
| Gestion des erreurs | `Result / Option / try / except` |
| Référence           | `&T`                |
| Référence mutable   | `&mut T`            |
| Pointeur brut       | `*const T / *mut T` |
| Bloc dangereux      | `unsafe`            |

Règles syntaxiques :

- Les accolades délimitent les blocs.
- Les parenthèses délimitent les paramètres.
- Les types sont déclarés après `:`.
- Les virgules séparent les éléments.
- Les instructions ne nécessitent pas de point-virgule.
- Les annotations commencent par `@`.
- Les conversions sont explicites.
- Une seule syntaxe est privilégiée pour chaque opération.

### **2.1 Syntaxe de base**

Le fichier fourni au compilateur est la racine du programme. Les sous-modules sont déclarés par `mod nom;` ; `use chemin;` importe un module ou un autre élément. Les blocs sont délimités par `{` et `}` ; une instruction simple se termine par un retour à la ligne, jamais par un point-virgule. Les annotations de type suivent `:`, et le type de retour d'une fonction suit `->`.

```nova
struct Point {
    x: i32,
    y: i32,
}

fn sum(point: Point) -> i32 {
    return point.x + point.y
}

fn main() {
    let origin = Point { x: 0, y: 0 }
    let mut total = sum(origin)

    if total == 0 {
        total = 1
    } else {
        total += 1
    }

    for index in 0..total {
        let doubled = index * 2
    }
}
```

Dans cet exemple, `let` déclare une variable immuable et `let mut` une variable réassignable. Les paramètres et champs déclarent leur type ; le type d'une variable locale peut être inféré depuis son initialiseur. Les formes de `while`, `match`, `enum`, `try/except`, `async fn` et `await` sont illustrées dans leurs sections respectives et définies précisément par la grammaire de la section 22.3.

## **3. Système de typage**

Le typage est statique, strict et avec inférence.

Le compilateur connaît le type de chaque expression avant la génération du code machine.

### **3.1 Types primitifs**

| Famille            | Types                             |
| ------------------ | --------------------------------- |
| Booléen            | `bool`                            |
| Entiers signés     | `i8`, `i16`, `i32`, `i64`, `i128` |
| Entiers non signés | `u8`, `u16`, `u32`, `u64`, `u128` |
| Flottants          | `f32`, `f64`                      |
| Taille mémoire     | `usize`, `isize`                  |
| Caractère          | `char`                            |
| Vide               | `void`                            |

Types composés :

```
let name: string = String.from("NOVA")

let values: [i32; 4] = [10, 20, 30, 40]

let scores: List<f64> = [12.5, 14.0, 18.5]

let user: Option<User> = None
```

Distinction importante :

- `[T; N]` : tableau de taille fixe.
- `List<T>` : collection dynamique.
- `string` : chaîne propriétaire.
- `str` : vue empruntée sur une chaîne.

### **3.2 Conversions**

Aucune conversion numérique implicite entre types de tailles différentes.

```
let a: i32 = 100
let b: i64 = a as i64
```

Une conversion susceptible de perdre des données doit être vérifiable :

```
let result: Result<u8, Error> = value.try_as<u8>()
```

### **3.3 Génériques**

```
fn identity<T>(value: T) -> T {
    return value
}
```

Les génériques sont monomorphisés par défaut : le compilateur produit des versions spécialisées selon les types utilisés.

Cela permet d'éviter un coût de dispatch dynamique systématique.

## **4. Modèle mémoire hybride**

C'est le cœur technique de NOVA.

Le modèle comporte quatre niveaux.

**Niveau 1 — Valeurs automatiques**

Sécurisé

Variables locales, structures et ressources avec destruction déterministe.

**Niveau 2 — Ownership et Borrowing**

Sécurisé

Transfert de propriété, références partagées et références mutables.

**Niveau 3 — Allocateurs**

Contrôle avancé

Heap, Arena, Pool, StackAllocator et allocateurs personnalisés.

**Niveau 4 — Pointeurs bruts**

Unsafe

Manipulation directe des adresses, mémoire matérielle, drivers et FFI.

### **4.1 Ownership**

Chaque valeur propriétaire possède une ressource.

```
fn main() {
    let data = Buffer.new(1024)

    process(data)

    // data ne peut plus être utilisé ici.
}
```

Les types simples comme `i32`, `bool` et les petits types copiables peuvent implémenter `Copy`.

Les autres types sont déplacés par défaut.

### **4.2 Borrowing**

```
fn calculate(data: &Buffer) -> usize {
    return data.length()
}

fn modify(data: &mut Buffer) {
    data.clear()
}
```

Règles fondamentales :

- Plusieurs références immuables simultanées sont autorisées.
- Une référence mutable est exclusive.
- Une référence ne peut pas survivre à son propriétaire.
- Les références invalides sont interdites en mode sûr.
- Les durées de vie sont inférées lorsque possible.

Les annotations de durée de vie explicites seront disponibles lorsque l'inférence ne suffit pas.

### **4.3 Destruction déterministe**

```
struct File {
    handle: FileHandle
}

impl File {
    fn drop(&mut self) {
        system.close(self.handle)
    }
}
```

`drop` est appelé automatiquement à la fin de vie de la valeur propriétaire.

L'ordre de destruction est inverse à l'ordre de construction des ressources locales.

### **4.4 Allocation manuelle**

```
unsafe fn raw_example() {
    let ptr: *mut u8 = mem.alloc(1024)

    mem.write(ptr, 0, 42)

    mem.free(ptr)
}
```

L'API mémoire devra également supporter :

```
mem.alloc(size)
mem.alloc_aligned(size, alignment)
mem.realloc(ptr, new_size)
mem.free(ptr)
```

L'utilisation d'un pointeur brut est toujours soumise aux règles de validité, d'alignement et de durée de vie.

Le compilateur ne prétendra pas garantir la sécurité mémoire à l'intérieur d'un bloc `unsafe`.

### **4.5 Allocateurs personnalisés**

```
fn main() {
    let arena = Arena.new(1024 * 1024)

    let users = arena.alloc<User>(1000)

    // Utilisation des données

    arena.reset()
}
```

Les allocateurs doivent pouvoir être spécialisés pour :

- les applications embarquées ;
- les moteurs de jeux ;
- les serveurs à forte charge ;
- les systèmes temps réel ;
- les traitements scientifiques.

**Exigence :** aucun mécanisme d'allocation implicite ne doit être caché derrière une opération présentée comme gratuite.

## **5. Structures, interfaces et méthodes**

NOVA adopte une programmation orientée données avec méthodes et interfaces.

```
struct User {
    id: u64
    name: string
    age: u32
}

impl User {

    fn new(name: string, age: u32) -> User {
        return User {
            id: 0,
            name: name,
            age: age
        }
    }

    fn is_adult(&self) -> bool {
        return self.age >= 18
    }

    fn set_age(&mut self, age: u32) {
        self.age = age
    }
}
```

### **Interfaces**

```
interface Comparable {
    fn compare(&self, other: &Self) -> i32
}
```

Implémentation :

```
impl Comparable for User {

    fn compare(&self, other: &User) -> i32 {
        return self.age as i32 - other.age as i32
    }
}
```

Décisions :

- Pas d'héritage multiple de classes.
- Composition privilégiée.
- Interfaces pour les comportements.
- Génériques pour la spécialisation statique.
- Dispatch dynamique explicite lorsque nécessaire.

## **6. Fonctions et contrôle du programme**

### **Fonctions**

```
fn add(a: i32, b: i32) -> i32 {
    return a + b
}
```

### **Conditions**

```
if temperature > 40 {
    print("High temperature")
} else {
    print("Normal temperature")
}
```

### **Boucles**

```
for index in 0..100 {
    process(index)
}

while running {
    update()
}
```

### **Match**

```
match result {
    Ok(value) => process(value),
    Err(error) => log(error)
}
```

### **Gestion des erreurs**

NOVA privilégie `Result` et `Option` pour les erreurs attendues et composables :

```
enum Result<T, E> {
    Ok(T),
    Err(E)
}

enum Option<T> {
    Some(T),
    None
}
```

Propagation :

```
fn load_config() -> Result<Config, Error> {
    let file = File.open("config.json")?
    let data = file.read_all()?
    let config = Json.parse<Config>(data)?

    return Ok(config)
}
```

L'opérateur `?` retourne immédiatement l'erreur compatible avec le type de retour de la fonction. Pour les erreurs exceptionnelles, NOVA fournit aussi `raise` et `try/except` ; ces exceptions ne traversent jamais une frontière FFI. Les exceptions étrangères doivent être converties en résultat ou traitées dans un adaptateur C.

```nova
enum ReadError {
    Missing
}

fn load() -> string {
    try {
        raise ReadError::Missing
    }
    except ReadError as error {
        log(error)
        return String.from("fallback")
    }
}
```

## **7. Programmation concurrente**

La concurrence doit être native au langage.

```
fn worker(id: u32) {
    print("Worker:", id)
}

fn main() {
    let first = spawn worker(1)
    let second = spawn worker(2)

    first.join()
    second.join()
}
```

Primitives nécessaires :

| Primitive       | Fonction               |
| --------------- | ---------------------- |
| `Thread`        | Threads système        |
| `Mutex<T>`      | Exclusion mutuelle     |
| `RwLock<T>`     | Lecture/écriture       |
| `Atomic<T>`     | Opérations atomiques   |
| `Channel<T>`    | Communication          |
| `spawn`         | Création de tâche      |
| `join`          | Synchronisation        |
| `async / await` | Fonctions et appels asynchrones |

Une fonction `async fn` retourne une future ; `await` suspend son exécution jusqu'à la disponibilité de son résultat. Un exécuteur de la bibliothèque standard permet de démarrer ces futures depuis une fonction synchrone.

```nova
async fn fetch_value() -> i32 {
    return 42
}

async fn compute() -> i32 {
    return await fetch_value()
}

fn main() {
    let value = block_on(compute())
}
```

Le système de types devra introduire deux propriétés :

- `Send` : une valeur peut être transférée entre threads.
- `Sync` : une valeur peut être partagée entre threads.

Les transferts de propriété devront être vérifiés par le compilateur.

## **8. Programmation bas niveau**

NOVA doit permettre la création de systèmes d'exploitation, de pilotes et de logiciels embarqués.

### **Accès matériel**

```
unsafe fn write_register(address: usize, value: u32) {
    let register = ptr.from_address<volatile u32>(address)

    *register = value
}
```

### **Alignement**

```
@align(64)
struct CacheLine {
    data: [u8; 64]
}
```

### **Représentation mémoire**

```
@repr(C)
struct Packet {
    id: u32
    size: u16
    flags: u16
}
```

### **SIMD**

```
let a: f32x4 = [1.0, 2.0, 3.0, 4.0]
let b: f32x4 = [5.0, 6.0, 7.0, 8.0]

let result = a + b
```

Le compilateur doit pouvoir exploiter les instructions vectorielles disponibles sur la cible.

## **9. Architecture du compilateur**

Le compilateur NOVA sera un projet indépendant du langage lui-même.

Nom provisoire : `novac`.

### **Pipeline de compilation**

**01**

**Source Manager**

Fichiers, imports, diagnostics

**02**

**Lexer**

Tokenisation

**03**

**Parser**

Construction de l'AST

**04**

**Semantic Analyzer**

Types, symboles, interfaces

**05**

**Ownership Analyzer**

Moves, borrows, lifetimes

**06**

**HIR**

Représentation de haut niveau

**07**

**MIR**

Représentation intermédiaire contrôlée

**08**

**Optimizer**

Optimisations indépendantes de la cible

**09**

**LLVM Backend**

IR LLVM, optimisation et codegen

**10**

**Linker**

Exécutable ou bibliothèque native

### **9.1 Lexer et Parser**

Le langage doit posséder une grammaire formelle et déterministe.

Je recommande une grammaire EBNF documentée, sans dépendance à des heuristiques d'interprétation.

Le parser doit produire des diagnostics avec :

- fichier ;
- ligne ;
- colonne ;
- expression concernée ;
- cause ;
- correction suggérée.

### **9.2 AST**

L'AST conserve la structure et les informations de localisation du code source.

Il ne doit pas être directement utilisé comme représentation d'optimisation.

### **9.3 HIR**

HIR normalise les constructions syntaxiques.

Il résout notamment :

- les noms ;
- les imports ;
- les types ;
- les méthodes ;
- les génériques ;
- les interfaces.

### **9.4 MIR**

MIR est la représentation intermédiaire propriétaire de NOVA.

Elle doit rendre explicites :

- les allocations ;
- les déplacements de valeurs ;
- les emprunts ;
- les destructions ;
- les appels ;
- les branches ;
- les opérations mémoire ;
- les effets secondaires.

C'est le composant central pour la vérification mémoire et l'optimisation.

### **9.5 Backend LLVM**

Le backend transforme MIR en LLVM IR.

LLVM gère notamment l'optimisation machine, la sélection d'instructions et les particularités des architectures. NOVA reste responsable de sa sémantique mémoire et de son système de types.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://llvm.org\&sz=32)

LLVM+1



Le backend doit utiliser :

- LLVM IR ;
- Target Triple ;
- Data Layout ;
- LTO ;
- optimisation selon le niveau demandé ;
- génération de code natif.

Le compilateur ne doit pas dépendre des détails internes de LLVM dans sa sémantique publique.

## **10. Architecture des outils**

La distribution NOVA doit fournir plusieurs exécutables.

| Commande    | Responsabilité            |
| ----------- | ------------------------- |
| `novac`     | Compilateur               |
| `nova`      | CLI et gestion de projets |
| `novafmt`   | Formateur                 |
| `novalsp`   | Language Server           |
| `novadoc`   | Documentation             |
| `novapkg`   | Gestionnaire de packages  |
| `novatest`  | Tests                     |
| `novadebug` | Interface de débogage     |

Exemples :

```
nova new my_project
nova build
nova run
nova test
nova check
nova fmt
nova doc
```

Compilation directe :

```
novac main.nx -o app
```

Compilation optimisée :

```
novac main.nx -O3 -o app
```

Compilation croisée :

```
novac main.nx --target aarch64-unknown-linux-gnu
```

## **11. Gestion des modules et packages**

Le fichier passé à la CLI est la racine du programme, et son dossier est la racine de recherche des modules. Les sous-modules sont déclarés explicitement dans le fichier parent ; les chemins de `use` suivent les noms des modules et des éléments, séparés par `::`.

```
my_project/
└── src/
    ├── main.nx
    ├── geometry.nx
    ├── services.nx
    └── services/
        └── database.nx
```

`src/main.nx` déclare les modules enfants ; `services.nx` peut à son tour déclarer `database` :

```nova
mod geometry;
mod services;

use services::database::query as query_db;
```

`mod foo;` charge `foo.nx` ou `foo/mod.nx` depuis le dossier du module parent. Si les deux existent, le compilateur signale une ambiguïté. Les enfants d'un module sont cherchés dans le dossier portant son nom. L'import `use chemin [as alias]` résout exactement un module, type, enum, fonction ou autre élément déclaré ; son nom final, ou l'alias, entre dans la portée.

Les manifestes, dépendances de packages et leur gestionnaire restent reportés ; le contrat minimal de compilation v0.1 n'exige pas `nova.toml`.

## **12. Profil de compilation**

NOVA doit fournir des profils clairement définis.

| Profil         | Utilisation                         |
| -------------- | ----------------------------------- |
| `debug`        | Débogage et diagnostics             |
| `release`      | Optimisation de production          |
| `release-fast` | Compilation rapide et optimisation  |
| `release-size` | Réduction de la taille              |
| `freestanding` | Bare-metal et environnement sans OS |

Les niveaux LLVM usuels pourront être exposés derrière ces profils.

Il faudra également contrôler :

- les vérifications runtime activées ;
- les assertions ;
- les symboles de débogage ;
- les sanitizers ;
- le LTO ;
- les options CPU.

## **13. Compatibilité C et interopérabilité**

NOVA doit préserver la possibilité de réutiliser du code C existant : appeler des bibliothèques C, être appelé depuis C et lier des unités de traduction C dans le même programme. Cette compatibilité repose sur l'ABI C de la cible et ne signifie pas que le compilateur NOVA traduit la syntaxe C.

Exemple :

```
@extern("C")
fn puts(text: *const u8) -> core.ffi.c_int

fn main() {
    unsafe {
        puts(c"Hello from NOVA")
    }
}
```

Le système FFI doit prendre en charge :

- C ABI ;
- structures compatibles C ;
- pointeurs ;
- callbacks au moyen de shims C (les pointeurs de fonction directs sont différés après v0.1) ;
- fonctions étrangères ;
- bibliothèques statiques et dynamiques.

La compatibilité C++ pourra être apportée progressivement à travers des bindings C et des interfaces dédiées.

## **14. Conception orientée LLM**

Cette caractéristique doit être intégrée dès la première version.

NOVA doit être facile à analyser mécaniquement.

Je propose cinq règles.

**Règle 1 — Une déclaration, une intention.**

Éviter les constructions syntaxiques qui ont plusieurs significations selon le contexte.

**Règle 2 — Les types sont explicites aux frontières.**

Les paramètres, les retours et les structures publiques doivent toujours déclarer leurs types.

**Règle 3 — Les effets sont identifiables.**

Les annotations `@effects` permettent de documenter les allocations, les accès réseau, les fichiers et les opérations système.

**Règle 4 — Le code doit être normalisable.**

Le formateur produit une représentation canonique, stable et reproductible.

**Règle 5 — Le compilateur doit exposer ses diagnostics en JSON.**

Exemple de diagnostic :

```
{
  "code": "NOVA-E2001",
  "severity": "error",
  "category": "ownership",
  "message": "Value used after move",
  "file": "src/main.nx",
  "line": 12,
  "column": 5,
  "suggestion": "Borrow the value instead"
}
```

Je recommande également de fournir un export AST/HIR/MIR en JSON, afin que les outils IA puissent analyser le programme sans avoir à reconstruire eux-mêmes toute sa structure.

## **15. Organisation du projet compilateur**

Je recommande d'écrire le compilateur en Rust.

Pas parce que NOVA doit dépendre de Rust, mais parce que Rust offre de bonnes garanties pour construire un compilateur complexe avec une gestion mémoire sûre.

Structure proposée :

```
nova/
│
├── compiler/
│   ├── driver/
│   ├── source/
│   ├── lexer/
│   ├── parser/
│   ├── ast/
│   ├── semantic/
│   ├── types/
│   ├── ownership/
│   ├── hir/
│   ├── mir/
│   ├── optimizer/
│   └── llvm_backend/
│
├── runtime/
│   ├── memory/
│   ├── allocator/
│   ├── collections/
│   ├── io/
│   ├── concurrency/
│   └── panic/
│
├── std/
│   ├── core/
│   ├── collections/
│   ├── filesystem/
│   ├── networking/
│   ├── threading/
│   ├── crypto/
│   └── math/
│
├── tools/
│   ├── formatter/
│   ├── lsp/
│   ├── package_manager/
│   └── documentation/
│
├── tests/
├── examples/
└── docs/
```

## **16. Feuille de route de développement**

Je déconseille de développer simultanément toutes les fonctionnalités. Le modèle mémoire et le système de types doivent être stabilisés avant de construire la bibliothèque standard.

1. **Phase 1 — NOVA Core**

   Priorité absolue
   - Grammaire EBNF.
   - Lexer et parser.
   - AST.
   - Variables et types primitifs.
   - Fonctions.
   - Structures.
   - Conditions et boucles.
   - Génération LLVM élémentaire.

   Résultat : compiler et exécuter les premiers programmes.
2. **Phase 2 — Type System**
   - Inférence de types.
   - Génériques.
   - Interfaces.
   - Enums.
   - Option et Result.
   - Résolution des symboles.

   Résultat : langage statiquement typé exploitable.
3. **Phase 3 — Memory Engine**

   Phase critique
   - Ownership.
   - Move semantics.
   - Borrow checker.
   - Lifetimes.
   - RAII.
   - Allocateurs.
   - Pointeurs bruts.
   - Unsafe.

   Résultat : modèle mémoire complet.
4. **Phase 4 — Runtime et concurrence**
   - Threads.
   - Atomiques.
   - Mutex.
   - Channels.
   - SIMD.
   - Runtime minimal.

   Résultat : applications concurrentes et système.
5. **Phase 5 — Toolchain**
   - Gestionnaire de packages.
   - LSP.
   - Formatter.
   - Debugger.
   - Documentation.
   - FFI C.

   Résultat : environnement de développement complet.
6. **Phase 6 — Universal Targets**
   - Linux.
   - Windows.
   - macOS.
   - ARM64.
   - RISC-V.
   - Bare-metal.
   - WebAssembly.

   Résultat : première version stable et portable.

## **17. Critères d'acceptation technique**

NOVA ne doit pas être déclaré performant ou sûr simplement parce qu'il utilise LLVM ou un système d'ownership.

Il faut des tests mesurables.

| Domaine     | Critère                                       |
| ----------- | --------------------------------------------- |
| Compilation | Compilation déterministe                      |
| Mémoire     | Aucun GC                                      |
| Ownership   | Erreurs de move détectées                     |
| Borrowing   | Références invalides rejetées                 |
| Runtime     | Allocation déterministe                       |
| Performance | Benchmarks comparatifs                        |
| FFI         | Compatibilité C ABI                           |
| Portabilité | Tests sur chaque cible supportée              |
| Concurrence | Tests de course et synchronisation            |
| LLM         | AST/MIR exportables et diagnostics structurés |

Pour les performances, les comparaisons devront inclure C++, Rust et Zig, avec des benchmarks identiques, les mêmes options d'optimisation et des mesures de temps, mémoire et taille binaire.

**Objectif :** atteindre des performances comparables au C++ sur les charges de travail pertinentes. Ce n'est pas une garantie que chaque programme NOVA sera aussi rapide.

## **18. Ce qui ne doit PAS être intégré dans NOVA v1**

Pour éviter un compilateur trop ambitieux dès le départ :

- Pas de garbage collector.
- Pas de réflexion dynamique générale.
- Pas de métaprogrammation arbitraire à l'exécution.
- Pas d'héritage multiple.
- Pas de conversions implicites dangereuses.
- Pas de runtime obligatoire.
- Pas de langage de script intégré.
- Pas de macros complexes avant la stabilisation du parser.
- Pas de système d'exceptions natif comme mécanisme principal.

Ces fonctionnalités pourront être réévaluées ultérieurement.

# **19. Décisions techniques supplémentaires que je recommande de figer**

Il reste cinq décisions importantes qui ne doivent pas être laissées à l'improvisation pendant le développement.

| Sujet               | Proposition                             |
| ------------------- | --------------------------------------- |
| Gestion des chaînes | `String` propriétaire et `str` emprunté |
| Génériques          | Monomorphisation par défaut             |
| Destruction         | RAII déterministe                       |
| Mémoire partagée    | Types explicites et atomiques           |
| Métaprogrammation   | Const evaluation puis macros contrôlées |

Je recommande aussi de séparer strictement trois composants :

1. **NOVA Language** : grammaire et sémantique.
2. **NOVA Compiler** : analyse, vérification et compilation.
3. **NOVA Runtime** : services minimaux facultatifs.

Cette séparation évitera que le langage soit prisonnier de son compilateur ou de son runtime.

## **20. Les références techniques fondatrices**

Quelques références importantes pour concevoir correctement le système :

- LLVM — [LLVM Language Reference](https://llvm.org/docs/LangRef.html?utm_source=chatgpt.com).
- Rust — [References and Borrowing](https://doc.rust-lang.org/stable/book/ch04-02-references-and-borrowing.html?utm_source=chatgpt.com).
- [LLVM Opaque Pointers](https://llvm.org/docs/OpaquePointers.html?utm_source=chatgpt.com) — modèle des pointeurs dans LLVM.

Ces références servent de fondations techniques, pas de modèles à recopier intégralement.

# **21. Vision finale**

# **NOVA**

Write simple. Control everything. Run native.

[Hoe werkt een compiler? Bouw je eigen simpele compiler in C#](https://images.openai.com/static-rsc-4/hjFcfsKny3fndlITXPROc-qS2xTo6AR90KQwffhRAiMRr3n8idq-qZdOJ4K2wyFa5q_cmTwQ0p-x8rDH2O9-rdphfLRkhv03Vp30uhiPdpXyVQ3Cn04sg1H45b9mrPpFqIoZqIvYD0DNrwbRQ4iChKlsLOFs9lO4o5m1Lj1kyN4?purpose=inline)

[hybrit.nl](https://hybrit.nl/blogs/writing-a-simple-compiler/?utm_source=chatgpt.com)

**Simplicité**

Code lisible et prévisible.

**Performance**

Compilation native et optimisation.

**Contrôle**

Mémoire, ressources et matériel.

**Intelligence**

Code conçu pour les humains et les LLM.

### **Ma recommandation stratégique**

Je vois trois caractéristiques qui pourraient rendre NOVA réellement intéressant :

1. **Un langage unique pour tous les niveaux** : du développement applicatif jusqu'au noyau système, sans devoir changer de langage.
2. **Un modèle mémoire hybride** : sécurité automatique dans le code courant, contrôle manuel lorsqu'il est nécessaire.
3. **Une représentation intermédiaire exploitable par l'IA** : le LLM pourrait comprendre les dépendances, les types, les effets et les opérations mémoire sans devoir deviner les intentions du programmeur.

Le troisième point pourrait devenir une vraie différenciation.

La spécification formelle v0.1 et la syntaxe de base étant posées, la prochaine étape recommandée est de valider la grammaire avec des exemples acceptés et rejetés, puis de concevoir le parseur avant de commencer le compilateur.

## **22. Spécification normative de NOVA v0.1**

Cette section transforme les décisions précédentes en règles vérifiables par un compilateur. Les mots **doit**, **ne doit pas** et **peut** sont normatifs. Les exemples des sections précédentes illustrent l'intention ; en cas de divergence, les règles de cette section prévalent.

### **22.1 Périmètre de la version**

NOVA v0.1 spécifie :

- les fichiers source UTF-8, modules et imports ;
- les fonctions, méthodes, structures, enums et paramètres de types ;
- les types primitifs, références, pointeurs bruts et tableaux de taille fixe ;
- les variables locales, appels, expressions, conditions, boucles et `match` ;
- `Option`, `Result`, l'opérateur `?` et les conversions explicites ;
- le déplacement, l'emprunt, la destruction déterministe, les blocs `unsafe` et les exceptions `raise`/`try/except` ;
- les fonctions asynchrones `async fn`, les futures et l'opérateur `await` ;
- une compilation AOT native, avec LLVM comme backend de référence.

Les interfaces et leur dispatch dynamique, les closures, les macros, `List`, SIMD, les allocateurs personnalisés, la réflexion, les packages et la syntaxe de fonctions de type ne font pas partie de la sémantique v0.1. Les modules source déclarés par `mod` et les imports explicites `use` en font partie ; les manifestes et la résolution de dépendances de packages restent hors périmètre. `Option<T>`, `Result<T, E>` et `Future<T>` sont des types génériques intégrés ; les paramètres de types utilisateur sont permis, mais aucun système de contraintes de type ou d'interfaces n'est spécifié en v0.1.

Un compilateur v0.1 doit rejeter toute construction hors périmètre avec un diagnostic, plutôt que de lui attribuer une sémantique implicite.

### **22.2 Conventions lexicales**

- Un fichier est du texte UTF-8. `LF` et `CRLF` représentent le même séparateur de ligne.
- Les identifiants sont ASCII : `[A-Za-z][A-Za-z0-9_]*` ou `_[A-Za-z0-9_]+`. Ils sont sensibles à la casse. Le token `_` seul est réservé au motif joker et ne peut pas être un nom de variable ; `_nom` reste un identifiant ordinaire.
- Les commentaires commencent par `//` et vont jusqu'à la fin de la ligne. Les commentaires de bloc ne sont pas définis en v0.1.
- Les espaces et tabulations séparent les tokens. Le retour à la ligne est un séparateur de déclarations et d'instructions, sauf à l'intérieur de `(...)` et `[...]`, où il est un espace.
- Une instruction simple occupe une seule ligne logique. Les accolades délimitent les corps ; les champs de structure et les bras de `match` peuvent être séparés par des virgules ou des retours à la ligne.
- Le point-virgule n'est pas un terminateur d'instruction en v0.1. Il n'est admis que dans les formes grammaticales qui le déclarent, notamment `[T; N]`, `mod foo;` et `use foo::bar;` ; ailleurs, il doit être rejeté.
- Le début de commentaire `//` est reconnu avant les tokens `/` et `/=` ; le préfixe `c"` est reconnu comme chaîne C avant un identifiant `c` suivi d'une chaîne. Lorsqu'un préfixe est également un token de ponctuation complet, le lexer reconnaît le plus long token valide (`::`, `..`, `->`, `=>`, `==`, `!=`, `<=`, `>=`, `<<`, `>>`, `&&`, `||`, `+=`, `-=`, `*=`, `/=`, `%=`) avant ses préfixes.
- Les entiers décimaux acceptent `_` comme séparateur visuel et un suffixe de type entier. Les flottants décimaux acceptent un point et/ou un exposant, ainsi qu'un suffixe `f32` ou `f64`.
- Les chaînes sont délimitées par `"`, les chaînes C par `c"`, et les caractères par `'`. Les échappements reconnus sont `\\`, `\"`, `\'`, `\n`, `\r`, `\t` et `\0`. Un caractère contient exactement un scalaire Unicode.
- Un littéral de caractère complet (`'x'`) est distingué d'une durée de vie (`'a`) par la présence de l'apostrophe fermante. Le préfixe `c"` est reconnu comme chaîne C uniquement sans espace entre `c` et `"`.
- Les mots-clés réservés comprennent : `as`, `async`, `await`, `bool`, `break`, `char`, `const`, `continue`, `else`, `enum`, `except`, `false`, `fn`, `for`, `if`, `impl`, `in`, `let`, `match`, `mod`, `mut`, `raise`, `return`, `self`, `Self`, `static`, `struct`, `true`, `try`, `type`, `unsafe`, `use`, `void` et `while`.

### **22.3 Grammaire EBNF**

La grammaire ci-dessous décrit les tokens après l'analyse lexicale. Les terminaux entre guillemets sont littéraux ; `{ X }` signifie zéro ou plusieurs répétitions, `X+` une ou plusieurs répétitions, `[ X ]` une partie facultative et `|` une alternative. `NL` désigne un retour à la ligne significatif. Les productions de liste autorisent une virgule finale lorsqu'elle est indiquée.

```ebnf
identifier          = letter, { identifier_continue }
                    | "_", identifier_continue, { identifier_continue } ;
identifier_continue = letter | decimal_digit | "_" ;
letter              = "A" | "B" | "C" | "D" | "E" | "F" | "G" | "H"
                    | "I" | "J" | "K" | "L" | "M" | "N" | "O" | "P"
                    | "Q" | "R" | "S" | "T" | "U" | "V" | "W" | "X"
                    | "Y" | "Z" | "a" | "b" | "c" | "d" | "e" | "f"
                    | "g" | "h" | "i" | "j" | "k" | "l" | "m" | "n"
                    | "o" | "p" | "q" | "r" | "s" | "t" | "u" | "v"
                    | "w" | "x" | "y" | "z" ;
decimal_digit       = "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" ;
decimal_digits      = decimal_digit, { [ "_" ], decimal_digit } ;
integer_literal     = decimal_digits, [ integer_suffix ] ;
integer_suffix      = "i8" | "i16" | "i32" | "i64" | "i128"
                    | "u8" | "u16" | "u32" | "u64" | "u128"
                    | "isize" | "usize" ;
float_literal       = decimal_digits, ".", decimal_digits, [ exponent ], [ float_suffix ]
                    | decimal_digits, exponent, [ float_suffix ]
                    | decimal_digits, float_suffix ;
exponent            = ( "e" | "E" ), [ "+" | "-" ], decimal_digits ;
float_suffix        = "f32" | "f64" ;
string_literal      = DQUOTE, { string_char | escape_sequence }, DQUOTE ;
c_string_literal    = "c", string_literal ;
char_literal        = SQUOTE, ( char_content | escape_sequence ), SQUOTE ;
escape_sequence     = BACKSLASH, escape_code ;
escape_code         = DQUOTE | SQUOTE | BACKSLASH | "n" | "r" | "t" | "0" ;

source_file       = { NL }, [ top_level_item, { NL+, top_level_item } ],
                    { NL }, EOF ;

top_level_item    = mod_decl | use_decl | struct_decl | enum_decl | function_decl | impl_decl ;
mod_decl          = "mod", identifier, ";" ;
use_decl          = "use", path, [ "as", identifier ], ";" ;
path              = identifier, { "::", identifier } ;

struct_decl       = [ attribute_block ], "struct", identifier, [ type_params ], "{", { NL },
                    [ field, { member_sep, field }, [ { NL }, "," ] ],
                    { NL }, "}" ;
field             = identifier, ":", type ;
enum_decl         = "enum", identifier, [ type_params ], "{", { NL },
                    [ variant, { member_sep, variant }, [ { NL }, "," ] ],
                    { NL }, "}" ;
variant           = identifier, [ "(", [ type_list ], ")" ] ;
member_sep        = { NL }, ",", { NL } | NL+ ;

impl_decl         = "impl", [ type_params ], type, "{", { NL },
                    [ method_decl, { NL+, method_decl } ], { NL }, "}" ;
method_decl       = [ attribute_block ], [ "async" ], [ "unsafe" ], "fn", identifier,
                    [ type_params ], "(", [ parameter_list ], ")",
                    [ return_type ], block ;
function_decl    = [ attribute_block ], [ "async" ], [ "unsafe" ], "fn", identifier,
                    [ type_params ], "(", [ parameter_list ], ")",
                    [ return_type ], [ block ] ;
attribute_block  = attribute, { NL+, attribute }, NL+ ;
attribute         = "@", identifier, [ "(", [ attribute_args ], ")" ] ;
attribute_args    = attribute_arg, { ",", attribute_arg }, [ "," ] ;
attribute_arg     = identifier | integer_literal | string_literal ;
parameter_list    = parameter, { ",", parameter }, [ "," ] ;
parameter         = receiver | identifier, ":", type ;
receiver          = "self" | "&", [ lifetime ], [ "mut" ], "self" ;
return_type       = "->", type ;
type_params       = "<", type_param, { ",", type_param }, [ "," ], ">" ;
type_param        = lifetime | identifier ;
type_list         = type, { ",", type }, [ "," ] ;
type_arg_list     = type_arg, { ",", type_arg }, [ "," ] ;
type_arg          = lifetime | type ;
type_args         = "<", type_arg_list, ">" ;

block             = "{", { NL }, [ statement, { NL+, statement } ],
                    { NL }, "}" ;
statement         = let_stmt | assignment | return_stmt | if_stmt
                  | while_stmt | for_stmt | match_stmt | "break"
                  | "continue" | unsafe_block | try_stmt | raise_stmt | expression ;
let_stmt          = "let", [ "mut" ], identifier, [ ":", type ], "=", expression ;
assignment        = place, assignment_op, expression ;
assignment_op     = "=" | "+=" | "-=" | "*=" | "/=" | "%=" ;
return_stmt       = "return", [ expression ] ;
if_stmt           = "if", expression, block, [ "else", ( block | if_stmt ) ] ;
while_stmt        = "while", expression, block ;
for_stmt          = "for", identifier, "in", expression, "..", expression, block ;
unsafe_block      = "unsafe", block ;
try_stmt          = "try", block, NL+, except_clause, { NL+, except_clause } ;
except_clause     = "except", type, [ "as", identifier ], block
                  | "except", block ;
raise_stmt        = "raise", expression ;
match_stmt        = "match", expression, "{", { NL },
                    [ match_arm, { member_sep, match_arm }, [ { NL }, "," ] ],
                    { NL }, "}" ;
match_arm         = pattern, "=>", ( block | expression ) ;
pattern           = "_" | literal | identifier
                  | path, "(", [ pattern_list ], ")" ;
pattern_list      = pattern, { ",", pattern }, [ "," ] ;

type              = "void" | "bool" | "char" | integer_type | float_type
                  | "string" | "str" | "Self" | path, [ type_args ]
                  | "&", [ lifetime ], [ "mut" ], type
                  | "*", ( "const" | "mut" ), type
                  | "[", type, ";", decimal_digits, "]" ;
lifetime          = "'", identifier | "'static" ;
integer_type      = "i8" | "i16" | "i32" | "i64" | "i128"
                  | "u8" | "u16" | "u32" | "u64" | "u128"
                  | "isize" | "usize" ;
float_type        = "f32" | "f64" ;

expression        = logical_or ;
logical_or        = logical_and, { "||", logical_and } ;
logical_and       = comparison, { "&&", comparison } ;
comparison        = bit_or, [ compare_op, bit_or ] ;
compare_op        = "==" | "!=" | "<" | "<=" | ">" | ">=" ;
bit_or            = bit_xor, { "|", bit_xor } ;
bit_xor           = bit_and, { "^", bit_and } ;
bit_and           = shift, { "&", shift } ;
shift             = additive, { ( "<<" | ">>" ), additive } ;
additive          = multiplicative, { ( "+" | "-" ), multiplicative } ;
multiplicative    = unary, { ( "*" | "/" | "%" ), unary } ;
unary             = ( "!" | "-" | "~" | "*" | "&", [ "mut" ] ), unary
                  | "await", unary
                  | postfix ;
postfix           = primary, { call_suffix | field_suffix | index_suffix
                              | "?" | "as", type } ;
call_suffix       = [ type_args ], "(", [ argument_list ], ")" ;
argument_list     = expression, { ",", expression }, [ "," ] ;
field_suffix      = ".", identifier ;
index_suffix      = "[", expression, "]" ;
primary           = literal | path, [ struct_literal ] | "(", expression, ")"
                  | array_literal ;
struct_literal    = "{", { NL }, [ struct_field, { member_sep, struct_field },
                                    [ { NL }, "," ] ], { NL }, "}" ;
struct_field      = identifier, ":", expression ;
array_literal     = "[", [ argument_list ], "]" ;
place             = ( identifier, { field_suffix | index_suffix } )
                  | "*", place ;

literal           = "true" | "false" | integer_literal | float_literal
                  | char_literal | string_literal | c_string_literal ;
```

Les terminaux `DQUOTE`, `SQUOTE` et `BACKSLASH` désignent respectivement les caractères `"`, `'` et `\`. `string_char` et `char_content` représentent un scalaire Unicode quelconque sauf le délimiteur correspondant, `BACKSLASH`, `LF` et `CR`. Le lexer émet un `NL` final si le fichier n'en contient pas déjà un ; les mots-clés sont reconnus après maximalisation d'un identifiant. Les lexèmes `identifier`, `integer_literal`, `float_literal`, `char_literal`, `string_literal` et `c_string_literal` sont donc définis par les productions et conventions ci-dessus. Les listes de paramètres et d'arguments peuvent contenir des retours à la ligne après une virgule. Dans un appel, `<...>` est interprété comme des arguments de types uniquement s'il est suivi directement dans le flux de tokens par `(` ; sinon `<` est un opérateur de comparaison. Dans le contexte d'analyse des arguments de type, un token `>>` peut fournir deux fermetures `>` adjacentes ; dans une expression, il reste l'opérateur de décalage. Les opérateurs binaires d'une même production sont associatifs à gauche ; les opérateurs unaires sont associatifs à droite. `else` appartient au `if` précédent et doit suivre son `}` fermant sur la même ligne. Chaque clause `except` suit le bloc précédent sur une nouvelle ligne ; les clauses d'un `try` appartiennent à ce `try`. Dans l'en-tête de `if`, `while`, `for` et `match`, l'accolade suivant l'expression ouvre toujours le corps ou la liste de bras ; un littéral de structure employé dans cette expression doit donc être parenthésé. Hors de ces en-têtes, `{` après un nom de type ouvre un littéral de structure.

### **22.3.1 Corpus de conformité syntaxique**

Les exemples ci-dessous évaluent l'analyse syntaxique selon les productions précédentes. « Accepté » signifie que l'analyse syntaxique doit réussir ; les exemples rejetés précisent si l'erreur relève du lexer ou du parseur. Les erreurs de typage ou de sémantique sont isolées : leur syntaxe est valide, mais le compilateur doit les rejeter à une étape ultérieure.

#### Exemples acceptés

**C01 — déclarations, blocs et précédence : accepté.** L'expression de `result` se groupe comme `1 + (2 * 3)` selon les niveaux de précédence EBNF.

```nova
fn calculate() -> i32 {
    let result = 1 + 2 * 3
    return result
}
```

**C02 — paramètres génériques, appel générique et comparaison : accepté.** `<i32>` est un argument de type puisque le `(` de l'appel suit la séquence de tokens `>`. L'expression `left < right` est une comparaison.

```nova
fn identity<T>(value: T) -> T {
    return value
}

fn compare(left: i32, right: i32) -> bool {
    let same = identity<i32>(left)
    return same < right
}
```

**C03 — types génériques imbriqués et décalage à droite : accepté syntaxiquement.** Les deux fermetures de `Outer<Inner>` appartiennent aux arguments de type ; `>>` dans `shift` reste un opérateur d'expression.

```nova
fn nested<T>(value: T) -> T {
    return make<Outer<Inner>>(value)
}

fn shift(value: u32) -> u32 {
    return value >> 1
}
```

**C04 — retours à la ligne dans les listes : accepté.** Les retours après les virgules ne terminent pas la liste de paramètres ni celle d'arguments ; les champs de structure peuvent être séparés par des retours à la ligne.

```nova
struct Point {
    x: i32
    y: i32
}

fn sum(
    left: i32,
    right: i32,
) -> i32 {
    return left + right
}

fn make_point() -> Point {
    return Point { x: sum(1, 2), y: 3 }
}
```

**C05 — littéral de structure dans un en-tête : accepté avec parenthèses.** Les parenthèses font de l'initialiseur de `Point` une sous-expression avant l'accolade du corps du `if`.

```nova
fn check() -> bool {
    if (Point { x: 0, y: 0 }).x == 0 {
        return true
    } else {
        return false
    }
}
```

**C06 — rattachement des clauses `else` et `except` : accepté.** `else` suit le `}` du `if` sur la même ligne ; chaque clause `except` commence sur une ligne ultérieure au bloc auquel elle appartient.

```nova
struct Error {
    code: i32,
}

fn fail() {
    raise Error { code: 1 }
}

fn handle() {
    if true {
        fail()
    } else {
        return
    }

    try {
        fail()
    }
    except Error as error {
        let code = error.code
    }
    except {
        return
    }
}
```

**C07 — imports, attributs, méthodes, tableaux fixes, contrôles et tâches asynchrones : accepté syntaxiquement.** Cet exemple exerce notamment les productions `use_decl`, `attribute_block`, `enum_decl`, `impl_decl`, boucles, motifs de variantes, `array_literal`, `unsafe_block`, `async fn`/`await` et déclaration FFI. La résolution de `ready` et la vérification des types relèvent des étapes ultérieures.

```nova
use core::ffi as ffi;

@repr(C)
struct CPoint {
    x: i32,
}

@extern("C")
unsafe fn c_abs(value: i32) -> i32

enum Choice {
    First,
    Second(i32),
}

struct Buffer<T> {
    values: [T; 4],
}

impl<T> Buffer<T> {
    fn first(&self) -> &T {
        return &self.values[0]
    }
}

async fn load() -> i32 {
    return await ready(1)
}

fn control(value: bool) {
    let values = [1, 2, 3]
    let mut index = 0
    while index < 3 {
        if value {
            continue
        }
        index += 1
    }
    for item in 0..3 {
        if item == 2 {
            break
        }
        match item {
            0 => { let selected = true }
            1 => item
            _ => { return }
        }
    }
    match Choice::Second(1) {
        Choice::Second(payload) => { let selected = payload }
        Choice::First => { return }
    }
    unsafe {}
}
```

**C08 — déclaration de module et import d'un élément avec alias : accepté syntaxiquement.** Le parseur reconnaît les déclarations de sous-modules terminées par `;`, les chemins `::` et les imports explicites terminés par `;`.

```nova
mod math;
use math::add as sum;

fn calculate() -> i32 {
    return sum(20, 22)
}
```

#### Exemples rejetés par le lexer ou le parseur

**R01 — séquence d'échappement inconnue : erreur lexicale.** `\q` n'appartient pas aux échappements reconnus ; le lexer doit signaler l'emplacement dans le littéral.

```nova
fn invalid_escape() {
    let text = "\q"
}
```

**R02 — point-virgule : erreur syntaxique.** Un point-virgule ne termine pas une instruction en v0.1.

```nova
fn semicolon() {
    let value = 1;
}
```

**R03 — expression simple coupée par un retour de ligne : erreur syntaxique.** Une instruction simple est limitée à une ligne logique ; le `NL` termine l'initialisation avant `2`.

```nova
fn split_expression() {
    let value = 1 +
        2
}
```

**R04 — comparaisons chaînées : erreur syntaxique.** `comparison` autorise au plus un opérateur de comparaison.

```nova
fn chained(left: i32, middle: i32, right: i32) -> bool {
    return left < middle < right
}
```

**R05 — littéral de structure non parenthésé dans un en-tête : erreur syntaxique.** L'accolade qui suit l'expression d'en-tête ouvre le corps du `if`, et non un littéral de structure.

```nova
fn unparenthesized() -> bool {
    if Point { x: 0, y: 0 }.x == 0 {
        return true
    }
    return false
}
```

**R06 — `else` séparé du `if` : erreur syntaxique.** Le retour à la ligne après l'accolade fermante empêche l'attachement de la clause.

```nova
fn detached_else(value: bool) {
    if value {
        return
    }
    else {
        return
    }
}
```

**R07 — clause `except` sur la même ligne que le bloc : erreur syntaxique.** `try_stmt` exige au moins un `NL` entre le bloc protégé et sa première clause.

```nova
fn detached_except() {
    try { fail() } except Error { return }
}
```

**R08 — `_` comme nom de variable : erreur syntaxique.** Le lexer réserve le token `_` aux motifs ; la production `let_stmt` exige un `identifier` différent.

```nova
fn wildcard_binding() {
    let _ = 1
}
```

**R09 — ancienne déclaration `module path` : erreur syntaxique.** Les noms de modules proviennent désormais des déclarations `mod nom;` faites par leur parent.

```nova
module legacy
```

**R10 — séparateur de chemin à point : erreur syntaxique.** Les chemins qualifiés utilisent `::` ; le point reste réservé à l'accès aux champs et méthodes.

```nova
use core.ffi as ffi;
```

**R11 — point-virgule manquant après `use` : erreur syntaxique.** Une déclaration d'import suit le terminateur requis par le modèle Rust-like.

```nova
use core::ffi as ffi
```

#### Syntaxe valide rejetée à une étape sémantique

**S01 — opérandes de types incompatibles : erreur de typage, pas de syntaxe.** La production `additive` accepte l'expression ; l'opérateur `+` ne permet pas de combiner `bool` et entier.

```nova
fn invalid_addition() {
    let value = true + 1
}
```

**S02 — `await` dans une fonction synchrone : erreur sémantique, pas de syntaxe.** La forme `await expression` est grammaticalement admise ; elle n'est valide que dans une fonction `async` et pour une valeur `Future<T>`.

```nova
fn invalid_await() {
    let value = await 1
}
```

**S03 — champ répété : erreur sémantique, pas de syntaxe.** Le littéral satisfait la production `struct_literal`, mais fournit deux initialisateurs au même champ.

```nova
struct Point {
    x: i32,
}

fn duplicate_field() {
    let point = Point { x: 1, x: 2 }
}
```

### **22.3.2 Audit EBNF et décisions intégrées**

L'audit des conventions lexicales de 22.2, de l'EBNF et du corpus a relevé les points suivants. Les décisions ci-dessous sont intégrées aux conventions lexicales et au contrat d'analyse ; elles ne rajoutent pas de constructions au langage.

**A01 — identifiant joker.** La convention lexicale réserve `_` au motif joker ; l'ancienne production `identifier` autorisait aussi `_` seul, ce qui contredisait `let_stmt`. La définition et l'expression régulière lexicales excluent maintenant `_` seul tout en conservant `_nom` et `__` comme identifiants.

**A02 — point-virgule dans les formes déclaratives.** Le point-virgule est requis dans `[T; N]`, `mod foo;` et `use foo::bar;`, mais ne termine jamais une instruction. La règle lexicale l'admet uniquement dans les formes grammaticales qui le déclarent.

**A03 — maximalisation des opérateurs et délimiteurs.** Sans ordre de reconnaissance, `0..n` pourrait être découpé en deux points de champ, et `::` en deux-points séparés. La règle lexicale impose maintenant la reconnaissance du plus long token de ponctuation valide avant ses préfixes.

**A04 — fermetures génériques et décalage à droite.** Le type imbriqué de `make<Outer<Inner>>(value)` exige deux fermetures `>`, tandis que `>>` est aussi un opérateur lexical de décalage à droite. La règle d'analyse permet maintenant de traiter un token `>>` comme deux fermetures uniquement pendant la lecture de types génériques ; dans une expression, il reste un opérateur. L'appel générique est reconnu si `(` suit immédiatement la liste complète d'arguments de type ; sinon `<` reste une comparaison.

**A05 — accolade d'un littéral de structure dans un en-tête de contrôle.** `primary` autorise `path, [struct_literal]`, tandis que `if_stmt`, `while_stmt`, `for_stmt` et `match_stmt` attendent ensuite un bloc ou les bras de `match`. L'analyse des en-têtes s'arrête maintenant avant l'accolade ouvrant le corps ; un littéral de structure utilisé dans l'expression contrôlée doit être parenthésé.

**A06 — attachement des clauses de contrôle.** Les règles et le corpus confirment deux contraintes distinctes : `else` suit l'accolade fermante du `if` sur la même ligne, alors qu'une clause `except` suit le bloc précédent sur une ligne ultérieure. La comparaison grammaticale comporte au plus un opérateur, donc `a < b < c` est rejeté ; l'appel `f<T>(x)` et la comparaison `a < b` restent distingués par les règles de `postfix` et `comparison`. Ces décisions doivent être préservées par l'analyse syntaxique, notamment lors de la récupération après erreur.

### **22.3.3 Conception du parseur**

#### Flux Lexer, parseur et AST

Le Lexer lit le texte UTF-8 et émet un flux ordonné de tokens : mots-clés, identifiants, littéraux, ponctuation, `NL`, `EOF` et, en cas d'erreur, un token d'erreur associé à son diagnostic. Chaque token porte son lexème brut ou sa valeur décodée et un `Span` source. Un `Span` conserve les offsets d'octets de début (inclus) et de fin (exclu), ainsi que les lignes et colonnes de début et de fin, numérotées à partir de 1 ; une colonne compte un scalaire Unicode, et une tabulation compte une colonne. `CRLF` compte comme un seul séparateur de ligne.

Le Lexer ignore les espaces, tabulations et commentaires `//`, mais préserve les `NL` hors de `(...)` et `[...]` ; dans ces délimiteurs, un retour à la ligne est un espace lexical. Il émet un `NL` final avant `EOF` si la source ne se termine pas déjà par un retour à la ligne. Les tokens d'erreur ne sont pas réinterprétés comme des identifiants ou des littéraux par le parseur.

Le parseur reçoit ce flux sans modifier les lexèmes ni leurs positions. Il construit un AST composé de nœuds de module, déclarations, blocs, instructions, types et expressions ; chaque nœud conserve son `Span`, et les nœuds opérateurs conservent également le span de l'opérateur. L'AST reflète la structure source et précède la résolution des noms, la vérification des types et l'abaissement vers HIR/MIR.

#### Descente récursive des déclarations et instructions

`parse_source_file` consomme les `NL` initiaux, les déclarations de premier niveau séparées par `NL+`, puis `EOF`. `parse_top_level_item` répartit selon le token initial entre `mod`, `use`, `struct`, `enum`, `impl` et `fn` (y compris les attributs, `async` et `unsafe`). Les déclarations `mod` ne sont permises qu'au niveau du fichier et exigent leur point-virgule ; des fonctions dédiées lisent les chemins `::`, signatures, paramètres, types, champs, variantes et listes de types.

`parse_block` consomme `{`, les `NL` initiaux, les instructions séparées par `NL+`, les `NL` finaux et `}`. `parse_statement` choisit la règle correspondant au token initial (`let`, `return`, contrôle, `try`, `raise`, `unsafe`, rupture de boucle ou expression/affectation), puis appelle le parseur d'expressions lorsque nécessaire. Des routines récursives distinctes traitent les blocs, `if`/`else`, boucles, `match` et `try`/`except` ; elles consomment les séparateurs requis sans perdre les `NL` utiles aux constructions qui suivent.

Dans les en-têtes de `if`, `while`, `for` et `match`, l'analyse de l'expression s'arrête sur l'accolade ouvrante de leur corps ou de leurs bras, au niveau courant des délimiteurs. Un littéral de structure dans cette expression doit être parenthésé. Pour `for`, le premier parseur d'expression s'arrête également avant `..`. Le parseur rattache `else` uniquement si ce token suit le `}` de son `if` sans `NL` intermédiaire ; pour `try`, il exige `NL+` avant chaque clause `except` et rattache les clauses au `try` immédiatement précédent.

#### Parseur Pratt des expressions

Le parseur utilise une routine Pratt `parse_expression(min_bp)` pour les expressions. Les opérateurs binaires sont consommés en boucle selon la puissance de liaison ci-dessous, de la plus faible à la plus forte ; les opérateurs d'un même niveau sont associatifs à gauche, sauf les comparaisons, qui ne peuvent pas être chaînées.

| Puissance de liaison | Opérateurs | Règle EBNF |
| -------------------- | ---------- | ---------- |
| 10 | `||` | `logical_or` |
| 20 | `&&` | `logical_and` |
| 30 | `==`, `!=`, `<`, `<=`, `>`, `>=` (non chaînés) | `comparison` |
| 40 | `|` | `bit_or` |
| 50 | `^` | `bit_xor` |
| 60 | `&` | `bit_and` |
| 70 | `<<`, `>>` | `shift` |
| 80 | `+`, `-` | `additive` |
| 90 | `*`, `/`, `%` | `multiplicative` |
| 100 | préfixes `!`, `-`, `~`, `*`, `&`, `&mut`, `await` | `unary` |
| 110 | appel, champ, indice, `?`, `as type` | `postfix` |

Les préfixes appellent récursivement `parse_expression` à leur puissance afin de rester associatifs à droite. Les suffixes postfixés sont analysés en boucle sur l'expression déjà construite ; les expressions primaires (littéraux, chemins, parenthèses et tableaux) constituent les opérandes de départ. Le parseur reconnaît un suffixe générique d'appel uniquement lorsqu'une liste complète `<...>` est immédiatement suivie du token `(` ; sans cette suite, `<` est traité comme opérateur de comparaison. Pendant la lecture d'arguments de type imbriqués, un token `>>` peut être scindé en deux fermetures `>` virtuelles, chacune conservant son sous-span source ; hors de ce contexte, Pratt le consomme comme décalage à droite.

#### Diagnostics et récupération

Chaque diagnostic lexical ou syntaxique respecte le contrat de 9.1 : fichier, ligne, colonne, expression ou construction concernée, cause et correction suggérée. Il porte le span fautif et identifie la phase (`lexicale` ou `syntaxique`) ; le parseur peut préciser le token attendu et le token rencontré. Les erreurs lexicales restent des diagnostics lexicaux et ne sont pas dupliquées comme erreurs de type.

Après une erreur syntaxique, le parseur peut produire un AST partiel pour les outils, mais celui-ci ne peut pas être transmis à la résolution ou à la génération de code. La récupération se synchronise de manière déterministe au prochain séparateur `NL`, `}`, `EOF` ou début d'une déclaration de premier niveau, sans consommer le délimiteur appartenant au contexte appelant. Une erreur de nom, de type, d'ownership ou de sémantique n'est pas produite par le parseur ; elle relève des phases suivantes décrites en 22.8.

### **22.4 Résolution des noms et types**

- Le fichier racine est celui passé au compilateur ; `mod foo;` y déclare un enfant chargé depuis `foo.nx` ou `foo/mod.nx`. Les noms de chemins utilisent `::`. Les déclarations d'un module sont visibles dans ce module ; sans visibilité publique en v0.1, elles peuvent être importées par `use`. Un `use path [as alias];` doit résoudre vers exactement un module, type, enum, fonction, variante ou autre élément ; son nom final, ou l'alias, entre dans la portée. Les déclarations de modules dupliquées ou récursives sont rejetées. Dans une expression, `::` qualifie un chemin de module ou de symbole ; `.` reste réservé aux champs et méthodes d'une valeur. Une résolution ambiguë est une erreur.
- Un nom de fonction est unique dans son espace de noms ; la surcharge de fonctions est interdite. Les noms de champs sont uniques par structure, et les noms de méthodes uniques par type.
- Les noms locaux sont visibles à partir de leur déclaration jusqu'à la fin de leur bloc. Une déclaration locale ne peut pas masquer un paramètre ou une autre déclaration locale encore visible dans le même bloc.
- Les noms de champs, fonctions, types et variantes sont résolus dans des espaces de noms distincts. Un nom non résolu ou ambigu est une erreur de compilation.
- Chaque expression possède exactement un type statique. Les types des champs de structure et des paramètres doivent être déclarés ; une variable locale peut omettre son type si son initialiseur permet de l'inférer. Le type de retour est celui indiqué après `->`, ou `void` si cette annotation est absente.
- Un entier sans suffixe prend le type attendu par son contexte, sinon `i32`. Un flottant sans suffixe prend le type attendu, sinon `f64`. Une constante numérique doit être représentable dans son type, sinon le programme est rejeté.
- `void` n'est permis que comme type de retour. Les fonctions sans flèche retournent `void` et doivent finir sans valeur de retour ; une fonction non-`void` doit retourner une valeur sur chaque chemin d'exécution.
- Une fonction synchrone déclarée `fn f(...) -> T` retourne `T`. Une fonction déclarée `async fn f(...) -> T` expose le type d'appel `Future<T>` ; son corps retourne logiquement `T` et n'est exécuté qu'au premier poll de la future. Les arguments sont évalués au moment de l'appel et leurs valeurs non copiables sont déplacées dans la future. `Future<T>` est un type intégré opaque, non copiable et que le programme ne peut pas construire directement.
- `await expr` est valide uniquement dans une fonction `async` et exige que `expr` ait le type `Future<T>` ; il consomme cette future, suspend la tâche courante jusqu'à sa résolution et produit une valeur de type `T`. Une exception levée pendant son exécution est propagée au point `await`. La bibliothèque standard fournit `block_on(Future<T>) -> T` pour démarrer une future depuis du code synchrone. `spawn(Future<T>) -> Future<T>` est une opération intégrée : elle consomme une future, la soumet immédiatement au pool multi-thread et retourne une future de jointure awaitable. Abandonner une future non soumise l'annule et détruit ses valeurs possédées selon les règles normales ; abandonner une future de jointure détache la tâche, qui termine puis détruit son résultat.
- Pour permettre le transfert structurel sans traits, les paramètres et le résultat de toute fonction `async` doivent être transférables, même si sa future n'est jamais soumise par `spawn`. Sont transférables les booléens, caractères, nombres, `string`, tableaux d'éléments transférables et structures/enums dont tous les champs le sont récursivement. Les références, pointeurs bruts, paramètres génériques non résolus et types opaques non prouvés transférables sont rejetés ; les valeurs d'exception levées dans une fonction `async` doivent également être transférables. Aucun trait utilisateur `Send`/`Sync` ni partage mémoire sûr n'est défini en v0.1.
- `str` est une vue non possédante et ne peut pas être stockée par valeur. Un littéral `"..."` a le type `&'static str` ; un littéral `c"..."` a le type `*const u8`, inclut un octet nul final et ne peut contenir de zéro intérieur. Le pointeur peut être stocké comme valeur brute ; son déréférencement ou son passage à une fonction `extern` exige `unsafe`. Les littéraux de chaîne ne créent pas implicitement de `string` propriétaire ; le prélude fournit `String.from(&str) -> string` pour demander explicitement cette allocation, qui provoque un trap si l'allocation échoue.
- `Option<T>` et `Result<T, E>` sont des enums intégrés équivalents à `Some(T) | None` et `Ok(T) | Err(E)`. Les noms de variantes peuvent être employés sans qualification lorsqu'ils sont non ambigus.
- `raise expr` lève la valeur évaluée de type statique non-`void` de `expr` et quitte immédiatement les blocs actifs jusqu'au premier gestionnaire correspondant ; les appels NOVA propagent cette exception implicitement. `try` est une instruction et exige au moins une clause `except`. `except T as nom` intercepte uniquement une exception dont le type statique est exactement `T` et transfère sa valeur possédée à la liaison `nom`, valide dans le bloc du gestionnaire ; `except T` intercepte le même type sans liaison et détruit sa valeur. Une clause `except` sans type intercepte toute exception et doit être la dernière. Les types ne suivent aucune hiérarchie. Les clauses dupliquées pour un même type et toute clause après une clause générale sont des erreurs. Il n'y a pas de `else` ni de `finally` en v0.1.
- Un `match` sur un enum ou un booléen doit être exhaustif et ne peut pas avoir deux bras couvrant le même cas. `_` couvre les cas restants ; pour les autres types, `_` est obligatoire. Un identifiant de motif désigne une variante sans payload s'il correspond à une variante du type examiné, sinon il déclare une nouvelle liaison. Un `match` consomme sa valeur examinée si son type n'est pas copiable ; un bras lie ses payloads par déplacement. Les motifs empruntés ne sont pas inclus en v0.1.
- Un appel générique doit fournir assez d'informations pour inférer chaque paramètre de type depuis les arguments. Si un paramètre ne peut pas être inféré, l'appel doit fournir les arguments de type explicitement, par exemple `identity<i32>(value)`. La monomorphisation produit une instance par combinaison de types effectivement utilisée.
- Un paramètre de type générique est opaque dans le corps de sa fonction ou de sa structure : il peut être déplacé, emprunté, stocké et passé à une autre fonction générique, mais aucune opération, comparaison ou copie n'est permise sans contrainte de type. Les contraintes génériques ne sont pas définies en v0.1.
- Dans une signature, chaque durée de vie omise sur un paramètre de référence est anonyme et distincte. Une référence de retour doit nommer explicitement sa durée de vie et celle-ci doit être liée à un paramètre emprunté ; seule une méthode qui retourne une référence issue de `self` peut omettre cette annotation, auquel cas la durée de vie du retour est celle du récepteur.
- Les conversions numériques implicites sont interdites. `as` n'est permis que lorsqu'il ne peut pas perdre d'information : élargissement entier de même signe, entier non signé vers un entier signé plus large, `f32` vers `f64`, ou conversion vers le même type. Toute autre conversion numérique doit utiliser `try_as<T>()`, qui réussit uniquement si la valeur est représentable exactement dans `T`, et retourne `Result<T, ConversionError>` ; `ConversionError` est un enum intégré contenant `OutOfRange` et `Inexact`.
- Les opérateurs logiques acceptent uniquement `bool`. `==` et `!=` acceptent deux opérandes du même type scalaire (`bool`, `char`, entier ou flottant) ; `<`, `<=`, `>` et `>=` acceptent deux opérandes du même type entier, flottant ou `char`. Les comparaisons chaînées ne sont pas permises. Les opérateurs `+`, `-`, `*` et `/` exigent deux opérandes du même type numérique ; `%`, `&`, `|`, `^`, `~`, `<<` et `>>` exigent des entiers. `!` exige `bool`, et `-` exige un type numérique signé. Les conversions de pointeurs avec `as` ne sont pas définies en v0.1.
- Une condition `if` ou `while` doit être de type `bool`. Une boucle `for` v0.1 parcourt une plage entière `début..fin` dont la borne finale est exclue ; les deux bornes doivent avoir le même type entier.
- Une structure doit être initialisée avec exactement un initialiseur pour chacun de ses champs. L'ordre des champs dans le littéral n'est pas significatif ; les champs manquants ou dupliqués sont des erreurs. Les paramètres de type d'une structure sont inférés depuis le type attendu ou ses champs ; ils ne sont pas écrits directement dans le littéral.
- Une expression de `match` utilisée comme instruction est évaluée pour ses effets et sa valeur éventuelle est abandonnée ; `match` n'est pas une expression produisant une valeur en v0.1.
- Une méthode est résolue à partir du type statique du récepteur. `self`, `&self` et `&mut self` signifient respectivement réception par valeur, emprunt partagé et emprunt exclusif. L'appel `x.method()` applique automatiquement l'emprunt correspondant au récepteur ; les appels de fonctions ordinaires n'ajoutent jamais d'emprunt implicite.

### **22.5 Valeurs, conversions et comportement des opérations**

- `bool` a exactement les valeurs `true` et `false`. `char` représente un scalaire Unicode. Les chaînes possédées sont en UTF-8. Un littéral de tableau infère `[T; N]` à partir de ses éléments ; tous ses éléments doivent avoir le même type et le nombre d'éléments est `N`. Un tableau vide exige un type et une taille déduits de son contexte.
- Les entiers ont une largeur fixe ; `usize` et `isize` ont la largeur d'un pointeur sur la cible. Les entiers utilisent la représentation binaire complément à deux.
- L'addition, la soustraction, la multiplication et la négation entières sont définies modulo `2^N` pour une largeur de `N` bits. La division signée tronque vers zéro et le reste a le signe du dividende. Les décalages exigent un compte inférieur à la largeur de l'opérande ; une division par zéro, un décalage hors plage ou `MIN / -1` provoque un trap déterministe. Un trap termine immédiatement le programme sans déroulement de pile ni appel des destructeurs ; le compilateur ne peut pas supposer que ces cas ne se produisent pas.
- Les flottants suivent IEEE 754 pour la cible choisie. `NaN` n'est égal à aucune valeur, y compris lui-même. Les options d'optimisation ne doivent pas remplacer ces règles par des hypothèses de type « fast math » non demandées.
- L'indexation d'un tableau est vérifiée à l'exécution en mode sûr. Un indice hors limites provoque un trap. Les tableaux ont une taille déterminée à la compilation et ne réalisent pas d'allocation implicite.
- L'évaluation des opérandes est de gauche à droite. `&&` et `||` court-circuitent leur opérande droit. Les arguments d'une fonction sont évalués de gauche à droite avant l'entrée dans la fonction.
- Les opérations sur les bits sont définies sur la représentation entière en complément à deux. Le décalage à droite est arithmétique pour les types signés et logique pour les types non signés. Les affectations composées ont le même résultat que l'opération correspondante suivie d'une affectation ; leur place et ses indices sont évalués une seule fois.
- `?` est défini uniquement pour `Result` et `Option`. Dans une fonction retournant `Result<T, E>`, `expr?` extrait `Ok(v)` ou retourne immédiatement `Err(e)` ; le type d'erreur doit être exactement `E`. Dans une fonction retournant `Option<T>`, il extrait `Some(v)` ou retourne immédiatement `None`. Tout autre emploi est une erreur de typage.
- Lorsqu'une exception est levée, les variables locales possédées des blocs quittés sont détruites dans l'ordre inverse de leur initialisation avant l'entrée dans le gestionnaire. Une exception levée depuis un gestionnaire se propage vers le gestionnaire extérieur. Un trap défini par la spécification n'est pas une exception et ne peut pas être intercepté par `try/except`.

### **22.6 Ownership, emprunts et destruction**

- Toute variable est immuable par défaut. Seule une variable déclarée `let mut` peut être réassignée ou empruntée par `&mut`.
- Les valeurs scalaires `bool`, `char`, les types entiers, les flottants, les pointeurs bruts et les références partagées sont copiables. Les références mutables, `string`, les enums et les structures ne sont pas copiables en v0.1 ; les tableaux sont copiables uniquement si leur élément est copiable. Il n'existe pas d'implémentation utilisateur de `Copy` en v0.1.
- Une valeur non copiable est déplacée lorsqu'elle est initialisée dans une autre variable, passée à un paramètre par valeur, retournée ou insérée dans un autre objet. Après un déplacement, son nom source ne peut plus être lu, déplacé ou emprunté. Un déplacement partiel depuis un champ ou un indice est interdit.
- Une affectation à une variable propriétaire déjà initialisée évalue d'abord la nouvelle valeur, détruit ensuite l'ancienne, puis place la nouvelle. L'affectation à un champ ou un indice exige que la base soit mutable et que l'accès soit valide.
- `&x` crée un emprunt partagé ; plusieurs emprunts partagés peuvent coexister. `&mut x` crée un emprunt exclusif et exige que `x` soit mutable. Tant qu'un emprunt est actif, son propriétaire ne peut pas être déplacé ni modifié ; pendant un emprunt exclusif, aucun autre accès (lecture ou écriture) au propriétaire n'est permis.
- Pour rendre le contrôle v0.1 déterministe, un emprunt local reste actif jusqu'à la fin du bloc lexical de la variable référence, et non seulement jusqu'à sa dernière lecture. Les emprunts temporaires créés pour un appel de méthode ou de fonction expirent à la fin de cet appel, sauf si la valeur retournée porte explicitement la durée de vie empruntée.
- Une référence ne peut jamais survivre à la valeur qu'elle référence. Une référence vers une variable locale ne peut pas être retournée ni stockée dans une valeur qui sort du bloc propriétaire. Une référence vers un paramètre peut être retournée ou stockée dans un type portant la même durée de vie nommée, à condition que l'analyse prouve qu'elle ne dépasse pas le propriétaire. Toute fonction qui retourne une référence doit déclarer une durée de vie nommée dans sa signature ; cette durée doit être celle d'un paramètre emprunté (ou `'static` pour une donnée statique). Les annotations ne peuvent pas rendre valide une référence qui survivrait à son propriétaire.
- L'ordre de destruction est déterministe : les variables locales sont détruites dans l'ordre inverse de leur initialisation ; les champs d'une valeur sont détruits dans l'ordre inverse de leur déclaration. Un unique `drop(&mut self)` défini pour un type est appelé exactement une fois avant la destruction de ses champs ; l'appel explicite à `drop` est interdit. Un type qui définit `drop` ne peut pas être déplacé partiellement. Une variable déplacée peut être réinitialisée avant toute nouvelle lecture.
- Tous les chemins de sortie d'un bloc détruisent les valeurs locales encore possédées par ce bloc. Les temporaires et valeurs d'expression abandonnées sont détruits à la fin de l'instruction logique. `return`, `break` et `continue` déclenchent les destructions des blocs quittés avant le transfert de contrôle.
- `raise` déroule les blocs NOVA actifs et exécute leurs destructions selon l'ordre défini avant de chercher un gestionnaire. Les destructeurs ne peuvent pas lever une exception ; une tentative provoque un trap. Si aucune clause ne la capture, l'exception non gérée termine le programme avec un diagnostic. Ce déroulement ne s'applique pas aux traps, qui terminent immédiatement sans destruction.
- Les règles d'ownership s'appliquent aux types sûrs et aux références même si le programme contient du code `unsafe`. Les pointeurs bruts peuvent être copiés, mais leur déréférencement et leur conversion depuis une adresse exigent un bloc `unsafe`. L'arithmétique de pointeurs n'est pas définie par les opérateurs v0.1.
- À l'intérieur d'un bloc `unsafe`, le programmeur est responsable de la validité, de l'alignement, de l'initialisation, de l'aliasing et de la durée de vie des pointeurs. Une violation peut produire un comportement indéfini ; le compilateur ne promet aucune garantie de sûreté pour ces opérations.

### **22.7 Fonctions, erreurs et ABI**

- Les arguments sont passés par valeur par défaut. Les signatures `&T` et `&mut T` indiquent explicitement les emprunts ; aucun passage par référence caché n'a lieu pour une fonction ordinaire.
- Les fonctions non `void` doivent retourner une valeur conforme à leur type déclaré sur tous les chemins. Une fonction `main` sans paramètres peut retourner `void` (code de sortie zéro) ou `i32` (code de sortie fourni par le programme).
- Une fonction `async fn` doit retourner une valeur conforme au type déclaré sur chaque chemin normal ; son appel produit une `Future<T>` et son corps ne commence qu'au poll. `await` est interdit dans une fonction synchrone. Une fonction asynchrone ne peut pas être déclarée `@extern("C")` ou `@export("C")`.
- Le pool exécute les futures soumises par `spawn` sur des workers concurrents. Le `Future<T>` rendu est un handle awaitable ; `await` y attend le résultat ou propage l'exception de la tâche. Abandonner ce handle détache la tâche, qui continue jusqu'à sa terminaison et détruit son résultat ; l'ordre des effets externes entre tâches distinctes n'est pas garanti. Le runtime conserve la propriété des tâches détachées jusqu'à leur fin.
- Une fonction marquée `unsafe` ne peut être appelée que depuis un bloc `unsafe`. Dans son corps, les opérations dangereuses sont permises sans bloc supplémentaire ; sa documentation doit préciser les préconditions nécessaires. `break` et `continue` ne sont valides qu'à l'intérieur d'une boucle.
- `@extern("C")` déclare une fonction C importée sans corps, tandis que `@export("C")` marque une fonction NOVA avec corps dont le symbole et la convention d'appel sont exportés selon l'ABI C de la cible. Un appel à une fonction importée exige un bloc `unsafe`. Le compilateur doit pouvoir produire les déclarations C des fonctions exportées. Les unités de traduction C existantes restent compilées par un compilateur C et peuvent être liées au même programme ; NOVA ne traduit pas le langage C et ne garantit pas la compatibilité source.
- Les types ABI C permis sont `void` en retour, `bool` correspondant au `_Bool` de la cible, les pointeurs bruts vers des types ABI C, les flottants, les types entiers de `core.ffi` correspondant exactement aux types entiers C de la cible, et les structures sans génériques marquées `@repr(C)` dont chaque champ est ABI-compatible. `core.ffi` fournit au minimum les alias `c_char`, `c_schar`, `c_uchar`, `c_short`, `c_ushort`, `c_int`, `c_uint`, `c_long`, `c_ulong`, `c_longlong`, `c_ulonglong`, `size_t` et `ptrdiff_t`. Le type NOVA `char` (scalaire Unicode), `string`, `str`, les références, les enums et les types génériques ne sont pas ABI-compatibles C. Les fonctions C variadiques et l'analyse automatique des en-têtes ne sont pas spécifiées en v0.1 ; les déclarations FFI sont écrites ou générées explicitement.
- `@repr(C)` est permis sur une structure sans paramètres de types. Il impose l'ordre des champs et leur disposition selon l'ABI C de la cible. `@align(N)` exige que `N` soit une puissance de deux valide pour la cible. Toute autre annotation est rejetée en v0.1.
- `@extern("C")` est la seule annotation d'attribut autorisée sur une fonction sans corps ; une fonction sans `@extern` doit avoir un corps. `@export("C")` exige un corps. `@repr(C)` et `@align(N)` ne s'appliquent qu'aux structures ; aucune annotation inconnue ou dupliquée n'est permise. Les attributs précèdent la déclaration sur une ligne séparée. `c"..."` fournit le pointeur nul-terminé requis par les fonctions C qui attendent une chaîne C.
- Aucune exception NOVA ou étrangère ne peut traverser une frontière C, qu'il s'agisse d'un appel importé, d'une fonction exportée ou d'un callback. Une exception non interceptée qui atteint une telle frontière termine le programme avec un diagnostic ; les exceptions d'une bibliothèque C++ doivent être converties dans un adaptateur compilé selon son ABI.

### **22.8 Règles de compilation et conformité**

1. Le compilateur lit les fichiers comme des unités UTF-8, attribue à chaque token une position source et produit des diagnostics localisés.
2. Il analyse la grammaire, résout modules et symboles, vérifie les types, puis effectue l'analyse de moves, d'emprunts et de destructions. Une erreur à une étape interdit la génération d'un exécutable.
3. La génération de code ne commence qu'après validation sémantique. Le compilateur abaisse les destructions et les vérifications de limites vers une représentation intermédiaire avant de produire le LLVM IR.
4. Une construction sûre acceptée ne doit pas introduire de comportement indéfini mémoire. Les traps définis par cette spécification restent observables dans tous les profils ; les optimisations ne peuvent pas les supprimer ni en changer le sens.
5. Aucune allocation dynamique ne peut être introduite silencieusement par une conversion, une copie ou une opération qui ne l'annonce pas dans son API. En particulier, convertir `&str` en `string` exige une opération explicite de la bibliothèque standard.
6. Pour une même version du compilateur, les mêmes sources, options et cible doivent produire le même résultat observable, sauf l'ordre des effets externes émis par des tâches `spawn` distinctes, qui n'est pas garanti ; l'ordre des opérations au sein d'une tâche reste préservé. Les options liées à la cible doivent être explicites et ne peuvent pas modifier la sémantique abstraite définie ci-dessus.
7. Le compilateur doit diagnostiquer au minimum : erreurs lexicales et syntaxiques, noms inconnus ou ambigus, types incompatibles, conversions interdites, utilisation après déplacement, conflit d'emprunts, référence échappant à son propriétaire, `match` non exhaustif, gestionnaire `except` invalide, `await` hors fonction asynchrone, signature non ABI-compatible et appel `unsafe` hors bloc `unsafe`.

La conformité v0.1 signifie qu'un programme dans le périmètre et accepté par le compilateur respecte ces règles. Elle ne constitue pas une garantie contre les erreurs introduites par des blocs `unsafe`, les fonctions étrangères ou les défauts de l'environnement d'exécution.

### **22.9 Décisions reportées**

Les choix suivants restent hors de cette spécification et doivent être définis avant leur implémentation : contraintes et interfaces génériques, traits `Send`/`Sync`, durée de vie inférée plus précise que les règles conservatrices ci-dessus, closures et mémoire partagée sûre, callbacks C par pointeur de fonction, fonctions C variadiques, collections dynamiques, allocateurs, mécanisme distinct de panic, format des packages et manifestes, système de build complet et garanties de stabilité ABI. Le modèle minimal de modules source (`mod`, chemins `::`, fichiers `.nx`) est défini en sections 11 et 22.2–22.4. Le transfert structurel des futures, `spawn` et l'ordonnancement concurrent sont définis en 22.4, 22.7 et 22.8 ; ils ne supposent aucun trait `Send`/`Sync` utilisateur ni partage mémoire sûr.


## **23. Sémantiques adoptées en v0.2**

Cette section fige, une à une, les sémantiques ajoutées après v0.1. Elle complète §22 sans en modifier les règles, sauf mention explicite.

### **23.1 Motifs empruntés**

Un `match` dont le sujet est de type `&E` ou `&mut E`, où `E` est un enum, filtre la valeur référencée sans la déplacer :

- les motifs s'écrivent comme sur un sujet `E` (`Some(v)`, `Leaf(x)`, `_`) et l'exhaustivité est vérifiée sur `E` ;
- un champ de payload lié par un motif a le type `&T` si le sujet est `&E`, `&mut T` si le sujet est `&mut E`, où `T` est le type déclaré du champ ; la liaison désigne le champ en place, sans copie ;
- le sujet n'est ni déplacé ni détruit par le `match` : aucun payload ne change de propriétaire, et le destructeur de chaque champ s'exécute une seule fois, quand le propriétaire de l'enum est détruit ;
- les liaisons sont des emprunts du sujet (§22.6) : tant qu'une liaison est utilisée, l'emprunt du sujet reste actif ; une liaison `&T` interdit l'écriture à travers elle, une liaison `&mut T` exige un sujet `&mut E` ; une référence issue d'une liaison peut être rendue par la fonction si le sujet provient d'un paramètre référence.

Exemple :

```nova
fn sum(t: &Tree) -> i64 {
    let mut total: i64 = 0
    match t {
        Leaf(n) => { total = *n }
        Node(a, b) => { total = sum(a.as_ref()) + sum(b.as_ref()) }
    }
    return total
}
```

Les sujets de type `&str`, comparés à des littéraux de chaîne, gardent la règle de §22. Un sujet `*e`, où `e` est une référence vers un enum non copiable, reste un déplacement à travers une référence et est rejeté. Les motifs empruntés sur une structure ou un tuple ne font pas partie de cette version.

### **23.2 Arguments du programme et système de fichiers**

Ces services de la bibliothèque standard sont définis pour les cibles POSIX ; ils sont testés sur Linux.

- Le point d'entrée C généré reçoit `argc` et `argv` et les confie au runtime avant d'appeler `main`. `std::env::args()` rend un `Vec<string>` possédé : l'indice 0 est le nom du programme, tel que transmis par le système, puis chaque argument dans l'ordre. Les octets ne sont pas validés en UTF-8. `std::env::var(nom)` rend `Some(valeur)` si la variable d'environnement existe, `None` sinon.
- `std::filesystem` expose des questions qui rendent un `bool` (`exists`, `is_file`, `is_dir`, liens symboliques suivis) et des opérations qui rendent `Result<T, IoError>` : `read_bytes -> Vec<u8>`, `read_to_string -> string`, `write` et `append -> usize` (octets écrits), `read_dir -> Vec<string>` (noms sans `.` ni `..`, triés par octets), `create_dir`, `remove_file`, `remove_dir`, `rename -> Done`, `canonicalize -> string` (chemin absolu, liens symboliques et `.`/`..` résolus ; le chemin doit exister). `Done` est une structure vide : NOVA n'a pas de type unité, et une exception ne transporte qu'un scalaire (§22.7), ce qui exclut de lever une erreur structurée.
- `IoError` et `Done` sont définis dans `std::io`, communs à `std::filesystem` et `std::process`. `IoError` classe l'`errno` de l'appel système : `NotFound`, `PermissionDenied` (`EACCES` ou `EPERM`), `AlreadyExists`, `NotADirectory`, `IsADirectory`, `DirectoryNotEmpty`, sinon `Other(code)`, d'après les constantes de la plateforme (`ENOENT`…) et non des numéros fixes. `code()` rend l'`errno` reçu pour `Other`, sinon le code représentatif de la classe sur la plateforme ; `message()` rend une description.
- Le builtin `mem.is_null(p)` rend vrai si le pointeur brut `p` est nul ; c'est une comparaison sans accès mémoire, permise hors `unsafe`. Un pointeur vers un objet `dyn` n'est pas accepté.
- Une même fonction C peut être déclarée `@extern("C")` par plusieurs modules, la bibliothèque standard comprise ; le programme n'en contient qu'une déclaration. Les signatures doivent concorder ; le compilateur ne le vérifie pas.
- `print`, `String.from`, `mem.str_ptr` et `mem.str_len` empruntent leurs arguments. Une valeur possédée temporaire qui leur est passée directement par une instruction (`print(f())`) est détruite à la sortie de la portée de cette instruction.

### **23.3 Processus**

`std::process` lance des programmes sur les cibles POSIX ; il est testé sur Linux.

- `Command::new(programme)` prépare une commande ; `arg(valeur)` ajoute un argument, transmis tel quel au programme, sans interprétation par un shell. Le programme est cherché dans le `PATH` du programme appelant. Le répertoire courant, l'environnement et l'entrée standard sont hérités, sauf : `current_dir(chemin)` choisit le répertoire du processus (introuvable : `Err(NotFound)` au lancement) ; `env(clé, valeur)` définit une variable, `env_remove(clé)` la retire, `env_clear()` part d'un environnement vide ; les modifications s'appliquent dans l'ordre où elles ont été données.
- `status()` lance la commande avec les sorties standard et d'erreur héritées, attend sa fin et rend `Result<i32, IoError>`. `output()` capture les deux sorties et rend `Result<Output, IoError>`, où `Output` porte `code`, `stdout` et `stderr` (octets non validés en UTF-8) ; `success()` est vrai si `code` vaut 0. Les deux flux sont lus en même temps, si bien qu'un processus qui écrit beaucoup sur l'un et l'autre ne bloque pas.
- Le code rendu est le code de sortie du processus, ou `128 + n` s'il a été tué par le signal `n`. Un programme introuvable donne `Err(NotFound)`.
- Ce que le programme a écrit avec `print` est vidé avant le lancement : ses sorties précèdent celles du processus lancé.
- `exit(code)` termine immédiatement le programme avec ce code. Les sorties de `print` sont vidées ; aucun destructeur ne s'exécute.

### **23.4 Méthode par référence sur une valeur temporaire**

Cette section assouplit la règle qui refusait d'appeler une méthode `&self` ou `&mut self` sur une valeur temporaire (le résultat d'un appel, non lié par `let`).

- Un tel appel est accepté si le type de son résultat, une fois instancié, ne peut contenir aucune référence : `Command::new("true").status()` rend `Result<i32, IoError>`, `make().len()` rend un entier. Il reste refusé si le résultat peut contenir une référence (`make().get(0)` rendant `&T`), puisqu'elle désignerait la valeur temporaire.
- La valeur temporaire est empruntée le temps de l'appel, puis détruite une fois, dès la fin de l'appel, que celui-ci se termine normalement ou par une exception. Une modification faite par `&mut self` est perdue avec elle.
- Une valeur temporaire passée à `print`, `String.from`, `mem.str_ptr` ou `mem.str_len`, directement ou par un accès de champ (`print(f().champ)`), est détruite tout entière à la sortie de la portée de l'instruction.

### **23.5 Comparaison de textes et vue `&str` d'une `string`**

- Les opérateurs `==`, `!=`, `<`, `<=`, `>` et `>=` s'appliquent à deux textes : `string`, `&str`, `&string` ou `&mut string`, mélangés librement (`nom == "nova"`, `a < b`). La comparaison porte sur les octets : ordre lexicographique des octets sur le préfixe commun, puis le texte le plus court est le plus petit. Ce n'est pas un ordre linguistique (`"é" > "z"`). Le résultat est un `bool`.
- Les deux opérandes sont empruntés, jamais déplacés : une `string` comparée reste utilisable. Une valeur temporaire (`f() == "x"`) est détruite juste après la comparaison.
- Comparer un texte à une valeur d'un autre type est une erreur de typage.
- Là où un `&str` est attendu (argument, `let` annoté, champ, retour), une référence `&string` ou `&mut string` est acceptée : elle devient une vue sur le contenu de la chaîne, sans copie ni `unsafe`. La vue emprunte la chaîne : celle-ci ne peut être déplacée ni modifiée tant que la vue est utilisée. La conversion inverse (`&str` → `&string`) n'existe pas.

### **23.6 Entrée standard**

- `std::io::read_line()` lit une ligne de l'entrée standard et rend `Result<Option<string>, IoError>` : `Ok(Some(ligne))` sans le `\n` final (ni le `\r` d'un `\r\n`), `Ok(None)` à la fin de l'entrée. Une dernière ligne sans `\n` est rendue telle quelle ; une ligne vide est `Some("")`.
- `std::io::read_all()` lit tout ce qui reste de l'entrée standard et rend `Result<string, IoError>` (vide à la fin de l'entrée).
- Les sorties de `print` sont vidées avant chaque lecture, si bien qu'une invite s'affiche avant que le programme attende.
- Les octets ne sont pas validés en UTF-8.

### **23.7 Portabilité des services système**

- Les services des §23.2, §23.3 et §23.6 utilisent les interfaces POSIX et les constantes `errno` de la plateforme. Ils sont vérifiés avec la glibc et avec la musl (édition de liens statique).
- Le runtime asynchrone (§22.8) repose sur `ucontext` (`makecontext`/`swapcontext`), absent de la musl : un programme lié à la musl doit fournir ces fonctions (par exemple `libucontext`). Les cibles autres que Linux (macOS…) ne sont pas encore testées.

### **23.8 Motifs imbriqués, motifs de structure et gardes**

Cette section lève la restriction de v0.1 qui limitait les champs d'un motif de variante à une liaison ou à `_`.

- Un champ de motif de variante peut être lui-même un motif : une variante, avec ou sans champs (`Ok(Some(x))`, `Ok(None)`), ou un littéral (`Err(5)`, `Some("oui")`). Le champ doit être du type enum de cette variante, ou du type du littéral.
- Les bras sont essayés dans l'ordre ; le premier dont tout le motif correspond est choisi. Les tests ne déplacent rien : si un champ ne correspond pas, le bras suivant voit le sujet intact.
- Une fois le bras choisi, chaque champ non copiable est déplacé hors du sujet, à toute profondeur, vers la variable du motif ou, pour `_`, un littéral ou une variante, vers une valeur cachée. Tout ce qui a été déplacé est détruit à la sortie du bras, une seule fois. Sur un sujet emprunté (§23.1), les variables liées à toute profondeur sont des références vers les champs, et rien n'est déplacé.
- L'exhaustivité tient compte de l'imbrication : `Ok(Some(x))`, `Ok(None)` et `Err(e)` couvrent `Result<Option<T>, E>`. Le diagnostic d'un `match` incomplet donne un exemple de valeur non couverte (`Ok(None)`). Un littéral entier, flottant, caractère ou texte ne couvre jamais tout son type.
- **Motif de structure.** `Nom { a, b: motif, .. }` filtre une structure `Nom` par ses champs : `a` seul lie le champ `a` à une variable du même nom, `b: motif` applique un motif au champ. Sans `..` final, chaque champ doit être cité ; un champ ne peut être cité qu'une fois. Le motif peut paraître au niveau du sujet ou dans un champ de variante (`Cercle(Point { x, .. }, r)`). Une structure n'a qu'une forme : seul le contenu de ses champs peut faire échouer le motif. Décomposée par valeur, la structure cède tous ses champs non copiables (cités ou non) aux liaisons du bras ou à des valeurs cachées, et n'est plus détruite elle-même ; c'est une erreur si elle a un destructeur `drop` et des champs non copiables, puisque ce destructeur ne pourrait plus s'exécuter (filtrer alors une référence, `match &valeur`).
- **Filtrage à travers une référence.** Un motif qui inspecte une valeur (variante, structure, littéral non texte) appliqué à une valeur de type `&T` ou `&mut T` filtre `T` : `Some(Some(n))` sur `Option<&Option<i64>>`, `Some(Point { x, .. })` sur `Option<&Point>`. Les variables liées au-delà de la référence sont des références vers les champs, `&mut` seulement si toutes les références traversées le sont. Un littéral texte appliqué à `&str` compare le texte, comme avant.
- **Garde.** `motif if condition => corps` : le bras n'est choisi que si le motif correspond et que la condition, de type `bool`, est vraie ; sinon le bras suivant est essayé. La garde voit les variables du motif. Elle ne peut rien déplacer (une variable possédée y est seulement lue) : les déplacements n'ont lieu qu'une fois le bras choisi. Un bras gardé ne compte pas pour l'exhaustivité.

### **23.9 Réemprunt implicite d'une référence mutable passée en argument**

Une liaison de type `&mut T` n'est pas copiable : en v0.1, la passer en argument la déplaçait, et elle devenait inutilisable après l'appel. Cette section adopte le réemprunt implicite pour le cas courant.

- Un argument qui est une simple liaison de type `&mut T` (`ajouter(acc, 1)` avec `acc: &mut Acc`) est *réemprunté* au lieu d'être déplacé : l'appel reçoit un emprunt exclusif de `*acc` qui prend fin avec l'appel, et `acc` reste utilisable ensuite.
- Le réemprunt n'a lieu que si les trois conditions suivantes sont réunies ; sinon l'argument est déplacé comme avant :
  - le type du résultat de l'appel, une fois instancié, ne peut contenir aucune référence, si bien que rien ne prolonge l'emprunt après l'appel ;
  - l'appelé ne conserve pas l'argument dans son receveur (comme le fait `Vec::push`) ;
  - la liaison n'apparaît qu'une fois parmi les arguments et n'est pas le receveur de l'appel. `les_deux(a, a)` reste refusé, puisque deux emprunts exclusifs de la même valeur coexisteraient.
- Une référence ne possède rien : la déplacer ou la réemprunter ne change jamais les destructions.

### **23.10 Ordre d'évaluation de `return`**

- L'expression de `return valeur` est entièrement évaluée avant la destruction des liaisons locales. Elle peut donc lire des liaisons qui seront détruites à la sortie de la fonction : `return mem.string_from_raw(copie.ptr, copie.len)` copie le contenu de `copie` avant de détruire `copie`.

### **23.11 Branches qui quittent la fonction et retour par `?`**

- Une branche de `if` ou de `match` qui quitte toujours la fonction (`return`, `raise`, appel de `panic`, bloc `unsafe` ou `if`/`else` dont toutes les branches quittent) ne compte pas dans l'état de possession après l'instruction : `if c { consume(s) return 1 }` suivi de `consume(s)` est accepté. `break` et `continue` ne quittent pas la fonction : un déplacement suivi de `break` reste un déplacement possible après la boucle.
- Le retour anticipé de `?` (`None` ou `Err` propagé) détruit les liaisons locales vivantes, comme `return`, avant de rendre la main.
- Le type d'un sujet de `match` temporaire rendu par une méthode générique (`v.pop()` sur `Vec<S>`) est connu après substitution des paramètres liés par le receveur : `Some(S { a, b })` en extrait les champs.
- `print(a, b, …)` évalue tous ses arguments, de gauche à droite, avant d'écrire quoi que ce soit : un argument qui écrit lui-même sur la sortie (fonction qui appelle `print`, processus enfant) le fait avant la ligne.

### **23.12 Court-circuit de `&&`/`||` et résultat ignoré**

- `a && b` n'évalue `b` que si `a` vaut `true` ; `a || b` n'évalue `b` que si `a` vaut `false` (règle du §22 sur l'ordre d'évaluation, que le générateur ne respectait pas : `i < n && byte_at(s, i)` lisait hors du texte). Une exception levée par `b` n'est donc levée que si `b` est évalué.
- Un appel en position d'instruction dont le résultat possédé est ignoré (`f()` rendant une `string`, `v.pop()`, une structure dotée de `drop`) détruit ce résultat à la fin de l'instruction, et non à la sortie de la portée.

### **23.13 Liaisons et sujets de `match` sans référence**

- Une liaison de motif dont le type ne peut contenir aucune référence (entier, `string`, structure ou enum sans champ référence…) n'hérite pas des emprunts ni des origines du sujet filtré : `match pile.pop() { Some(x) => autre.push(x) … }` range `x` dans un autre conteneur même si `pile` contient des références ailleurs dans le programme. Une liaison qui peut contenir une référence garde ces origines (une `&string` sortie d'un `Vec<&string>` local ne peut toujours pas s'en échapper).
- Si le type du sujet d'un `match` ne peut contenir aucune référence, les emprunts temporaires pris pour l'évaluer (receveur, arguments) prennent fin avant les bras : `match trouver(&items, &cle) { Some(k) => items.set(k, v) None => items.push(v) }` est accepté.

### **23.14 Bibliothèques C (`@link`) et espace des symboles**

- `@link("nom")` accompagne `@extern("C")` sur une fonction : la bibliothèque est passée à l'éditeur de liens en `-lnom` (après les objets du programme), une seule fois quel que soit le nombre de déclarations. Le nom est non vide et ne contient que des lettres et chiffres ASCII, `_`, `-`, `.`, `+` (« @link attend le nom d'une bibliothèque ») ; `@link` sans `@extern` est une erreur (« @link exige une fonction @extern("C") »). `std::math::sys` (`std::sys` avant §23.20) déclare ainsi la libm (`@link("m")`), sur laquelle repose `std::math`.
- Les fonctions et méthodes NOVA ordinaires ont un symbole dans un espace propre (`nova.<nom>` en IR, `.` étant impossible dans un identifiant C) : une fonction du programme nommée comme une fonction C (`strlen`, `sin`) ne la redéfinit pas. Seules les fonctions `@extern`/`@export` (et les méthodes `@export`, `Type_méthode`) portent leur nom C nu.

### **23.15 Rappels C (`extern fn`)**

- Le type `extern fn(A, B) -> R` désigne l'adresse d'une fonction d'ABI C : sans slot d'exception, il est distinct de `fn(A, B) -> R` (aucune conversion dans un sens ni dans l'autre). `extern` n'est réservé que devant `fn`, en position de type.
- La valeur d'une fonction `@export("C")` (son adaptateur C) ou `@extern("C")` est un `extern fn` ; il est copiable, ni comparable ni hachable, comme un pointeur NOVA. Il est accepté par l'ABI C (signatures `@extern`/`@export`, champs `@repr(C)`) dès que ses paramètres et son retour le sont ; un `fn(..)` NOVA y reste refusé.
- Appeler un `extern fn` exige `unsafe` (il peut venir du C). Une exception ou un `panic` d'une fonction `@export` appelée ainsi s'arrête à la frontière C (§22.7) : le programme se termine.
- `nova header` écrit un rappel en déclarateur C : `R (*nom)(A, B)`.
- Pour `mem.write(p, i, v)`, un littéral numérique sans suffixe prend le type pointé quand celui-ci est numérique de même nature (`mem.write(p: *mut i64, 0, 42)` écrit un `i64`) ; sinon le type écrit reste celui de la valeur.

### **23.16 Threads système (`std::threading`)**

- `threading::spawn<T: Send, R: Send>(f: fn(T) -> R, valeur: T) -> Thread<R>` exécute `f(valeur)` sur un thread système (pthread). Il n'y a pas de fermetures : la fonction reçoit tout son contexte par la valeur, qui lui est *déplacée*. `Thread::join(self) -> R` attend le thread et rend son résultat ; détruire un `Thread` non joint l'attend aussi (jamais de thread détaché qui survivrait à ses données).
- Une exception non attrapée ou un `panic` dans un thread terminent le programme entier, avec le même message que s'ils sortaient de `main` (il n'y a pas de frontière de reprise entre threads).
- `Send` est une interface marqueur de `std::threading`, satisfaite *structurellement* par le compilateur : un type est `Send` s'il ne contient aucune référence (`&T`, `&mut T`, `&dyn I`), en suivant les champs et payloads instanciés, les tableaux, les pointeurs bruts et les futures. Un paramètre générique n'est `Send` que par sa borne (`T: Send`). Les pointeurs bruts sont `Send` : c'est au code `unsafe` qui les partage de garantir l'exclusion.
- Partage : `Shared<T>` est un propriétaire à compteur atomique (`clone` ajoute un détenteur, la destruction du dernier détruit la valeur) ; `get(&self) -> &T` n'en donne qu'un accès partagé. La mutation passe par `Mutex<T>` (`lock(&self) -> Guard<T>`, le verrou est rendu à la destruction du `Guard` ; `get`, `get_mut`, `set`), `Condition` (`wait(&self, &mut Guard<T>)`, `notify_one`, `notify_all` ; les réveils intempestifs sont possibles, attendre en boucle) ou `AtomicI64` (`load`, `store`, `fetch_add` qui rend l'ancienne valeur, `compare_swap` qui rend la valeur trouvée ; ordre séquentiellement cohérent).
- `Channel<T>` est une file multi-producteurs multi-consommateurs partagée par `clone` : `send` rend `false` après `close`, `recv` attend une valeur et rend `None` une fois le canal fermé *et* vidé, `try_recv` n'attend pas.
- `available_parallelism() -> u64` (cœurs en ligne, au moins 1) et `sleep_ms(ms)` complètent le module.
- Limite : l'ownership ne lie pas les références rendues par `Shared::get` ou `Guard::get` à la durée de vie du verrou au-delà de ce qu'il fait pour toute méthode ; garder une telle référence après la destruction du `Guard` n'est pas détecté.
- Une fonction générique peut être une valeur quand le type `fn(..)` attendu fixe son instance (`let f: fn(i64) -> i64 = ident`, argument `spawn(run_start, …)`) ; les bornes de l'instance sont vérifiées. Sans type attendu, c'est une erreur.
- Au premier niveau d'un `match` sur un enum, une variante inconnue (`Some(n)` sur un `Result`) ou un nom à initiale majuscule qui n'en est pas une est une erreur, et non plus une liaison attrape-tout.

### **23.17 Réseau (`std::networking`)**

- Sockets bloquants, IPv4 et IPv6, sur les fonctions `nova_rt_tcp_*`, `nova_rt_udp_*`, `nova_rt_socket_*` et `nova_rt_addr_*` du runtime C. Un hôte est un `&str` résolu par le système (`getaddrinfo` : nom, `127.0.0.1`, `::1`) ; la première adresse résolue qui convient est retenue. Le port 0 demande un port libre.
- `TcpListener::bind(hôte, port)`, `accept(&self) -> TcpStream`, `local_addr()`. `TcpStream::connect(hôte, port)` ; lectures tamponnées : `read(max)` (ce qui est disponible, chaîne vide en fin de flux), `read_line()` (`Option<string>`, sans `\n` ni `\r\n`, la dernière ligne sans `\n` est rendue), `read_to_string()` ; `write(&str)` écrit tout ; `shutdown_write()`, `set_read_timeout(ms)`, `set_write_timeout(ms)` (0 : illimité), `local_addr()`, `peer_addr()`. `UdpSocket::bind`, `send_to(data, hôte, port) -> usize`, `recv_from(max) -> Datagram { data, from }` (au-delà de `max`, la suite du datagramme est perdue), `set_read_timeout`, `local_addr`.
- Les données sont des `string` non validées en UTF-8. Un socket est fermé à sa destruction ; il est `Send` (aucune référence), donc confiable à un thread.
- Erreurs : `IoError` gagne `ConnectionRefused`, `ConnectionReset`, `BrokenPipe` (écriture vers un pair parti : jamais de `SIGPIPE`), `AddrInUse`, `AddrNotAvailable`, `TimedOut` (délai d'un socket dépassé), `NotConnected` et `HostNotFound` (nom non résolu, sans `errno` : `code()` rend 0).
- `SocketAddr { ip: string, port: u16 }` ; `to_string()` donne `ip:port`, `[ip]:port` en IPv6.
- Lire un champ copiable sur un temporaire possédé (`f().n`, `g()?.port`) est accepté : le champ est copié et le reste du temporaire est détruit aussitôt. Un champ non copiable reste un déplacement partiel refusé.

### **23.18 Motifs de plage et littéraux négatifs**

- **Plage.** `début..fin` filtre les valeurs de `début` (inclus) à `fin` (exclue) ; `début..=fin` inclut `fin`. Les deux bornes sont des littéraux de même nature : entiers (éventuellement négatifs, avec `_` et suffixe de type) sur un sujet entier, ou caractères sur un sujet `char` (comparés par point de code). Une plage sur un autre type est une erreur, comme une plage vide (`5..5`, `9..=2`). La comparaison est signée ou non selon le type du sujet.
- Une plage s'emploie partout où un littéral est admis : au niveau du sujet, dans un champ de variante (`Some(0..10)`), à travers une référence (`match n { 1..5 => … }` avec `n: &i64`), avec une garde. Les bras sont essayés dans l'ordre, si bien qu'une plage et un littéral peuvent se recouvrir : le premier bras qui correspond est choisi.
- **Littéral négatif.** Un littéral entier ou flottant de motif peut être précédé de `-` (`-1 =>`, `Some(-2.5)`, `-10..0`).
- **Exhaustivité.** Une plage ne couvre jamais tout son type, même quand ses bornes en atteignent les extrêmes (`0..=255` sur `u8`) : un bras `_` reste exigé.
- `..=` n'est pas un jeton : c'est `..` immédiatement suivi de `=`.

### **23.19 Emprunts et boucles**

- Le dernier usage d'une liaison (fin de ses emprunts, NLL) se calcule en suivant le texte. Un usage situé dans une boucle qui n'englobe pas la déclaration de la liaison vaut pour toute cette boucle (la plus externe dans ce cas), puisqu'elle peut itérer : l'emprunt reste vivant jusqu'à la fin de la boucle, et seulement jusque-là ; une mutation qui suit la boucle est acceptée.
- Une liaison déclarée dans le corps d'une boucle est neuve à chaque itération : son dernier usage dans le même corps reste linéaire, et une mutation de l'emprunté qui le suit dans la même itération est acceptée (`let e = self.items.get(i)` puis `self.count += 1` dans un `while`).
- Un usage dans une boucle interne d'une liaison déclarée dans la boucle externe la garde vivante pendant toute la boucle interne.
- `Vec::replace(i, v) -> T` remplace l'élément `i` et rend l'ancien, possédé et non détruit (l'équivalent de `std::mem::replace` sur un élément).

### **23.20 Unités C compagnons des modules**

- Un module dont le fichier est `foo.nx` (ou `foo/mod.nx`) peut avoir une unité C compagnon `foo.c` (ou `foo/mod.c`) à côté de lui. Dès que le module est chargé — fichier racine compris, et pour la bibliothèque standard comme pour le code utilisateur —, `nova build` compile ce C avec le compilateur C choisi (`--cc`, `-pthread`, même `--target`) et le lie au binaire, sans `--link`.
- Le module déclare ce que son compagnon définit par des fonctions `@extern("C")` (§22.9) ; rien d'autre ne relie les deux côtés. Un `--link` qui désigne un fichier déjà lié comme compagnon n'est lié qu'une fois.
- `nova check`, `nova ir` et la sortie `.ll` ignorent les compagnons, qui ne concernent que l'édition de liens.
- Chaque module de la bibliothèque standard qui a besoin de C le place dans son compagnon et déclare ses fonctions `@extern("C")` dans son propre `mod.nx` : `std/io/mod.c` (classement de `errno`, entrée standard et tampons), `std/filesystem/mod.c`, `std/process/mod.c`, `std/threading/mod.c` et `std/networking/mod.c`. Les fonctions de la libc et de la libm qu'il emploie sont déclarées dans son sous-module interne `sys` (`std/<module>/sys.nx`, par exemple `std::math::sys::sqrt`), à part parce que leurs noms C (`sqrt`, `rename`, `exit`) rencontreraient ceux du module ; le module global `std::sys` n'existe plus. Le runtime lié à chaque binaire ne garde que les fibres, l'ordonnanceur des futures et les arguments de la ligne de commande (déclarés par `std::env`) ; c'est lui-même le compagnon de la racine de la bibliothèque standard, `std/mod.c`, lié par la même règle.

### **23.21 Hachage cryptographique (`std::crypto`)**

- `std::crypto` fournit SHA-224, SHA-256, SHA-384 et SHA-512 (FIPS 180-4) et HMAC-SHA-256/HMAC-SHA-512 (RFC 2104), écrits en NOVA pur : aucune dépendance C. Les données sont des textes d'octets quelconques (`&str`, non validés en UTF-8) ; une empreinte est un `Vec<u8>` gros-boutiste.
- Fonctions d'une traite : `sha224`, `sha256`, `sha384`, `sha512(data: &str) -> Vec<u8>` ; `hmac_sha256`, `hmac_sha512(key: &str, message: &str) -> Vec<u8>` (une clé plus longue qu'un bloc est d'abord hachée).
- Calcul incrémental : `Sha256::new()`/`new_224()`, `Sha512::new()`/`new_384()`, puis `update(&str)`, `update_bytes(&Vec<u8>)`, `update_byte(u8)` autant de fois que voulu, et `finish() -> Vec<u8>` une seule fois.
- `to_hex(&Vec<u8>) -> string` écrit en hexadécimal minuscule ; `equal(&Vec<u8>, &Vec<u8>) -> bool` compare en temps constant pour une longueur donnée (vérification d'un HMAC).
- Ce sont des primitives de hachage et d'authentification : le chiffrement, la dérivation de clés et les courbes vivent dans les sous-modules de §23.44. Seul `equal` (et les sélections masquées de Curve25519/Ed25519) est conçu contre les canaux auxiliaires temporels.

### **23.22 Littéraux entiers hexadécimaux, octaux et binaires**

- Un littéral entier peut s'écrire en base 16, 8 ou 2 avec un préfixe : `0x` (ou `0X`) suivi de chiffres `0-9`, `a-f`, `A-F` ; `0o` (ou `0O`) suivi de chiffres `0-7` ; `0b` (ou `0B`) suivi de `0` et `1`. La grammaire de §22 devient :

```ebnf
integer_literal     = ( decimal_digits | prefixed_digits ), [ integer_suffix ] ;
prefixed_digits     = "0", ( "x" | "X" ), radix_digits(16)
                    | "0", ( "o" | "O" ), radix_digits(8)
                    | "0", ( "b" | "B" ), radix_digits(2) ;
radix_digits(b)     = [ "_" ], digit(b), { [ "_" ], digit(b) } ;
```

- Comme en décimal, `_` sépare des chiffres (`0xFFFF_FFFF`, `0b1010_1010`, `0x_ff`) et un suffixe de type peut suivre (`0xffu8`, `0o17i64`). Les lettres `a`-`f` étant des chiffres en base 16, `0x1f32` vaut `0x1f32` et non `0x1` de type `f32`.
- Le littéral désigne la même valeur que son écriture décimale et suit les mêmes règles de typage (§22.6 : `i32` sans suffixe ni type attendu, type attendu sinon), de signe (`-0x10`) et d'emploi, motifs et plages compris (`0x00..0x80`).
- Il n'y a pas de flottant hexadécimal. Diagnostics lexicaux : préfixe sans chiffre (`0x`, « littéral hexadécimal sans chiffre ») ; chiffre décimal hors de la base, ou lettre juste après le préfixe (`0b102`, `0o8`, `0xZ`, « chiffre invalide dans un littéral … », le mot entier formant le littéral fautif) ; toute autre lettre après les chiffres est un suffixe, invalide s'il n'est pas un type entier (`0x1G`).


### **23.23 `print` des références et des caractères**

- `print(r)` avec `r` de type `&T` ou `&mut T` (références imbriquées comprises) affiche la valeur désignée quand `T` est un scalaire (`bool`, `char`, entier, flottant) ou `string` : `print(v.get(0))` et `print(&s)` affichent l'élément et le texte, sans `*` explicite. `&str` reste une vue de texte affichée telle quelle ; toute autre référence (structure, enum, tableau…) affiche l'adresse.
- Un `char` est affiché encodé en UTF-8, indépendamment de la locale du processus (`print('é')` écrit les deux octets de `é`), comme une chaîne d'un caractère.

### **23.24 Noms de types inconnus**

- Tout nom de type écrit dans le programme doit désigner une structure, un enum, un type primitif ou un paramètre de type en portée (de la déclaration, de la fonction, ou de l'`impl`) ; sinon le diagnostic « type inconnu 'Nom' » (aide : déclarer la structure ou l'enum, ou l'importer avec `use`) est émis à la position du type. Sont vérifiés : les champs de structure et les charges d'enum (au typage des déclarations), les paramètres et le type de retour des fonctions et méthodes, les annotations de `let`, et le type d'un `except`. Les arguments de types génériques, les types pointés et les composants de tableaux, de pointeurs de fonction et de `dyn I<A>` le sont aussi.
- Le type inconnu est remplacé par un type d'erreur : les expressions qui en dépendent ne produisent pas de diagnostic en cascade.

### **23.25 Position des erreurs du codegen**

- Une construction refusée seulement par la génération de code (par exemple `print` d'un tableau, ou une clé `HashMap` non hachable découverte à l'instanciation) est signalée dans le fichier de la fonction en cause, à la position de l'instruction MIR qui la provoque : valeur d'un `let`, cible et valeur d'une affectation, expression évaluée, condition d'un branchement, valeur retournée ou levée, message d'un `panic` ; à défaut (destruction, extraction de variante synthétisée), au nom de la fonction. Une erreur hors de toute fonction reste en 1:1 du fichier racine.
- Dans une instance générique, la position est celle du gabarit (le corps de la fonction générique, éventuellement dans la std), non celle de l'appel qui l'a instanciée.

### **23.26 Texte, nombres et temps (`std::text`, `std::time`)**

- `std::text` gagne des fonctions libres sur `&str` (les textes sont des octets ; la casse et les espaces ne concernent que l'ASCII) : `starts_with`, `ends_with`, `find`, `find_from(texte, motif, début) -> Option<usize>`, `contains`, `trim` (espace, tabulation, `\r`, `\n`), `to_lowercase`, `to_uppercase`, `equals_ignore_case`, `split(texte, séparateur) -> Vec<string>` (les morceaux vides sont gardés ; `panic` si le séparateur est vide), `to_bytes(&str) -> Vec<u8>` et `from_bytes(&Vec<u8>) -> string`.
- Conversions : `from_i64(i64) -> string`, `parse_i64(&str) -> Option<i64>` (signe facultatif, au moins un chiffre, rien d'autre, `None` au-delà de `i64`), `from_f64(f64) -> string` (la plus courte écriture qui se relit à l'identique ; un flottant entier de moins de 10¹⁵ s'écrit sans exposant ; `nan`, `inf`, `-inf`), `parse_f64(&str) -> Option<f64>` (en entier, fini : ni espaces, ni `nan`, ni `inf`, ni débordement) et `is_finite_f64`. Les flottants passent par `std/text/mod.c` (`strtod`, `snprintf`).
- `std::time` : `unix_nanos()`, `unix_millis()`, `unix_seconds()` (horloge murale), `monotonic_nanos()` (ne recule jamais), `Instant::now()` avec `elapsed_nanos`, `elapsed_ms`, `elapsed_seconds`. `DateTime` (UTC, calendrier grégorien proleptique, sans fuseaux ni secondes intercalaires) : `from_unix(secondes)`, `to_unix()`, `to_iso8601()` (`2026-12-29T23:18:43Z`), `to_http_date()` (`Tue, 29 Dec 2026 23:18:43 GMT`), champs `year`, `month`, `day`, `hour`, `minute`, `second`, `weekday` (0 = dimanche) ; `parse_iso8601(&str) -> Option<DateTime>` (le `Z` final est obligatoire, la date doit exister) ; `days_from_civil`, `civil_from_days`, `is_leap_year`, `days_in_month`. Les horloges sont dans `std/time/mod.c`.

### **23.27 Encodages (`std::encoding`)**

- `hex_encode(&Vec<u8>) -> string` (minuscules) et `hex_decode(&str) -> Option<Vec<u8>>` (majuscules et minuscules acceptées ; longueur impaire ou caractère étranger : `None`).
- `base64_encode` / `base64_decode` (RFC 4648 §4, bourrage `=` obligatoire) et `base64url_encode` / `base64url_decode` (§5, alphabet `-` `_`, sans bourrage). Les décodeurs rendent `None` sur une entrée mal formée au lieu de paniquer.
- `percent_encode(&str) -> string` laisse tels quels les caractères non réservés de la RFC 3986 (lettres, chiffres, `-` `.` `_` `~`) et écrit les autres octets `%XX` (majuscules) ; `percent_decode` et `percent_decode_form` (où `+` est une espace, pour les formulaires et les requêtes) rendent `None` si un `%` n'est pas suivi de deux chiffres hexadécimaux.

### **23.28 URL (`std::url`)**

- `Url::parse(&str) -> Result<Url, UrlError>` lit une URL absolue à autorité `schéma://[infos@]hôte[:port][/chemin][?requête][#fragment]` ; `UrlError` : `Empty`, `MissingScheme`, `InvalidScheme`, `MissingHost`, `InvalidPort`, `InvalidHost` (`message()` les décrit). Le schéma est mis en minuscules, l'hôte garde sa casse, un hôte IPv6 s'écrit `[::1]` et est rangé sans crochets, les informations d'utilisateur sont ignorées, le chemin vaut `/` s'il manque. `port` est le port écrit, sinon celui du schéma (`http` 80, `https` 443, `ws` 80, `wss` 443, `ftp` 21), sinon 0.
- Les parties restent pourcent-encodées telles qu'écrites. `authority()`, `target()` (`chemin?requête`), `to_string()` (port par défaut omis), `query_params()`, `query_get(nom)`.
- `parse_target(&str) -> Target { path, query }` pour la cible d'une requête HTTP ; `parse_query` découpe `a=1&b=x%20y` en `Vec<Param { name, value }>` décodés (`+` = espace, `%` mal formé laissé tel quel, paire sans `=` : valeur vide, paires vides ignorées) ; `query_value`, `build_query` (qui encode).

### **23.29 HTTP/1.1 (`std::http`)**

- Messages : `Request { method, target, path, query, version, headers, body, params }` (`header(nom)` sans égard à la casse, `query_get`, `param`, `keep_alive`), `Response { status: u16, headers, body }` (`text`, `html`, `json`, `redirect`, `with_body`, `set_header`, `header`, `is_success`), `Header { name, value }`. `Content-Length`, `Date`, `Server` et `Connection` sont posés à l'écriture.
- Lecture bornée : ligne de 8 192 octets au plus, 100 en-têtes au plus (`HeaderTooLarge`, 431), corps de `max_body` octets au plus (`TooLarge`, 413) ; `Content-Length` et `Transfer-Encoding: chunked` (extensions et trailers acceptés et ignorés) ; une réponse sans longueur se lit jusqu'à la fermeture. Les en-têtes repliés, une ligne de requête mal formée ou un `Content-Length` invalide sont `Malformed` (400), une version autre que 1.0/1.1 `Unsupported` (505).
- Client : `request(méthode, url, &en-têtes, corps)`, `get(url)` (suit jusqu'à 5 redirections), `post(url, type, corps)` ; HTTP en clair seulement (`https://` donne `Unsupported`) ; une connexion par requête (`Connection: close`) ; délais de 30 s. `HttpError` : `Network(IoError)`, `Closed`, `Malformed`, `HeaderTooLarge`, `TooLarge`, `Unsupported`, `BadUrl(UrlError)`.
- Serveur : `Server<S>::new(état)`, `route(méthode, motif, gestionnaire)`, `get`/`post`/`put`/`delete`/`patch`, champs `max_body` (1 Mio) et `idle_ms` (5 000), puis `listen(hôte, port, threads) -> Result<Running, IoError>` (rend la main aussitôt ; `Running::port()`, `wait()`, `stop()`). Un gestionnaire est un pointeur de fonction `fn(&S, &Request) -> Response` : pas de captures, l'état partagé est le `S` donné à `new` (`S: Send`, une valeur modifiable y est un `Mutex` ou un `AtomicI64`). Un motif a des segments littéraux, `:nom` (capturé, décodé) et un `*` final qui prend le reste ; un chemin connu avec une autre méthode donne 405 avec `Allow`, un chemin inconnu 404 ; `GET` répond aussi à `HEAD` (sans corps).
- Concurrence : `threads` fils acceptent chacun sur le même socket ; une connexion garde son fil tant qu'elle est ouverte (au plus 1 000 requêtes, `idle_ms` d'inactivité). Après une réponse d'erreur, la connexion est fermée « en s'attardant » (fermeture de l'écriture, puis lecture de 64 Kio au plus) pour que le client reçoive la réponse au lieu d'un `RST`. Un `panic` dans un gestionnaire arrête le programme. Un client lent occupe un fil jusqu'à `idle_ms` : il n'y a pas de défense contre une saturation de ce genre.

### **23.30 JSON (`std::json`)**

- `Json` : `Null`, `Bool`, `Int(i64)`, `Float(f64)`, `Str`, `Array(Vec<Json>)`, `Object(Vec<Member { key, value }>)` ; un objet garde l'ordre des clés. Accès : `get(clé)`, `at(indice)`, `len`, `is_null`, `as_bool`, `as_i64`, `as_f64`, `as_str` (copie) ; construction : `Json::object()`, `Json::array()`, `Json::text(&str)`, `push`, `set` (remplace un membre existant).
- `parse(&str) -> Result<Json, JsonError { message, position }>` : RFC 8259 stricte (pas de virgule finale, pas de zéro initial, clés entre guillemets, échappements `\uXXXX` avec paires de substituts, un substitut isolé est refusé, caractères de contrôle interdits dans les chaînes), 256 niveaux d'imbrication au plus. Un nombre sans point ni exposant qui tient dans un `i64` est un `Int`, sinon un `Float` ; une clé répétée remplace la précédente. Les chaînes ne sont pas validées en UTF-8.
- `to_string()` (compact) et `to_pretty()` (deux espaces par niveau) ; un `Float` entier garde son `.0` (`2.0`), `nan` et l'infini s'écrivent `null`.

### **23.31 Corrections du compilateur issues de `nxgui`**

Trouvées en écrivant un connecteur SQLite et un ORM en NOVA, puis ce serveur :

- **Sujet `f()?` d'un `match`** : `mir::expr_ty` type `Try` (on dépouille `Result`/`Option`), donc `match x.step()? { Row => …, Done => … }` reconnaît des variantes et non des liaisons attrape-tout.
- **Littéral large dans une comparaison** : un littéral sans suffixe adopte le type de l'autre opérande (`n == -9_000_000_000` avec `n: i64`), hors décalages. Un littéral à gauche d'une comparaison avec un `i64` (`3 == n`) reste refusé par le vérificateur : écrire `n == 3`.
- **Variante locale homonyme d'une variante de la std** : un nom de variante unique dans son module (`Other`) se résout vers l'énumération du module avant celles de la std ; deux énumérations d'un même module qui partagent le nom l'ôtent de cette table.
- **`for i in 0..n`** avec `n: i64` : la borne de fin est typée d'abord quand le début est un littéral sans suffixe.
- **`self.int(x)`** appelle la méthode `int` même s'il existe une fonction libre `int` (`project::is_receiver_call_path`).
- **Receveur issu d'une référence rendue par un appel** : `v.get_mut(i).champ.push(x)` agit sur l'élément (le résultat de l'appel est rangé dans un emplacement, `@refcall` dans la `TypeEnv`), `v.get(i).champ.len()` ne libère plus le champ deux fois ; `v.get(i).champ.push(x)` est une erreur (« appel de 'push' (&mut self) à travers une référence partagée »).
- **Accès à un champ à travers une référence à une structure générique** : `&p.left.name` avec `p: &Pair<User, i64>` donne le type instancié (`User`), non le paramètre déclaré (`L`).
- **Littéral flottant à exposant sans point** : `1e20` est écrit `1.0e20` dans l'IR, que LLVM accepte.
- **`Send` et paramètres imbriqués** : un paramètre de type portant la borne `Send` est `Send` à tout niveau (`Tache<S>`, `Shared<Coeur<S>>`), ce qui permet un serveur générique sur son état. 
- **Borne sur une interface inconnue** : `fn f<S: Send>(…)` sans `use std::threading::Send;` est signalée à la déclaration de la borne (« interface 'Send' inconnue », avec l'aide « déclarer `interface Nom { … }` ou l'importer avec `use` ») ; elle ne l'était qu'aux appels, avec un message qui ne disait pas la cause (`types::check_unknown_bound_interfaces`, miroir dans `selfhost/types.nx`). Vaut pour les paramètres de type des fonctions, structures, enums, `impl` et méthodes.

### **23.32 WebSocket (`std::websocket`) et SHA-1**

- `crypto::sha1(&str) -> Vec<u8>` et `crypto::Sha1` (`new`, `update`, `update_byte`, `finish`, 20 octets) : RFC 3174, vérifié sur les vecteurs officiels et le million de `a`. SHA-1 n'est plus résistant aux collisions : il n'est là que parce que la poignée de main WebSocket l'impose.
- `websocket::accept(stream, &Request) -> Result<WebSocket, WsError>` (serveur) vérifie `GET`, `Connection: Upgrade`, `Upgrade: websocket`, `Sec-WebSocket-Key` (16 octets en base64) et `Sec-WebSocket-Version: 13`, répond `101` avec `Sec-WebSocket-Accept`, ou `400`/`426` et rend `Handshake`. `websocket::connect("ws://hôte[:port]/chemin")` fait la poignée de main côté client et contrôle la clé d'acceptation ; `wss://` est refusé (pas de TLS).
- `WebSocket` : `send_text`, `send_binary`, `ping`, `close(code, raison)`, `receive() -> Result<Message, WsError>` avec `Message::{Text(string), Binary(Vec<u8>), Close(u16, string)}` ; `max_message` (1 Mio) borne un message recollé ; `set_idle_timeout(ms)` (60 s par défaut côté serveur). `receive` recolle les fragments (un `ping` intercalé reçoit son `pong`), ignore les `pong`, acquitte un `Close` puis rend `Closed` aux appels suivants. Les trames du client sont masquées avec une clé de 4 octets tirée de `random::bytes` (aléa du système ; en cas d'échec, repli sur un splitmix64 initialisé par l'horloge, moins sûr).
- Le serveur refuse toute violation en envoyant un `Close` avant de couper : bits réservés, opcode inconnu, trame de contrôle de plus de 125 octets ou fragmentée, continuation sans début, nouveau message au milieu d'un message fragmenté, trame du client non masquée, `close` d'un octet ou de code invalide → `1002` ; texte qui n'est pas de l'UTF-8 (forme trop longue, substitut, au-delà de U+10FFFF) → `1007` ; trame ou message au-delà de `max_message` → `1009` (la longueur est lue avant la charge, rien n'est alloué).
- Intégration au serveur HTTP : `Server::upgrade(motif, gestionnaire)` avec `fn(&S, &Request, TcpStream)`. Une requête `GET` à `Connection: Upgrade` sur un motif enregistré (captures `:nom` dans `request.params`) donne la connexion au gestionnaire, qui appelle `websocket::accept` ; sans route d'`upgrade` correspondante, la requête suit les routes ordinaires (404, 405…).
- Limites : un gestionnaire occupe un fil du serveur tant que la connexion est ouverte (prévoir plus de fils que de connexions simultanées) et `Running::stop` attend la fin des gestionnaires (d'où `set_idle_timeout`) ; pas d'extensions (compression), pas de sous-protocoles, pas de partage d'une `WebSocket` entre threads, pas de diffusion intégrée.

### **23.33 Aléa, hachage, UUID et signaux (`std::random`, `std::hash`, `std::uuid`, `std::signal`)**

- **`std::random` — aléa du système.** `random::bytes(n: usize) -> Result<Vec<u8>, IoError>` lit `n` octets de l'aléa du noyau : `getrandom(2)` (Linux), sinon `/dev/urandom`. Les lectures partielles et `EINTR` sont reprises (vérifié avec un `getrandom` qui ne rend que 7 octets et échoue un appel sur deux), un `getrandom` absent (`ENOSYS`) ou filtré (`EPERM`) bascule sur le fichier. `bytes(0)` rend un vecteur vide ; au-delà de `random::max_bytes()` (64 Mio) la fonction rend `Err(IoError::Other(22))` (`EINVAL`) sans rien allouer. `random::bytes_urandom(n)` force la voie `/dev/urandom` (exposée pour la tester). Ces octets conviennent aux clés, sels et jetons. Compagnon C : `std/random/mod.c` (`nova_rt_random_fill`, `nova_rt_random_fill_urandom`).
- **`std::random::Rng` — générateur pseudo-aléatoire** xoshiro256** (Blackman et Vigna), état de quatre `u64` : rapide, bonne qualité statistique, **prévisible dès qu'on a vu quelques sorties** — jamais pour des secrets (utiliser `random::bytes`). `Rng::from_seed(u64)` étire la graine par SplitMix64 (toute graine convient, 0 compris) et donne la même suite sur toutes les plateformes ; les sorties sont celles du code C de référence (état `{1, 2, 3, 4}` : `11520, 0, 1509978240, 1215971899390074240…`). `Rng::from_state(s0, s1, s2, s3) -> Option<Rng>` (`None` pour l'état nul, interdit), `Rng::from_os() -> Result<Rng, IoError>` (état tiré de `bytes(32)`).
- **Tirages.** `next_u64`, `next_u32` (poids forts), `next_bool`, `next_f64() -> f64` dans `[0, 1)` (53 bits divisés par 2⁵³, `1.0` jamais produit), `chance(p: f64) -> bool`, `below(n: u64) -> u64` dans `[0, n)` (0 si `n <= 1`), `range(lo: i64, hi: i64) -> i64` dans `[lo, hi)` et `try_range -> Option<i64>`. `below` et `range` éliminent le biais de modulo par rejet (tirage rejeté s'il tombe sous `2⁶⁴ mod n`) et `range` accepte toute la plage de `i64` (`range(i64::MIN, i64::MAX)`) sans débordement. **Intervalle vide** (`hi <= lo`, dont `range(5, 5)`) : `range` rend `lo` sans consommer de tirage, `try_range` rend `None` — jamais de panique. `fill_bytes(&mut Vec<u8>)` remplace chaque octet existant (poids faible du mot d'abord), `shuffle<T>(&mut Vec<T>)` mélange en place (Fisher-Yates, éléments possédés compris : aucun n'est copié ni détruit) et `choose<T>(&Vec<T>) -> Option<&T>`.
- **`std::hash` — sommes de contrôle et hachages non cryptographiques**, en NOVA pur, chacun d'une traite sur un `&str` (lu comme ses octets, sans validation UTF-8) ou sur un `&Vec<u8>` (suffixe `_bytes`) : `crc32` (IEEE, table de 256 mots calculée à la création), `crc32c` (Castagnoli), `adler32`, `fnv1a32`, `fnv1a64`, `xxh32(données, graine: u32)` et `xxh64(données, graine: u64)`, ainsi que `md5` (RFC 1321, 16 octets, **cassé** : UUID v3 et formats hérités seulement). Les valeurs sont celles des vecteurs officiels (`crc32("123456789") == 0xcbf43926`, `crc32c == 0xe3069283`, `adler32("Wikipedia") == 0x11e60398`, `xxh64("abc", 0) == 0x44bc2cf5ad770999`, MD5 de la RFC 1321) et ont été comparées à zlib, xxhash 0.8.4 et aux algorithmes de référence en C sur 24 longueurs (0 à un million d'octets, dont les frontières 16/32 octets de xxHash). `Crc32` (`new()` IEEE, `new_c()` Castagnoli), `Adler32`, `Fnv1a32`, `Fnv1a64` sont incrémentaux : `update(&str)`, `update_bytes(&Vec<u8>)`, `update_byte(u8)`, `finish(&self)` (ne consomme rien : on peut continuer) et `reset()` ; `Md5` (`new`, `update*`, `finish() -> Vec<u8>`, à n'appeler qu'une fois). `crc32("")` vaut 0 et `adler32("")` vaut 1. `hash::hex32(u32)` et `hash::hex64(u64)` écrivent en hexadécimal minuscule zéro-complété. Aucune de ces fonctions n'est résistante aux attaques : pour SHA-2 et HMAC voir `std::crypto`.
- **`std::uuid` — UUID de la RFC 9562 (ex-4122).** `Uuid { hi: u64, lo: u64 }` (les 16 octets, premier octet = poids fort de `hi`) ; comme toute structure NOVA il se déplace (`copy(&self)` pour en dupliquer un), se range dans une `HashMap` et s'ordonne comme son texte (`impl Ord` : `less`, donc `Vec<Uuid>::sort()` ; les v7 se trient par date). Constructeurs : `nil()`, `max_value()`, `from_parts(hi, lo)`, `from_bytes(&Vec<u8>)` (exactement 16 octets), `parse(&str)`, `v4()`, `v7()`, `v3(&espace, nom)`, `v5(&espace, nom)` et les espaces `namespace_dns()`, `namespace_url()`, `namespace_oid()`, `namespace_x500()`. Lecture : `version() -> u8`, `variant() -> Variant::{Ncs, Rfc4122, Microsoft, Future}`, `to_bytes()`, `byte(i)`, `is_nil()`, `equals(&autre)`, `timestamp_ms() -> Option<i64>` (v7 seulement). Écriture : `to_string()` (minuscules, 8-4-4-4-12), `to_simple()` (32 chiffres), `to_urn()` (`urn:uuid:…`), `to_braced()` (`{…}`).
- **Production.** `v4()` rend 122 bits de l'aléa du système (`Result<Uuid, IoError>`) ; `v4_with(&mut Rng)` et `v4_from_bytes(&Vec<u8>)` (16 octets, bits de version et de variante forcés) servent aux tests reproductibles. `v7()` met 48 bits de millisecondes Unix (`std::time`), un compteur de 12 bits et 62 bits d'aléa : **les v7 d'un même processus sont strictement croissants**, même dans la même milliseconde, entre threads (le compteur est partagé et protégé par un verrou, `std/uuid/mod.c`) et même si l'horloge recule ; si les 4096 valeurs d'une milliseconde sont épuisées l'horodatage avance d'une milliseconde « empruntée » (RFC 9562 §6.2, méthode 1). Pas de monotonie entre processus. `v7_from_parts(ms, rand_a, rand_b)` rejoue l'exemple A.6 de la RFC. `v5` hache l'espace de noms puis le nom avec SHA-1 (`crypto::Sha1`), `v3` avec MD5 (`hash::Md5`) : mêmes entrées, même UUID, conforme aux exemples de la RFC 9562 (`v5(DNS, "www.example.com") == 2ed6657d-e927-568b-95e1-2665a8aea6a2`) et à Python ; le nom est lu comme des octets (UTF-8 compris) sans limite de longueur.
- **Lecture tolérante.** `Uuid::parse` (aussi `uuid::parse`) accepte majuscules et minuscules, la forme à tirets (36 caractères), les 32 chiffres seuls, `{…}` autour de l'une ou l'autre et le préfixe `urn:uuid:` (casse libre) ; rien n'est rogné (une espace ou un saut de ligne autour est une erreur). Erreurs (`UuidError`, avec `message()`) : `InvalidLength` (ni 32 ni 36 caractères après retrait du préfixe ou des accolades, y compris `urn:uuid:` seul, `{}` et `urn:uuid:{…}`), `InvalidCharacter` (premier octet qui n'est pas hexadécimal, non ASCII compris), `InvalidFormat` (tiret absent aux colonnes 8, 13, 18, 23 de la forme à tirets, accolade ouvrante ou fermante seule). Aucun texte ne fait paniquer `parse`.
- **`std::signal` — signaux POSIX.** `enum Signal { Interrupt, Terminate, Hangup, User1, User2, Pipe, Child, Alarm }` (`SIGINT`, `SIGTERM`, `SIGHUP`, `SIGUSR1`, `SIGUSR2`, `SIGPIPE`, `SIGCHLD`, `SIGALRM` ; `number()`, `name()`, `index()`, `copy()`) — un `enum` NOVA se déplace : les fonctions prennent le signal par valeur (`signal::watch(Signal::Interrupt)`), `copy()` en réutilise un. `signal::watch(sig) -> Result<Done, IoError>` installe (`sigaction`) un gestionnaire qui ne fait que lever un drapeau et écrire un octet dans un tube de réveil propre au signal (opérations async-signal-safe ; aucun code NOVA ne s'exécute dans le gestionnaire). `caught(sig) -> bool` lit le drapeau, `take(sig) -> bool` le lit et le remet à zéro (plusieurs signaux avant lecture ne comptent qu'une fois), `ignore(sig)` (`SIG_IGN`), `reset(sig)` (`SIG_DFL` et drapeau effacé : `Interrupt` tue de nouveau le processus), `send_self(sig)` (`raise` : synchrone, le drapeau est levé au retour — pour les tests ; sans `watch` ni `ignore` le comportement par défaut s'applique, souvent la mort du processus), `send_process(sig)` (`kill(getpid())` : asynchrone, comme un signal d'un autre processus, envoyable depuis un autre thread). Compagnon C : `std/signal/mod.c`.
- **Attente passive.** `signal::wait(sig, timeout_ms: i64) -> bool` dort dans `poll` sur le tube de réveil jusqu'à la réception de `sig` ou l'expiration du délai, et rend vrai en remettant le drapeau à zéro (comme `take`) : aucun CPU consommé (0 tick après 3 s d'attente) et réaction immédiate, quel que soit le thread qui reçoit le signal. `timeout_ms == 0` ne fait que `take` ; un délai négatif attend sans limite ; sans `watch` préalable le signal n'est pas reçu et l'attente dure tout le délai. `signal::wait_any(&Vec<Signal>, timeout_ms) -> Option<Signal>` attend le premier d'un ensemble (rang le plus petit s'il y en a plusieurs ; les autres drapeaux restent levés).
- **`EINTR`.** Le gestionnaire est installé **sans `SA_RESTART`** : un appel système bloquant du thread qui reçoit le signal rend `EINTR`. `std::networking` (`accept`, `connect`, `read`, `write`), `std::process` et `std::threading` (`sleep_ms`) reprennent sur `EINTR` d'eux-mêmes : un signal n'y fait jamais échouer d'opération (vérifié : 150 requêtes HTTP pendant 300 `SIGUSR1`, toutes réussies) mais n'interrompt pas non plus un `accept` — pour arrêter un serveur on passe par `Running::stop`. `io::read_line`/`io::read_all` (entrée standard) NE reprennent PAS : interrompus, ils rendent `Err(IoError::Other(4))` (`code() == 4` sous Linux) et le programme regarde `take`. L'indicateur d'erreur de `stdin` est remis à zéro avant chaque lecture (`clearerr`) : la lecture suivante reprend normalement. `Child` n'est signalé qu'à la terminaison d'un fils (`SA_NOCLDSTOP`) ; `Pipe` surveillé ou ignoré fait échouer l'écriture en `EPIPE` au lieu de tuer le processus (la std de `networking` n'envoie déjà jamais `SIGPIPE`). Plateforme : POSIX, testé sous Linux/glibc ; seuls `getrandom` (derrière `__linux__`) et `pipe`/`poll`/`sigaction` sont spécifiques.
- **Arrêter un `http::Server` sur Ctrl-C ou `kill`.** La boucle principale attend le signal par tranches courtes (le test de `Terminate` se fait avec `take` dans le même tour), puis appelle `Running::stop`, qui lève le drapeau d'arrêt, réveille chaque thread bloqué dans `accept` par une connexion et les joint :

  ```
  use std::http::Request;
  use std::http::Response;
  use std::http::Server;
  use std::io::IoError;
  use std::signal;
  use std::signal::Signal;

  fn bonjour(etat: &i64, requete: &Request) -> Response {
      return Response::text(200, "bonjour\n")
  }

  fn servir(port: u16) -> Result<i64, IoError> {
      // Ctrl-C et `kill` ne tuent plus le programme : ils lèvent un drapeau
      signal::watch(Signal::Interrupt)?
      signal::watch(Signal::Terminate)?
      let mut serveur: Server<i64> = Server::new(0)
      serveur.get("/", bonjour)
      let en_marche = serveur.listen("127.0.0.1", port, 4)?
      print("à l'écoute sur le port", en_marche.port())
      let mut arret = false
      while !arret {
          // dort dans `poll` (aucun CPU) jusqu'à 200 ms ou jusqu'au signal
          if signal::wait(Signal::Interrupt, 200) || signal::take(Signal::Terminate) {
              arret = true
          }
      }
      print("arrêt demandé : fin des connexions en cours")
      return Ok(en_marche.stop())
  }

  fn main() -> i32 {
      match servir(8080) {
          Ok(servies) => {
              print("connexions servies :", servies)
              return 0
          },
          Err(e) => {
              print("erreur :", e.message())
              return 1
          },
      }
  }
  ```

  Lancé, ce programme répond à `curl http://127.0.0.1:8080/`, puis sort proprement (« connexions servies : 1 ») sur `kill -INT` comme sur `kill -TERM`.
- Limites : pas de monotonie des v7 entre processus ; `Rng` n'est pas partageable entre threads (un par thread) ; pas de `jump`/`long_jump` xoshiro, pas de flottants gaussiens ni de tirage dans une plage de flottants ; pas d'UUID v1, v6 ni v8 en production (ils se lisent et se classent) ; xxHash n'est pas incrémental (`xxh32`/`xxh64` d'une traite seulement) ; pas de `SIGKILL`/`SIGSTOP` (non interceptables), de signaux temps réel ni de masquage par thread (`pthread_sigmask`) ; un signal reçu est un événement binaire (pas de compteur, pas de `siginfo`).

### **23.34 Chemins POSIX (`std::path`)**

- Fonctions libres sur des `&str` (une `string` s'y passe), **purement lexicales** : aucune ne touche au disque ni ne suit les liens symboliques (pour un chemin réel, `filesystem::canonicalize`). Le séparateur est `/` seul (POSIX) ; `\` est un octet ordinaire. Un chemin qui commence par `/` (même `//`) est absolu. Un *composant significatif* est un morceau non vide entre deux `/` qui n'est pas `.` ; `..` en est un. Les barres répétées (`a//b`) et finales (`a/b/`) ne comptent pas.
- Construction : `join(a, b)` (un `/` entre les deux sans le doubler ; `b` absolu remplace `a` ; si l'un est vide, le résultat est l'autre ; `a` n'est pas normalisé : `join("a//", "b")` donne `a//b`), `with_extension(chemin, ext)` (remplace, ajoute ou, avec `""`, retire la dernière extension ; sans nom de fichier — `""`, `/`, `..` — rend le chemin tel quel ; les barres finales sont perdues), `with_file_name(chemin, nom)` (remplace le dernier composant ; sans nom de fichier, ajoute comme `join`). `ext` et `nom` sont insérés tels quels (pas de `/` attendu).
- Découpage : `components(chemin) -> Vec<string>` (`"/"` en premier pour un chemin absolu, puis chaque composant significatif : `.` disparaît, `..` reste ; `""` et `.` n'ont aucun composant), `parent` (le texte d'origine est conservé jusqu'à la coupure : `/a/b` → `/a`, `/a` → `/`, `a` → `""`, `//a///b/` → `//a` ; `None` pour `""`, `/`, `.`, donc une boucle `parent` termine toujours), `file_name` (dernier composant, `None` pour `..`, `/`, `""` ; `a/b/` et `a/.` donnent `b` et `a`), `stem` et `extension` (dernier `.` du nom, sauf en tête : `.bashrc` n'a pas d'extension, `archive.tar.gz` donne `archive.tar` et `gz`, `foo.` donne `foo` et `""`).
- `normalize(chemin)` : résout `.` et `..` et supprime les barres répétées et finales, sans toucher au disque. Un `..` au-dessus de la racine d'un chemin absolu est ignoré (`/../a` → `/a`) ; un chemin relatif garde ses `..` de tête (`a/../..` → `..`, `../a` → `../a`). Le résultat n'est jamais vide : `.` pour un relatif sans composant, `/` pour un absolu. Idempotente. Limite : `a/lien/..` n'est pas forcément `a` si `lien` est un lien symbolique.
- Préfixes : `starts_with(chemin, préfixe)` et `strip_prefix(chemin, préfixe) -> Option<string>` comparent composant par composant, sans normaliser (`/ab` ne commence pas par `/a`, `a/./b` commence par `a/b`, tout chemin commence par `""`) ; `strip_prefix` rend `""` si les deux sont égaux. `relative_to(base, chemin) -> Option<string>` rend le chemin pour aller de `base` à `chemin` (comme `relpath`) après avoir normalisé les deux : `relative_to("/a/b", "/a/c/d")` donne `../c/d`, deux chemins égaux donnent `.` ; `None` si l'un est absolu et l'autre non, ou si `base` garde des `..` que `chemin` n'a pas.
- `is_safe_relative(chemin)` : vrai si le chemin est relatif, sans octet NUL, et si aucun `..` ne remonte au-dessus de son point de départ (`a/../b` oui ; `..`, `../a`, `a/../../b`, `/etc` non ; `""` oui). Pensé pour les serveurs de fichiers statiques : décoder l'URL (`encoding::percent_decode`) **avant** de vérifier, puis `join` à la racine servie. La vérification est lexicale : un lien symbolique placé dans le répertoire servi reste une sortie possible.
- Environnement : `home_dir() -> Option<string>` (`$HOME`, `None` s'il est absent ou vide), `temp_dir() -> string` (`$TMPDIR` s'il est défini et non vide, sinon `/tmp`).
- Les fonctions sont linéaires en la taille du chemin (vérifié sur 50 000 composants) et ne paniquent sur aucune entrée.

### **23.35 Journal (`std::log`)**

- `Level` : `Trace` < `Debug` < `Info` < `Warn` < `Error` (`rank()` de 0 à 4, `name()` en majuscules, `Level::parse(&str)` sans égard à la casse — `warning` vaut `Warn` —, `Level::from_rank`, `copy()` car un `enum` n'est pas copiable ; `impl Ord`). `level_from_env("LOG", défaut)` lit le niveau dans une variable d'environnement (`LOG=debug`), le défaut si elle est absente ou ne nomme pas un niveau.
- `Logger` : `Logger::new_stderr(niveau)`, `new_stdout(niveau)` (par stdio, donc dans l'ordre de `print`), `to_file(chemin, niveau) -> Result<Logger, IoError>` (ouvre le fichier en ajout à chaque ligne par `filesystem::append` : une rotation externe qui renomme le fichier est suivie ; erreur si le fichier ne peut pas être ouvert), `from_env(variable, défaut)` (stderr au niveau de la variable). Réglages avant partage : `with_field(clé, valeur)` (champ fixe, écrit sur chaque ligne) et `with_format(Format::Text | Format::JsonLines)`.
- Écriture : `log(niveau, message)`, `trace`/`debug`/`info`/`warn`/`error(message)` et leurs variantes `*_with(message, &Vec<Field>)`, `log_with(niveau, message, &champs)`. Un champ est `Field { key, value }` (des textes), construit par `log::field(clé, valeur)`, `field_i64`, `field_bool`, `field_f64`. `set_level(niveau)` (atomique, effet immédiat), `level()`, `enabled(niveau)` (évite de construire un message inutile), `lines()` (lignes écrites), `failures()` (écritures échouées : disque plein, fichier devenu inaccessible — un échec ne fait jamais échouer le programme), `format_line(millis, niveau, message, &champs)` (la ligne sans fin de ligne, pure, sert aux tests).
- Format texte : `2026-12-30T09:00:00.123Z INFO message clé=valeur clé2="deux mots"` (UTC, à la milliseconde, via `std::time` ; niveau en majuscules ; message omis s'il est vide ; champs fixes puis champs de l'appel). Une valeur vide ou contenant une espace, `"`, `=`, `\` ou un caractère de contrôle est entre guillemets avec `\"` et `\\` ; une clé est assainie (octet de contrôle, espace, `=`, `"` → `_`, clé vide → `_`). Format JSON-lignes : un objet `std::json` par ligne, `{"time":…,"level":"INFO","msg":…,` puis les champs (valeurs textuelles) ; une clé de champ `time`, `level` ou `msg` reçoit un `_` en tête, un champ répété garde sa dernière valeur.
- Une ligne reste une ligne : dans le format texte, `\n`, `\r`, `\t` et tout autre octet de contrôle (y compris 127) d'un message ou d'une valeur sont écrits `\n`, `\r`, `\t`, `\xNN` ; en JSON, ce sont les échappements JSON. Les octets non ASCII passent tels quels (rien ne valide l'UTF-8).
- Threads : `Logger` est `Send` et ses méthodes prennent `&self` ; on le partage par `Shared<Logger>` (`partagé.get()`). Un `Mutex` interne couvre la lecture de l'horloge, la mise en forme et l'écriture : une ligne est écrite d'un seul bloc (un seul `write(2)`, un seul `puts` ou un seul ajout de fichier), sans entrelacement même au-delà de 300 Kio, et les horodatages ne décroissent pas dans la sortie. Vérifié avec 8 fils × 200 lignes dans un fichier (1 600 lignes entières, chaque couple fil/indice une fois, ordre propre à chaque fil conservé), 4 fils sur stderr avec une ligne de 300 Kio, et en JSON-lignes.
- Limites : pas de journal global implicite (en créer un et le partager), pas de rotation intégrée (le fichier est rouvert à chaque ligne, ce qui coûte un `open`/`close` par ligne), pas de niveaux par module, les champs sont des textes (en JSON, aussi les nombres). Un `Level` s'utilise par valeur (`Level::Info` à chaque appel) ; l'appel d'une méthode sur une variante nue (`Level::Info.name()`) échoue à `nova build` à cause d'un défaut du compilateur : lier d'abord (`let l = Level::Info`).

### **23.36 Arguments de la ligne de commande (`std::cli`)**

- Déclaration (instructions sur une `Command`, sans chaînage — une instruction finit à la fin de la ligne) : `Command::new(nom, description)`, `flag(court, long, aide)`, `option(court, long, nom_de_valeur, aide)`, `positional(nom, aide)`, `subcommand(Command)`, `version(texte)`, `require_subcommand()`. `court` est un seul caractère (UTF-8 accepté) ou `""`, `long` un nom sans `--` ou `""` ; l'identifiant utilisé par les accesseurs est le nom long, sinon le court. Des modificateurs agissent sur le **dernier** argument déclaré : `default(valeur)` (sur un drapeau, `"true"` le fait valoir par défaut), `required()`, `variadic()` (positionnel qui recueille le reste, dernier de la liste), `negatable()` (accepte `--no-<long>`), `int()` (valeur entière décimale), `one_of("a,b,c")` (valeur parmi une liste). Une déclaration invalide (nom en double, court de plus d'un caractère, positionnel après un variadique, positionnels et sous-commandes ensemble…) est une erreur de programmation et fait `panic` à la déclaration, jamais sur les arguments reçus.
- Formes reconnues par `parse(&Vec<string>)` (arguments sans le nom du programme) : `--opt valeur`, `--opt=valeur`, `-o valeur`, `-ovaleur`, `-o=valeur`, drapeaux courts groupés `-abc` (le dernier du groupe peut prendre une valeur : `-vo fichier`, `-vofichier`), `--no-x`, `--` (tout ce qui suit est positionnel), `-` seul (positionnel). Une option répétée accumule ses valeurs, un drapeau répété se compte (`-vvv`). La valeur d'une option est l'argument suivant, sauf s'il ressemble à une option (`-` suivi d'autre chose qu'un chiffre, ou `--`) : `--n -5` convient, `--sortie --verbose` est une valeur manquante ; `--sortie=--verbose` donne toujours la valeur. Pas d'abréviation des noms longs, casse exacte ; un argument négatif comme positionnel s'écrit après `--`.
- `Matches` : `flag(nom) -> bool` (dernier mot entre `--x` et `--no-x`), `count(nom)`, `value(nom) -> Option<string>` (dernière valeur ; la valeur par défaut si l'option est absente), `value_or(nom, défaut)`, `values(nom) -> Vec<string>`, `value_i64(nom) -> Option<i64>`, `is_present(nom)`, `positionals() -> Vec<string>` (tous les arguments ordinaires, ceux d'après `--` compris ; un positionnel est aussi lisible par son nom), `command_name()`. Sous-commandes : `subcommand_name() -> Option<string>` et `subcommand() -> Option<&Matches>` (le langage n'a pas de tuples : deux accesseurs au lieu d'un couple). Le premier argument ordinaire d'une commande qui a des sous-commandes la nomme ; tout ce qui suit est analysé par elle, les options placées avant son nom par la commande parente ; un nom inconnu est `UnknownSubcommand`.
- `CliError` : `UnknownOption(option)`, `MissingValue(option)`, `UnexpectedValue(option)` (`--drapeau=1`), `MissingRequired(nom)`, `InvalidValue(option, valeur, attendu)`, `UnexpectedArgument(valeur)`, `UnknownSubcommand(nom)`, `MissingSubcommand`, `HelpRequested(aide)` (`--help`, `-h` si non déclarés ; l'aide de la commande ou sous-commande concernée) et `VersionRequested(texte)` (`--version`, `-V` quand `version` est posée). `message()` donne une phrase française (« option inconnue : --x », « l'option --sortie attend une valeur », « argument obligatoire absent : <fichier> », « valeur invalide « abc » pour --n (attendu : un entier) ») ; `is_request()` distingue les deux demandes des fautes. `--help` est traité dès qu'il est rencontré, avant les contrôles d'arguments obligatoires et après les erreurs qui le précèdent.
- Aide : `help()` rend la description, `Utilisation : prog [OPTIONS] <entrée> [reste]... [COMMANDE]`, puis les sections `Arguments :`, `Options :` et `Commandes :` dont les descriptions sont alignées en colonnes (largeur calculée en caractères), avec les remarques `[défaut : x]`, `[obligatoire]`, `[entier]`, `[valeurs : a, b]` ; `-h, --help` (et `-V, --version`) y figurent sauf s'ils sont déclarés. `usage()` rend la seule ligne d'utilisation. L'aide d'une sous-commande utilise le nom complet (`app remote add`).
- Programme : `parse_env(&Command)` analyse `std::env::args()` sans l'indice 0 ; `parse_env_or_exit(&Command) -> Matches` affiche `--help`/`--version` sur la sortie standard et sort avec 0, ou écrit `erreur : …`, l'utilisation et un rappel sur la sortie d'erreur et sort avec 2. Ne pas importer ensemble `std::cli::Command` et `std::process::Command` sans qualifier l'un des deux.
- Limites : pas de valeurs par défaut calculées, pas d'options globales héritées par les sous-commandes, pas de groupes d'options exclusives, pas d'abréviations ni de suggestions (« vouliez-vous dire … »), pas de complétion de shell. Les arguments et leurs valeurs sont recopiés : la mémoire est proportionnelle à leur taille (vérifié avec 50 000 arguments, un groupe de 200 000 drapeaux et des valeurs de 1 Mo).

### **23.37 HTTP étendu (`std::http`)**

Étend §23.29 sans en casser l'API : tout programme écrit pour §23.29 et §23.32 se compile et se comporte pareil (hors les durcissements listés plus bas). `std/http/mod.nx` déclare quatre sous-modules (`mod files; mod guard; mod multipart; mod sse;`) et garde ses fonctions publiques ; l'unité C compagnon `std/http/mod.c` (§23.20) ne contient que de petites fonctions système (`open` sans suivre les liens, `fstat`, `pread`, une écriture de journal) déclarées par `@extern("C")` dans `mod.nx`.

- **Fichiers statiques** : `Server::serve_dir(préfixe, répertoire)` et `serve_dir_with(préfixe, répertoire, &StaticOptions { index, dotfiles, max_age })` (`StaticOptions::new()` : index `index.html`, fichiers cachés refusés, pas de `Cache-Control`). Les routes enregistrées par `route`/`get`… passent avant les montages ; plusieurs montages sont essayés dans l'ordre. Seuls `GET` et `HEAD` servent (`OPTIONS` répond `204`, toute autre méthode `405`, avec `Allow: GET, HEAD, OPTIONS`). Un fichier n'est **jamais chargé en mémoire** : il est envoyé par blocs de 64 Kio lus par `pread`, donc il n'y a pas de limite de taille de fichier (la mémoire utilisée ne dépend pas de sa taille) ; `Content-Length`, `ETag` et `Last-Modified` viennent d'un `fstat` sur le descripteur déjà ouvert.
- **Chemins sûrs** : le chemin sous le préfixe est décodé **une seule fois** ; un NUL ou un caractère de contrôle (`%00`, `%0d%0a`) donne `400`, un segment `..` ou une `\` `403` (même si le résultat resterait sous la racine : `/a/../b` est refusé), un segment qui commence par `.` `404` (sauf `dotfiles: true`), les segments vides et `.` sont ignorés. Le chemin obtenu est joint à la racine puis résolu par `filesystem::canonicalize` (liens symboliques suivis) ; si le résultat canonique sort de la racine canonique, `403`. Un lien symbolique qui reste sous la racine est servi. Le fichier est ouvert par son chemin canonique avec `O_NOFOLLOW`. `%2e%2e`, `..%2f`, `%252e` (décodé en nom littéral `%2e%2e`), `\`, UTF-8 surlong, `//etc/passwd`, lien sortant vers un fichier ou un répertoire : testés, jamais de contenu hors racine.
- **Réponses de fichier** : `Content-Type` d'après l'extension (`html css js json txt md csv xml svg png jpg gif webp avif bmp ico wasm pdf woff woff2 ttf otf eot mp3 wav ogg mp4 webm zip gz tar`, `application/octet-stream` sinon ; les types textuels portent `charset=utf-8`), `ETag: "<taille hex>-<mtime ns hex>"`, `Last-Modified` (IMF-fixdate), `Accept-Ranges: bytes`, `X-Content-Type-Options: nosniff`, `Cache-Control: public, max-age=N` si `max_age` ≥ 1 (`no-cache` pour 0, rien si négatif). Un répertoire sans `/` final reçoit `301` vers `…/` (reconstruit à partir du chemin nettoyé, la requête `?…` conservée : jamais de redirection ouverte `//hôte`) ; avec `/`, son `index` (`404` s'il manque ou si `index` est vide : pas de liste de répertoire).
- **Conditions et intervalles** (RFC 9110) : `If-Match`/`If-Unmodified-Since` en échec `412` ; `If-None-Match` (comparaison faible, liste, `*`) ou `If-Modified-Since` (lue seulement sans `If-None-Match`) satisfaits `304` sans corps ni `Content-Length` ; `Range: bytes=a-b`, `a-`, `-n` (un seul intervalle) → `206` avec `Content-Range: bytes a-b/taille`, `b` au-delà de la fin ramené à la fin ; un intervalle hors du fichier, inversé, non numérique, `-0` ou sur un fichier vide → `416` avec `Content-Range: bytes */taille` ; plusieurs intervalles et les unités autres que `bytes` sont ignorés (`200`, fichier entier) ; `If-Range` (ETag fort ou date) périmé → `200` entier. `HEAD` rend les mêmes en-têtes (`206`, `304`… compris) sans corps.
- **Cookies** : `Request::cookies() -> Vec<Param>` et `cookie(nom)` lisent tous les en-têtes `Cookie` (valeurs décodées de `%XX`, guillemets extérieurs retirés, `%` mal formé laissé tel quel, premier cookie de ce nom gagnant, paires sans `=` ou à nom invalide ignorées, 200 au plus). `Response::set_cookie(nom, valeur, &CookieOptions) -> Result<Done, CookieError>` ajoute un `Set-Cookie` indépendant (plusieurs possibles, les précédents restent) ; `CookieOptions { path, domain, max_age: Option<i64>, http_only, secure, same_site: SameSite }`, `CookieOptions::new()` = `Path=/; HttpOnly; SameSite=Lax`, sans `Secure` (HTTP en clair). `SameSite` : `Strict`, `Lax`, `CrossSite` (écrit `SameSite=None`, qui exige `secure`), `Unset`. La **valeur est pourcent-encodée** dès qu'un octet sort de la grammaire RFC 6265 (CR, LF, `;`, espace, `"`, `,`, `\`, `%`, contrôles, non ASCII) : aucune valeur ne peut injecter d'attribut ni d'en-tête. Refus (`CookieError`, rien n'est ajouté) : nom vide ou qui n'est pas un `token` (`InvalidName`), `path`/`domain` avec `;` ou contrôle (`InvalidAttribute`), `SameSite=None` ou préfixe `__Secure-`/`__Host-` sans `Secure`, `__Host-` avec `Domain` ou sans `Path=/` (`Inconsistent`). `delete_cookie(nom)` / `delete_cookie_with(nom, &options)` écrivent `Max-Age=0` et une expiration passée (`Secure` ajouté pour un nom préfixé). `Response::add_header` n'écrase pas, `header_all` / `Request::header_all` rendent toutes les valeurs.
- **Formulaires** : `Request::form() -> Vec<Param>` (corps `application/x-www-form-urlencoded`, décodé comme une requête ; vide pour un autre `Content-Type`, dont le type de média est comparé sans casse ni paramètres), `form_get(nom)`, `content_type()`. `multipart::parse(content_type, corps) -> Result<Vec<Part { name, filename: Option<string>, content_type: Option<string>, data: string }>, HttpError>` (aussi `Request::multipart()`, `multipart::parse_with(.., &Limits)`) : délimiteur de 1 à 70 octets permis par la RFC 2046 (entre guillemets accepté), préambule et épilogue ignorés ; `data` garde les octets tels quels (NUL, `\r\n`, texte qui ressemble à un délimiteur : un `\r\n--limite` n'est un délimiteur que suivi de `--` ou d'espaces puis CRLF) ; `filename` est **ramené à son dernier segment** (`C:\x\a.txt`, `../../etc/passwd` → `a.txt`, `passwd`) et peut être vide (champ fichier sans fichier). Bornes par défaut : 100 parties (`TooLarge`), 16 Mio par partie (`TooLarge`), 16 en-têtes par partie et 8 Kio d'en-têtes (`HeaderTooLarge`) ; `Malformed` pour un type autre, un délimiteur absent ou invalide, un délimiteur de fin manquant, une partie sans `Content-Disposition: form-data; name=…`, un NUL dans le nom ou le nom de fichier. Le corps entier est déjà en mémoire (borné par `Server::max_body`).
- **Server-Sent Events** : `Server::stream(motif, fn(&S, &Request, TcpStream))` enregistre un flux `GET` ; les intergiciels s'appliquent d'abord (un `before` peut refuser avec 401, la limitation de débit répondre 429), puis le serveur écrit lui-même l'en-tête `200` (`Content-Type: text/event-stream`, `Cache-Control: no-cache`, `X-Accel-Buffering: no`, `Connection: keep-alive`, sans longueur ni `chunked` ; les `after`, CORS et en-têtes de sécurité y sont appliqués) et donne la connexion au gestionnaire (`Last-Event-ID` est dans `request.header`). Module `sse` : `send(&mut flux, événement, données)`, `send_with_id(.., id, ..)` (une donnée sur plusieurs lignes donne plusieurs `data:` ; `événement` vide : pas de ligne `event:` ; CR/LF dans `id`/`événement` remplacés par des espaces, `\r\n`, `\r` et `\n` dans les données tous traités comme fins de ligne), `comment(&mut flux, texte)`, `keepalive` (`: keepalive`), `retry(&mut flux, ms)`, `start`/`start_with` (en-tête pour un gestionnaire de `Server::upgrade`) ; chacune rend `Result<Done, IoError>` (`BrokenPipe`/`ConnectionReset` quand le client est parti : le gestionnaire doit s'arrêter). Chaque événement est un seul `write` : les événements arrivent au fur et à mesure.
- **Intergiciels sans fermetures** : `Server::before(fn(&S, &mut Request) -> Option<Response>)` (peut modifier la requête, par exemple son chemin ; `Some(réponse)` répond à la place des routes et court-circuite les suivants) et `Server::after(fn(&S, &Request, &mut Response))`, chacun dans l'ordre d'enregistrement ; les `after` s'appliquent à toute réponse (routes, fichiers, `404`/`405`, réponse d'un `before`, `429`). Ordre d'une requête : limitation de débit → préflight CORS → `before` → aiguillage (`upgrade`, `stream`, routes, montages statiques, `405`/`404`) → CORS → en-têtes de sécurité → `after` → journal. Prêts à l'emploi : `cors(origines, méthodes, en-têtes)` (`*` ou liste séparée par des virgules ; un `OPTIONS` avec `Origin` et `Access-Control-Request-Method` reçoit `204` avec `Access-Control-Allow-Origin/Methods/Headers/Max-Age` avant toute route, ou `204` sans en-tête CORS si l'origine est inconnue ; les autres réponses à une origine permise reçoivent `Access-Control-Allow-Origin` et `Vary: Origin` ; `cors_options(identifiants, max_age)` ajoute `Access-Control-Allow-Credentials: true`, avec `*` l'origine de la requête est alors renvoyée), `security_headers(true)` (`X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, sans écraser un en-tête déjà posé) et `content_security_policy(texte)`, `rate_limit(max, fenêtre_ms)` (fenêtre fixe par adresse IP du pair, `Mutex<HashMap>` ; au-delà, `429` avec `Retry-After` en secondes arrondies au-dessus ; 0 la désactive ; table de 10 000 clients au plus, vidée quand elle déborde), `request_log(true)` (une ligne par requête sur stderr, `ip MÉTHODE chemin statut duréems`, un seul `write`, octets de contrôle du chemin remplacés par `?`).
- **Client persistant** : `Client::new()` (délai 30 s, redirections suivies, corps de 16 Mio au plus), `set_timeout(ms)`, `set_header`, `basic_auth(utilisateur, mot de passe)`, `bearer_auth(jeton)`, `set_follow_redirects`, `set_max_body`, `get`/`head`/`delete`/`post`/`put`/`patch`, `request(méthode, url, &en-têtes, corps)`, `close_idle()`. Les connexions sont **gardées par hôte:port** (8 inactives au plus) et réutilisées ; avant de réutiliser une connexion inactive, le client vérifie par une lecture de 1 ms que le serveur ne l'a pas fermée (sinon il en ouvre une neuve) ; si l'écriture ou la lecture échoue quand même sur une connexion réutilisée, la requête est rejouée **une seule fois**, sur une connexion neuve, et seulement pour une méthode idempotente (`GET`, `HEAD`, `PUT`, `DELETE`, `OPTIONS`) : un `POST` n'est jamais rejoué. `connections_opened()` et `connections_reused()` comptent. Redirections : `303` (et `301`/`302` sur un `POST`) deviennent un `GET` sans corps ni en-têtes `Content-*` ; `307`/`308` gardent méthode et corps ; au plus 5 ; vers un autre hôte ou port, l'en-tête `Authorization` n'est plus envoyé ; une `Location` `//hôte/…` est résolue comme relative au schéma. Cookie jar optionnel (`enable_cookies`, `cookie(nom)`, `cookie_count`, `clear_cookies`) : les `Set-Cookie` sont rangés par hôte (`Domain` ignoré) et par chemin, renvoyés quand le chemin correspond ; `Max-Age` ≤ 0 ou `Expires` passé effacent ; un cookie `Secure` n'est pas gardé (le client est en clair) ; un en-tête `Cookie` explicite passe avant le pot ; 200 cookies au plus, expirations futures non suivies. `http::get`/`post`/`request` gardent leur comportement (une connexion par appel).
- **`parse_response_text(&str) -> Result<Response, HttpError>`** lit une réponse déjà en mémoire (ligne d'état `HTTP/1.0` ou `HTTP/1.1`, `Content-Length`, `chunked` avec extensions et trailers, ou jusqu'à la fin du texte ; une réponse `1xx` autre que 101 est passée, `204`/`304`/`HEAD` n'ont pas de corps) : `Closed` si le corps est tronqué, `Malformed` pour une version mal écrite ou un code qui n'a pas trois chiffres, `Unsupported` pour `HTTP/2.0`, `HTTP/0.9`…
- **Durcissement du protocole** (serveur et client) : `Content-Length` répété avec des valeurs différentes, signé (`+5`), en hexadécimal, en liste (`5 5`) ou plus grand qu'un `i64` → `400` (identique répété : accepté) ; `Content-Length` avec `Transfer-Encoding` → `400` ; un `Transfer-Encoding` qui n'est pas exactement `chunked` → `400` ; deux `Host` → `400` ; un nom d'en-tête qui n'est pas un `token` (espace, parenthèse…) ou un NUL/CR isolé dans une valeur → `400` ; plus de 100 trailers → `431` ; plus de 10 lignes vides avant la requête → `400` ; ligne de requête à 4 champs, méthode en minuscules ou cible sans `/` → `400`. Un gestionnaire ne peut plus fausser le cadrage ni injecter d'en-tête : à l'écriture, les en-têtes `Content-Length` et `Transfer-Encoding` de l'application sont ignorés (le serveur pose le sien), `Connection: close` est respecté, un CR/LF/NUL dans une valeur devient une espace et un en-tête dont le nom n'est pas un `token` est omis ; `1xx`, `204` et `304` n'ont ni `Content-Length` ni corps. `Expect: 100-continue` reçoit `100 Continue` avant la lecture du corps (`413` sans `100` si le corps annoncé dépasse `max_body`). Le client refuse (`Malformed`), avant d'ouvrir une connexion, une méthode ou un nom d'en-tête qui n'est pas un `token`, une valeur d'en-tête avec NUL/CR/LF et une cible avec espace ou caractère de contrôle (`Url::parse` les laisse passer dans le chemin et la requête) ; une version de réponse mal écrite est `Malformed`, `HTTP/2.0` et autres versions bien formées mais pas 1.0/1.1 sont `Unsupported`.
- **Limites** : pas de TLS (`https://` refusé), pas de compression, pas de `multipart/byteranges` (plusieurs intervalles ignorés), pas de liste de répertoire. Un fichier statique est vérifié puis ouvert par son chemin canonique avec `O_NOFOLLOW` : une course où un lien remplace un composant du chemin entre la résolution et l'ouverture reste théoriquement possible pour un attaquant qui peut écrire sous la racine (ne pas servir un répertoire modifiable par des tiers). Une connexion occupe un fil du serveur tant qu'elle est ouverte : un flux SSE ou un client lent en occupe un jusqu'à son retour ou `idle_ms`, et `Running::stop` les attend (prévoir plus de fils que de flux simultanés). La limitation de débit se fonde sur l'adresse du pair, jamais sur `X-Forwarded-For` (derrière un proxy, toutes les requêtes ont son adresse), et une table pleine de 10 000 clients est vidée (les compteurs repartent de zéro). Le pot à cookies du client ignore `Domain` et ne suit pas les expirations futures. Le `Content-Type` d'un fichier vient de son seul nom (pas de détection de contenu).

### **23.38 Collections ordonnées et ensembles (`std::collections`)**

- `HashSet<T>` (`std::collections::hash_set`) est une `HashMap<T, Marqueur>` dont on ne garde que les clés : mêmes contraintes de clé que `HashMap` (hachage et égalité structurels fournis par le compilateur : entiers, `bool`, `char`, textes par contenu, structs/enums/tableaux de ces types ; flottants, références et pointeurs refusés). `new`, `with_capacity`, `insert(T) -> bool` (`false` pour un doublon, qui est détruit), `contains(&T)`, `remove(&T) -> bool`, `len`, `is_empty`, `clear`. Parcours par cases comme `HashMap` (`slots`, `occupied`, `key_at`, dans l'ordre de la table). Relations sans copie : `is_subset`, `is_superset`, `is_disjoint`. Les opérations qui construisent de nouveaux ensembles, `union`, `intersection`, `difference`, `symmetric_difference`, `clone_set` et `to_vec`, exigent `T: Clone` ; les opérandes ne changent pas.
- `std::collections::clone::Clone` est une interface `fn clone(&self) -> Self`, implémentée pour les entiers, les flottants, `bool`, `char` et `string` ; un type du programme l'implémente par `impl Clone for T`. Elle doit être visible (`use`) là où l'on appelle `x.clone()` ; `Shared` et `Channel` gardent leur méthode propre `clone`.
- `std::cmp::Ord` est maintenant aussi implémentée pour `string` (ordre lexicographique des octets, celui de `<` sur les textes) : `BTreeMap<string, V>`, `Vec<string>::sort`, `BinaryHeap<string>` fonctionnent.
- `BTreeMap<K: Ord, V>` (`std::collections::btree_map`) est un arbre AVL rangé dans une arène de trois `Vec` parallèles (clés, valeurs, liens ; aucun pointeur brut), dont chaque nœud retient la taille de son sous-arbre : `insert`, `get`, `get_mut`, `remove`, `contains_key`, `get_or_insert`, `first_key`, `last_key`, `pop_first`, `pop_last` (qui rendent une `Entry { key, value }`) sont en O(log n) ; la hauteur reste ≤ 1,44·log2(n+2) (vérifiable par `tree_height()` et `validate()`, qui contrôle ordre, tailles, hauteurs et équilibre). Deux clés sont égales quand aucune n'est strictement avant l'autre (`Ord::less`). `insert` sur une clé existante conserve la clé stockée, remplace la valeur et rend l'ancienne ; `remove` détruit la clé et rend la valeur ; `clear`/`drop` détruisent chaque entrée une fois.
- Parcours dans l'ordre : par rang (`key_at(i)`, `value_at(i)`, `value_at_mut(i)` pour la i-ème plus petite clé, `panic` hors de `0..len()`, `rank_of(&k)`), ou par `for_each(f: fn(&K, &V))` (O(n)) et `for_each_range(&de, &à, f)` (clés de `[de, à[` en O(log n + k)). Bornes : `lower_bound(&k)` (nombre de clés < k, donc le rang de la plus petite clé ≥ k), `upper_bound(&k)`, et `range(&de, &à)` / `range_inclusive(&de, &à)` qui rendent un `RankRange { start, end }` (`len`, `is_empty`) à parcourir par rang.
- `BTreeSet<T: Ord>` (`std::collections::btree_set`) est une `BTreeMap<T, Marqueur>` : `insert -> bool`, `contains`, `remove -> bool`, `first`, `last`, `pop_first`, `pop_last` (rendent l'élément), `key_at`, `rank_of`, `lower_bound`, `upper_bound`, `range`, `range_inclusive`, `for_each`, `for_each_range`, `is_subset`/`is_superset`/`is_disjoint`, et `union`/`intersection`/`difference`/`symmetric_difference`/`clone_set`/`to_vec` (`T: Ord + Clone`, résultats triés).
- `BinaryHeap<T: Ord>` (`std::collections::binary_heap`) est un TAS MAX rangé dans un `Vec` : `push`, `pop -> Option<T>` en O(log n), `peek -> Option<&T>`, `from_vec(Vec<T>)` en O(n), `into_sorted_vec(self)` (ordre croissant) et `into_vec(self)`. Un TAS MIN s'obtient en enveloppant les éléments dans `Reverse { value }`, dont `Ord` est inversé (`BinaryHeap<Reverse<i64>>`). À égalité d'ordre, l'ordre de sortie est quelconque.
- Limites : pas d'itérateurs (parcours par indice, case ou rang) ; les références rendues (`get`, `key_at`, `first_key`…) empruntent la collection, donc plus d'insertion ni de suppression tant qu'elles servent ; un `Ord` qui n'est pas un ordre total strict peut faire paniquer (jamais boucler) ; sans `Clone`, on ne peut pas copier un ensemble ; `T` d'un `HashSet`/`BTreeSet` n'est pas contraint à `Send`.

### **23.39 Synchronisation étendue (`std::threading`)**

- Sous-modules de `std::threading` en NOVA pur (sur `Mutex`, `Condition`, `Shared`, `Channel`, `spawn`), sans nouveau code C : `std::threading::sync` (`RwLock`, `Barrier`, `Once`, `Semaphore`) et `std::threading::pool` (`ThreadPool`). Comme `Mutex`, ils se partagent par `Shared<…>` (méthodes `&self`) et leurs gardes libèrent à la destruction ; une garde n'est pas liée par l'ownership à sa source (ne pas la garder après la destruction du verrou) ; rien n'est ré-entrant. Comme il n'y a pas de bloc nu `{ … }`, on relâche une garde en fin de fonction, de `if`/`while`, ou en la passant par valeur à une fonction.
- `RwLock<T>` : `read(&self) -> ReadGuard<T>` (autant de lecteurs simultanés que l'on veut ; `get`), `write(&self) -> WriteGuard<T>` (exclusif ; `get`, `get_mut`, `set`), `try_read`/`try_write -> Option<…>` sans attente, `readers()`, `writers_waiting()` (indicatifs). Un écrivain en attente passe avant les nouveaux lecteurs (pas de famine) : reprendre `read` depuis un thread qui en tient déjà une, pendant qu'un écrivain attend, bloque à jamais.
- `Barrier::new(parties)` (au moins 1) : `wait(&self) -> bool` bloque jusqu'à l'arrivée de `parties` threads puis les libère tous, et rend `true` pour exactement un d'entre eux par tour (le dernier arrivé). Réutilisable tour après tour.
- `Once` : `call_once(&self, f: fn()) -> bool` et `call_once_with<A>(&self, f: fn(A), arg: A) -> bool` exécutent l'action au plus une fois (`true` pour l'appel qui l'a exécutée) ; les autres appels attendent sa fin. L'action tourne verrou pris : elle ne doit pas rappeler `call_once` sur le même `Once`. `is_completed()`. L'argument d'un appel qui n'exécute rien est détruit.
- `Semaphore::new(permis)` : `acquire` (bloque s'il n'y a plus de permis), `try_acquire -> bool`, `release` (peut dépasser le nombre initial), `available`, et `permit() -> Permit` qui prend un permis et le rend à la destruction du `Permit`.
- `ThreadPool<T: Send>` : `ThreadPool::new(workers, handler: fn(T))` (au moins 1 thread, file NON BORNÉE : `submit` ne bloque jamais) ou `ThreadPool::bounded(workers, capacité, handler)` (au plus `capacité` travaux EN ATTENTE ; `submit` attend qu'une place se libère). `submit(&self, job: T) -> bool` (`false`, travail détruit, si le pool est fermé), `try_submit(&self, job) -> Option<T>` (`None` si accepté, sinon le travail rendu), `wait_idle()` (file vide et plus aucun travail en cours ; le pool reste utilisable), `pending()`, `completed()`, `workers()`. Pas de fermetures : l'état passe par `T` (par exemple des `Shared<…>`) ; chaque thread appelle `handler(job)` pour chaque travail.
- Arrêt propre : `join(self) -> i64` ferme la file, laisse les threads vider les travaux déjà en file puis les joint, et rend le nombre de travaux exécutés ; `shutdown(&mut self)` fait de même sans consommer le pool (les `submit` suivants rendent `false`) ; détruire le pool sans `join` fait la même chose, donc aucun thread ni travail n'est perdu et rien ne fuit. Un `panic` ou une exception qui sort du gestionnaire termine le programme (comme dans un `Thread`) ; un gestionnaire qui soumet au pool qui l'exécute (via `Shared<ThreadPool<T>>`) peut bloquer si la file bornée est pleine.

### **23.40 CSV (`std::csv`)**

- `csv::parse(&str) -> Result<Vec<Vec<string>>, CsvError>` lit du CSV RFC 4180 : champs séparés par `,`, champs entre guillemets (délimiteur, `\n`, `\r\n` et guillemets doublés `""` y sont du texte ; les fins de ligne d'un champ quoté sont conservées telles quelles), fins de ligne `\n`, `\r\n` ou `\r` isolé hors guillemets, dernière ligne sans fin de ligne, BOM UTF-8 de tête ignoré. La ligne vide qui suit le dernier saut de ligne n'est pas une ligne ; une ligne vide au milieu est une ligne d'un champ vide (`skip_empty_lines` la retire). `,,` donne trois champs vides, `a,` deux, le texte vide aucune ligne.
- Erreurs `CsvError { message, line, column }` (à partir de 1, la colonne compte des caractères UTF-8 ; `describe()` rend `message (ligne L, colonne C)`) : `guillemet non fermé` (position du guillemet ouvrant), `guillemet au milieu d'un champ non quoté` (toujours une erreur, même après une espace : `a"b`, ` "a"`), `caractère inattendu après un champ entre guillemets` (`"a"b`), `nombre de champs incohérent : N au lieu de M` en mode `strict` (position du début de la ligne fautive), et les dépassements de bornes ci-dessous. Les options invalides (délimiteur ou guillemet `\n`/`\r`/non ASCII, ou égaux) donnent une erreur de ligne 0.
- `Options { delimiter: u8, quote: u8, trim, strict, skip_empty_lines, crlf, max_field_bytes, max_fields, max_rows, max_cells }` : `Options::new()` (`,` `"`, aucun drapeau, fins de ligne `\n`, bornes ci-dessous), `Options::with_delimiter(59)` (`;`, ou 9 pour la tabulation) ; `csv::parse_with(&str, &Options)`. `trim` ignore les espaces et tabulations autour d'un champ (quoté ou non) en lecture, et à l'écriture met entre guillemets un champ qui en commence ou finit par une.
- Lecture bornée, sans copie du texte : un champ de 1 Mio au plus (`max_field_bytes`), 16 384 champs par ligne (`max_fields`), 1 000 000 de lignes (`max_rows`), 5 000 000 de cellules (`max_cells`). Un champ de 10 Mo ou une ligne d'un million de virgules donne `champ trop long` / `trop de champs dans une ligne` sans que rien ne soit alloué au-delà de la borne.
- `csv::write(&Vec<Vec<string>>) -> string` écrit chaque ligne suivie de `\n` ; un champ n'est entouré de guillemets que s'il contient le délimiteur, un guillemet, `\n` ou `\r`, ou s'il est l'unique champ vide d'une ligne (sinon la ligne serait vide), ou s'il commence par un BOM au tout début. `csv::write_with(&rows, &Options) -> Result<string, CsvError>` (`delimiter`, `quote`, `trim`, `crlf` pour `\r\n`). `parse(write(x)) == x` pour tout `x` dont chaque ligne a au moins un champ (une ligne sans champ s'écrit comme une ligne vide et se relit `[""]`), avec les mêmes options des deux côtés.
- `Table` à en-têtes : `Table::parse(&str)` (première ligne = noms de colonnes, mode `strict` : chaque ligne a autant de champs que l'en-tête ; texte vide : erreur `aucune ligne d'en-têtes`), `Table::parse_with(&str, &Options)` (sans `strict`, une ligne trop courte ou trop longue est acceptée), `headers() -> &Vec<string>`, `rows() -> &Vec<Vec<string>>`, `len()` (lignes de données), `column_index(nom) -> Option<usize>` (la première colonne de ce nom), `cell(ligne, colonne) -> Option<string>`, `get(ligne, "colonne") -> Option<string>` (`None` si la colonne ou la ligne n'existe pas ou si la ligne est trop courte), `to_string()`.
- Les textes restent des octets : rien n'est validé en UTF-8, le délimiteur et le guillemet sont des octets ASCII.

### **23.41 TOML (`std::toml`)**

- `Toml` : `Str(string)`, `Int(i64)`, `Float(f64)`, `Bool(bool)`, `Datetime(string)`, `Array(Vec<Toml>)`, `Table(Vec<Entry { key, value }>)` ; une table garde l'ordre de définition de ses clés (recherche linéaire). Construction : `Toml::table()`, `Toml::array()`, `Toml::text(&str)`, `set(clé, valeur)` (remplace une entrée existante ; `panic` hors d'une table), `push` (`panic` hors d'un tableau).
- Accès : `get("a.b.0.c")` (chemin pointé : clés de tables et indices de tableaux, `Option<&Toml>`), `field(clé)` (une clé entière, points compris), `at(i)` (élément d'un tableau, valeur de la i-ème entrée d'une table), `key_at(i)`, `keys()`, `len()`, `is_table`, `is_array`, `as_str` (copie), `as_i64`, `as_f64` (`Int` ou `Float`), `as_bool`, `as_datetime`, `get_str/get_i64/get_f64/get_bool(chemin)`, `equals(&Toml)` (l'ordre des clés d'une table ne compte pas, celui d'un tableau oui ; deux `nan` sont égaux, `0.0` et `-0.0` non).
- **Dates-heures** : `Datetime(string)` garde le texte validé tel qu'écrit, pas `std::time::DateTime` (UTC seulement, sans fraction de seconde ni date ou heure locale). Les quatre formes de TOML 1.0 sont reconnues et vérifiées (mois, jour selon l'année bissextile, heure ≤ 23, minute ≤ 59, seconde ≤ 60, décalage `Z`/`z`/`±hh:mm`, séparateur `T`, `t` ou une espace, fraction d'au moins un chiffre, secondes obligatoires) : `datetime_kind()` rend `offset-date-time`, `local-date-time`, `local-date` ou `local-time`, `as_unix_seconds()` les secondes UNIX d'une date-heure avec décalage (fraction ignorée, via `std::time::days_from_civil`).
- `toml::parse(&str) -> Result<Toml, TomlError { message, line, column }>` (toujours une `Table`) suit TOML v1.0.0 : commentaires, clés nues / `"…"` / `'…'` / pointées (`a . b`), tables `[a.b]`, tableaux de tables `[[x]]`, tables en ligne `{ a = 1 }`, chaînes basiques (échappements `\b \t \n \f \r \" \\ \uXXXX \UXXXXXXXX`, un point de code invalide est refusé), littérales, multilignes `"""` / `'''` (premier saut de ligne ignoré, `\` en fin de ligne, jusqu'à deux guillemets avant le délimiteur de fin ; `\r\n` devient `\n`), entiers (`+`, `-`, `_` entre deux chiffres, `0x`/`0o`/`0b`, zéro de tête refusé, dépassement de `i64` refusé), flottants (`inf`, `nan` signés, exposants, `_`), booléens, dates-heures.
- Règles de structure : clé dupliquée, table définie deux fois, valeur sur une table ou table sur une valeur, `[[x]]` sur une table ou sur un tableau statique, extension d'une table en ligne ou d'un tableau statique, clé pointée vers une table définie par un en-tête (`[a.b.c]` puis `[a]` avec `b.c.t = 1`), `[a.b]` après `a.b.c = 1` : refusés ; `[a.b]` peut précéder `[a]`, `[fruit.apple.texture]` peut étendre une table définie par clés pointées, `[x.y]` sous un `[[x]]` agit sur son dernier élément. Les en-têtes et clés sont repérés par un index (table de hachage), donc 100 000 clés ou 50 000 tables restent rapides.
- Erreurs : `line`/`column` à partir de 1 (colonne en caractères UTF-8), `describe()` rend `message (ligne L, colonne C)`. Position : début de la clé ou de l'en-tête pour une redéfinition, début du mot pour une valeur invalide, guillemet ouvrant pour une chaîne ou un tableau non terminé, barre inverse pour un échappement invalide. Le texte doit être de l'UTF-8 valide (`UTF-8 invalide`) ; un BOM de tête est ignoré ; contrôles et DEL interdits dans commentaires et chaînes (la tabulation est permise) ; un `\r` doit précéder `\n`.
- Bornes : 256 niveaux d'imbrication (tableaux, tables en ligne, segments d'un chemin de clés ou d'un en-tête cumulés) → `imbrication trop profonde` sans récursion démesurée ; la mémoire est proportionnelle au texte (environ 30 octets par valeur simple, borner le texte en amont pour un contenu non fiable).
- `to_string()` écrit du TOML valide qui se relit en un arbre égal (`equals`) et se réécrit à l'identique : valeurs simples d'abord, puis `[table]` et `[[tableau]]` sous leur chemin complet (clés nues si possible, sinon `"…"`), tableaux de tables non vides en `[[…]]`, autres tableaux et tables imbriquées dans un tableau en ligne (`[1, { a = 2 }]`) ; chaînes toujours basiques sur une ligne (`\n`, `\"`, `\\`, `\uXXXX` pour les contrôles, le reste en UTF-8 brut), un flottant entier garde son `.0`, `nan`, `inf` et `-inf` s'écrivent tels quels. Une valeur qui n'est pas une table s'écrit en ligne.

### **23.42 Compression (zlib) (`std::compress`)**

- Formats : `Format::{Zlib, Gzip, Raw, Auto}`. `Zlib` est la RFC 1950 (en-tête de 2 octets, Adler-32 ; c'est le « deflate » de HTTP), `Gzip` la RFC 1952 (en-tête gzip, CRC-32 et taille ISIZE en fin, **vérifiés**), `Raw` la RFC 1951 (blocs deflate seuls). `Auto` ne sert qu'à décompresser : gzip si le premier octet est `0x1f`, zlib sinon. Les fonctions de commodité sont `deflate(&Vec<u8>, niveau)` / `inflate(&Vec<u8>, max_output)` (zlib), `gzip` / `gunzip`, `deflate_raw` / `inflate_raw`, et les génériques `compress(&données, format, niveau)` / `decompress(&données, format, max_output)`. Les variantes sur du texte (octets non validés en UTF-8) sont `deflate_text`, `inflate_text`, `gzip_text` et `gunzip_text`. Tout rend un `Result<_, CompressError>` ; rien ne panique sur une entrée corrompue.
- Niveaux : 0 (stocké) à 9 (le plus fort), -1 pour le niveau par défaut de zlib (6) ; un autre entier donne `InvalidLevel(n)`. La sortie est déterministe : l'en-tête gzip écrit n'a ni nom ni date (`mtime` 0, système 3), si bien que la même entrée donne les mêmes octets.
- **Sortie bornée.** Toute décompression prend `max_output` (octets) : la sortie ne le dépasse jamais, sinon `CompressError::TooLarge`. C'est la défense contre les bombes de décompression : 1 Gio de zéros tient dans 4,7 Mio de gzip, et `gunzip(&bombe, 1 Mio)` échoue en quelques millisecondes ; la mémoire réservée ne dépasse jamais le double de `max_output + 1` octets (un seul octet de trop suffit à déclencher l'erreur). La borne s'applique au total, membres gzip compris ; `usize::MAX` veut dire « sans borne ». Une décompression en une passe garde la sortie en entier avant de la copier (jusqu'à `max_output` plus la copie) : pour de gros volumes, passer par `Inflater`.
- Flux : `Deflater::new(format, niveau)` (`feed(&données)`, `flush(&données)`, `finish()`, `finish_with(&données)`) et `Inflater::new(format, max_output)` (`feed`, `finish`, `is_finished`, `total_out`). Chaque appel rend les octets prêts (éventuellement aucun : zlib en garde pour mieux compresser) ; la concaténation des sorties est le flux. `flush` force la sortie de tout ce qui a été fourni (vidage synchronisé : le pair peut tout décoder jusqu'ici, pour des messages successifs, ce qui coûte un peu de compression). `Inflater::feed` accepte les données par morceaux de n'importe quelle taille, jusqu'à l'octet ; `finish` vérifie que le flux est complet. Un flux se libère à sa destruction.
- Erreurs (`CompressError`, `message()` en français) : `BadData(texte de zlib)` (en-tête, bloc ou code invalide), `BadChecksum` (CRC-32 gzip ou Adler-32 zlib faux), `BadLength` (ISIZE gzip faux), `Truncated` (le flux s'arrête avant sa fin, y compris pour une entrée vide), `TrailingData` (octets après la fin du flux), `TooLarge`, `Memory`, `InvalidLevel(n)`, `Unsupported` (`Auto` pour compresser), `Finished` (`feed` après `finish`), `Internal`. Après une erreur, un `Inflater` répond la même erreur à tous les appels suivants.
- Gzip : plusieurs membres bout à bout (`cat a.gz b.gz`, comme `gzip -dc`) sont décompressés en un seul flux ; des octets qui n'ouvrent pas un membre (pas de `0x1f`) après la fin sont `TrailingData` (le remplissage d'octets nuls de certains fichiers gzip l'est aussi). Les champs optionnels de l'en-tête (nom, commentaire, extra, CRC d'en-tête) sont acceptés et ignorés. Un dictionnaire prédéfini zlib est refusé (`BadData`).
- Sommes de contrôle : `crc32(&Vec<u8>) -> u32`, `adler32`, et leurs formes incrémentales `crc32_update(crc, &données)` / `adler32_update(somme, &données)` (`crc32_update(crc32(a), b) == crc32(a ++ b)` ; départ : 0 pour le CRC, 1 pour Adler).
- Compagnon C : `std/compress/mod.c` (`nova_rt_z_*`, `nova_rt_crc32`, `nova_rt_adler32`) sur la bibliothèque système zlib, liée par `@link("z")` : sa présence (`-lz`, `zlib.h`) est requise pour construire n'importe quel programme, puisque tous les modules de la std sont chargés. Les tests (`tests/compress.nx`) comparent à des vecteurs de référence, relisent la sortie par Python (`gzip`, `zlib`) et `gzip(1)` (`-t`, `-dc`), lisent les fichiers de Python et de `gzip -9 -k` (nom et date dans l'en-tête, fichier vide, `cat a.gz b.gz`), corrompent chaque octet d'un flux gzip, le tronquent à chaque longueur et falsifient CRC et ISIZE, et décompressent une bombe de 1 Gio.

### **23.43 TLS (OpenSSL) (`std::tls`)**

- Client et serveur TLS 1.2 / 1.3 par-dessus le socket d'un `TcpStream`, avec OpenSSL (`@link("ssl")` et `@link("crypto")`, dont les en-têtes et bibliothèques sont requis pour construire n'importe quel programme). À ne pas confondre avec `std::crypto` (SHA-2 et HMAC en NOVA pur). Compagnon C : `std/tls/mod.c` (`nova_rt_tls_*`). OpenSSL est initialisé une seule fois, sans course (`pthread_once`) ; les erreurs sont lues par `ERR_get_error` / `ERR_error_string_n`.
- Client : `tls::connect(hôte, port, &TlsConfig) -> Result<TlsStream, TlsError>`, ou `TlsConnector::new(&config)` puis `connect(hôte, port)` / `connect_stream(TcpStream, hôte)` pour réutiliser une configuration (les autorités ne sont chargées qu'une fois ; un `TlsConnector` se partage entre fils par `Shared`). Par défaut la chaîne est vérifiée contre les autorités du système ET le certificat doit couvrir le nom visé : SAN DNS (jokers partiels refusés), ou SAN IP quand l'hôte est une adresse. Un nom DNS part aussi dans l'extension SNI (pas une adresse). `TlsConfig::new()` donne : `ca_file: None` (autorités du système ; `Some(chemin PEM)` les remplace), `verify: true` (`false` coupe chaîne et nom), `server_name: None` (nom visé s'il diffère de l'hôte), `min_version: Tls12`, `max_version: Tls13` (`TlsVersion`), `alpn: Vec<string>` (protocoles par ordre de préférence, de 1 à 255 octets), `handshake_timeout_ms: 0` (illimité ; sinon délai de la poignée de main, remis à zéro ensuite). Une adresse IPv6 s'écrit sans crochets.
- Serveur : `TlsAcceptor::new(cert_pem, clé_pem)` charge une chaîne de certificats PEM (certificat final en tête) et une clé privée PEM **non chiffrée** (une clé chiffrée est refusée sans jamais demander de mot de passe sur le terminal ; `Config` si un fichier est illisible ou si la clé n'est pas celle du certificat) ; `with_config(cert, clé, &config)` honore `min_version`, `max_version`, `alpn` (le serveur choisit selon **son** ordre ; sans protocole commun la connexion se fait sans ALPN) et `handshake_timeout_ms`. `accept(&self, TcpStream) -> Result<TlsStream, TlsError>` fait la poignée de main sur un flux rendu par `TcpListener::accept` ; l'acceptor se partage entre fils. Pas de certificat client (pas de TLS mutuel), pas de sélection de certificat par SNI.
- `TlsStream` (possède son `TcpStream`, champ public `stream`) : `read(max)` (au moins un octet, chaîne vide quand le pair a fermé proprement par `close_notify`), `read_exact(n)` (`Closed` si le flux s'arrête avant), `read_line()` (sans `\n` ni `\r\n`, au plus 1 Mio) et `read_line_max(max)` (`LineTooLong` au-delà, sans rien allouer au-delà de la borne), `read_to_string(max)` (jusqu'à la fermeture propre, `TooLarge` au-delà), `write(&str)` (tout `data`), `shutdown()` (envoie `close_notify` puis ferme l'écriture TCP ; la lecture reste possible), `peer_certificate_subject() -> Option<string>` (RFC 2253, `CN=localhost`), `negotiated_alpn() -> Option<string>`, `version()` (`TLSv1.3`), `cipher()`, `set_read_timeout(ms)` / `set_write_timeout(ms)`, `local_addr()` / `peer_addr()`. Les lectures passent par un tampon interne, comme `TcpStream`. À la destruction : `close_notify`, libération d'OpenSSL, puis fermeture du socket. Un `TlsStream` est `Send` (confiable à un fil de travail) mais ne se partage pas : un seul fil lit ou écrit à la fois.
- Montée en TLS sur un flux existant : `connect_stream` et `accept` exigent que le tampon de lecture du `TcpStream` soit vide (sinon `TlsError::PendingData`, car des octets déjà lus en clair ne passeraient plus par TLS ; c'est le cas d'un STARTTLS bien mené : le pair n'envoie rien d'avance après la dernière ligne lue) ; le flux est consommé et fermé en cas d'échec.
- Délais : `set_read_timeout` du flux (ou `handshake_timeout_ms` pour la poignée de main) fait échouer l'opération avec `TlsError::Io(IoError::TimedOut)` ; après un délai de lecture le flux reste utilisable et la lecture peut être reprise, après un délai d'écriture il faut le considérer comme perdu.
- Erreurs (`TlsError`, `message()` en français) : `Io(IoError)` (socket : refus, `ConnectionReset`, `BrokenPipe`, `TimedOut`…), `Handshake(message d'OpenSSL)` (pair en clair — `wrong version number` —, versions incompatibles, alerte du pair), `Certificate(diagnostic de vérification)` (`self-signed certificate`, `hostname mismatch`, `IP address mismatch`, `certificate has expired`…), `Config` (fichier PEM illisible, clé qui ne correspond pas, ALPN invalide), `Protocol` (erreur après la poignée de main), `Closed` (le pair a coupé la connexion sans `close_notify` : pendant la poignée de main, ou flux tronqué), `PendingData`, `LineTooLong`, `TooLarge`. Écrire vers un pair parti donne une `Io`, jamais un `SIGPIPE` : OpenSSL lit et écrit par un BIO maison sur le descripteur qui envoie avec `MSG_NOSIGNAL` et reprend les `EINTR`.
- Tests (`tests/tls.nx`, `tests/tls_init.nx`) : certificats EC P-256 intégrés (SAN DNS et IP, DNS seul, expiré), boucle locale NOVA ↔ NOVA (TLS 1.2 et 1.3, ALPN, échecs de certificat — autorité inconnue, mauvais nom, adresse non couverte, expiré —, pair en clair, pair muet, pair qui ferme en cours de poignée de main, flux tronqué, délais, tampon non vide, 5 Mio dans chaque sens, connecteur partagé entre 8 fils, seize fils qui initialisent OpenSSL en même temps, connexions confiées à des fils) et interopérabilité avec Python (`ssl`) dans les deux sens ; exécutés sous AddressSanitizer et LeakSanitizer sans rapport.
- Limites : pas de TLS mutuel, pas de reprise de session ni de tickets exposés, pas de choix des suites de chiffrement, pas de liste de révocation ni d'OCSP, pas de DTLS, pas de lecture asynchrone (`TlsStream` est bloquant, comme `TcpStream`), pas de clé privée chiffrée.

### **23.44 Cryptographie étendue (`std::crypto`)**

- `std::crypto` (§23.21) gagne des sous-modules en NOVA pur (aucune dépendance C ni bibliothèque système) : `crypto::kdf` (PBKDF2, HKDF), `crypto::poly1305`, `crypto::chacha` (ChaCha20, HChaCha20, ChaCha20-Poly1305, XChaCha20-Poly1305), `crypto::aes` (AES-128/192/256, CTR, GCM), `crypto::x25519` et `crypto::ed25519`, plus `crypto::field25519` (l'arithmétique de Curve25519, interne). Ils se déclarent par `mod kdf; mod poly1305; mod chacha; mod aes; mod field25519; mod x25519; mod ed25519;` dans `std/crypto/mod.nx` et s'emploient par `use std::crypto::chacha;` puis `chacha::seal(…)`. Aucune signature de §23.21 n'a changé.
- **Conventions.** Toute donnée binaire (clé, nonce, IV, sel, message, données associées) est un `&Vec<u8>` (`std::text::to_bytes` tire des octets d'un texte, `std::encoding::hex_decode` d'un hexadécimal, `std::random::bytes` des clés et nonces) ; les résultats sont des `Vec<u8>`. Une entrée de mauvaise taille n'est jamais une panique : toutes les fonctions rendent `Result<_, CryptoError>` (sauf `ed25519::verify`, qui rend `bool`).
- `enum CryptoError { InvalidKeyLength, InvalidNonceLength, InvalidInputLength, InvalidParameter, OutputTooLong, AuthenticationFailed, WeakPublicKey }`, avec `message(&self) -> &str`. `InvalidKeyLength` : clé de taille incorrecte (32 octets pour ChaCha20, X25519 et Ed25519 ; 16, 24 ou 32 pour AES ; au moins la taille du hachage pour la clé pseudo-aléatoire de HKDF-Expand) ; `InvalidNonceLength` : nonce ou IV (12 octets pour ChaCha20, 24 pour XChaCha20, IV de GCM non vide, compteur de CTR de 16) ; `InvalidInputLength` : autre taille (bloc AES, clé publique X25519) ; `InvalidParameter` : itérations nulles ; `OutputTooLong` : sortie au-delà de la borne du module ou du compteur ; `AuthenticationFailed` : étiquette fausse ; `WeakPublicKey` : clé publique X25519 d'ordre faible.
- **Dérivation de clés (`crypto::kdf`).** `pbkdf2_hmac_sha256` et `pbkdf2_hmac_sha512(password, salt: &Vec<u8>, iterations: u32, length: usize)` (RFC 8018 §5.2) : `InvalidParameter` si `iterations` vaut 0, `OutputTooLong` au-delà de 1 Mio ; le nombre d'itérations n'est pas borné (le coût est le choix de l'appelant) ; 100 000 itérations coûtent environ 0,5 s (SHA-256) et 0,7 s (SHA-512). HKDF (RFC 5869) : `hkdf_extract_sha256/512(salt, ikm) -> Vec<u8>` (un sel vide vaut HashLen zéros), `hkdf_expand_sha256/512(prk, info, length) -> Result<…>` (`prk` d'au moins 32 ou 64 octets, sortie d'au plus 255 × HashLen octets) et `hkdf_sha256/512(salt, ikm, info, length)`. `hmac_sha256_bytes` et `hmac_sha512_bytes(key, message: &Vec<u8>) -> Vec<u8>` sont les HMAC de §23.21 sur des `Vec<u8>`.
- **Poly1305 et ChaCha20 (`crypto::poly1305`, `crypto::chacha`).** `poly1305::mac(key: &Vec<u8>, message: &Vec<u8>) -> Result<Vec<u8>, CryptoError>` (clé de 32 octets, étiquette de 16 ; arithmétique sur 5 limbes de 26 bits, sans `u128`). `chacha::chacha20_block(key, nonce, counter)`, `chacha20_xor(key, nonce, counter, data)` (chiffre et déchiffre ; `OutputTooLong` si le compteur de 32 bits déborderait), `hchacha20(key, nonce16)`, `xchacha20_xor`. AEAD : `chacha::seal(key, nonce, aad, plaintext) -> Result<Vec<u8>, CryptoError>` rend chiffré suivi de l'étiquette de 16 octets (RFC 8439 §2.8) ; `chacha::open(key, nonce, aad, sealed)` vérifie l'étiquette en temps constant (`crypto::equal`) avant de déchiffrer et rend `AuthenticationFailed` si elle est fausse ou si `sealed` fait moins de 16 octets. `xseal` / `xopen` : XChaCha20-Poly1305 à nonce de 24 octets (sous-clé par HChaCha20, draft-irtf-cfrg-xchacha-03). Un nonce ne doit jamais servir deux fois avec la même clé.
- **AES (`crypto::aes`).** `AesKey::new(key)` développe une clé de 16, 24 ou 32 octets (`InvalidKeyLength` sinon) et offre `encrypt_block`, `decrypt_block` (blocs de 16 octets, `InvalidInputLength` sinon), `ctr_xor(counter16, data)` (SP 800-38A, compteur de 128 bits gros-boutiste, chiffre et déchiffre), `gcm_seal(iv, aad, plaintext)` et `gcm_open(iv, aad, sealed)` (SP 800-38D : IV non vide de toute taille, 12 octets recommandés ; chiffré suivi de l'étiquette de 16 octets ; `open` compare l'étiquette en temps constant avant de déchiffrer). Les fonctions libres `aes::encrypt_block`, `decrypt_block`, `ctr_xor`, `gcm_seal`, `gcm_open` prennent la clé brute et développent à chaque appel. Un couple (clé, IV) ne doit jamais servir deux fois en GCM.
- **Curve25519.** `x25519::x25519(k, u) -> Result<Vec<u8>, CryptoError>` est la fonction X25519 de la RFC 7748 §5 (scalaire bridé, `u` de 32 octets au bit 255 ignoré, valeurs non réduites acceptées) ; `x25519::public_key(secret)` calcule X25519(secret, 9) ; `x25519::shared_secret(secret, peer_public)` rend le secret partagé, ou `WeakPublicKey` s'il est nul (point d'ordre faible, RFC 7748 §6.1). Il est prudent de passer ce secret par HKDF avant de l'employer comme clé. `ed25519::public_key(seed32)`, `ed25519::sign(seed32, message) -> Result<Vec<u8>, CryptoError>` (signature déterministe de 64 octets, RFC 8032 §5.1.6) et `ed25519::verify(public32, message, signature64) -> bool` : `verify` rend `false` pour toute entrée invalide (mauvaise taille, clé publique non canonique ou hors de la courbe, `S >= L`, signature fausse) ; elle suit la RFC 8032 (vérification non « cofacteur » par comparaison des encodages), donc elle accepte les clés publiques d'ordre faible avec leurs signatures valides.
- **Validation.** Chaque primitive est testée contre les vecteurs officiels (RFC 5869 annexe A, RFC 7914 §11, RFC 8439 §2.3–2.8 et annexe A.3, draft XChaCha A.3.1, FIPS 197 annexes B et C, SP 800-38A F.5, McGrew-Viega cas 1 à 18, RFC 7748 §5.2 et §6.1 dont l'itération 1 000 fois, RFC 8032 §7.1) et contre la bibliothèque Python `cryptography` (OpenSSL) sur des centaines d'entrées de longueurs variées ; l'altération de n'importe quel octet du chiffré ou de l'étiquette, un autre nonce et une autre clé sont toujours rejetés.
- **Limites.** Le code n'a pas été audité. Seules la comparaison des étiquettes (`crypto::equal`) et les échanges conditionnels de Curve25519 et d'Ed25519 sont écrits sans branche ni indice dépendant d'un secret ; AES lit une S-box par des indices qui dépendent de la clé et des données, donc il est sensible aux attaques par canaux auxiliaires de cache et ne doit pas servir à un adversaire qui mesure le temps d'exécution ; rien n'est garanti par le compilateur NOVA, qui n'optimise pas. Pas de générateur d'aléa (voir `std::random::bytes`), pas de zéroïsation des secrets, pas de CBC/ECB/OCB/SIV, pas de scrypt/Argon2/bcrypt, pas de RSA ni d'ECDSA, pas de SHA-3 ni de BLAKE2, pas d'Ed448/X448. Débits mesurés (code NOVA non optimisé) : ChaCha20-Poly1305 ≈ 8 Mio/s, AES-GCM ≈ 1,6 Mio/s, X25519 ≈ 11 ms, signature Ed25519 ≈ 33 ms.
- **Compilation.** Ces modules ajoutent ≈ 27 000 lignes d'IR à un programme qui cite `std::crypto` ; les autres ne les compilent pas (§23.46). `Sha256`/`Sha512::compress` ont été réécrits sur des tableaux locaux (`sha256_compress`/`sha512_compress`, fonctions libres de `std::crypto`) : lire `self.tableau[i]` recopie le tableau entier, ce qui rendait l'ancienne version ≈ 3,4 fois plus lente (23 µs au lieu de 6,8 µs par bloc SHA-256) et son IR environ 12 000 lignes plus gros..

### **23.45 Bases de données : SQLite, PostgreSQL, MySQL (`std::sqlite`, `std::postgres`, `std::mysql`)**

Trois clients synchrones, écrits en NOVA au-dessus des bibliothèques C (`libsqlite3`, `libpq`, `libmariadb`, liées par `@link("sqlite3")`, `@link("pq")`, `@link("mariadb")` sur des déclarations `@extern("C")`, §23.14) avec un petit compagnon C chacun (§23.20) pour ce que NOVA ne sait pas écrire : le pointeur nul, les tableaux de `char *`, les structures `MYSQL_BIND`, la constante `SQLITE_TRANSIENT`. Les trois partagent la même forme : une `Connection` (fermée à sa destruction), des valeurs qui voyagent **toujours** séparées du texte SQL, des erreurs typées (`Result<_, XxxError>`, `std::io::Done` pour les opérations sans valeur) et des transactions « tout ou rien ». Aucune API n'interpole de valeur dans le SQL ; les fonctions d'échappement (`escape_literal`, `escape_identifier`) n'existent que pour les cas où le SQL lui-même doit varier (noms de tables).

- **`std::sqlite`** : `sqlite::open(chemin)`, `sqlite::open_memory()`, `Connection::open_with(Options)` (`Options::new(chemin)` : `readonly`, `create_if_missing`, `timeout_ms` = 15 000, `foreign_keys` = vrai, `wal` = vrai) ; `sqlite::version()`. `Connection` : `execute(&str)` (une ou plusieurs instructions, sans paramètre), `prepare(&str) -> Statement` (exactement une instruction), `changes`, `total_changes`, `last_insert_rowid`, `busy_timeout(ms)`, `in_transaction`, `begin` (`BEGIN IMMEDIATE`), `commit`, `rollback`, `abort`, `transaction(&contexte, travail)` (COMMIT si `travail` réussit, ROLLBACK sinon ; sans fermetures, les données passent par `contexte`), `close` (`sqlite3_close_v2` : une requête encore vivante reste utilisable jusqu'à sa destruction). `Statement` : paramètres numérotés **à partir de 1** (`bind_null`, `bind_int`, `bind_bool`, `bind_double`, `bind_text`, `bind_blob(&Vec<u8>)`, `bind_option_int/double/text`, `parameter_count`, `parameter_index(":nom")`), exécution (`step() -> Step::{Row, Done}`, `next() -> bool` pour `while requete.next()? { … }`, `run()` pour INSERT/UPDATE/DELETE, `reset`, `clear_bindings`) et lecture des colonnes **à partir de 0** (`column_count`, `column_name`, `column_type -> ColumnType::{Integer, Real, Text, Blob, Null}`, `column_is_null`, `column_int/bool/double/text/blob`, `column_option_int/double/text/blob`). Les `column_*` paniquent hors bornes ou sans ligne courante (erreur de programmation, comme un indice de tableau) ; après un `next()` qui a rendu `false`, `reset` avant de relire. Un texte et un blob sont liés avec leur longueur : un octet NUL dans une valeur est conservé, un NUL dans le **SQL** ou dans un chemin est refusé (code 21) au lieu de tronquer. `SqliteError { code, message }` avec `code()` (le code SQLite exact), `message()` et `kind() -> ErrorKind::{Busy, Locked, ReadOnly, Corrupt, CantOpen, Constraint, Misuse, Range, Permission, Sql, NotADatabase, Full, Io, Interrupted, TooBig, Mismatch, Unknown}`.
- **`std::postgres`** : `Connection::open(conninfo)` (chaîne libpq ou URL `postgresql://…`), `Connection::open_config(&Config)` (`Config::new()` puis `set("host", …)`, `set("password", …)` : clés et valeurs passées par `PQconnectdbParams`, sans réanalyse, donc sans risque pour un mot de passe contenant espaces ou apostrophes) ; l'encodage client est forcé à UTF-8 et les messages de notice sont ignorés. `query(sql, &Params) -> Rows` et `execute_params(sql, &Params) -> i64` (lignes touchées) passent par `PQexecParams` : le SQL (`$1`, `$2`, …) et les valeurs voyagent séparément, en texte. `Params` : `text`, `int`, `float`, `boolean`, `null`, `bytes(&Vec<u8>)` (envoi hexadécimal `\x…` pour `bytea`) ; un paramètre sans type déclaré est du texte côté serveur (`SELECT $1 + $2` échoue donc en 42725, ajouter `$1::int`). `execute(sql)` (`PQexec`, plusieurs instructions admises, sans paramètre), `query_simple(sql)`. `Rows` (le `PGresult`, libéré par `PQclear` à la destruction, y compris pour un résultat en erreur, et encore lisible après `close()` de sa connexion) : `row_count`, `column_count`, `affected`, `column_name`, `column_index(nom)` (−1 si absente), `column_type_oid`, `is_null(ligne, colonne)`, `get_string/get_i64/get_f64/get_bool/get_bytes -> Option<_>` (`None` pour NULL, pour une position hors bornes ou une conversion impossible ; `get_f64` lit `NaN`/`Infinity`). `escape_literal`, `escape_identifier` (`PQescapeLiteral`/`PQescapeIdentifier`, `Err` pour un NUL). Transactions : `begin`, `commit`, `rollback`, `abort`, `transaction(&contexte, travail)`, `in_transaction` / `transaction_state` (`PQtransactionStatus` : 3 = transaction en erreur, jusqu'au `rollback`), `reset()` (reconnexion `PQreset`), `server_version()`, `postgres::client_version()`. `PgError { message, sqlstate, detail, hint }` : `message()` est le texte du serveur, `sqlstate()` le code à cinq caractères (vide pour un échec de connexion ou une erreur du client), `kind() -> PgErrorKind::{Disconnected, Misuse, Auth, Syntax, UndefinedObject, UniqueViolation, ForeignKeyViolation, NotNullViolation, CheckViolation, Conflict, Unknown}` (`Conflict` : sérialisation 40001, interblocage 40P01, verrou refusé 55P03 — échecs qu'on rejoue). `COPY … FROM STDIN` / `TO STDOUT` n'est pas pris en charge : la commande est terminée proprement et rendue en erreur, la connexion reste utilisable.
- **`std::mysql`** (MySQL et MariaDB) : `Connection::open(hôte, port, utilisateur, mot_de_passe, base)` (`port: i32`), `Connection::open_config(&Config)` (`Config::new()` : `127.0.0.1:3306`, `socket` Unix, `connect_timeout` = 10 s, `read_timeout`/`write_timeout` en secondes, 0 = sans limite) ; un NUL dans un argument est refusé. `query(sql, &Params) -> Rows` et `execute_params(sql, &Params) -> i64` sont des **requêtes préparées** (`mysql_stmt_*`, `?` comme marque) liées avec leur type : `Params::{text, int, float, boolean, null, bytes}` ; un `f64` non fini (`NaN`, infini), que MySQL ne représente pas, et un nombre de valeurs différent du nombre de `?` sont refusés **avant** l'envoi (`MysqlErrorKind::Misuse`). `execute(sql)` : une seule instruction en protocole texte (le serveur refuse l'enchaînement `a; b`). `Rows` (résultat lu en entier, indépendant de la connexion) : mêmes accesseurs que `std::postgres` plus `insert_id()` ; `Connection::affected()` / `insert_id()` pour le dernier `execute`. Les colonnes `FLOAT`/`DOUBLE` sont lues dans leur type natif puis formatées au plus court texte qui se relit à l'identique (`0.1` reste `0.1`) ; tout autre type est lu en texte (relecture complète au-delà de 256 octets) ; les `BLOB` gardent leurs octets nuls. `escape_literal` (`mysql_real_escape_string`, entre apostrophes ; le NUL devient `\0`), `escape_identifier` (accents graves doublés, `Err` pour un NUL), `ping`, `in_transaction` (drapeau du serveur), `begin` (`START TRANSACTION`), `commit`, `rollback`, `abort`, `transaction(&contexte, travail)`, `server_version`, `mysql::client_version()`. `MysqlError { code, message, sqlstate }` : `code()` est le numéro MySQL (−1 pour une erreur détectée par la bibliothèque NOVA avant d'atteindre le serveur), `sqlstate()` le code à cinq caractères, `kind() -> MysqlErrorKind::{Disconnected, Misuse, Auth, Syntax, UndefinedObject, UniqueViolation, ForeignKeyViolation, NotNullViolation, CheckViolation, Conflict, Unknown}` (`Disconnected` : toute la plage cliente 2000–2999, serveur injoignable, hôte inconnu, connexion perdue ou délai de lecture dépassé). Avec la bibliothèque d'Oracle (`libmysqlclient`), remplacer `@link("mariadb")` par `@link("mysqlclient")` dans `std/mysql/mod.nx` ; le compagnon C accepte les deux types `my_bool`/`bool`.
- **Points communs.** Une `Connection` est `Send` (un simple pointeur) et peut être confiée à un autre fil (`std::threading`), mais pas partagée : une connexion par fil. `close()` est facultatif et répétable ; une `Connection` fermée répond `Err` (jamais d'arrêt brutal). Toutes les ressources C (connexion, requête, résultat, paramètres) sont libérées à la destruction, y compris sur les chemins d'erreur : les tests passent sous AddressSanitizer/LeakSanitizer sans rapport. Les messages d'erreur ne contiennent jamais le mot de passe.
- **Limites (v0.2).** Chargement : le module est lié dès qu'il est déclaré dans `std/mod.nx`, comme tout module à compagnon C ; la compilation d'un programme exige donc les en-têtes et `-lsqlite3 -lpq -lmariadb` (section d'intégration du rapport). Pas de curseur côté serveur ni de lecture en flux (un `Rows` contient tout le résultat), pas de `COPY`, pas de `LISTEN/NOTIFY`, pas de pool de connexions, pas de TLS configurable pour MySQL au-delà de ce que `libmariadb` négocie, pas de requêtes asynchrones ni d'annulation (`PQcancel`, `sqlite3_interrupt`), pas d'extensions SQLite chargeables, pas de fonctions SQL définies en NOVA. Les types dates/heures, `numeric`/`DECIMAL`, `uuid`, `json` sont lus comme **texte** (`get_string`) et écrits comme texte.

### **23.46 Chargement paresseux de la bibliothèque standard**

NOVA compile toutes les fonctions non génériques des modules chargés, et `nova build` compile et lie les unités C compagnons (§23.20) et les bibliothèques `@link` de chacun. Charger toute la std pour tout programme aurait fait de `hello.nx` un programme de 190 000 lignes d'IR, lié à `-lz -lssl -lcrypto -lsqlite3 -lpq -lmariadb` et exigeant leurs en-têtes. `project::load` (donc `check`, `build`, `ir` et les commandes de vidage) ne garde donc de la std que les modules utiles :

- **Modules de base**, toujours gardés parce que le compilateur ou le prélude les nomme : `core`, `cmp`, `boxed`, `collections`, `io`, `text`. `std/mod.nx` lui-même reste.
- **Modules cités.** Un module `std::m` est gardé si le texte d'un fichier du programme, ou d'un module déjà gardé, contient `std::m` (commentaires et chaînes compris : la détection est textuelle et ne charge jamais un module de moins, parfois un de trop). La fermeture est transitive : `std::websocket` cite `std::crypto`, donc un programme qui l'importe garde les deux.
- **Ce qui disparaît** pour un module non gardé : ses déclarations, son IR, son compagnon C, ses `@link` et ses diagnostics.
- **Serveur de langage.** `novalsp` (`project::load_with_overrides`) garde toute la std, pour que la complétion de `use std::…` et le survol voient tous les modules.
- **Conséquence pour la std.** Un module de la std qui en utilise un autre doit l'écrire `std::autre` (un `use std::autre::…` suffit) ; `super::` ne sort jamais de son module de tête.
- **Mesure.** L'IR de `examples/hello.nx` passe de 193 589 à 18 766 lignes et sa compilation de 27 s à 3,5 s. `selfhost/project.nx::prune_std` fait la même chose, et `nova project` des deux côtés est identique octet pour octet.

### **23.47 Itérateurs (`std::iter`) et `for x in itérateur`**

`std::iter` définit l'interface `Iterator<T>` et ses adaptateurs, en NOVA pur et à dispatch statique : il n'y a ni fermeture ni `dyn` obligatoire, les rappels sont des pointeurs de fonction (`fn(A) -> B`, §V2.5). Le module est un module de base (§23.46) parce que le parseur réécrit `for x in it` en appels à `Iterator`.

- **Interface.** `interface Iterator<T> { fn next(&mut self) -> Option<T> }` : seule `next` est requise. Les méthodes par défaut sont copiées dans chaque `impl` (§V2.7) : `collect() -> Vec<T>`, `count`, `last`, `nth(n)`, `fold(init, f)`, `for_each(f)`, `any(f)`, `all(f)`, `find(f)`, `position(f)`, `map(f)`, `filter(f)`, `filter_map(f)`, `enumerate()` (`Indexed<A> { index, value }`), `zip(autre)` (`Pair<A, B>`), `take(n)`, `skip(n)`, `take_while(f)`, `skip_while(f)`, `step_by(n)`, `chain(autre)`, `peekable()`, `inspect(f)`. Un adaptateur est un struct (`Map<I, A, B>`, `Filter`, `Zip`, …) qui implémente à son tour `Iterator`. Il faut `use std::iter::Iterator;` pour écrire `x.map(f)` ; l'écriture `Iterator::map(x, f)` n'en a pas besoin.
- **Sources.** `iter::range(a, b)` et `range_inclusive(a, b)` (`i64`), `range_usize(a, b)`, `repeat(v)`, `once(v)`, `empty()`, `from_fn(f)`, `chars(&str)` (décodage UTF-8, `U+FFFD` pour une séquence invalide), `bytes(&str)` ; sur `Vec<T>` : `v.iter()` (`&T`), `v.iter_mut()` (`&mut T`), `v.into_iter()` (`T`, consomme le vecteur), et `iter::vec_rev_iter(&v)`. `cloned()` copie un itérateur de références. Les consommateurs libres sont `sum_i64`, `sum_u64`, `sum_usize`, `sum_f64`, `min_of(it)` et `max_of(it)` (`T: Ord`).
- **`for x in expr { … }`.** Quand l'itérable n'est pas suivi de `..`, le parseur écrit `if true { let mut __nova_it_N = expr  while true { match __nova_it_N.next@std.iter.Iterator() { Some(x) => { corps }  None => { break } } } }` (même forme dans `selfhost/parser.nx`). `break` et `continue` agissent sur cette boucle, l'itérateur est détruit à la sortie, et `x` a le type `T` de l'itérateur (`&T` pour `v.iter()`). Le type de `expr` doit implémenter `Iterator<T>` : sinon « le type 'i64' n'implémente pas l'interface 'std::iter::Iterator' (méthode 'next') ». `for i in a..b` garde sa forme à bornes.
- **Emprunts.** `v.iter()` rend un `VecIter<T>` qui garde `&Vec<T>` : empiler dans `v` pendant la boucle est refusé (« 'v' est déjà emprunté »). `v.into_iter()` prend le vecteur.
- **Déduction depuis les bornes.** Dans `fn premier<I: Iterator<T>, T>(it: I) -> Option<T>`, `T` n'apparaît pas dans les arguments : le vérificateur le déduit de l'unique `impl Iterator<_> for <type de I>` (`types::implemented_interface_args`, `FnChecker::infer_from_bounds`), sans jamais écraser un argument ni le type attendu. Deux `impl` possibles ou aucun : le paramètre reste « non inféré ».
- **Propriété (ownership).** Une méthode dont le résultat ne porte que des paramètres génériques et des conteneurs sans référence (`Option<T>`, `Result<T, E>`, `Vec<T>`, `Box<T>`) ne garde pas le receveur emprunté (`value_indices` dans le résumé d'appel) : `match self.inner.next() { Some(x) => { self.compte += 1 } … }` est accepté. Un résultat à type nommé (`VecIter<T>`) reste lié à son receveur. Un champ typé par un paramètre à borne (`inner: I`) se résout sur l'interface (`self.inner.next()`), et `self` par valeur peut porter l'élision de durée de vie : la référence retournée peut venir des références que `self` porte (`VecIter` garde un `&Vec<T>`), jamais de son propre stockage — `&self.x` sur un `self` passé par valeur est refusé, y compris dans un `impl` générique (`ownership::place_inline` ajoute alors l'origine locale `self` à celles qu'il porte).
- **Cohérence de signature.** Dans `impl<T> Iterator<&T> for VecIter<T>`, le `T` de l'interface et celui de l'`impl` sont substitués en une seule passe (`check_interface_method`) : plus de capture accidentelle.
- **Filtres de motifs.** Un motif nu à initiale majuscule qui nomme une variante de n'importe quelle énumération (`None`) reste une variante quand le type du sujet n'est pas encore connu (MIR, `variant_pattern`).
- **Conversions `char` ↔ entiers.** `c as u32`, `c as u64`, `c as i64` donnent le point de code (au moins 32 bits : `as u8` reste refusé) ; `n as char` est permis depuis `u8` ; `try_as<char>(n)` (n entier) rend `Result<char, ConversionError>` et refuse les substituts `U+D800..U+DFFF`, les valeurs au-delà de `U+10FFFF` et les négatifs.
- **Limites.** Pas de fermetures (les adaptateurs prennent des `fn`), pas d'`impl Iterator` en retour, pas d'itérateur double-bout ni de `rev()` générique (`vec_rev_iter` pour un vecteur), pas de `for` sur `HashMap`/`VecDeque` (se parcourent par cases ou par `get(i)`).

### **23.48 Mise en forme de texte : `format` et `std::fmt`**

`format("x = {}, y = {:>5}", x, y)` rend un `string`. Ce n'est pas une fonction : à l'analyse syntaxique, tout appel `format(…)` dont le premier argument est un littéral texte est réécrit en une chaîne d'appels de `std::fmt::Formatter` (`parser::expand_format`, miroir `selfhost/parser.nx`) :

`y.fmt_to@std.fmt.Display(x.fmt_to@std.fmt.Display(std::fmt::Formatter::new().lit("x = "), "").lit(", y = "), ">5").finish()`

Chaque argument est le *receveur* d'un appel de méthode : le receveur est déréférencé comme pour toute méthode, donc `&str`, `&string`, `&i64` et `&&T` s'écrivent comme les valeurs, un appel de fonction ou un littéral (`format("{}", f())`, `format("{}", 5)`, `format("{}", "texte")`) sont des temporaires détruits après l'écriture, et la chaîne en cours passe en argument, donc le texte produit suit l'ordre du format. L'appel `format` ordinaire (premier argument qui n'est pas un littéral) n'est pas touché ; un fichier qui déclare sa propre fonction libre `format` (`fn format(…)` sans receveur) ou qui importe un nom `format` par `use` n'est pas réécrit du tout, de sorte que cette fonction garde son sens (une méthode `fn format(&self…)` ne compte pas : elle s'appelle avec un receveur). Le module `fmt` est gardé (§23.46) dès qu'un fichier contient `format(`.

- **Pièces.** `{}` argument suivant, `{N}` indice, `{nom}` variable visible lue à cet endroit (comme en Rust 2021 ; pas d'arguments nommés `nom = expr`), `{{` et `}}` accolades. Après `:`, la spécification `[[remplissage]alignement][+][#][0][largeur][.précision][type]` : alignement `<` `>` `^` (défaut : nombres à droite, textes à gauche), remplissage de n'importe quel caractère Unicode, largeur et précision en entiers littéraux (pas de `width$`), type `?` (Debug), `x` `X` `b` `o` (entiers : complément à deux de la largeur du type pour un négatif ; `#` ajoute `0x`, `0b`, `0o`) ou `e` `E` (flottants : `1.2345e3`). La largeur compte des caractères Unicode ; la précision tronque un texte, fixe les décimales d'un flottant (jusqu'à 100) et est ignorée pour un entier.
- **Erreurs à l'analyse.** « format : accolade ouvrante '{' non fermée (écrire '{{') », « accolade fermante '}' isolée », « nom d'argument invalide 'a b' », « argument N absent » (à la position du littéral), « argument N inutilisé » et « argument N lu plusieurs fois, le lier d'abord à une variable » (à la position de l'argument ; un chemin ou un accès de champ peut être lu plusieurs fois, pas un appel ni un calcul). Un `panic` signale à l'exécution une spécification invalide (`{:é}`), puisque seul le texte de la spécification voyage jusqu'à l'exécution.
- **`Display` et `Debug`.** Deux interfaces de `std::fmt` : `fn fmt(&self, f: &mut Formatter)` et `fn debug(&self, f: &mut Formatter)` (plus `fmt_to` et `debug_to`, méthodes par défaut qu'utilise la réécriture : un type qui implémente `fmt` n'a rien d'autre à écrire). `Display` existe pour `i8`…`i64`, `u8`…`u64` (`usize` et `isize` sont `u64`/`i64`), `f32`, `f64`, `bool`, `char`, `string` ; `Debug` pour les mêmes types (un texte et un `char` s'écrivent entre guillemets avec échappements `\"` `\\` `\n` `\t` `\u{…}`, un flottant entier garde `.0`), plus `Option<T>`, `Result<T, E>` et `Vec<T>` quand leurs paramètres l'implémentent. `{}` d'un type sans `Display` est refusé : « le type 'Compte' n'implémente pas l'interface 'std::fmt::Display' (méthode 'fmt_to') », à la position de l'argument.
- **Écrire son `Display`.** `impl Display for Point { fn fmt(&self, f: &mut Formatter) { f.write_str("("); f.write(&self.x); … } }`. `Formatter` offre `write_str(&str)` (brut), `write(&T)` et `write_debug(&T)` (avec la spécification par défaut, puis rétablissent la courante), `pad_str(&str)` (applique largeur, alignement et précision), `emit_padded`, et `int_signed`/`int_unsigned`/`float` pour les nombres. Fonctions libres : `fmt::to_string(&x)` et `fmt::debug_string(&x)`.
- **Flottants.** `{}` écrit la plus courte écriture qui se relit à l'identique (`0.1`, `3.14159`, `1` pour `1.0`, `1e+20`) ; `NaN`, `inf`, `-inf`. Le formatage avec précision ou notation scientifique est une fonction C de `std/fmt/mod.c` (`snprintf`, exposant réécrit à la manière de Rust).
- **Ordre d'évaluation.** Le texte produit suit le format, mais les *expressions* des arguments sont évaluées du dernier au premier : le receveur d'un appel se calcule avant ses arguments, et chaque argument du `format` est le receveur du `fmt_to` qui l'écrit. `format("{} {}", a(), b())` appelle donc `b` puis `a`. Quand les effets de bord comptent (compteur, `print`, lecture), lier d'abord chaque valeur à une variable (`let x = a()`, `let y = b()`) puis écrire `format("{} {}", x, y)`.
- **Limites.** Pas de `{:#?}` (joli affichage), pas de `{:width$}`, pas de `{:p}`, pas de `write!` sur un fichier ou un flux (écrire `format(…)` puis le texte), pas de `Display` pour les références comme *paramètre de type* (`T = &i64` : écrire `x.fmt(…)` directement sur la valeur) ; `Display` pour `Box<T>`, `HashMap`, tuples et tableaux n'existe pas ; les types du programme implémentent `Display`/`Debug` à la main (pas de dérivation).

### **23.49 Expressions rationnelles (`std::regex`)**

- `Regex::new(&str) -> Result<Regex, RegexError>` et `Regex::with_options(&str, &Options)` compilent un motif en NOVA pur (aucun C) : `use std::regex::Regex;`. La syntaxe est le sous-ensemble de RE2 / de la crate Rust `regex` qui se simule en temps linéaire. `Regex::as_str`, `captures_len` (groupe 0 compris) et `capture_names` (un texte vide pour un groupe sans nom) décrivent le motif ; `Regex::escape(&str) -> string` protège les métacaractères (`\ . + * ? ( ) | [ ] { } ^ $ # & - ~`).
- **Recherche** : `is_match(&str) -> bool`, `find(&str) -> Option<Match>`, `find_at(&str, usize)` (le contexte des assertions `^`, `\b`… regarde le texte AVANT le départ ; le départ doit tomber sur une frontière de point de code), `find_all(&str) -> Vec<Match>`, `captures(&str) -> Option<Captures>`, `captures_all(&str) -> Vec<Captures>`. `Match { start, end }` donne des indices d'OCTETS ; `len`, `is_empty`, `as_str(&text) -> string` (copie, `panic` si `text` n'est pas le texte parcouru). `Captures` : `len()` (groupes, le 0 compris), `get(i)` et `name("n")` rendent `Option<Match>` (`None` si le groupe n'existe pas ou n'a pas participé), `text(i)` et `text_named("n")` rendent la copie du groupe, `index_of("n")`. Une `Captures` ne copie que le texte de la correspondance entière (lister `n` correspondances reste linéaire) ; ses positions sont celles du texte parcouru.
- **Correspondances successives** (`find_all`, `captures_all`, `replace*`, `split*`) comme la crate `regex` : sans chevauchement, et une correspondance VIDE qui touche la fin de la précédente est ignorée, la recherche reprenant un point de code plus loin (`x*` sur `abxd` donne `0-0, 1-1, 2-3, 4-4` ; le motif vide donne une correspondance par frontière de point de code, `é😀` en a trois). C'est la différence connue avec `re.finditer` de Python.
- **Remplacement** : `replace(&str, &str)` (première), `replace_all`, `replacen(texte, n, modèle)` (`n = 0` : toutes), avec le modèle `$1`, `${1}`, `$nom`, `${nom}`, `$$` ; `$nom` prend le plus long nom de lettres ASCII, chiffres et `_` (`$1a` désigne le groupe nommé `1a`), un groupe inexistant ou absent donne le texte vide, un `$` qui n'introduit rien reste littéral. `replace_with(texte, f)` et `replacen_with(texte, n, f)` appellent `f: fn(&Captures) -> string` pour chaque correspondance (pas de fermetures : `f` est une fonction). `split(&str) -> Vec<string>` et `splitn(&str, n)` (au plus `n` morceaux, le dernier contient le reste, `0` = sans limite) gardent les morceaux vides ; les groupes ne s'insèrent pas dans le résultat. `RegexSet::new(&Vec<string>)` : `matches(&str) -> Vec<usize>` (numéros des motifs qui correspondent, croissants), `is_match`, `len` (un automate par motif ; coût = somme des recherches).
- **Syntaxe prise en charge** : littéraux et échappements `\n \t \r \f \v \a \0 \\ \. …` (toute ponctuation ASCII s'échappe), `\x41`, `\x{1F600}`, `\u0041`, `\u{…}`, `\U0001F600` ; `.` (un point de code UTF-8 entier, sauf `\n` ; `(?s)` l'ajoute) ; classes `[a-z0-9_]`, `[^…]`, `[]a]`, `[a\-z]`, échappements `\d \w \s \D \W \S` et classes POSIX `[[:alpha:]]` (`alpha digit alnum upper lower space blank punct print graph cntrl xdigit word ascii`, `[:^alpha:]` nié) à l'intérieur ; `\d \w \s \b \B` sont ASCII par défaut, `(?u)` (ou `Options::unicode`) les passe en Unicode (voir plus bas) ; ancres `^ $ \A \z` (`$` ne reconnaît QUE la fin du texte, pas avant un `\n` final ; `(?m)` : `^`/`$` aux limites de ligne `\n`, `\r` n'en est pas une, `\A`/`\z` ignorent `(?m)`) ; groupes `( )`, `(?:…)`, nommés `(?P<nom>…)` et `(?<nom>…)` ; alternance `|` (priorité à gauche) ; répétitions gloutonnes `* + ? {n} {n,} {n,m}` et paresseuses `*? +? ?? {n,m}?`, qui peuvent s'empiler (`a{2}{3}`, `a**`) ; drapeaux `i m s x u` : `(?i)`, `(?-i)`, `(?im-sx)`, `(?i:…)` ; un drapeau vaut jusqu'à la fin du groupe qui le contient, `(?x)` ignore blancs et commentaires `# …` (y compris dans les classes). Les groupes répétés rendent leur DERNIÈRE itération ; un groupe d'une itération vide ne se met pas à jour dans une boucle (`(a*)*`, `(a*)+` sur `aaa` : groupe 1 = `aaa`), contrairement à Python.
- **Syntaxe refusée** par `RegexError::Unsupported` : références arrière (`\1`, `(?P=n)`), anticipation et assertions arrière (`(?=…)`, `(?!…)`, `(?<=…)`, `(?<!…)`), groupes atomiques `(?>…)`, `(?|…)` — ce sont les constructions qui exigent un retour arrière ou un temps non linéaire — ainsi que les classes imbriquées `[[a]]`, les intersections `[a&&b]`, `\b{start}`, les drapeaux `U` et `R`, et les scripts et propriétés binaires Unicode (`\p{Greek}`, `\p{Alphabetic}`). Les propriétés `\p{…}` / `\P{…}` / `\pL` existent pour `Any`, `ASCII` et les **catégories générales** (`L`, `Lu`, `Ll`, `Lt`, `Lm`, `Lo`, `LC`, `M`, `Mn`, `Mc`, `Me`, `N`, `Nd`, `Nl`, `No`, `P*`, `S*`, `Z*`, `C*`, et leurs noms longs `Letter`, `Uppercase_Letter`, `Decimal_Number`, `Punctuation`…) : elles passent par UNE fonction isolée, `tables::property_ranges(nom) -> Option<Vec<usize>>` (paires `début, fin` à plat), qui balaie les points de code avec `std::unicode::category_index` à la compilation du motif (environ 30 ms). Un programme qui cite `std::regex` se lie donc au compagnon C de `std::unicode` (§23.50). Autres refus (`Syntax`) : `\Z`, les échappements alphabétiques inconnus, un `{` qui n'est pas un quantificateur (écrire `\{`), une répétition sans expression, `[z-a]`.
- **Mode Unicode** `(?u)` : `\d` = catégorie Nd, `\s` = White_Space, `\w` = catégories L, M, Nd, Nl, Pc plus U+200C/U+200D (Unicode 16.0, décodées d'une liste de plages en hexadécimal), `\b` en découle ; c'est une approximation de UTS#18 (les caractères alphabétiques hors L/M, comme les lettres encerclées, manquent). **Casse** `(?i)` : ASCII, Latin-1, Latin étendu A, grec (sans `ς`) et cyrillique de base, sans table complète (`ß`/`ẞ`, `ſ`/`s`, `K` Kelvin, `µ`… ne se replient pas) ; elle s'applique aux classes avant leur négation (`(?i)[^a]` refuse `A`).
- **UTF-8** : le motif et le texte sont lus point de code par point de code, en décodage STRICT (octets de continuation isolés, séquences tronquées, formes surlongues, substituts et valeurs au-delà de U+10FFFF sont invalides). Dans un TEXTE, un octet invalide ne correspond à rien (ni `.` ni classe niée, pas de mot) et se saute un par un, sans jamais lire hors borne ; les correspondances vides y restent possibles à chaque octet. Un motif qui n'est pas de l'UTF-8 donne `InvalidUtf8` avec l'indice de l'octet.
- **Complexité** : la recherche est une machine de Pike (automate de Thompson avec captures, un seul passage, gauche-gloutonne) : temps O(texte × programme) et jamais de retour arrière, pour tous les motifs — `(a+)+b`, `(a*)*c`, `(x+x+)+y` sur 100 000 caractères prennent quelques dizaines de millisecondes et doublent quand le texte double. Mémoire de travail, allouée par appel et libérée à sa fin : O(programme × captures), indépendante du texte (un test d'existence n'a aucune capture, `find` deux cases). Accélérations sans effet sur la complexité : préfixe littéral et ensemble des premiers octets pour sauter jusqu'au prochain candidat, motif purement littéral sans groupe (≤ 32 octets), motif ancré en `\A`. Mesuré sur 10 Mo en mode normal du compilateur : littéral ou classe 30 ms, `\w+@\w+\.com` sans correspondance 1 s, `\w+` (2 millions de correspondances) en `find_all` 1,5 s, `replace_all` 1,8 s.
- **Limites** (`Options`, tout motif hostile donne une erreur typée, jamais un `panic`) : `max_pattern_bytes` (défaut 262 144) → `PatternTooLarge` ; `max_nesting` (défaut 250, plafonné à 500) borne les groupes imbriqués, les répétitions empilées sur un même atome et, à 4 fois cette valeur, la hauteur de l'arbre → `TooDeep` (100 000 `(` s'arrêtent à la 251e) ; `max_repeat` (défaut et plafond 1000) → `RepeatTooLarge` ; `max_program` (défaut 100 000 instructions ; le réservoir de plages des classes est borné à 4 fois cette valeur, et le TRAVAIL de compilation à 8 fois : `(?:){1000}{1000}{1000}` ne produit aucune instruction mais est refusé) → `ProgramTooLarge`, comme `a{1000}{1000}` ; `max_memory` (défaut 64 Mio) borne la mémoire de travail d'une recherche avec toutes les captures (`ProgramTooLarge`, « trop de groupes de capture pour la taille du programme »). Le coût par octet de texte est proportionnel à la taille du programme : un motif de 100 000 instructions reste linéaire en le texte mais lent. L'analyse et la compilation sont récursives sur la profondeur de l'arbre (environ 6 Kio de pile par niveau d'imbrication à l'analyse : 250 niveaux ≈ 1,6 Mio) ; dans un thread à pile réduite, baisser `max_nesting`.
- **Erreurs** : `RegexError` est une énumération `Syntax`, `Unsupported`, `InvalidUtf8`, `PatternTooLarge`, `TooDeep`, `RepeatTooLarge`, `ProgramTooLarge`, `DuplicateName` ; chacune porte un message français et l'indice de l'octet fautif du motif (`message()`, `position()`, `kind()` = `"syntax"`, `"unsupported"`…, `is_unsupported()`, `describe()` = `message (octet N)`) : `(` → position 0, `a)` → 1, `[a-` → 0 (le crochet ouvrant), `a{2,1}` → 1, `*a` → 0, `(?P<n>a)(?P<n>b)` → 8 (`DuplicateName`), `\` → 0. Les noms de groupes sont `[A-Za-z_][A-Za-z0-9_]*`, uniques.
- **Partage entre threads** : un `Regex` est immuable une fois construit et ne contient aucune référence (`Send`) : il se partage en lecture (`Shared<Regex>`, `get() -> &Regex`) sans verrou ; chaque appel de recherche alloue sa propre mémoire de travail et la libère. Aucun état global.
- Hors périmètre : références arrière et anticipation (non linéaires, documentées ci-dessus), scripts Unicode `\p{Greek}`, repli de casse complet, classes imbriquées et intersections, recherche d'une correspondance la plus LONGUE (la sémantique est toujours gauche-gloutonne), texte lu en flux (le texte entier est un `&str`), `RegexSet` à passage unique (un automate par motif).

### **23.50 Unicode (`std::unicode`)**

- `std::unicode` donne à NOVA l'UTF-8 strict, les propriétés des caractères, la casse, la normalisation (UAX #15), la segmentation en graphèmes et en mots (UAX #29) et la largeur d'affichage. Il s'emploie par `use std::unicode;` puis `unicode::to_upper("straße")` (le module ne dépend d'aucun autre module de la std que `collections::vec` et `text`). Les points de code sont des `u32`, jamais des `char` (`char` n'a aucune conversion d'entier) ; les positions sont des indices d'octets (`usize`). Un `string` NOVA peut contenir n'importe quels octets (réseau, fichier) : chaque fonction dit ce qu'elle fait d'un octet mal formé, et aucune ne panique, ne boucle ni n'alloue sans borne sur une entrée hostile (toutes les passes sont linéaires, même le tri canonique d'une marque suivie de 500 000 autres).
- **UTF-8 et UTF-16.** `decode_at(&str, pos) -> Decoded { cp: u32, len: usize, valid: bool }` décode strictement : formes trop longues (`C0 80`), substituts (`ED A0 80`), valeurs au-delà de `0x10FFFF`, octets de suite isolés et séquences tronquées donnent `valid: false`, `cp = 0xFFFD` et `len` = la *sous-partie maximale* de la séquence (1 à 3 octets, au moins 1 ; c'est la règle de `errors="replace"` de Python), et `Decoded { cp: 0, len: 0, valid: false }` hors du texte. `is_valid_utf8`, `valid_up_to` (indice du premier octet fautif), `to_valid_utf8` (remplace chaque séquence mal formée par U+FFFD), `encode(cp, &mut StringBuilder) -> bool` (faux sans rien écrire si `cp` n'est pas un scalaire), `utf8_len(cp) -> usize` (0 pour un non-scalaire), `char_count`, `code_points(&str) -> Vec<u32>` (U+FFFD pour une séquence mal formée) et `code_points_strict -> Result<Vec<u32>, UnicodeError>`, `from_code_points(&Vec<u32>) -> Result<string, UnicodeError>`, `next_boundary(text, pos)` (avance toujours d'au moins un octet, donc `while p < len { p = next_boundary(t, p) }` termine), `prev_boundary`, `is_char_boundary`, `to_utf16(&str) -> Result<Vec<u16>, UnicodeError>`, `from_utf16(&Vec<u16>) -> Result<string, UnicodeError>` (`InvalidUtf16` sur un substitut isolé), `utf16_len`. `enum UnicodeError { InvalidUtf8, InvalidCodePoint, InvalidUtf16, OutOfMemory }` avec `message(&self) -> string`.
- **Propriétés.** `general_category(cp) -> Category` (les 30 valeurs : `UppercaseLetter` … `Unassigned`, avec `index()`, `code()` = `"Lu"` … `"Cn"` et `Category::from_index`) ; prédicats `is_alphabetic`, `is_lowercase`, `is_uppercase`, `is_whitespace` (`White_Space`), `is_default_ignorable`, `is_cased`, `is_extended_pictographic`, `is_numeric` (`N*`), `is_alphanumeric`, `is_control` (`Cc`), `is_punctuation` (`P*`), `is_symbol` (`S*`), `is_letter` (`L*`), `is_mark` (`M*`), `is_digit` (`Nd`) ; `digit_value(cp) -> Option<u32>` (chiffres décimaux `Nd` de tous les systèmes d'écriture, 0 à 9) ; `combining_class(cp) -> u8` ; `east_asian_width(cp) -> EastAsianWidth { Neutral, Ambiguous, Fullwidth, Halfwidth, Narrow, Wide }` (UAX #11, `code()` rend `N A F H Na W`, les plages CJK non attribuées ont la valeur par défaut `W` du fichier). Un `cp` qui n'est pas un point de code (`> 0x10FFFF`) n'a aucune propriété : `Unassigned`, prédicats faux, largeur 1.
- **Largeur.** `char_width(cp) -> usize` rend 0 (contrôles `Cc`, `Zl`, `Zp`, marques `Mn`/`Me`, formats `Cf`, caractères ignorables par défaut hors lettres, voyelles et finales Hangul), 2 (`W`, `F`) ou 1 (le reste, `U+00AD` compris) ; `char_width_cjk` compte aussi les caractères ambigus `A` pour 2 (contexte CJK). `string_width(&str)` et `string_width_cjk` sont fondés sur les **amas de graphèmes** : un amas vaut le *maximum* des largeurs de ses caractères, et 2 s'il contient deux indicateurs régionaux ou un pictogramme suivi de VS16 (`e` + accent = 1, drapeau, famille en emoji ZWJ, `👍🏽` = 2, `日本` = 4) ; une séquence mal formée compte 1.
- **Casse.** Par point de code : `simple_lower`, `simple_upper`, `simple_title`, `simple_fold` (correspondances simples ; `cp` si aucune). Sur un texte : `to_lower`, `to_upper`, `to_title`, `casefold`, qui appliquent les correspondances *complètes* de `SpecialCasing.txt` et `CaseFolding.txt` (`ß` → `SS`, `ŉ` → `ʼN`, `ﬃ` → `ffi`, `İ` → `i` + U+0307) et le sigma final (`ΟΔΟΣ` → `οδος`, contexte `Final_Sigma` de Unicode §3.13). Les variantes `*_locale(text, Locale)` ajoutent `Locale::Turkic` (turc, azéri : `I` ↔ `ı`, `i` ↔ `İ`, et `Before_Dot`/`After_I` du fichier) ; `Locale::Root` est la valeur par défaut. `to_title` met en casse de titre le premier caractère « cased » de chaque *mot UAX #29* et en minuscules le reste du mot (`they're` → `They're`, `ǆ` → `ǅ`, `ß` → `Ss`) : ce n'est pas le `title()` de Python, qui coupe aux apostrophes. Ces fonctions rendent un `string` (une mémoire épuisée est une panique) et **recopient telles quelles les séquences mal formées**. `compare_ci(a, b) -> i32` (-1, 0 ou 1) et `eq_ignore_case(a, b) -> bool` comparent les *replis complets* (`Straße` = `STRASSE`) en flux, **sans aucune allocation** ; un octet mal formé ne se compare qu'à lui-même (deux textes mal formés ne sont égaux que s'ils le sont octet pour octet). `compare_codepoints` donne l'ordre des points de code (= l'ordre des octets UTF-8, ce que font déjà `<` et `==` sur les textes).
- **Normalisation.** `enum Form { Nfc, Nfd, Nfkc, Nfkd }` (par valeur : les énumérations ne sont pas `Copy`, `&Form::Nfc` est un emprunt de temporaire refusé) ; `normalize(&str, Form) -> Result<string, UnicodeError>`, et les raccourcis `nfc`, `nfd`, `nfkc`, `nfkd`. `Err(InvalidUtf8)` si le texte est mal formé, `Err(OutOfMemory)` si l'allocation échoue. Décomposition, tri canonique des marques (insertion jusqu'à 32 marques, tri par comptage stable au-delà : linéaire) et composition (exclusions de composition, singletons et non-débutants comprises ; `U+212B` → `U+00C5`), Hangul algorithmique (11 172 syllabes, jamos L V T). `is_normalized(&str, Form) -> bool` et `is_nfc`, `is_nfd`, `is_nfkc`, `is_nfkd` utilisent les *quick checks* (`NFC_QC`…) puis, pour un `Maybe`, comparent à la forme calculée ; faux si le texte est mal formé. `eq_normalized(a, b)` est l'équivalence canonique (compare les NFD, faux si l'un est mal formé) ; `eq_normalized_form(a, b, Form)`.
- **Segmentation (UAX #29).** `grapheme_boundaries(&str) -> Vec<usize>` (positions d'octets, 0 et la longueur comprises : `n` amas donnent `n + 1` positions, le texte vide `[0]`), `graphemes(&str) -> Vec<string>`, `grapheme_count`. Règles GB1 à GB13 : CRLF, Control, jamos Hangul, `Extend`/`ZWJ`/`SpacingMark`/`Prepend`, pictogrammes `\p{ExtPict} Extend* ZWJ × \p{ExtPict}`, drapeaux par paires d'indicateurs régionaux, et GB9c (consonnes conjointes indiennes : `क्ष` est un seul amas). `word_boundaries`, `word_segments(&str) -> Vec<string>` (tous les segments : mots, espaces, ponctuation, dont la concaténation redonne le texte) et `words(&str) -> Vec<string>` (les seuls segments qui contiennent une lettre ou un chiffre) suivent WB1 à WB16 (apostrophes, points décimaux, `ExtendNumLet`, katakana, hébreu, indicateurs régionaux, séquences emoji). Une séquence mal formée forme un point de code isolé de classe « autre ».
- **Version et données.** Unicode **17.0.0** (`unicode::version()`), générée par `tools/gen_unicode.py` à partir de l'UCD de unicode.org (`UnicodeData`, `SpecialCasing`, `CaseFolding`, `DerivedNormalizationProps`, `PropList`, `DerivedCoreProperties`, `EastAsianWidth`, `GraphemeBreakProperty`, `WordBreakProperty`, `emoji-data`) : `python3 tools/gen_unicode.py --ucd ucd/17.0.0 --out std/unicode/tables.h` (6 s ; `--version` pour une autre version, les fichiers sont téléchargés s'ils manquent). `tables.h` (537 Ko de source C) contient trois tries à deux niveaux (propriétés 391 enregistrements en 93 Ko, casse 194 en 12 Ko, décompositions 3 805 en 37 Ko plus un réservoir de 6 763 points de code), la table des casses spéciales (104) et celle des 961 paires de composition ; tout vit dans le compagnon C `std/unicode/mod.c` (§23.20, fonctions `nova_rt_unicode_*`, sans variable globale ni initialisation à l'exécution) : un programme qui cite `std::unicode` grossit d'environ 290 Ko (§23.46 : les autres n'en paient rien) et de 7 400 lignes d'IR.
- **Validation.** `tools/gen_unicode_tests.py` engendre `tests/unicode_{utf8,proprietes,casse,normalisation,segmentation}.nx`, comparés à Perl 5.44 (qui embarque aussi l'Unicode 17 : `prop_invmap`, `fc`, `lc`, `uc`, `\b{wb}`) et à Python (`unicodedata`, `str.lower/upper/casefold`, `bytes.decode("replace")`) : les propriétés, la casse simple et l'encodage de **chacun des 1 114 112 points de code** ; 2 551 chaînes aléatoires pour la casse ; 3 516 chaînes pour la normalisation, plus `NormalizationTest.txt` en entier (20 034 lignes, les quatre formes et `is_normalized`) ; `GraphemeBreakTest.txt` (766 cas) et `WordBreakTest.txt` (1 944 cas) officiels ; 4 049 séquences d'octets hostiles ; des entrées vides et de 1 Mo (ASCII, deux, trois et quatre octets, octets invalides, marques empilées, expansions NFKD ×12, 131 072 drapeaux, un amas de 500 000 marques). Les cinq programmes passent aussi sous AddressSanitizer, UBSan et LeakSanitizer sans aucun rapport. Python 3.14 embarque l'Unicode 16.0.0 : ses seuls écarts avec NOVA sont les majuscules de U+A7D3 et U+A7D5 (nouvelles en 17).
- **Limites.** Pas de casse propre au lituanien (ni d'autre localisation que `Root` et `Turkic`) ; pas de segmentation en phrases (UAX #29 `SB`), en lignes (UAX #14) ni de bidirectionnel (UAX #9), pas de collation (UTS #10), d'identifiants (UAX #31) ni d'IDNA ; pas de fonction de comparaison « caseless canonique » (D145 : `NFD(casefold(NFD(x)))`) — on l'obtient en composant `nfd`, `casefold` et `eq_ignore_case`, avec allocations. Les propriétés d'un point de code non attribué sont celles de l'Unicode 17 : un texte qui contient des caractères plus récents n'est ni normalisé ni segmenté comme une bibliothèque plus récente le ferait. La largeur est une approximation sans terminal : elle prend le maximum d'un amas (une kana demi-chasse suivie de son dakuten ou une conjointe indienne valent 1, ce que certains terminaux dessinent plus large), compte 1 un pictogramme à présentation textuelle sans VS16 et ignore la police. La mise en casse de titre suit les mots UAX #29, pas la langue. `is_normalized` et `eq_normalized` rendent faux sur un texte mal formé au lieu d'une erreur (utiliser `normalize` pour l'obtenir).

### **23.51 HTTPS et WSS (`std::http`, `std::websocket`, `std::tls`)**

- `std::http` et `std::websocket` parlent TLS par-dessus `std::tls` (§23.43) : `https://` et `wss://` côté client, `Server::listen_tls` côté serveur, et un gestionnaire d'`Upgrade` qui sert `ws` et `wss` avec le même code. Aucune signature publique d'avant n'a changé de sens : les programmes et les tests existants (`http`, `http_etendu`, `websocket`, `tls`, `signaux`) compilent et passent sans modification. Chargement paresseux (§23.46) : `std::http` cite désormais `std::tls` et `std::compress`, donc tout programme qui importe `std::http` ou `std::websocket` se lie à `-lssl -lcrypto -lz` et exige leurs en-têtes (OpenSSL, zlib), comme tout programme qui cite `std::tls` ou `std::compress`.
- **Transport (`std::http::conn`).** Toute la lecture du protocole (`read_request`, `read_response`, `read_line_max`, `read_headers`, chunked, `sse::send`, `files::send_file`, `websocket::read_frame`…) est écrite pour une interface `Stream` (dispatch statique, une instance par type concret, §V2.7) : `read`, `write`, `fill`/`take` (tampon de lecture), `buffered`/`byte_at`, `shutdown_write`, `set_read_timeout`/`set_write_timeout`, `peer_addr`, `is_secure`. Elle est implantée pour `TcpStream`, `TlsStream` et pour `enum Conn { Plain(TcpStream), Secure(TlsStream) }`, le transport que le client (connexions inactives) et le serveur gardent en mémoire. `Conn` a aussi des méthodes **inhérentes** de même nom (un code qui écrit `ws.stream.write(..)` continue de compiler sans importer `Stream`), et `interface IntoConn { fn into_conn(self) -> Conn }` (pour `TcpStream`, `TlsStream`, `Conn`) permet à `websocket::accept` d'accepter n'importe lequel.
- **Client : `https://`.** `http::get`, `post`, `request`, `Client::{get, head, post, put, patch, delete, request}` acceptent `https://` : poignée de main TLS 1.2/1.3 avec SNI et vérification du nom de l'URL (nom DNS ou adresse IP du SAN), chaîne vérifiée contre les autorités du système (celles d'OpenSSL ; `SSL_CERT_FILE` et `SSL_CERT_DIR` sont honorés), ALPN `http/1.1` (jamais `h2`). Les fonctions libres refusent tout certificat non fiable. `http::request_tls(méthode, url, &en-têtes, corps, &TlsConfig)` prend une configuration complète (autorité de test, version minimale…) ; elle est sans effet pour `http://`.
- **Réglages du `Client`.** `set_tls_ca_file(chemin)` (autorités PEM à la place de celles du système ; le nom reste vérifié), `set_tls_config(TlsConfig)` (`alpn` vide → `http/1.1`), `set_tls_server_name(nom)` (SNI et vérification sur ce nom, pour une adresse qui sert un autre nom), `set_timeout(ms)` (aussi le délai de la poignée de main sauf `handshake_timeout_ms` positif), `allow_https_downgrade(bool)`, `accept_encoding(bool)`, `last_tls_error()` (message d'OpenSSL du dernier échec). **`insecure_skip_verify(true)` est DANGEREUX** : il coupe toute vérification (chaîne ET nom), donc n'importe qui peut se faire passer pour le serveur et lire ou modifier les échanges ; il n'existe que pour les essais sur une machine de développement, son nom l'indique, et il n'a pas d'équivalent dans les fonctions libres. Changer un réglage TLS (ou le délai) oublie le connecteur et les connexions inactives.
- **Erreurs.** Aucune variante n'a été ajoutée à `HttpError` ni à `WsError` (un `match` exhaustif écrit avant HTTPS resterait complet) : un échec TLS est une `HttpError::Network(IoError::Other(code))` avec un code réservé de `1414090496 + n` (hors de tout `errno`). `http::tls_error_kind(&HttpError) -> i32` rend 0 (pas TLS), 1 `Io`, 2 poignée de main (pair en clair, versions incompatibles, alerte), 3 certificat refusé (autorité inconnue, nom ou adresse non couverts, expiré), 4 configuration (fichier d'autorité illisible), 5 protocole, 6 coupure sans `close_notify`, 10 redirection de `https` vers `http` refusée ; `http::is_certificate_error(&e)` vaut `tls_error_kind(&e) == 3`. `HttpError::message()` rend un texte français (« certificat TLS refusé (chaîne non fiable, nom non couvert ou expiré) »…). Côté WebSocket, un échec TLS de `connect` est `WsError::Http(HttpError::Network(..))` (mêmes codes), un incident du socket reste `WsError::Network`.
- **Connexions persistantes.** Les connexions TLS inactives de `Client` se réutilisent comme les autres (clé : schéma, hôte, port ; une connexion `https` ne sert jamais une URL `http` ni l'inverse) : un `GET` sur 6 requêtes ouvre une connexion et en réutilise 5 (`connections_opened`/`connections_reused`). Avant réutilisation, une lecture d'1 ms vérifie que le pair n'a pas fermé (ni `close_notify`, ni EOF). Une requête idempotente sur une connexion coupée entre-temps est rejouée une fois sur une neuve ; un `POST` ne l'est jamais. Un corps délimité par la fermeture de la connexion sur TLS exige un `close_notify` : une coupure franche est l'erreur 6, jamais un corps tronqué rendu comme complet.
- **Redirections.** Suivies jusqu'à 5 fois comme avant ; l'origine est (schéma, hôte, port) : `Authorization` n'est pas renvoyé à une autre origine, **y compris de `https` vers `http` sur le même hôte**. De `http` vers `https`, la redirection est suivie. **De `https` vers `http` elle est refusée** (erreur 10, ni connexion ni cookie en clair) : `Client::allow_https_downgrade(true)` l'autorise ; `set_follow_redirects(false)` rend la 3xx telle quelle. La fonction libre `http::get` applique la même règle sans option.
- **Cookies.** `Secure` n'est renvoyé qu'en `https` ; un `Set-Cookie: …; Secure` reçu d'une réponse en clair est ignoré ; une réponse en clair ne remplace ni n'efface un cookie `Secure` existant ; `__Secure-…` exige `Secure` et une origine `https`, `__Host-…` aussi, plus `Path=/` et aucun `Domain` (RFC 6265bis §4.1.3). `Domain` est toujours ignoré (cookies propres à l'hôte qui les pose).
- **Compression de contenu.** `Client::accept_encoding(true)` envoie `Accept-Encoding: gzip, deflate` (sauf si la requête en pose un) et décompresse la réponse via `std::compress` : `gzip` (et `x-gzip`), `deflate` (zlib, repli sur le flux brut que certains serveurs envoient). `Content-Encoding` est retiré et `Content-Length` donne la taille décompressée. `http::decode_content(réponse, max_body) -> Result<Response, HttpError>` fait la même chose sur une réponse déjà reçue (codages inconnus, `identity` et corps vide rendus tels quels). **La sortie est bornée par `max_body`** (16 Mio par défaut, `set_max_body`) : une bombe (64 Mio de zéros en quelques dizaines de Kio) donne `HttpError::TooLarge` sans jamais allouer plus que la borne ; un flux corrompu ou tronqué donne `Malformed`. Sans l'option, le corps est rendu tel que reçu, comme avant ; il n'y a aucune compression côté serveur.
- **Serveur HTTPS.** `Server::listen_tls(hôte, port, workers, cert_pem, clé_pem) -> Result<Running, TlsError>` = `use_tls_files` + `listen` (certificat final en tête de la chaîne PEM, clé PEM non chiffrée, ALPN `http/1.1`, TLS 1.2 à 1.3 ; une erreur de bind est `TlsError::Io`). `Server::use_tls(TlsAcceptor)` prend un `TlsAcceptor` déjà construit (`TlsAcceptor::with_config` pour une version minimale), `use_tls_files(cert, clé) -> Result<Done, TlsError>` en fait un. C'est le même pool de threads : chaque thread accepte sur le même `TcpListener` puis fait la poignée de main (une poignée de main qui échoue ferme la connexion sans rien répondre), puis boucle sur les requêtes comme en clair, avec les mêmes routes, `before`/`after`, CORS, en-têtes de sécurité, limiteur de débit, journal, `serve_dir`, limites de taille et d'inactivité. Le délai de la poignée de main est celui de l'`acceptor` (`handshake_timeout_ms`) ; à 0 il devient 10 s, pour qu'un client muet ne garde pas un thread indéfiniment. `Request::is_secure()` dit si la requête est arrivée en TLS (aussi bien dans les gestionnaires que dans `before`/`after`, pour un HSTS ou une redirection vers `https`), `Running::is_secure()` si le serveur sert en TLS ; `Running::stop` arrête un serveur TLS comme un autre (sans poignée de main sur la connexion de réveil).
- **Flux, SSE et montées de protocole.** `Server::upgrade_conn(motif, fn(&S, &Request, Conn))` et `Server::stream_conn(motif, fn(&S, &Request, Conn))` enregistrent des gestionnaires qui servent **indifféremment** le clair et le TLS (`Conn::is_secure()` les distingue). `websocket::accept(conn, &request)`, `sse::send`/`send_with_id`/`keepalive`/`retry`/`start` et `files::send_file` sont génériques sur `Stream`. **Les gestionnaires `Server::upgrade` et `Server::stream`, qui reçoivent un `TcpStream`, ne sont appelés que sur une connexion en clair** (un `TcpStream` ne sait pas chiffrer) : sur un serveur TLS la requête suit les routes ordinaires (404 faute de route) ; leur signature n'a pas changé.
- **WebSocket sur TLS.** `websocket::connect("wss://hôte[:port]/chemin")` vérifie le certificat comme `http::get` ; `connect_with(url, &TlsConfig)` donne la configuration (`ca_file`, `server_name`, `verify`…) ; `ws://` et `wss://` seuls sont acceptés (`http://` → `Handshake`). `WebSocket::is_secure()` ; le champ `WebSocket.stream` est maintenant une `Conn` (avant : `TcpStream`). `websocket::accept<C: IntoConn>(flux, &request)` accepte un `TcpStream`, un `TlsStream` (serveur écrit à la main avec `TlsAcceptor` et `http::read_request`) ou une `Conn`. Toutes les protections existantes (trames non masquées 1002, bits réservés, opcode inconnu, UTF-8 invalide 1007, message au-delà de `max_message` 1009, client qui disparaît en pleine trame) valent sur TLS.
- **Tests** (`tests/https_client.nx`, `https_flux.nx`, `wss.nx`, `https_python.nx`, tous autonomes, sur 127.0.0.1 port 0, certificats EC P-256 intégrés dont un expiré et un pour un autre nom) : GET/POST/HEAD et corps de 2 Mio (écho) et de 3 Mio en https, `http::get`/`post`/`request_tls`, redirections (relative, http→https suivie, https→http refusée, désactivable, `Authorization` retiré), cookies `Secure` et préfixes, persistance (1 connexion ouverte, 5 réutilisées, remise à zéro au changement de réglage), certificat d'une autre autorité / nom non couvert / expiré / fichier d'autorité absent refusés, `insecure_skip_verify`, autorités du système par `SSL_CERT_FILE`, gzip/deflate/deflate brut, `identity`, codage inconnu, flux corrompu et tronqué, bombe de 64 Mio refusée, octets bruts hostiles envoyés au serveur TLS (requêtes pipelinées, 400, 413, 431, 505, clair sur le port TLS, clients muets ou partis), 10 clients × 6 requêtes sur 4 threads, https↔http croisés (échec propre des deux côtés) ; fichiers statiques (700 Ko, `Range` 206, `ETag`/304, `HEAD`, évasions `../` et `%2e%2e`), SSE sur TLS, CORS, limiteur 429, crochets `before`/`after` ; WSS (aller-retour texte, Unicode, binaire de 300 Ko, texte de 900 Ko, 200 messages, ping, fermeture, 6 connexions simultanées, certificat non fiable / autre nom / expiré refusés, `ws`↔`wss` croisés, `upgrade` ignoré sur TLS, trames hostiles, `accept` sur un `TlsStream` écrit à la main) ; interopérabilité avec Python (`http.server` + `ssl` comme serveur du client NOVA : GET, keep-alive, ALPN, chunked, 1 Mo, redirections, cookies `Secure`, gzip/deflate, bombe ; `http.client`, `urllib`, `ssl` comme clients du serveur NOVA : keep-alive, ALPN `http/1.1`, TLS 1.2 et 1.3, pipeline, upload chunked, certificat refusé ; WSS dans les deux sens avec un client et un serveur Python écrits à la main) et avec `curl` (`--cacert`, `--http2` qui retombe sur `http/1.1`, réutilisation de la connexion, `-d`, `-k`, code 60 sans autorité). Les programmes existants de `http.rs`, `http_etendu.rs`, `websocket.rs`, `tls.rs` et `signaux.rs` passent inchangés ; le tout sous LeakSanitizer sans fuite.
- **Limites.** HTTP/1.1 seulement (pas de HTTP/2 : l'ALPN annonce `http/1.1`, un serveur qui n'accepte que `h2` échoue à la poignée de main) ; pas de TLS mutuel (certificat client), pas de reprise de session, pas de HSTS intégré (un `after` qui pose `Strict-Transport-Security` selon `is_secure()` suffit) ni de redirection automatique http→https côté serveur, pas de compression côté serveur ni de `Content-Encoding` brotli/zstd (un codage inconnu est rendu tel quel), pas de WebSocket compressée (`permessage-deflate`). Une poignée de main TLS bloque son thread jusqu'à son délai (10 s par défaut) : un attaquant qui ouvre autant de connexions silencieuses que de threads occupe le serveur le temps du délai, comme pour une requête en clair qui n'arrive jamais (`idle_ms`) ; dimensionner `workers` en conséquence. Un `TcpStream` dont le tampon de lecture n'est pas vide ne peut pas passer en TLS (`PendingData`), ce que le serveur et le client évitent en n'ayant jamais lu avant la poignée de main. Les gestionnaires `Server::upgrade`/`stream` à `TcpStream` ne servent que le clair (voir plus haut) ; `WebSocket.stream` est une `Conn` et non plus un `TcpStream` (un code qui appelait `ws.stream.méthode_de_TcpStream()` hors de `read`/`write`/`shutdown_write`/`set_*_timeout`/`peer_addr`/`local_addr` doit passer par `Conn`). Les autorités du système sont celles d'OpenSSL : sans magasin installé, seule `set_tls_ca_file` permet de joindre un serveur.

### **23.52 Entrées-sorties asynchrones et serveur asynchrone (`std::aio`, `std::aio::http_server`)**

- Modèle : une *tâche* est une `async fn` lancée par `spawn` ; elle a sa pile (fibre de 1 Mio, réservée mais paginée à l'usage) et tourne sur l'un des deux workers du runtime. Les opérations de `std::aio` qui doivent attendre (`accept`, `read`, `write_all`, `connect`, `pause`…) sont des **fonctions ordinaires** qui *garent la tâche* : la fibre cède, le `poll` rend « pas prête » et le worker ne la remet **pas** en file ; le réacteur la réveille quand le descripteur est prêt, quand la minuterie expire ou quand un jeton d'annulation est levé. Des milliers de tâches en attente n'occupent donc aucun fil et aucune attente ne tourne en boucle. Hors d'une tâche (fil principal sous `block_on`, fil de `std::threading`), la même opération bloque simplement le fil sur une condition que le réacteur signale (pas de boucle non plus). Comme ces opérations ne sont pas des `async fn`, elles prennent `&mut self` et des références, ce qu'une `async fn` ne peut pas faire (§22.8 : paramètres transférables) ; seules les racines de tâche sont des `async fn`, à paramètres entiers.
- Réacteur (`std/mod.c`, Linux seulement) : un fil dédié, lancé à la première attente et joint par `nova_rt_shutdown`, dort dans `epoll_wait` (délai = prochaine échéance d'un tas de minuteries). Une seule table d'attentes sous un verrou ; chaque attente a un indice et une génération, portés par l'événement `epoll` (`génération|indice`) : un événement tardif d'une attente déjà finie est ignoré. Les descripteurs sont enregistrés en `EPOLLONESHOT` pour la durée d'une attente et retirés au réveil. Résultat d'une attente : prêt, délai écoulé, annulé, ou erreur (`EPERM` pour un fichier ordinaire, `EEXIST` si un autre attend déjà ce descripteur : **un seul attendeur par descripteur**). Une tâche abandonnée (poignée lâchée) reste garée jusqu'à son réveil, qui termine son corps normalement. `await` d'une tâche `spawn`ée depuis une autre tâche gare aussi la tâche appelante (plus de `sched_yield` en boucle) ; hors tâche, `block_on` d'un `spawn` dort sur une condition. Le runtime n'embarque que cette partie : ni `kqueue`, ni IOCP. Hors Linux, `std/mod.c` ne tire ni `<sys/epoll.h>` ni `<sys/eventfd.h>` (garde `NOVA_HAVE_REACTOR`) : un programme qui n'utilise pas `std::aio` se compile comme avant, et `nova_reactor_wait` rend -1 avec `ENOSYS` pour les autres. Une fois le réacteur arrêté (`nova_rt_shutdown`), l'attente de repli sur `poll` relit l'état de son jeton toutes les 20 ms (un jeton levé donne « annulé ») et reprend un délai très long par morceaux. L'annulation (`aio::cancelled`) et la ligne trop longue (`aio::too_long`) sont des `IoError::Other` de code `aio_base() + 1` et `+ 2` (`aio_base()` = « AIO\0 » en ASCII), hors de la plage des `errno` : un vrai `ECANCELED` ou `EMSGSIZE` du système n'est pas pris pour eux.
- Fonctions du réacteur : définies dans `std/mod.c` sous le préfixe `nova_reactor_*` (hors du contrat `codegen::abi`, qui n'est pas modifié) et exposées à `std::aio` par son compagnon `std/aio/mod.c` sous les noms `nova_rt_wait`, `nova_rt_token_*`, `nova_rt_reactor_pending`. `nova_rt_shutdown` attend les tâches puis arrête et joint le réacteur ; il ne bloque pas à cause de lui, mais une tâche garée sans délai ni jeton bloque la sortie du programme (c'est le cas d'un serveur non arrêté : appeler `stop`).
- Erreurs : `Result<_, IoError>`. Délai dépassé : `Err(IoError::TimedOut)` (`aio::is_timeout`) ; attente annulée : `Err(IoError::Other(125))` (`aio::is_cancelled`, `aio::cancelled()`) ; ligne trop longue pour `read_line_max` : `Err(IoError::Other(90))` (`aio::is_too_long`) ; connexion refusée : `ConnectionRefused` ; pair qui ferme au milieu d'une ligne : `ConnectionReset`. Les codes `EAGAIN` ne remontent jamais (l'opération attend).
- `std::aio`, minuteries : `pause(ms)` (fonction, suspend la tâche), `async fn sleep(ms)` (à `await`er), `pause_with(ms, jeton) -> bool` / `sleep_with` (`false` si annulée), `CancelToken { new, fire, reset, is_fired }` (libéré à sa destruction) ; les fonctions `token_new/token_free/token_fire/token_reset/token_fired/token_wait` travaillent sur l'identifiant `i64` du jeton (transférable dans une `async fn`, partageable par plusieurs tâches). Un jeton levé annule toutes les attentes qui le surveillent, présentes et futures, jusqu'à `reset`.
- `std::aio`, écouteur : `AsyncListener::bind(hôte, port)` (non bloquant, file de 1 024 connexions ; `bind_backlog`), `local_addr`, `accept() -> Result<AsyncStream, IoError>`, `accept_within(ms)`, `try_accept() -> Result<Option<AsyncStream>, _>`, `accept_fd()` (rend le descripteur, `AsyncStream::adopt(fd)` en reprend la propriété), `set_token(jeton)`. `detach_fd()` duplique le descripteur d'écoute et `AsyncListener::from_fd(fd)` le reprend : c'est ainsi qu'on confie un écouteur à une racine de tâche (qui ne reçoit que des entiers).
- `std::aio`, flux : `AsyncStream::connect(hôte, port, délai_ms)` / `connect_with(…, jeton)` (connexion sortante non bloquante ; **la résolution de nom est bloquante**, instantanée pour une adresse numérique), `adopt(fd)`, `read(max)` (rend ce qui est disponible, chaîne vide en fin de flux), `read_exact(n)`, `read_line_max(max) -> Result<Option<string>, _>` (`\n` ou `\r\n` retiré ; `None` en fin de flux propre ; fin de flux au milieu d'une ligne : `ConnectionReset` ; plus de `max` octets : `is_too_long`), `write_all(&str)` (contre-pression : la tâche est garée tant que le tampon du noyau est plein), `try_write`, `shutdown_write`, `peer_addr`, `local_addr`, `into_blocking() -> TcpStream`. Délais : `set_timeout(ms)` borne **chaque** attente (inactivité) ; `set_deadline(ms)` fixe une échéance **absolue** (ms à partir de maintenant) pour toutes les attentes suivantes, quel que soit le nombre d'octets reçus entre-temps (c'est la défense contre les clients qui envoient au compte-gouttes) ; `clear_deadline`. `set_token(jeton)` rend annulables toutes les attentes du flux. `release_buffer` rend le tampon de lecture d'une connexion inactive et `wait_data` attend un octet sans l'allouer (10 000 connexions inactives coûtent chacune une pile et un descripteur, pas de tampon).
- `std::aio`, diagnostics : `pending_waits()` (attentes en cours dans le réacteur), `thread_count()` (fils du processus, `/proc/self/task`), `cpu_time_ms()`, `raise_fd_limit()` (monte `RLIMIT_NOFILE` à sa limite dure et la rend). Un registre d'identifiants (`ctx_new/ctx_ptr/ctx_free`) range un bloc mémoire derrière un entier : c'est le moyen de passer un état générique à une racine de tâche sans conversion pointeur↔entier (absente en v0.1).
- `std::aio::http_server::AsyncServer<S>` : même API de construction que `Server<S>` (`new(état)`, `route`, `get`/`post`/`put`/`delete`/`patch`, `before`, `after`, `cors`, `cors_options`, `request_log`, `security_headers`, `content_security_policy`, `rate_limit`, mêmes motifs `:nom` et `*`, 404, 405 + `Allow`, `HEAD` pour un `GET`), plus `max_body` (1 Mio), `max_head` (32 Kio d'en-têtes au total), `max_connections(n)`, `queue_when_full(bool)`, `idle_timeout` (5 000 ms), `header_timeout` (10 000), `body_timeout` (30 000), `write_timeout` (10 000), `requests_per_connection` (1 000). `listen(hôte, port) -> Result<AsyncRunning, IoError>` (`S: Send`, port 0 pour un port libre) rend la main aussitôt ; il n'y a pas de paramètre `threads` : les tâches tournent sur les workers du runtime. Les gestionnaires sont les mêmes pointeurs de fonction **synchrones** `fn(&S, &Request) -> Response` : ils s'exécutent jusqu'au bout sur un worker (un gestionnaire long ou bloquant retarde d'autant les autres connexions ; il peut appeler `aio::pause` et les flux asynchrones, qui garent la tâche sans occuper le worker) ; seules les E/S de la connexion sont asynchrones. L'état `S` est lu par `&S` depuis les deux workers à la fois (`Mutex`, `AtomicI64`, `Channel`…).
- `AsyncRunning` : `port()`, `active()` (connexions ouvertes), `accepted()`, `rejected()` (refus 503), `requests()`, `peak()` (pic de connexions simultanées), `stop() -> i64` (nombre de requêtes servies), `wait() -> i64` (attend un `stop` fait ailleurs, sans occuper de CPU). `stop` lève le jeton d'arrêt que toutes les attentes du serveur surveillent : les connexions inactives se ferment aussitôt, une requête en cours de traitement finit (`Connection: close`), puis les tâches sont attendues et l'état `S` est détruit. Le serveur doit être arrêté avant la fin de `main`. `AsyncRunning` n'a pas de destructeur : un serveur lâché sans `stop` continue de tourner (et retient le programme à sa sortie).
- Garde-fous (mêmes que `Server`, §23.29) : ligne de requête et lignes d'en-tête de 8 192 octets au plus, 100 en-têtes au plus, 32 Kio d'en-têtes au plus (431) ; corps borné par `max_body` en `Content-Length` comme en `chunked` (413), tailles de morceau hexadécimales vérifiées (400) ; `Content-Length` multiple ou contradictoire, négatif ou accompagné de `Transfer-Encoding` : 400 (contre le « request smuggling ») ; deux `Host`, en-tête replié, nom d'en-tête invalide, méthode non majuscule, cible mal formée : 400 ; version autre que 1.0/1.1 : 505 ; valeurs d'en-tête de réponse purgées de CR/LF/NUL (pas de scission de réponse). `Expect: 100-continue` reçoit son `100 Continue`. Keep-alive (1 000 requêtes par connexion), pipeline (les requêtes se suivent dans l'ordre sur la même connexion) et HTTP/1.0 sans keep-alive sont gérés. Après une réponse d'erreur la connexion est fermée « en s'attardant » (fermeture de l'écriture, puis lecture de 64 Kio au plus pendant 500 ms) pour que le client reçoive la réponse au lieu d'un `RST`.
- Clients lents : une connexion silencieuse est fermée après `idle_timeout` (sans réponse) ; une requête dont les en-têtes (`header_timeout`) ou le corps (`body_timeout`) ne sont pas arrivés à l'échéance reçoit `408` — l'échéance est absolue, des octets isolés ne la prolongent pas ; un client qui ne lit pas sa réponse est coupé après `write_timeout`. Aucune de ces attentes n'occupe de fil : un client lent n'en retarde pas un autre.
- Surcharge : `max_connections(n)` borne les connexions simultanées (0 : pas de limite). Au-delà, le serveur répond `503 Service Unavailable` avec `Retry-After: 1` puis ferme (au plus 256 refus en cours de traitement, les suivants sont fermés sans réponse) ; avec `queue_when_full(true)` il cesse au contraire d'accepter tant que la limite est atteinte : les connexions patientent dans la file d'écoute du noyau (`somaxconn`) et sont servies dès qu'une place se libère. Un descripteur épuisé (`EMFILE`) fait attendre 20 ms avant de réessayer, sans boucle active.
- Mesures (machine de développement de 8 cœurs, souvent chargée par d'autres compilations, loopback) : 10 000 connexions inactives simultanées dans un seul processus, **4 fils** au total (principal, deux workers, réacteur) avant, pendant et après, 0 ms de CPU en 2 s d'inactivité, environ 18 Kio résidents par connexion, une requête normale servie en moins d'une milliseconde (machine calme) parmi elles ; `ab -n 50000 -c 64 -k` : de 44 000 à 70 000 requêtes/s, 0 échec ; sans keep-alive (`-c 100`) de 4 000 à 26 000 requêtes/s selon la charge de la machine. Aucune fuite ni erreur mémoire sous AddressSanitizer/LeakSanitizer (`nova build --cc` avec `-fsanitize=address`, `ASAN_OPTIONS=detect_leaks=1`).
- Limites : Linux seulement (`epoll`, `accept4`, `MSG_NOSIGNAL`) ; deux workers seulement (`NOVA_WORKER_COUNT`) : le débit d'un serveur dont les gestionnaires calculent est celui de deux cœurs, et un gestionnaire qui bloque un fil du système en occupe un des deux ; pas d'`async fn` générique ni de référence dans une `async fn` (d'où l'effacement de `S` derrière un `Box<dyn ServerCore>` rangé dans le registre `ctx_*`) ; un descripteur n'a qu'un attendeur à la fois ; résolution de noms bloquante ; pas de TLS, de fichiers statiques (`serve_dir`), d'`upgrade` WebSocket ni de flux SSE sur ce serveur (`std::http::Server` les offre, avec un fil par connexion) ; un `panic` dans un gestionnaire arrête le programme.
- **Emplacement.** Le serveur est sous `std::aio` et non sous `std::http` : `prune_std` ne retire que des modules de premier niveau, et la présence de `std::http::async_server` aurait fait compiler le réacteur, `std::aio` et ses fibres à tout programme qui cite `std::http` (compilation ×3,5 mesurée). Un programme qui cite `std::aio` charge en revanche `std::http` (et ses `-lssl -lcrypto -lz`).


### **23.53 Littéraux sans suffixe : opérande gauche et littéral de structure générique**

- **Opérande gauche.** Un littéral numérique sans suffixe (ou une arithmétique de littéraux) à gauche d'un opérateur binaire prend le type numérique de l'opérande de droite quand rien d'autre ne le fixe : `let e = 48 + d` avec `d: u64`, `0 < n`, `4 * c - 3` avec `c: usize` (avant : « opération arithmétique exige deux opérandes du même type numérique », parce que le littéral valait `i32`). Un type attendu (`let a: u64 = 48 + d`) a toujours priorité, les décalages (`1 << n`) sont exclus, et deux littéraux se calculent ensemble comme avant. `types::FnChecker::binary_ty` ; côté codegen, `partner_expected` faisait déjà de même.
- **Littéral de structure générique.** `let w: Wrap<i64> = Wrap { count: 0, last: 5 }` et `return Wrap { last: 5 }` pour un retour `Wrap<i64>` : le type attendu fixe les arguments de type, comme dans le vérificateur, avant tout type tiré d'un champ (`codegen::infer::struct_literal_args` ; le littéral `5` ne devient plus `i32`, d'où « conversion { i64, i32 } → { i64, i64 } non supportée »).
- **Méthodes sur `&&T` et sur `&str`.** Un receveur de méthode à plusieurs niveaux de référence (`v: &&Vec<i64>`, `v.len()`) charge un pointeur par niveau excédentaire (avant : la méthode lisait l'adresse de la référence comme le vecteur et rendait 0). Une vue `&str` appelle les méthodes de `string` (`method_owner_key(str)` vaut `string`) : elle est rangée dans un emplacement dont l'adresse sert d'`&self` (même disposition `{ptr, len}`).


### **23.54 Emprunts par champ**

- **Règle.** Un emprunt (`&p.a`, `&mut p.a.n`, le receveur `p.c` d'une méthode `&mut self`) porte un *chemin de champs* depuis sa liaison racine : `["a"]`, `["a", "n"]`, `["c"]`. Deux chemins de la même racine ne se gênent que si l'un est un préfixe de l'autre ; le chemin vide (la liaison entière : `&p`, `&mut p`, `p.m()`, `p = …`, un déplacement) recouvre tout. `let x = &mut p.a` puis `let y = &mut p.b` est donc accepté, comme `let r = &mut p.c` suivi de `p.d.ajoute(4)` ou de `somme(&mut p.a, &mut p.b)` ; `&mut p.a` suivi de `&p.a`, de `&p` ou de `p.a.n = 1` reste refusé, avec les mêmes diagnostics qu'avant (« 'p' est déjà emprunté », « emprunt partagé de 'p' pendant un emprunt mutable », « 'p' est mutablement emprunté », « affectation de 'p' pendant qu'il est emprunté »).
- **Ce qui arrête le chemin.** Un indice ou un déréférencement couvre tout ce qui le précède : `p.t[0]` et `p.t[1]` s'empruntent sur `["t"]` et se recouvrent, `(*p).a` vaut la liaison `p` entière. Seules les chaînes de champs sont donc précisées (`p.a.b`, aussi à travers un paramètre `&mut Paire`, où `p.a` est `(*p).a`). Les lectures `p.b.n` sont vérifiées sur leur propre chemin (`ownership::eval_field_chain`) ; l'état de la liaison (déplacé, non initialisé) reste celui de la liaison entière, un déplacement partiel étant refusé.
- **Emprunt mutable à travers une `&mut`.** `&mut p.a` avec `p: &mut Paire` n'exige plus que `p` soit déclaré `mut` (c'est la référence qui donne l'accès, comme pour l'affectation `p.a = …`) ; `&mut p` (la liaison elle-même) et `&mut p.a` avec `p: &Paire` (référence partagée) restent refusés (`root_is_mut_ref`, `is_field_or_index_place`).
- **Limites.** Les champs d'un enum ou d'un tableau ne sont pas distingués (un indice emprunte tout le tableau) ; un emprunt temporaire garde son chemin jusqu'à la fin de l'instruction, sauf ceux des arguments d'un appel à résultat sans référence (§23.55). `ownership.rs` : `Borrow.path`, `paths_overlap`, `place_path` ; miroir `selfhost/ownership.nx` (`Borrow.path` en chaîne, chaque champ suivi d'un point, `place_path`, `paths_overlap`).

### **23.55 Emprunts d'arguments et références réaffectées**

- **Un emprunt d'argument ne dure que l'appel.** `&x` / `&mut x` écrit directement comme argument (`cumule(&mut p)`, `q.somme(&p)`, aussi entre parenthèses) est relâché à la fin de l'appel quand le résultat ne peut contenir aucune référence (type connu par le typage) et que le résumé de l'appel ne range aucun argument (`stored_indices` vide) : `print(cumule(&mut p), p.b.n)`, `f(&mut p) + g(&p)` et `essaie(&mut c, 1) || essaie(&mut c, 2)` sont acceptés. Pendant l'appel les arguments restent tous empruntés (`deux(&mut p, &p)` est refusé), un résultat qui porte une référence (`garde(&mut p) -> &mut Cellule`) garde l'emprunt tant que sa liaison vit, et dans l'analyse non typée rien n'est relâché (`ownership::release_argument_borrows`). C'est la règle que le receveur d'une méthode suivait déjà (`release_receiver_borrow`).
- **Réaffecter une référence pendant que son référent est emprunté.** Un emprunt pris *à travers* une liaison de type `&T`/`&mut T` (`node.suivant(g)` avec `node: &Noeud`, `&p.a` avec `p: &mut Paire`, `&*p`) porte sur le référent, pas sur la liaison (`Borrow.via_ref`). Réaffecter la liaison (`node = next`) ne le contredit donc pas, et l'abandonne : `let r = node.lit(); node = autre; print(*r)` et le curseur `cur = cur.avance()` sont acceptés, comme en Rust. Restent refusés : écrire à travers la référence (`*p = …`, `p.val = …`) pendant l'emprunt du référent, réaffecter une liaison dont la référence elle-même est empruntée (`let r = &cur; cur = b`) et réaffecter une valeur qui n'est pas une référence.
- **Limites.** Seules les liaisons dont le type est une référence sont concernées (`Option<&T>`, `Box<T>` et les champs de type référence gardent l'ancien comportement) ; un argument qui n'est pas un `&`/`&mut` écrit sur place (`let r = &mut p; f(r)`) suit les règles du §23.9. `ownership.rs` : `Borrow.via_ref`, `has_own_borrow`, `release_argument_borrows` ; miroir `selfhost/ownership.nx`.
