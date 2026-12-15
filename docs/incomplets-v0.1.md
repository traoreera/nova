# Incomplets NOVA v0.1

État des écarts restants pour la conformité v0.1 (`nova.md` §22, voir aussi `plan.md`). Ce document liste ce qui est incomplet ou conservateur ; il ne couvre pas les éléments explicitement reportés après v0.1 (§22.9 : plugins dynamiques, blocs C++ `.nx`, intégration xcoreRuntime).

## 1. Sûreté mémoire / ownership (§22.6, §22.8)

- Analyse de durées de vie/emprunts **conservative** (lexicale, pas de NLL) : pas une preuve de sûreté mémoire.
- Provenance d'appels inconnue/non résumée, alias/agrégats/indirections suivis insuffisamment.
- Moves partiels, formes génériques/imbriquées et réinitialisations non couverts complètement.
- Emprunts temporaires/méthodes : cas résiduels à durcir selon la spec.
- `panic`/destructeurs : chemins à valider sur tous les cas de propagation.

## 2. Résolution / typage (§22.4–22.7)

- `try_as<T>()` : conversions numériques int↔int, int→float, float→int (jusqu'à 128 bits) et float↔float implémentées et testées, avec sémantique runtime `Ok`/`OutOfRange`/`Inexact`. Reste à valider les cas exotiques éventuels de §22.4.
- Inférence générique et contraintes incomplètes (cas généraux).
- Diagnostics sémantiques manquants pour certaines règles de la spec.

## 3. ABI C / FFI

- Export C des fonctions et des méthodes supporté (`Type_method` côté IR/C, receveur pointeur pour `&self`/`&mut self`, valeur pour `self`).
- Couverture incomplète des types/structs représentables en C dans les en-têtes.
- Contrat `@repr(C)`, `@align`, alias entiers `core.ffi` : layout/validation/tests à compléter.

## 4. Lexer

- Unifié sur `crates/nova-frontend/src/lexer.rs` ; l'ancien crate autonome `compiler/lexer` a été retiré (tokens incompatibles avec les sauts de ligne significatifs).

## 5. HIR / MIR / codegen

- Les appels indirects sont implémentés. Plusieurs autres formes sont encore rejetées tardivement en codegen (`non supporté`) au lieu d'être diagnostiquées avant génération ou implémentées. Exemples déjà couverts avant codegen : `raise` non scalaire, motifs imbriqués dans une variante ; restent notamment certains motifs/accès de champs/conversions.
- Toute construction acceptée par le typechecker doit soit compiler selon §22.5–22.8, soit être refusée avant codegen.

## 6. Cible / liaison

- `--target`/triple propagés (IR/`llc`/`cc`) ; `data_layout` émis automatiquement pour les triples reconnus (x86_64, aarch64/arm64, riscv64, wasm64).
- Pas de sélection automatique de data layout/ABI/largeurs pour les autres cibles 64 bits.
- Contrat 64 bits validé (`usize/isize`, longueurs string, tags enum) ; les cibles 32 bits/inconnues sont refusées.

## 7. Validation v0.1

- Corpus de conformité incomplet : cas positifs/négatifs sémantiques, ownership, FFI, exécution.
- Ajouter tests de régression par limite traitée ; garder `cargo test --workspace`, `cargo fmt --check`, `cargo clippy --workspace --all-targets` verts.

## Déjà en place (référence)

- Pipeline CLI/front-end, modules/imports, génériques monomorphisés de base.
- Async/await/spawn/block_on + runtime fibres.
- Exceptions typées avec propagation et destructeurs ; `panic` distinct.
- FFI C de base : `@extern("C")`, `@export("C")`, `--link`, `header`.
- std de base : `core` (Option/Result/prelude), `math`, collections de base.
