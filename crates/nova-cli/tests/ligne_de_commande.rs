//! `std::cli` (nova.md §23.36) : analyse déclarative des arguments, aide, sous-commandes et entrées extrêmes.

mod support;

const ANALYSE_DES_ARGUMENTS: &str = r####"
// Tests de `std::cli` : formes d'options, erreurs, aide, sous-commandes,
// entrées extrêmes, `parse_env` dans un processus fils.

use std::cli;
use std::cli::CliError;
use std::cli::Command;
use std::cli::Matches;
use std::collections::vec::Vec;
use std::env;
use std::process;
use std::text;
use std::text::StringBuilder;

fn is(failures: &mut i64, got: string, want: &str, name: &str) {
    if got == want {
        check(failures, true, name)
    } else {
        print("  obtenu :", got, "attendu :", want)
        check(failures, false, name)
    }
}

// Arguments séparés par `|` (`""` : aucun argument).
fn argv(line: &str) -> Vec<string> {
    if mem.str_len(line) == 0 {
        return Vec::new()
    }
    return text::split(line, "|")
}

fn base() -> Command {
    let mut cmd = Command::new("prog", "Programme d'essai")
    cmd.flag("v", "verbose", "Plus de détails")
    cmd.flag("q", "quiet", "Moins de détails")
    cmd.flag("x", "", "Drapeau court seul")
    cmd.flag("", "color", "Couleurs")
    cmd.negatable()
    cmd.option("o", "output", "FICHIER", "Fichier de sortie")
    cmd.option("n", "count", "N", "Nombre")
    cmd.int()
    cmd.option("f", "format", "FMT", "Format")
    cmd.one_of("json,text")
    cmd.option("t", "tag", "ETIQUETTE", "Étiquette répétable")
    cmd.option("d", "dir", "DOSSIER", "Dossier")
    cmd.default(".")
    cmd.option("", "level", "NIVEAU", "Niveau")
    cmd.default("info")
    cmd.positional("input", "Fichier d'entrée")
    cmd.required()
    cmd.positional("rest", "Autres fichiers")
    cmd.variadic()
    return cmd
}

// Analyse `line` avec `cmd` ; en cas d'échec inattendu, le signale.
fn must(failures: &mut i64, cmd: &Command, line: &str) -> Matches {
    let args: Vec<string> = argv(line)
    match cmd.parse(&args) {
        Ok(m) => { return m },
        Err(e) => {
            print("  erreur inattendue pour", line, ":", e.message())
            check(failures, false, "analyse reussie")
            return Matches::new("?")
        },
    }
    return Matches::new("?")
}

// Message d'erreur de l'analyse de `line`, ou `OK` si elle réussit.
fn bad(cmd: &Command, line: &str) -> string {
    let args: Vec<string> = argv(line)
    match cmd.parse(&args) {
        Ok(_) => { return String.from("OK") },
        Err(e) => { return e.message() },
    }
    return String.from("?")
}

fn bad_base(line: &str) -> string {
    let cmd = base()
    return bad(&cmd, line)
}

fn joined(parts: &Vec<string>) -> string {
    let mut out = StringBuilder::new()
    let mut i: usize = 0
    while i < parts.len() {
        if i > 0 {
            out.push_byte(124)
        }
        out.push_str(parts.get(i))
        i += 1
    }
    return out.to_string()
}

fn joined_values(m: &Matches, name: &str) -> string {
    let all: Vec<string> = m.values(name)
    return joined(&all)
}

fn joined_pos(m: &Matches) -> string {
    let all: Vec<string> = m.positionals()
    return joined(&all)
}

// 1 si l'analyse échoue par une demande (`--help`, `--version`), 2 par une
// faute, 0 si elle réussit.
fn outcome(cmd: &Command, line: &str) -> i64 {
    let args: Vec<string> = argv(line)
    match cmd.parse(&args) {
        Ok(_) => { return 0 },
        Err(e) => {
            if e.is_request() {
                return 1
            }
            return 2
        },
    }
    return 0
}

fn len_of(value: Option<string>) -> usize {
    match value {
        Some(s) => { return mem.str_len(&s) },
        None => { return 0 },
    }
    return 0
}

fn show(value: Option<string>) -> string {
    match value {
        Some(s) => { return s },
        None => { return String.from("<aucun>") },
    }
    return String.from("?")
}

