# Plugins dynamiques, blocs C++ et xcoreRuntime — statut

Ce document fait le point sur trois chantiers **explicitement reportés** par la
spécification [`nova.md`](nova.md) §22.9 (« Décisions reportées ») et par le
[`plan.md`](plan.md). Aucun n'est implémenté en v0.1 ; ils doivent être
définis et spécifiés avant toute implémentation.

## 1. Plugins dynamiques

Chargement de bibliothèques externes à l'exécution (plugins). En v0.1, le
seul mécanisme d'interopérabilité est le FFI statique `@extern("C")` /
`@export("C")` (§22.7, §22.9) avec liaison à la compilation via `--link`.

Questions à trancher avant implémentation : format des plugins, découverte des
symboles, gestion des erreurs de chargement, interaction avec le modèle
d'ownership (les plugins ne peuvent pas participate aux garanties §22.8),
portabilité des cibles.

## 2. Blocs C++ dans les sources `.nx`

Ancienne idée de syntaxe embarquant du C++ dans les fichiers NOVA. Le modèle
v0.1 la remplace par la liaison C propre : les unités de traduction C/C++ sont
compilées par leur propre compilateur et liées au programme (§22.7,
« NOVA ne traduit pas le langage C »). Les exceptions C++ ne traversent jamais
une frontière NOVA : elles doivent être converties dans un adaptateur (§1703).

## 3. Intégration à xcoreRuntime

xcoreRuntime est le runtime système d'exploitation visé à terme (au-delà de
l'environnement hôte actuel). En v0.1, le codegen émet du LLVM IR standard et
le runtime async repose sur des fibres implémentées en C (`pthread`), le tout
lié par `cc`. Le passage à xcoreRuntime impliquera de revoir l'allocation, les
fibres, les exceptions et la bibliothèque standard.

## Critère de reprise

Ces chantiers ne seront repris qu'après validation complète de la conformité
v0.1 (corpus, ownership, cibles) — voir `plan.md`, étape 8.
