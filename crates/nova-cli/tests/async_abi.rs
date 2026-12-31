//! Le code généré et `std/mod.c` partagent un contrat ABI
//! (`nova_frontend::codegen::abi`) : fonctions `nova_rt_*`, en-tête
//! `{poll, drop}` des futures et signatures des callbacks. Ce test relit la
//! source C et échoue dès qu'un des deux côtés change sans l'autre.

use nova_frontend::codegen::abi;

const ASYNC_C: &str = include_str!("../../../std/mod.c");

/// Type C → type LLVM tel que le codegen le déclare.
fn llvm_of(c: &str) -> String {
    let c = c.trim();
    if c == "void" {
        "void".into()
    } else if c == "bool" {
        "i1".into()
    } else if c == "int32_t" {
        "i32".into()
    } else if c == "int64_t" {
        "i64".into()
    } else if c == "double" {
        "double".into()
    } else if c.contains('*') {
        // pointeurs de données comme pointeurs de fonction : `ptr` opaque
        "ptr".into()
    } else {
        panic!("type C non prévu par le contrat : {c}")
    }
}

/// Découpe une liste de paramètres C au premier niveau de parenthèses.
fn split_params(params: &str) -> Vec<String> {
    let params = params.trim();
    if params.is_empty() || params == "void" {
        return Vec::new();
    }
    let (mut out, mut depth, mut cur) = (Vec::new(), 0, String::new());
    for ch in params.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(ch);
    }
    out.push(cur);
    out
}

/// Type d'un paramètre C nommé (`void *handle`, `void (*entry)(void *)`).
fn param_type(param: &str) -> String {
    let param = param.trim();
    if param.contains("(*") {
        return "ptr".into();
    }
    let name_start = param
        .rfind(|c: char| !(c.is_alphanumeric() || c == '_'))
        .map(|i| i + 1)
        .unwrap_or(0);
    llvm_of(&param[..name_start])
}

/// Signature LLVM `(retour, paramètres)` de la fonction C non statique `name`.
fn c_signature(name: &str) -> (String, Vec<String>) {
    c_signature_in(ASYNC_C, "std/mod.c", name)
}

/// Comme `c_signature`, dans la source C `source` (nommée `file`).
fn c_signature_in(source: &str, file: &str, name: &str) -> (String, Vec<String>) {
    let lines: Vec<&str> = source.lines().collect();
    let start = lines
        .iter()
        .position(|l| {
            !l.starts_with("static") && !l.starts_with(' ') && l.contains(&format!(" {name}("))
                || l.contains(&format!("*{name}("))
        })
        .unwrap_or_else(|| panic!("{name} n'est pas défini dans {file}"));
    // une signature longue continue sur les lignes suivantes jusqu'au `{`
    let mut line = String::new();
    for part in &lines[start..] {
        line.push_str(part.trim_start());
        line.push(' ');
        if part.trim_end().ends_with('{') {
            break;
        }
    }
    let line = line.as_str();
    let open = line.find(&format!("{name}(")).unwrap();
    let ret = &line[..open];
    let after = &line[open + name.len() + 1..];
    let close = after.rfind(')').expect("fin des paramètres");
    let params = split_params(&after[..close])
        .iter()
        .map(|p| param_type(p))
        .collect();
    (llvm_of(ret), params)
}

#[test]
fn fonctions_du_runtime_concordent_avec_async_c() {
    for import in abi::ASYNC_RUNTIME_IMPORTS {
        let (ret, params) = c_signature(import.name);
        assert_eq!(ret, import.ret, "retour de {}", import.name);
        assert_eq!(params, import.params, "paramètres de {}", import.name);
    }
}

/// Noms des fonctions `nova_rt_*` non statiques définies dans `source`.
fn exported_functions(source: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in source.lines() {
        // une définition commence en colonne 0 par son type de retour ; sa
        // signature peut continuer sur les lignes suivantes
        if line.starts_with("static")
            || line.starts_with("extern")
            || line.starts_with(['/', '#', '*', ' ', '}'])
            || line.ends_with(';')
        {
            continue;
        }
        let Some(start) = line.find("nova_rt_") else {
            continue;
        };
        if line[start..].contains('(') {
            names.push(
                line[start..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect(),
            );
        }
    }
    names
}

#[test]
fn toute_fonction_publique_d_async_c_est_dans_le_contrat() {
    for name in exported_functions(ASYNC_C) {
        assert!(
            abi::ASYNC_RUNTIME_IMPORTS.iter().any(|i| i.name == name),
            "{name} est exporté par std/mod.c mais absent de codegen::abi"
        );
    }
}

// ----- unités C compagnons de la std (nova.md §23.20) -----

fn std_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std")
}

/// `(chemin relatif, source)` de chaque `std/**/*.c`.
fn std_companions() -> Vec<(String, String)> {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("lecture de std/") {
            let path = entry.expect("entrée de std/").path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "c") {
                out.push(path);
            }
        }
    }
    let root = std_dir();
    let mut paths = Vec::new();
    walk(&root, &mut paths);
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let name = path.strip_prefix(&root).unwrap().display().to_string();
            (name, std::fs::read_to_string(&path).expect("lecture du C"))
        })
        .collect()
}

/// Type NOVA d'une déclaration `@extern("C")` → type LLVM.
fn llvm_of_nova(ty: &str) -> String {
    match ty.trim() {
        "" => "void".into(),
        "i32" => "i32".into(),
        "i64" => "i64".into(),
        "f64" => "double".into(),
        t if t.starts_with("*mut ") => "ptr".into(),
        t => panic!("type NOVA non prévu par le contrat : {t}"),
    }
}