fn test_forms(failures: &mut i64) {
    let cmd = base()
    let m = must(failures, &cmd, "in")
    is(failures, show(m.value("input")), "in", "positionnel simple")
    check(failures, !m.flag("verbose") && !m.flag("quiet") && !m.flag("x"), "drapeaux absents")
    is(failures, show(m.value("output")), "<aucun>", "option absente")
    is(failures, show(m.value("dir")), ".", "defaut dir")
    is(failures, show(m.value("level")), "info", "defaut level")

    is(failures, show(must(failures, &cmd, "--output|a.txt|in").value("output")), "a.txt", "--opt valeur")
    is(failures, show(must(failures, &cmd, "--output=a.txt|in").value("output")), "a.txt", "--opt=valeur")
    is(failures, show(must(failures, &cmd, "-o|a.txt|in").value("output")), "a.txt", "-o valeur")
    is(failures, show(must(failures, &cmd, "-oa.txt|in").value("output")), "a.txt", "-ovaleur")
    is(failures, show(must(failures, &cmd, "-o=a.txt|in").value("output")), "a.txt", "-o=valeur")
    is(failures, show(must(failures, &cmd, "--output=|in").value("output")), "", "--opt= valeur vide")
    is(failures, show(must(failures, &cmd, "-o=|in").value("output")), "", "-o= valeur vide")
    is(failures, show(must(failures, &cmd, "--output=a=b|in").value("output")), "a=b", "= dans la valeur")
    is(failures, show(must(failures, &cmd, "--output=-x|in").value("output")), "-x", "valeur qui commence par -")
    is(failures, show(must(failures, &cmd, "--output|-|in").value("output")), "-", "valeur -")
    is(failures, show(must(failures, &cmd, "--output|a b|in").value("output")), "a b", "valeur avec espace")
    is(failures, show(must(failures, &cmd, "in|--output|z").value("output")), "z", "option apres le positionnel")

    // drapeaux groupés
    let c = must(failures, &cmd, "-vq|in")
    check(failures, c.flag("verbose") && c.flag("quiet") && !c.flag("x"), "-vq")
    let d = must(failures, &cmd, "-vxq|in")
    check(failures, d.flag("verbose") && d.flag("x") && d.flag("quiet"), "-vxq")
    let e = must(failures, &cmd, "-vo|f|in")
    check(failures, e.flag("verbose"), "-vo f : drapeau")
    is(failures, show(e.value("output")), "f", "-vo f : option en fin de groupe")
    let f = must(failures, &cmd, "-vofile|in")
    is(failures, show(f.value("output")), "file", "-vofile")
    let g = must(failures, &cmd, "-vn5|in")
    check(failures, g.flag("verbose") && g.value_i64("count").unwrap() == 5, "-vn5")
    let h = must(failures, &cmd, "-ovx|in")
    is(failures, show(h.value("output")), "vx", "-ovx : le reste est la valeur")
    check(failures, !h.flag("verbose") && !h.flag("x"), "-ovx : pas de drapeaux")
    // nom court seul : l'identifiant est la lettre
    check(failures, must(failures, &cmd, "-x|in").flag("x"), "drapeau court seul")
    // compte
    let v3 = must(failures, &cmd, "-vvv|in")
    check(failures, v3.count("verbose") == 3 && v3.flag("verbose"), "-vvv compte 3")
    let v4 = must(failures, &cmd, "-v|--verbose|-vv|in")
    check(failures, v4.count("verbose") == 4, "melange -v --verbose -vv compte 4")
    check(failures, must(failures, &cmd, "in").count("verbose") == 0, "compte 0")
}

fn test_repeat_and_defaults(failures: &mut i64) {
    let cmd = base()
    let m = must(failures, &cmd, "-t|a|--tag|b|--tag=c|-td|in")
    is(failures, joined_values(&m, "tag"), "a|b|c|d", "valeurs repetees dans l'ordre")
    is(failures, show(m.value("tag")), "d", "value : la derniere")
    check(failures, m.count("tag") == 4, "count d'une option")
    is(failures, joined_values(&m, "dir"), ".", "values du defaut")
    let o = must(failures, &cmd, "--dir|x|in")
    is(failures, joined_values(&o, "dir"), "x", "valeur remplace le defaut")
    let none = must(failures, &cmd, "in")
    is(failures, joined_values(&none, "tag"), "", "values vide")
    is(failures, m.value_or("nope", "dflt"), "dflt", "value_or")
    is(failures, m.value_or("tag", "dflt"), "d", "value_or present")
    check(failures, m.is_present("tag") && !m.is_present("output"), "is_present")
}

