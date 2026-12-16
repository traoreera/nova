use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn builds_and_runs_imports_with_aliases_and_same_named_functions() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let project = std::env::temp_dir().join(format!("nova_modules_{nonce}"));
    fs::create_dir_all(&project).expect("create module project");
    let root = project.join("main.nx");
    let left = project.join("left.nx");
    let right = project.join("right.nx");
    let binary = project.join("program");
    fs::write(
        &root,
        "mod left;\nmod right;\nuse left as left_ops;\nuse right::compute as compute_right;\n\nfn main() -> i32 {\n    return left_ops::compute() + compute_right()\n}\n",
    )
    .expect("write crate root");
    fs::write(&left, "fn compute() -> i32 {\n    return 19\n}\n").expect("write left module");
    fs::write(&right, "fn compute() -> i32 {\n    return 23\n}\n").expect("write right module");

    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&root)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("run nova build");
    assert!(
        build.status.success(),
        "module project should compile\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );

    let run = Command::new(&binary)
        .output()
        .expect("run compiled module project");
    assert_eq!(run.status.code(), Some(42));
    fs::remove_dir_all(&project).expect("remove module project");
}

#[test]
fn loads_nested_module_and_imports_types_and_variants() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let project = std::env::temp_dir().join(format!("nova_nested_modules_{nonce}"));
    let geometry = project.join("geometry");
    fs::create_dir_all(&geometry).expect("create nested module directory");
    let root = project.join("main.nx");
    let child = geometry.join("mod.nx");
    let binary = project.join("program");
    fs::write(
        &root,
        "mod geometry;\nuse geometry::Shape;\nuse geometry::Shape::Circle;\n\nfn main() -> i32 {\n    let shape: Shape = Circle(42)\n    match shape {\n        Shape::Circle(value) => { return value }\n        Shape::Square(_) => { return 1 }\n    }\n}\n",
    )
    .expect("write crate root");
    fs::write(&child, "enum Shape { Circle(i32), Square(i32) }\n").expect("write nested module");

    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&root)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("run nova build");
    assert!(
        build.status.success(),
        "nested module project should compile\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );

    let run = Command::new(&binary)
        .output()
        .expect("run compiled nested module project");
    assert_eq!(run.status.code(), Some(42));
    fs::remove_dir_all(&project).expect("remove nested module project");
}

#[test]
fn reports_missing_declared_module_at_its_source_location() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let project = std::env::temp_dir().join(format!("nova_missing_module_{nonce}"));
    fs::create_dir_all(&project).expect("create missing module project");
    let root = project.join("main.nx");
    fs::write(&root, "mod missing;\nfn main() -> i32 { return 0 }\n").expect("write crate root");

    let check = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("check")
        .arg(&root)
        .output()
        .expect("run nova check");
    assert!(!check.status.success());
    let stderr = String::from_utf8_lossy(&check.stderr);
    assert!(
        stderr.contains("fichier du module 'missing' introuvable"),
        "{stderr}"
    );
    assert!(stderr.contains("main.nx:1:1"), "{stderr}");
    fs::remove_dir_all(&project).expect("remove missing module project");
}

#[test]
fn rejects_ambiguous_module_file_layouts() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let project = std::env::temp_dir().join(format!("nova_ambiguous_module_{nonce}"));
    let child_dir = project.join("child");
    fs::create_dir_all(&child_dir).expect("create ambiguous module project");
    let root = project.join("main.nx");
    fs::write(&root, "mod child;\nfn main() -> i32 {\n    return 0\n}\n")
        .expect("write crate root");
    fs::write(project.join("child.nx"), "fn first() {}\n").expect("write flat module");
    fs::write(child_dir.join("mod.nx"), "fn second() {}\n").expect("write directory module");

    let check = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("check")
        .arg(&root)
        .output()
        .expect("run nova check");
    assert!(!check.status.success());
    let stderr = String::from_utf8_lossy(&check.stderr);
    assert!(stderr.contains("module 'child' est ambigu"), "{stderr}");
    fs::remove_dir_all(&project).expect("remove ambiguous module project");
}

#[test]
fn header_includes_exports_from_child_modules() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let project = std::env::temp_dir().join(format!("nova_module_header_{nonce}"));
    fs::create_dir_all(&project).expect("create module header project");
    let root = project.join("main.nx");
    let child = project.join("api.nx");
    let header = project.join("api.h");
    let c_source = project.join("consumer.c");
    fs::write(&root, "mod api;\n").expect("write crate root");
    fs::write(
        &child,
        "@export(\"C\")\nfn api_value() -> i32 {\n    return 7\n}\n",
    )
    .expect("write exported module");

    let generated = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("header")
        .arg(&root)
        .arg("-o")
        .arg(&header)
        .output()
        .expect("run nova header");
    assert!(
        generated.status.success(),
        "header generation should include child exports\nstderr: {}",
        String::from_utf8_lossy(&generated.stderr)
    );
    let declarations = fs::read_to_string(&header).expect("read generated header");
    assert!(
        declarations.contains("int32_t api_value(void);"),
        "{declarations}"
    );
    fs::write(
        &c_source,
        format!(
            "#include \"{}\"\nint main(void) {{ return api_value(); }}\n",
            header.display()
        ),
    )
    .expect("write C consumer");
    let compile = Command::new("cc")
        .arg("-std=c11")
        .arg("-fsyntax-only")
        .arg(&c_source)
        .output()
        .expect("compile C header consumer");
    assert!(
        compile.status.success(),
        "generated module header should compile\nstderr: {}",
        String::from_utf8_lossy(&compile.stderr)
    );
    fs::remove_dir_all(&project).expect("remove module header project");
}

