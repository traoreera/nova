//! Le code généré et `runtime/async.c` partagent un contrat ABI
//! (`nova_frontend::codegen::abi`) : fonctions `nova_rt_*`, en-tête
//! `{poll, drop}` des futures et signatures des callbacks. Ce test relit la
//! source C et échoue dès qu'un des deux côtés change sans l'autre.

use nova_frontend::codegen::abi;

const ASYNC_C: &str = include_str!("../runtime/async.c");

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
    let lines: Vec<&str> = ASYNC_C.lines().collect();
    let start = lines
        .iter()
        .position(|l| {
            !l.starts_with("static") && !l.starts_with(' ') && l.contains(&format!(" {name}("))
                || l.contains(&format!("*{name}("))
        })
        .unwrap_or_else(|| panic!("{name} n'est pas défini dans async.c"));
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

#[test]
fn toute_fonction_publique_d_async_c_est_dans_le_contrat() {
    for line in ASYNC_C.lines() {
        if line.starts_with("static") || line.starts_with(' ') || !line.ends_with('{') {
            continue;
        }
        if let Some(start) = line.find("nova_rt_") {
            let name: String = line[start..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            assert!(
                abi::ASYNC_RUNTIME_IMPORTS.iter().any(|i| i.name == name),
                "{name} est exporté par async.c mais absent de codegen::abi"
            );
        }
    }
}

/// Champs, dans l'ordre, du `typedef struct { … } name;` de `async.c`.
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