fn test_positionals(failures: &mut i64) {
    let cmd = base()
    let m = must(failures, &cmd, "a|b|c|d")
    is(failures, show(m.value("input")), "a", "input")
    is(failures, joined_values(&m, "rest"), "b|c|d", "rest")
    is(failures, joined_pos(&m), "a|b|c|d", "positionals()")
    // `--` termine les options
    let n = must(failures, &cmd, "a|--|-v|--output|--")
    check(failures, !n.flag("verbose") && n.value("output").is_none(), "apres -- : pas d'options")
    is(failures, joined_pos(&n), "a|-v|--output|--", "apres -- : positionnels")
    let dd = must(failures, &cmd, "--|-a")
    is(failures, joined_pos(&dd), "-a", "-- puis -a")
    // `-` seul et texte vide sont des positionnels
    let dash = must(failures, &cmd, "-|y")
    is(failures, joined_pos(&dash), "-|y", "- seul positionnel")
    let args: Vec<string> = Vec::new()
    let mut one: Vec<string> = Vec::new()
    one.push(String.from(""))
    match cmd.parse(&one) {
        Ok(m2) => { is(failures, show(m2.value("input")), "", "argument vide") },
        Err(_) => { check(failures, false, "argument vide") },
    }
    // options entre les positionnels
    let p = must(failures, &cmd, "a|-v|b|--count|3|c")
    is(failures, joined_pos(&p), "a|b|c", "options melangees aux positionnels")
    check(failures, p.flag("verbose") && p.value_i64("count").unwrap() == 3, "options melangees : valeurs")
    // trop d'arguments sans variadique
    let mut two = Command::new("deux", "")
    two.positional("a", "")
    two.required()
    two.positional("b", "")
    is(failures, bad(&two, "x"), "OK", "b facultatif absent")
    is(failures, bad(&two, "x|y"), "OK", "deux positionnels")
    is(failures, bad(&two, "x|y|z"), "argument inattendu : z", "positionnel en trop")
    is(failures, bad(&two, ""), "argument obligatoire absent : <a>", "a obligatoire absent")
    is(failures, bad(&two, "--|x|y|z"), "argument inattendu : z", "en trop apres --")
    let none = Command::new("rien", "")
    is(failures, bad(&none, ""), "OK", "aucun argument declare : vide")
    is(failures, bad(&none, "x"), "argument inattendu : x", "aucun argument declare : x")
}

