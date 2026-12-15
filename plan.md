# Plan pour terminer NOVA v0.1

La priorité est de rendre le compilateur conforme au périmètre v0.1 de
[`nova.md`](nova.md). Les plugins chargés à l'exécution et les blocs C++ dans
`.nx` sont reportés après cette étape ; leur statut est documenté dans
[`DYNAMIC_MODULES_CPP.md`](DYNAMIC_MODULES_CPP.md). « Terminer NOVA » signifie
ici compléter les exigences v0.1, pas implémenter les décisions explicitement
reportées par la spécification en §22.9.

## Architecture actuelle

```text
nova-cli
  └── nova-frontend
      ├── lexer → parser → AST
      ├── résolution des déclarations
      ├── vérification des types
      ├── analyse ownership et destructions
      └── HIR → MIR → LLVM IR
```

Le CLI `check` exécute les phases jusqu'à l'ownership. `build` poursuit jusqu'au
codegen, puis peut invoquer `llvm-as`, `llc` et `cc`. Le lexer actif est
`crates/nova-frontend/src/lexer.rs` ; l'ancien crate autonome `compiler/lexer`
a été retiré (modèle de tokens incompatible : pas de sauts de ligne
significatifs exigés par la grammaire).

## État des chantiers

- **Durées de vie :** l'analyse suit les origines, les paramètres et les
  références statiques à travers alias et agrégats, rejette les sorties de
  portée non prouvables, vérifie les durées de vie de retour et les
  déplacements (y compris `self` par valeur, les paramètres de fonction et les
  moves pendant un emprunt). Les moves partiels — champs, indices, formes
  génériques et imbriquées — sont rejetés ; les moves conditionnels passent
  par une analyse « peut-déplacer » par chemin. Les emprunts restent
  lexicaux (pas de NLL) et les résumés d'appels approximatifs : le compilateur
  ne revendique pas encore les garanties complètes de §22.8.
- **Résolution :** `mod`/`use` multi-fichiers, alias et imports de types et
  variantes sont implémentés et testés.
- **Génériques :** `struct S<T>`, `impl<T>`, `fn f<T>` et les arguments de type
  explicites sont monomorphisés de bout en bout ; les types récursifs par
  valeur sont rejetés. Pas de bornes ni de traits (spec) : `&self` ne peut ni
  lire ni déplacer un champ `T`.
- **Cibles :** `--target <triple>` écrit `target triple` dans l'IR et passe
  `-mtriple` à `llc` ; seules les architectures 64 bits sont acceptées car
  `usize`/`isize`, les longueurs `string`/`&str` et les tags d'enum sont codés
  sur 64 bits. `--cc` sélectionne le compilateur C/linker ; `--target` n'est
  transmis qu'aux compilateurs compatibles clang, gcc utilisant le préfixe de
  l'outilchaîne croisée. Les cibles 32 bits sont rejetées explicitement.
- **Exceptions et FFI :** exceptions synchrones et async propagées avec
  destructions ; `drop(&mut self)` invoqué automatiquement (champs en ordre
  inverse, trap si le destructeur lève) ; FFI `@extern`/`@export`,
  `@repr(C)`/`@align`, alias `core.ffi`, en-têtes et liaison C testés.
- **Lexer :** unifié sur `nova-frontend/src/lexer.rs` ; le crate orphelin a
  été retiré.

## Ordre de réalisation

1. ~~Sûreté §22.6~~ : fait dans la mesure des règles v0.1 ; restent le NLL et
   des résumés d'appels plus fins, non exigés explicitement par la spec mais
   nécessaires à une garantie mémoire complète.
2. ~~Résolution et typage §22.4–22.7~~ : modules, génériques, conversions et
   diagnostics en place.
3. ~~ABI C~~ : `@repr(C)`, `@align`, `core.ffi`, en-têtes et tests de liaison.
4. ~~Unifier le lexer~~ : fait, orphelin retiré.
5. ~~HIR/MIR et codegen~~ : les constructions acceptées compilent ou sont
   refusées avant génération ; le drop utilisateur et les paramètres sont
   désormais gérés.
6. ~~Contrat de cible~~ : `--target`/`--cc` avec validation 64 bits et
   détection clang/gcc.
7. Validation de la conformité v0.1 sur les corpus positifs/négatifs, les
   phases sémantiques, l'exécution et le FFI ; `cargo test --workspace`,
   `cargo fmt --check` et Clippy.
8. Après conformité v0.1 seulement, reprendre les plugins dynamiques, les
   blocs C++ dans `.nx` et l'intégration à xcoreRuntime (§22.9).

## Contrôles

Les tests existants couvrent le corpus syntaxique, les types, l'ownership, le
MIR, le codegen, les diagnostics CLI, l'exécution async, les modules, le FFI
et la génération d'en-têtes exportés. À chaque étape, compléter ces tests par
des cas de régression correspondant à la limite traitée et exécuter
`cargo test --workspace`, `cargo fmt --check` et Clippy.
