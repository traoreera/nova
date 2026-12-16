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
- Ce sont des primitives de hachage et d'authentification seulement : pas de chiffrement ni de gestion de clés, et seul `equal` est conçu contre les canaux auxiliaires temporels.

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