fn test_errors(failures: &mut i64) {
    let cmd = base()
    is(failures, bad(&cmd, "--bogus|in"), "option inconnue : --bogus", "option longue inconnue")
    is(failures, bad(&cmd, "--bogus=1|in"), "option inconnue : --bogus", "option longue inconnue avec =")
    is(failures, bad(&cmd, "-z|in"), "option inconnue : -z", "option courte inconnue")
    is(failures, bad(&cmd, "-vz|in"), "option inconnue : -z", "inconnue dans un groupe")
    is(failures, bad(&cmd, "--=x|in"), "option inconnue : --=x", "nom long vide")
    is(failures, bad(&cmd, "-é|in"), "option inconnue : -é", "option courte non ASCII inconnue")
    is(failures, bad(&cmd, "--no-verbose|in"), "option inconnue : --no-verbose", "no- sur un drapeau non negatable")
    is(failures, bad(&cmd, "--Verbose|in"), "option inconnue : --Verbose", "casse exacte")
    is(failures, bad(&cmd, "--verb|in"), "option inconnue : --verb", "pas d'abreviation")
    is(failures, bad(&cmd, "--output"), "l'option --output attend une valeur", "valeur manquante en fin")
    is(failures, bad(&cmd, "in|-o"), "l'option -o attend une valeur", "-o sans valeur")
    is(failures, bad(&cmd, "in|-vo"), "l'option -o attend une valeur", "-vo sans valeur")
    is(failures, bad(&cmd, "in|--output|--verbose"), "l'option --output attend une valeur", "valeur qui ressemble a une option")
    is(failures, bad(&cmd, "in|--output|--"), "l'option --output attend une valeur", "-- n'est pas une valeur")
    is(failures, bad(&cmd, "in|-o|-v"), "l'option -o attend une valeur", "-o -v")
    is(failures, bad(&cmd, "--verbose=1|in"), "l'option --verbose n'accepte pas de valeur", "drapeau avec valeur")
    is(failures, bad(&cmd, "--color=no|in"), "l'option --color n'accepte pas de valeur", "negatable avec valeur")
    is(failures, bad(&cmd, "--no-color=1|in"), "l'option --no-color n'accepte pas de valeur", "no- avec valeur")
    is(failures, bad(&cmd, ""), "argument obligatoire absent : <input>", "positionnel obligatoire absent")
    is(failures, bad(&cmd, "-v"), "argument obligatoire absent : <input>", "obligatoire absent avec options")
    // option obligatoire
    let mut req = Command::new("req", "")
    req.option("k", "key", "CLE", "Clé")
    req.required()
    is(failures, bad(&req, ""), "argument obligatoire absent : --key", "option obligatoire absente")
    is(failures, bad(&req, "--key|v"), "OK", "option obligatoire presente")
    let mut req2 = Command::new("req2", "")
    req2.option("k", "", "CLE", "Clé")
    req2.required()
    is(failures, bad(&req2, ""), "argument obligatoire absent : -k", "option courte obligatoire absente")
    let mut req3 = Command::new("req3", "")
    req3.option("k", "key", "CLE", "Clé")
    req3.required()
    req3.default("def")
    is(failures, bad(&req3, ""), "OK", "obligatoire avec defaut : le defaut suffit")
}

fn test_values(failures: &mut i64) {
    let cmd = base()
    is(failures, bad(&cmd, "in|--count|abc"), "valeur invalide « abc » pour --count (attendu : un entier)", "entier invalide")
    is(failures, bad(&cmd, "in|-n|12x"), "valeur invalide « 12x » pour --count (attendu : un entier)", "entier invalide -n")
    is(failures, bad(&cmd, "in|--count="), "valeur invalide «  » pour --count (attendu : un entier)", "entier vide")
    is(failures, bad(&cmd, "in|--count=99999999999999999999"), "valeur invalide « 99999999999999999999 » pour --count (attendu : un entier)", "entier trop grand")
    is(failures, bad(&cmd, "in|--count=1.5"), "valeur invalide « 1.5 » pour --count (attendu : un entier)", "entier decimal")
    is(failures, bad(&cmd, "in|--count= 5"), "valeur invalide «  5 » pour --count (attendu : un entier)", "entier avec espace")
    check(failures, must(failures, &cmd, "in|--count|-5").value_i64("count").unwrap() == -5, "entier negatif en valeur suivante")
    check(failures, must(failures, &cmd, "in|-n|-5").value_i64("count").unwrap() == -5, "-n -5")
    check(failures, must(failures, &cmd, "in|--count=-7").value_i64("count").unwrap() == -7, "--count=-7")
    check(failures, must(failures, &cmd, "in|--count|+9").value_i64("count").unwrap() == 9, "+9")
    check(failures, must(failures, &cmd, "in|--count|9223372036854775807").value_i64("count").unwrap() == 9223372036854775807, "i64 max")
    check(failures, must(failures, &cmd, "in|--count|0").value_i64("count").unwrap() == 0, "zero")
    check(failures, must(failures, &cmd, "in").value_i64("count").is_none(), "value_i64 absent")
    check(failures, must(failures, &cmd, "in|--output|12").value_i64("output").unwrap() == 12, "value_i64 sur une option libre")
    check(failures, must(failures, &cmd, "in|--output|x").value_i64("output").is_none(), "value_i64 non entier")
    // un entier invalide est signalé sur un positionnel aussi
    let mut pos = Command::new("p", "")
    pos.positional("age", "")
    pos.int()
    is(failures, bad(&pos, "abc"), "valeur invalide « abc » pour <age> (attendu : un entier)", "positionnel entier invalide")
    is(failures, bad(&pos, "42"), "OK", "positionnel entier valide")
    // choix
    is(failures, bad(&cmd, "in|--format|xml"), "valeur invalide « xml » pour --format (attendu : l'une de : json, text)", "choix invalide")
    is(failures, bad(&cmd, "in|-f|JSON"), "valeur invalide « JSON » pour --format (attendu : l'une de : json, text)", "choix sensible a la casse")
    is(failures, bad(&cmd, "in|-f|json"), "OK", "choix valide")
    is(failures, bad(&cmd, "in|-ftext"), "OK", "choix valide colle")
    is(failures, bad(&cmd, "in|--format="), "valeur invalide «  » pour --format (attendu : l'une de : json, text)", "choix vide")
}