/// Signatures LLVM des `@extern("C") fn nova_rt_*` d'une source NOVA.
fn nova_externs(source: &str) -> Vec<(String, String, Vec<String>)> {
    let mut out = Vec::new();
    let mut rest = source;
    while let Some(at) = rest.find("\nfn nova_rt_") {
        let decl = &rest[at + 4..];
        let open = decl.find('(').unwrap();
        let name = decl[..open].to_string();
        let close = decl.find(')').unwrap();
        let params = split_params(&decl[open + 1..close])
            .iter()
            .filter(|p| !p.trim().is_empty())
            .map(|p| llvm_of_nova(p.split_once(':').expect("paramètre typé").1))
            .collect();
        let line_end = decl[close..].find('\n').map_or(decl.len(), |i| close + i);
        let ret = decl[close + 1..line_end]
            .trim()
            .strip_prefix("->")
            .unwrap_or("");
        out.push((name, llvm_of_nova(ret), params));
        rest = &decl[close..];
    }
    out
}

/// Chaque fonction d'un compagnon `std/<m>/mod.c` est déclarée, avec la même
/// signature, par le `std/<m>/mod.nx` voisin ; chaque `nova_rt_*` déclaré dans
/// un module de la std est défini par son compagnon (ou, pour les arguments
/// de `std::env`, par le runtime `std/mod.c`).
#[test]
fn compagnons_c_de_la_std_concordent_avec_leur_module() {
    let companions = std_companions();
    assert!(!companions.is_empty(), "aucune unité C compagnon dans std/");
    let mut defined = exported_functions(ASYNC_C);
    for (file, source) in &companions {
        // `std/mod.c` est le runtime lui-même, vérifié contre `codegen::abi`
        if file == "mod.c" {
            continue;
        }
        let nx = file.strip_suffix(".c").unwrap().to_string() + ".nx";
        let module = std::fs::read_to_string(std_dir().join(&nx))
            .unwrap_or_else(|_| panic!("{file} n'a pas de module {nx}"));
        let externs = nova_externs(&module);
        for name in exported_functions(source) {
            let (ret, params) = c_signature_in(source, file, &name);
            let (_, nova_ret, nova_params) = externs
                .iter()
                .find(|(n, _, _)| *n == name)
                .unwrap_or_else(|| panic!("{name} ({file}) n'est pas déclaré dans {nx}"));
            assert_eq!(&ret, nova_ret, "retour de {name} ({file})");
            assert_eq!(&params, nova_params, "paramètres de {name} ({file})");
            assert!(!defined.contains(&name), "{name} est défini deux fois");
            defined.push(name);
        }
        for (name, _, _) in &externs {
            assert!(
                exported_functions(source).contains(name)
                    || exported_functions(ASYNC_C).contains(name),
                "{name} est déclaré dans {nx} mais n'est défini ni par {file} ni par std/mod.c"
            );
        }
    }
    // les modules sans compagnon ne déclarent que des fonctions du runtime `std/mod.c`
    let env = std::fs::read_to_string(std_dir().join("env/mod.nx")).expect("std/env/mod.nx");
    for (name, ret, params) in nova_externs(&env) {
        let (c_ret, c_params) = c_signature(&name);
        assert_eq!((ret, params), (c_ret, c_params), "signature de {name}");
    }
}

/// Champs, dans l'ordre, du `typedef struct { … } name;` du runtime.
fn struct_fields(name: &str) -> Vec<String> {
    let end = ASYNC_C
        .find(&format!("}} {name};"))
        .unwrap_or_else(|| panic!("struct {name} introuvable"));
    let start = ASYNC_C[..end].rfind('{').expect("début de la struct");
    ASYNC_C[start + 1..end]
        .split(';')
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .map(str::to_string)
        .collect()
}

#[test]
fn en_tete_des_futures_concorde_avec_async_c() {
    // toute future (et la future de `spawn`) commence par {poll, drop}
    for name in ["NovaFuture", "NovaJoinFuture"] {
        let fields = struct_fields(name);
        assert_eq!(
            fields.get(abi::FUTURE_POLL_SLOT).map(String::as_str),
            Some("NovaPollFn poll"),
            "{name} : {fields:?}"
        );
        assert_eq!(
            fields.get(abi::FUTURE_DROP_SLOT).map(String::as_str),
            Some("NovaDropFn drop"),
            "{name} : {fields:?}"
        );
    }
}

/// Signature LLVM d'un `typedef R (*name)(…);`.
fn fn_typedef(name: &str) -> (String, Vec<String>) {
    let line = ASYNC_C
        .lines()
        .find(|l| l.starts_with("typedef") && l.contains(&format!("(*{name})")))
        .unwrap_or_else(|| panic!("typedef {name} introuvable"));
    let ret = line["typedef".len()..line.find("(*").unwrap()].trim();
    let rest = &line[line.find(&format!("(*{name})")).unwrap() + name.len() + 3..];
    let params = &rest[rest.find('(').unwrap() + 1..rest.rfind(')').unwrap()];
    (
        llvm_of(ret),
        split_params(params).iter().map(|p| llvm_of(p)).collect(),
    )
}

#[test]
fn signatures_des_callbacks_concordent_avec_async_c() {
    for (name, (want_ret, want_params)) in [
        ("NovaPollFn", abi::FUTURE_POLL_SIG),
        ("NovaDropFn", abi::FUTURE_DROP_SIG),
    ] {
        let (ret, params) = fn_typedef(name);
        assert_eq!(ret, want_ret, "retour de {name}");
        assert_eq!(params, want_params, "paramètres de {name}");
    }
}