#[test]
fn imports_and_calls_an_associated_function() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let project = std::env::temp_dir().join(format!("nova_module_method_{nonce}"));
    fs::create_dir_all(&project).expect("create module method project");
    let root = project.join("main.nx");
    let child = project.join("counters.nx");
    let binary = project.join("program");
    fs::write(
        &root,
        "mod counters;\nuse counters::Counter::make;\n\nfn main() -> i32 {\n    return make()\n}\n",
    )
    .expect("write crate root");
    fs::write(
        &child,
        "struct Counter { value: i32 }\nimpl Counter {\n    fn make() -> i32 {\n        return 42\n    }\n}\n",
    )
    .expect("write associated function module");

    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&root)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("run nova build");
    assert!(
        build.status.success(),
        "associated function import should compile\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&binary)
        .output()
        .expect("run associated function program");
    assert_eq!(run.status.code(), Some(42));
    fs::remove_dir_all(&project).expect("remove module method project");
}

#[test]
fn module_a_l_ancienne_extension_nova_est_signale_pour_migration() {
    // les sources portent l'extension .nx ; un `foo.nova` restant n'est plus
    // chargé, mais le diagnostic indique le renommage à faire
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let project = std::env::temp_dir().join(format!("nova_legacy_ext_{nonce}"));
    fs::create_dir_all(&project).expect("create legacy project");
    let root = project.join("main.nx");
    fs::write(&root, "mod util;\nfn main() -> i32 { return 0 }\n").expect("write crate root");
    fs::write(
        project.join("util.nova"),
        "fn f() -> i32 {\n    return 1\n}\n",
    )
    .expect("write legacy module");

    let check = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("check")
        .arg(&root)
        .output()
        .expect("run nova check");
    assert!(!check.status.success());
    let stderr = String::from_utf8_lossy(&check.stderr);
    assert!(stderr.contains("util.nx"), "{stderr}");
    assert!(stderr.contains("util.nova existe"), "{stderr}");
    assert!(stderr.contains("extension .nx"), "{stderr}");
    fs::remove_dir_all(&project).expect("remove legacy project");
}

/// nova.md §23.20 : `foo.nx` (ou `foo/mod.nx`) accompagné de `foo.c` (ou
/// `foo/mod.c`) — racine comprise — fait compiler et lier ce C sans `--link` ;
/// le redonner par `--link` ne le lie qu'une fois.
#[test]
fn unites_c_compagnons_des_modules_liees_automatiquement() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let project = std::env::temp_dir().join(format!("nova_compagnons_{nonce}"));
    let geometry = project.join("geometrie");
    fs::create_dir_all(&geometry).expect("create module directory");
    let root = project.join("main.nx");
    let binary = project.join("program");
    fs::write(
        &root,
        "mod calcul;\nmod geometrie;\n\n@extern(\"C\")\nfn racine_c() -> i32\n\nfn main() -> i32 {\n    let mut total: i32 = 0\n    unsafe { total = racine_c() + calcul::double(10) + geometrie::aire(3) }\n    return total\n}\n",
    )
    .expect("write crate root");
    fs::write(project.join("main.c"), "int racine_c(void) { return 3; }\n").expect("write root C");
    fs::write(
        project.join("calcul.nx"),
        "@extern(\"C\")\nfn calcul_double_c(value: i32) -> i32\n\nfn double(value: i32) -> i32 {\n    let mut out: i32 = 0\n    unsafe { out = calcul_double_c(value) }\n    return out\n}\n",
    )
    .expect("write calcul module");
    fs::write(
        project.join("calcul.c"),
        "#include <stdint.h>\nint32_t calcul_double_c(int32_t value) { return value * 2; }\n",
    )
    .expect("write calcul C");
    fs::write(
        geometry.join("mod.nx"),
        "@extern(\"C\")\nfn geometrie_carre_c(side: i32) -> i32\n\nfn aire(side: i32) -> i32 {\n    let mut out: i32 = 0\n    unsafe { out = geometrie_carre_c(side) }\n    return out\n}\n",
    )
    .expect("write geometrie module");
    fs::write(
        geometry.join("mod.c"),
        "#include <stdint.h>\nint32_t geometrie_carre_c(int32_t side) { return side * side; }\n",
    )
    .expect("write geometrie C");

    for extra in [None, Some(project.join("calcul.c"))] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nova"));
        command.arg("build").arg(&root).arg("-o").arg(&binary);
        if let Some(extra) = &extra {
            command.arg("--link").arg(extra);
        }
        let build = command.output().expect("run nova build");
        assert!(
            build.status.success(),
            "les compagnons C doivent être liés ({extra:?})\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&build.stdout),
            String::from_utf8_lossy(&build.stderr)
        );
        let run = Command::new(&binary).output().expect("run program");
        assert_eq!(run.status.code(), Some(3 + 20 + 9));
    }
    fs::remove_dir_all(&project).expect("remove module project");
}