fn test_negatable_and_default_flags(failures: &mut i64) {
    let cmd = base()
    check(failures, !must(failures, &cmd, "in").flag("color"), "color absent : faux")
    check(failures, must(failures, &cmd, "--color|in").flag("color"), "--color")
    check(failures, !must(failures, &cmd, "--no-color|in").flag("color"), "--no-color")
    check(failures, !must(failures, &cmd, "--color|--no-color|in").flag("color"), "--color puis --no-color")
    check(failures, must(failures, &cmd, "--no-color|--color|in").flag("color"), "--no-color puis --color")
    check(failures, must(failures, &cmd, "--no-color|--color|in").count("color") == 2, "count color 2")
    // drapeau actif par défaut
    let mut on = Command::new("on", "")
    on.flag("", "cache", "Utilise le cache")
    on.negatable()
    on.default("true")
    check(failures, must(failures, &on, "").flag("cache"), "defaut actif")
    check(failures, !must(failures, &on, "--no-cache").flag("cache"), "defaut actif : --no-cache")
    check(failures, must(failures, &on, "--cache").flag("cache"), "defaut actif : --cache")
    check(failures, must(failures, &on, "").count("cache") == 0, "defaut : count 0")
}

fn test_help_and_version(failures: &mut i64) {
    let cmd = base()
    let h = bad(&cmd, "--help")
    check(failures, text::starts_with(&h, "Programme d'essai\n\nUtilisation : prog [OPTIONS] <input> [rest]...\n"), "--help : en-tete")
    check(failures, text::contains(&h, "  -h, --help"), "--help : ligne -h")
    check(failures, bad(&cmd, "-h") == h, "-h = --help")
    check(failures, bad(&cmd, "-vh") == h, "-vh = --help")
    check(failures, bad(&cmd, "in|--help|--bogus") == h, "--help avant l'erreur")
    check(failures, bad(&cmd, "--bogus|--help") == "option inconnue : --bogus", "l'erreur avant --help")
    check(failures, bad(&cmd, "--help") == cmd.help(), "help() = texte de --help")
    check(failures, bad(&cmd, "-ohelp|in") == "OK", "-ohelp : valeur ordinaire")
    check(failures, bad(&cmd, "--|--help") == "OK", "-- --help : positionnel")
    check(failures, outcome(&cmd, "--help") == 1, "HelpRequested est une demande")
    check(failures, outcome(&cmd, "--bogus") == 2, "UnknownOption n'est pas une demande")
    check(failures, outcome(&cmd, "in") == 0, "succes")

    // colonnes alignées
    let mut small = Command::new("petit", "Un petit programme")
    small.flag("v", "verbose", "Bavard")
    small.option("o", "output", "FICHIER", "Sortie")
    small.default("a.out")
    small.option("", "level", "N", "Niveau")
    small.int()
    small.positional("fichier", "Entrée")
    small.required()
    let expected: &str = "Un petit programme\n\nUtilisation : petit [OPTIONS] <fichier>\n\nArguments :\n  <fichier>               Entrée\n\nOptions :\n  -v, --verbose           Bavard\n  -o, --output <FICHIER>  Sortie [défaut : a.out]\n      --level <N>         Niveau [entier]\n  -h, --help              Affiche cette aide"
    is(failures, small.help(), expected, "aide exacte")
    let usage: string = small.usage()
    is(failures, usage, "Utilisation : petit [OPTIONS] <fichier>", "usage()")

    // -h déclaré par l'utilisateur : plus l'aide
    let mut host = Command::new("h", "")
    host.option("h", "host", "HOTE", "Hôte")
    check(failures, must(failures, &host, "-h|x").value("host").unwrap() == "x", "-h declare : option")
    check(failures, bad(&host, "--help") != "OK", "--help reste l'aide")
    let hh = bad(&host, "--help")
    check(failures, text::contains(&hh, "-h, --host <HOTE>") && text::contains(&hh, "    --help"), "aide avec -h declare")

    // version
    let mut ver = Command::new("prog", "")
    ver.version("1.0")
    is(failures, bad(&ver, "--version"), "prog 1.0", "--version")
    is(failures, bad(&ver, "-V"), "prog 1.0", "-V")
    is(failures, bad_base("--version"), "option inconnue : --version", "pas de version : inconnue")
    is(failures, bad_base("-V|in"), "option inconnue : -V", "pas de version : -V inconnu")
    let ver_help: string = ver.help()
    check(failures, text::contains(&ver_help, "-V, --version"), "version dans l'aide")
}

fn test_subcommands(failures: &mut i64) {
    let mut build = Command::new("build", "Compile")
    build.flag("r", "release", "Optimisé")
    build.option("j", "jobs", "N", "Parallélisme")
    build.int()
    build.positional("cible", "Cible")
    let mut add = Command::new("add", "Ajoute")
    add.positional("nom", "Nom")
    add.required()
    add.positional("url", "URL")
    add.required()
    let mut remote = Command::new("remote", "Dépôts distants")
    remote.subcommand(add)
    remote.require_subcommand()
    let mut app = Command::new("app", "Application")
    app.flag("v", "verbose", "Bavard")
    app.option("c", "config", "FICHIER", "Configuration")
    app.subcommand(build)
    app.subcommand(remote)

    let m = must(failures, &app, "build|-r|--jobs|4|lib")
    is(failures, show(m.subcommand_name()), "build", "nom de sous-commande")
    match m.subcommand() {
        Some(sub) => {
            check(failures, sub.flag("release"), "sous-commande : -r")
            check(failures, sub.value_i64("jobs").unwrap() == 4, "sous-commande : --jobs")
            is(failures, show(sub.value("cible")), "lib", "sous-commande : positionnel")
            is(failures, sub.command_name(), "build", "command_name")
        },
        None => { check(failures, false, "sous-commande presente") },
    }
    check(failures, !m.flag("release"), "-r n'est pas au niveau parent")
    // options du parent avant le nom
    let p = must(failures, &app, "-v|-c|a.toml|build")
    check(failures, p.flag("verbose"), "option du parent avant la sous-commande")
    is(failures, show(p.value("config")), "a.toml", "valeur du parent")
    check(failures, p.subcommand().unwrap().value("cible").is_none(), "sous-commande sans argument")
    // pas de sous-commande
    let q = must(failures, &app, "")
    check(failures, q.subcommand_name().is_none() && q.subcommand().is_none(), "aucune sous-commande")
    // erreurs
    is(failures, bad(&app, "deploy"), "commande inconnue : deploy", "sous-commande inconnue")
    is(failures, bad(&app, "-v|deploy"), "commande inconnue : deploy", "sous-commande inconnue apres une option")
    is(failures, bad(&app, "build|--bogus"), "option inconnue : --bogus", "option inconnue dans la sous-commande")
    is(failures, bad(&app, "build|-v"), "option inconnue : -v", "-v du parent inconnu dans la sous-commande")
    is(failures, bad(&app, "build|--jobs|x"), "valeur invalide « x » pour --jobs (attendu : un entier)", "validation dans la sous-commande")
    is(failures, bad(&app, "build|a|b"), "argument inattendu : b", "positionnel en trop dans la sous-commande")
    // sous-sous-commandes
    let r = must(failures, &app, "remote|add|origine|https://x.y")
    check(failures, r.subcommand_name().unwrap() == "remote", "niveau 1")
    let r1: &Matches = r.subcommand().unwrap()
    check(failures, r1.subcommand_name().unwrap() == "add", "niveau 2")
    let r2: &Matches = r1.subcommand().unwrap()
    is(failures, show(r2.value("nom")), "origine", "niveau 2 : nom")
    is(failures, show(r2.value("url")), "https://x.y", "niveau 2 : url")
    is(failures, bad(&app, "remote"), "une commande est attendue", "sous-commande exigee")
    is(failures, bad(&app, "remote|add|x"), "argument obligatoire absent : <url>", "obligatoire de la sous-sous-commande")
    // aide des sous-commandes
    let top = bad(&app, "--help")
    check(failures, text::contains(&top, "Utilisation : app [OPTIONS] [COMMANDE]"), "aide : usage avec commande")
    check(failures, text::contains(&top, "Commandes :\n  build                   Compile\n  remote                  Dépôts distants"), "aide : liste des commandes")
    let sub_help = bad(&app, "build|--help")
    check(failures, text::starts_with(&sub_help, "Compile\n\nUtilisation : app build [OPTIONS] [cible]"), "aide de la sous-commande")
    let deep = bad(&app, "remote|add|-h")
    check(failures, text::contains(&deep, "Utilisation : app remote add [OPTIONS] <nom> <url>"), "aide de la sous-sous-commande")
    let need = bad(&app, "remote|--help")
    check(failures, text::contains(&need, "Utilisation : app remote [OPTIONS] <COMMANDE>"), "usage avec commande exigee")
    // `--` : le nom de sous-commande reste reconnu
    is(failures, show(must(failures, &app, "--|build").subcommand_name()), "build", "-- puis nom de commande")
}

fn test_extremes(failures: &mut i64) {
    let cmd = base()
    // un très long argument
    let mut big = StringBuilder::new()
    let mut i: i64 = 0
    while i < 100000 {
        big.push_str("0123456789")
        i += 1
    }
    let long: string = big.to_string()
    let mut args: Vec<string> = Vec::new()
    args.push(String.from("--output"))
    args.push(String.from(&long))
    args.push(String.from(&long))
    match cmd.parse(&args) {
        Ok(m) => {
            check(failures, len_of(m.value("output")) == 1000000, "valeur de 1 Mo")
            check(failures, len_of(m.value("input")) == 1000000, "positionnel de 1 Mo")
        },
        Err(_) => { check(failures, false, "arguments de 1 Mo") },
    }
    // 50 000 arguments
    let mut many: Vec<string> = Vec::new()
    let mut k: i64 = 0
    while k < 50000 {
        many.push(String.from("-v"))
        many.push(String.from("--tag=t"))
        many.push(String.from("x"))
        k += 1
    }
    match cmd.parse(&many) {
        Ok(m) => {
            check(failures, m.count("verbose") == 50000, "50000 -v")
            check(failures, m.values("tag").len() == 50000, "50000 --tag")
            check(failures, m.positionals().len() == 50000, "50000 positionnels")
        },
        Err(e) => {
            print(e.message())
            check(failures, false, "50000 arguments")
        },
    }
    // un groupe de 200 000 drapeaux
    let mut group = StringBuilder::new()
    group.push_byte(45)
    let mut j: i64 = 0
    while j < 200000 {
        group.push_byte(118)
        j += 1
    }
    let mut one: Vec<string> = Vec::new()
    one.push(group.to_string())
    one.push(String.from("in"))
    match cmd.parse(&one) {
        Ok(m) => { check(failures, m.count("verbose") == 200000, "groupe de 200000 drapeaux") },
        Err(_) => { check(failures, false, "groupe de 200000 drapeaux") },
    }
    // UTF-8
    let mut uni = Command::new("u", "")
    uni.flag("é", "", "Accent")
    uni.flag("日", "", "Idéogramme")
    uni.option("ü", "", "V", "Tréma")
    uni.option("", "nom", "V", "Nom")
    let c = must(failures, &uni, "-é日|-üvaleur")
    check(failures, c.flag("é") && c.flag("日"), "drapeaux UTF-8")
    is(failures, show(c.value("ü")), "valeur", "option UTF-8")
    is(failures, show(must(failures, &uni, "--nom=日本語").value("nom")), "日本語", "valeur UTF-8")
    is(failures, bad(&uni, "-ï"), "option inconnue : -ï", "inconnue UTF-8")
    // octets d'un caractère tronqué : pas de panique
    let mut trunc = StringBuilder::new()
    trunc.push_byte(45)
    trunc.push_byte(195)
    let mut t: Vec<string> = Vec::new()
    t.push(trunc.to_string())
    match uni.parse(&t) {
        Ok(_) => { check(failures, false, "octet UTF-8 isole refuse") },
        Err(_) => { check(failures, true, "octet UTF-8 isole refuse") },
    }
}

// ----- processus fils : `parse_env` et `parse_env_or_exit` -----

fn child() -> i32 {
    let mut cmd = Command::new("enfant", "Programme enfant")
    cmd.flag("v", "verbose", "Bavard")
    cmd.option("o", "output", "FICHIER", "Sortie")
    cmd.positional("input", "Entrée")
    cmd.required()
    let mode: string = match_mode()
    if mode == "exit" {
        let m = cli::parse_env_or_exit(&cmd)
        print(m.flag("verbose"), m.value_or("output", "-"), m.value_or("input", "-"))
        return 0
    }
    match cli::parse_env(&cmd) {
        Ok(m) => {
            print(m.flag("verbose"), m.value_or("output", "-"), m.value_or("input", "-"))
            return 0
        },
        Err(e) => {
            print("erreur", e.message())
            return 3
        },
    }
    return 4
}

fn match_mode() -> string {
    match env::var("CLI_CHILD") {
        Some(v) => { return v },
        None => { return String.from("") },
    }
    return String.from("")
}

fn run_child(program: &str, mode: &str, line: &str) -> process::Output {
    let mut cmd = process::Command::new(program)
    cmd.env("CLI_CHILD", mode)
    let words: Vec<string> = argv(line)
    let mut i: usize = 0
    while i < words.len() {
        cmd.arg(words.get(i))
        i += 1
    }
    match cmd.output() {
        Ok(out) => { return out },
        Err(_) => { return process::Output { code: -1, stdout: String.from(""), stderr: String.from("") } },
    }
    return process::Output { code: -1, stdout: String.from(""), stderr: String.from("") }
}

fn test_children(failures: &mut i64, program: &str) {
    let a = run_child(program, "env", "-v|--output|x.txt|entree")
    check(failures, a.code == 0, "parse_env : code 0")
    is(failures, text::trim(&a.stdout), "true x.txt entree", "parse_env : sans le nom du programme")
    let b = run_child(program, "env", "")
    check(failures, b.code == 3, "parse_env : erreur code 3")
    is(failures, text::trim(&b.stdout), "erreur argument obligatoire absent : <input>", "parse_env : obligatoire absent")
    let c = run_child(program, "env", "--bogus|x")
    is(failures, text::trim(&c.stdout), "erreur option inconnue : --bogus", "parse_env : inconnue")
    let d = run_child(program, "exit", "-v|in")
    check(failures, d.code == 0, "or_exit : succes")
    is(failures, text::trim(&d.stdout), "true - in", "or_exit : valeurs")
    let e = run_child(program, "exit", "--help")
    check(failures, e.code == 0, "or_exit --help : code 0")
    check(failures, text::starts_with(&e.stdout, "Programme enfant\n\nUtilisation : enfant [OPTIONS] <input>"), "or_exit --help : texte")
    check(failures, text::ends_with(&e.stdout, "Affiche cette aide\n"), "or_exit --help : fin de ligne sans espace")
    check(failures, mem.str_len(&e.stderr) == 0, "or_exit --help : rien sur stderr")
    let f = run_child(program, "exit", "--bogus")
    check(failures, f.code == 2, "or_exit erreur : code 2")
    is(failures, String.from(&f.stdout), "", "or_exit erreur : rien sur stdout")
    is(failures, String.from(&f.stderr), "erreur : option inconnue : --bogus\nUtilisation : enfant [OPTIONS] <input>\nEssayer --help pour la liste des options.\n", "or_exit erreur : message et usage sur stderr")
    let g = run_child(program, "exit", "--|-v")
    is(failures, text::trim(&g.stdout), "false - -v", "or_exit : -- puis -v")
}

fn main() -> i32 {
    let args: Vec<string> = env::args()
    if match_mode() != "" {
        return child()
    }
    let mut failures: i64 = 0
    test_forms(&mut failures)
    test_repeat_and_defaults(&mut failures)
    test_positionals(&mut failures)
    test_errors(&mut failures)
    test_values(&mut failures)
    test_negatable_and_default_flags(&mut failures)
    test_help_and_version(&mut failures)
    test_subcommands(&mut failures)
    test_extremes(&mut failures)
    test_children(&mut failures, args.get(0))
    return finish(failures)
}
"####;

#[test]
fn analyse_des_arguments() {
    support::verifier(
        "ligne_de_commande_analyse_des_arguments",
        ANALYSE_DES_ARGUMENTS,
    );
}
