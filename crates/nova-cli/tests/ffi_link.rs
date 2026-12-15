use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn build_links_existing_c_translation_unit_for_extern_import() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_ffi_{nonce}.nx"));
    let c_source = std::env::temp_dir().join(format!("nova_ffi_{nonce}.c"));
    let binary = std::env::temp_dir().join(format!("nova_ffi_{nonce}"));
    fs::write(
        &source,
        r#"
@extern("C")
fn c_double(value: i32) -> i32
fn main() -> i32 {
    let mut result: i32 = 0
    unsafe { result = c_double(21) }
    return result
}
"#,
    )
    .expect("write NOVA source fixture");
    fs::write(&c_source, "int c_double(int value) { return value * 2; }\n")
        .expect("write C source fixture");

    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .arg("--link")
        .arg(&c_source)
        .output()
        .expect("run nova build");
    assert!(
        build.status.success(),
        "NOVA build should link the C translation unit\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );

    let run = Command::new(&binary).output().expect("run linked fixture");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&c_source);
    let _ = fs::remove_file(&binary);
    assert_eq!(run.status.code(), Some(42));
}

#[test]
fn c_translation_unit_calls_nova_exported_function() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_export_{nonce}.nx"));
    let c_source = std::env::temp_dir().join(format!("nova_export_{nonce}.c"));
    let binary = std::env::temp_dir().join(format!("nova_export_{nonce}"));
    fs::write(
        &source,
        r#"
@export("C")
fn nova_double(value: i32) -> i32 {
    return value * 2
}
@extern("C")
fn c_validate() -> i32
fn main() -> i32 {
    let mut result: i32 = 0
    unsafe { result = c_validate() }
    return result
}
"#,
    )
    .expect("write NOVA source fixture");
    fs::write(
        &c_source,
        "extern int nova_double(int value);\nint c_validate(void) { return nova_double(21) == 42 ? 0 : 1; }\n",
    )
    .expect("write C source fixture");

    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .arg("--link")
        .arg(&c_source)
        .output()
        .expect("run nova build");
    assert!(
        build.status.success(),
        "C consumer should link to the NOVA export\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );

    let run = Command::new(&binary).output().expect("run linked fixture");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&c_source);
    let _ = fs::remove_file(&binary);
    assert_eq!(run.status.code(), Some(0));
}

#[test]
fn header_emits_c_declaration_for_exported_function() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_header_{nonce}.nx"));
    let header = std::env::temp_dir().join(format!("nova_header_{nonce}.h"));
    fs::write(
        &source,
        r#"
@export("C")
fn nova_double(value: i32) -> i32 {
    return value * 2
}
"#,
    )
    .expect("write NOVA source fixture");

    let output = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("header")
        .arg(&source)
        .arg("-o")
        .arg(&header)
        .output()
        .expect("run nova header");
    assert!(
        output.status.success(),
        "header generation should succeed\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let generated = fs::read_to_string(&header).expect("read generated header");
    let c_source = header.with_extension("c");
    fs::write(
        &c_source,
        format!(
            "#include \"{}\"\nint main(void) {{ return nova_double(21) == 42 ? 0 : 1; }}\n",
            header.display()
        ),
    )
    .expect("write C header consumer");
    let compile = Command::new("cc")
        .arg("-fsyntax-only")
        .arg(&c_source)
        .output()
        .expect("compile C header consumer");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&header);
    let _ = fs::remove_file(&c_source);
    assert!(
        compile.status.success(),
        "generated header should compile in C\nstderr: {}",
        String::from_utf8_lossy(&compile.stderr)
    );
    assert!(generated.contains("#include <stdint.h>"), "{generated}");
    assert!(
        generated.contains("int32_t nova_double(int32_t value);"),
        "{generated}"
    );
}

#[test]
fn header_emits_aligned_repr_c_struct_and_core_ffi_aliases() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_header_struct_{nonce}.nx"));
    let header = std::env::temp_dir().join(format!("nova_header_struct_{nonce}.h"));
    let c_source = header.with_extension("c");
    fs::write(
        &source,
        r#"
use core::ffi as ffi;

@repr(C)
@align(64)
struct Packet { code: ffi::c_int }

@repr(C)
struct Outer { inner: Inner }

@repr(C)
struct Inner { enabled: bool }

@export("C")
fn packet_code(packet: *const Packet) -> ffi::c_int {
    return 0
}
"#,
    )
    .expect("write NOVA source fixture");

    let output = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("header")
        .arg(&source)
        .arg("-o")
        .arg(&header)
        .output()
        .expect("run nova header");
    assert!(
        output.status.success(),
        "header generation should succeed\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let generated = fs::read_to_string(&header).expect("read generated header");
    fs::write(
        &c_source,
        format!(
            "#include \"{}\"\n_Static_assert(_Alignof(struct Packet) == 64, \"alignment\");\nint main(void) {{ struct Packet p = {{0}}; return packet_code(&p); }}\n",
            header.display()
        ),
    )
    .expect("write C header consumer");
    let compile = Command::new("cc")
        .arg("-std=c11")
        .arg("-fsyntax-only")
        .arg(&c_source)
        .output()
        .expect("compile C header consumer");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&header);
    let _ = fs::remove_file(&c_source);
    assert!(
        compile.status.success(),
        "generated C header should compile and preserve alignment\nstderr: {}\nheader: {generated}",
        String::from_utf8_lossy(&compile.stderr)
    );
    assert!(generated.contains("aligned(64)"), "{generated}");
    assert!(generated.contains("struct Packet"), "{generated}");
    assert!(generated.contains("int32_t packet_code"), "{generated}");
    assert!(
        generated.find("struct Inner {").unwrap() < generated.find("struct Outer {").unwrap(),
        "nested C structures should be emitted in dependency order: {generated}"
    );
}

#[test]
fn export_c_ne_laisse_pas_traverser_une_exception() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_ffi_exception_{nonce}.nx"));
    let c_source = std::env::temp_dir().join(format!("nova_ffi_exception_{nonce}.c"));
    let binary = std::env::temp_dir().join(format!("nova_ffi_exception_{nonce}"));
    fs::write(
        &source,
        r#"
@export("C")
fn nova_fail() -> i32 {
    raise 43i64
    return 0
}

@extern("C")
unsafe fn c_invoke() -> i32

fn main() -> i32 {
    let mut result: i32 = 0
    unsafe { result = c_invoke() }
    return result
}
"#,
    )
    .expect("write NOVA FFI exception fixture");
    fs::write(
        &c_source,
        "extern int nova_fail(void);\nint c_invoke(void) { return nova_fail(); }\n",
    )
    .expect("write C FFI exception fixture");
    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .arg("--link")
        .arg(&c_source)
        .output()
        .expect("run nova build");
    assert!(
        build.status.success(),
        "FFI exception fixture should compile\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&binary)
        .output()
        .expect("run FFI exception fixture");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&c_source);
    let _ = fs::remove_file(&binary);
    assert!(!run.status.success());
    assert!(
        String::from_utf8_lossy(&run.stdout).contains("NOVA exception non rattrapée: i64 (43)"),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn header_emits_c_declaration_for_exported_method() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_method_header_{nonce}.nx"));
    let header = std::env::temp_dir().join(format!("nova_method_header_{nonce}.h"));
    fs::write(
        &source,
        r#"
@repr(C)
struct Point { x: i32 }

impl Point {
    @export("C")
    fn twice(&self) -> i32 {
        return self.x * 2
    }
}
"#,
    )
    .expect("write NOVA method fixture");

    let output = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("header")
        .arg(&source)
        .arg("-o")
        .arg(&header)
        .output()
        .expect("run nova header");
    assert!(
        output.status.success(),
        "method header generation should succeed\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let generated = fs::read_to_string(&header).expect("read generated method header");
    let c_source = header.with_extension("c");
    fs::write(
        &c_source,
        format!(
            "#include \"{}\"\nint main(void) {{ struct Point p = {{ 21 }}; return Point_twice(&p) == 42 ? 0 : 1; }}\n",
            header.display()
        ),
    )
    .expect("write C header consumer");
    let compile = Command::new("cc")
        .arg("-fsyntax-only")
        .arg(&c_source)
        .output()
        .expect("compile C header consumer");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&header);
    let _ = fs::remove_file(&c_source);
    assert!(
        compile.status.success(),
        "generated method header should compile in C\nstderr: {}",
        String::from_utf8_lossy(&compile.stderr)
    );
    assert!(
        generated.contains("int32_t Point_twice(const struct Point * self);"),
        "{generated}"
    );
}

#[test]
fn c_translation_unit_calls_nova_exported_method() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_method_export_{nonce}.nx"));
    let header = std::env::temp_dir().join(format!("nova_method_export_{nonce}.h"));
    let c_source = std::env::temp_dir().join(format!("nova_method_export_{nonce}.c"));
    let binary = std::env::temp_dir().join(format!("nova_method_export_{nonce}"));
    let nova = r#"
@repr(C)
struct Point { x: i32 }

impl Point {
    @export("C")
    fn twice(&self) -> i32 {
        return self.x * 2
    }
}

@extern("C")
fn c_validate() -> i32

fn main() -> i32 {
    let mut result: i32 = 0
    unsafe { result = c_validate() }
    return result
}
"#;
    fs::write(&source, nova).expect("write NOVA method export fixture");

    let header_output = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("header")
        .arg(&source)
        .arg("-o")
        .arg(&header)
        .output()
        .expect("run nova header");
    assert!(header_output.status.success());

    fs::write(
        &c_source,
        format!(
            "#include \"{}\"\nint c_validate(void) {{ struct Point p = {{ 21 }}; return Point_twice(&p) == 42 ? 0 : 1; }}\n",
            header.display()
        ),
    )
    .expect("write C method consumer");

    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .arg("--link")
        .arg(&c_source)
        .output()
        .expect("run nova build");
    assert!(
        build.status.success(),
        "NOVA method export should link\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );

    let run = Command::new(&binary)
        .output()
        .expect("run linked method fixture");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&header);
    let _ = fs::remove_file(&c_source);
    let _ = fs::remove_file(&binary);
    assert_eq!(run.status.code(), Some(0));
}

/// Construit `nova` (avec `--link` sur `c_code` s'il n'est pas vide) puis
/// exécute le binaire : (code de sortie, sortie standard).
fn construire_et_executer(etiquette: &str, nova: &str, c_code: &str) -> (Option<i32>, String) {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("horloge postérieure à l'epoch")
        .as_nanos();
    let dir = std::env::temp_dir();
    let source = dir.join(format!("nova_{etiquette}_{nonce}.nx"));
    let c_source = dir.join(format!("nova_{etiquette}_{nonce}.c"));
    let binary = dir.join(format!("nova_{etiquette}_{nonce}"));
    fs::write(&source, nova).expect("écriture de la source NOVA");
    let mut build = Command::new(env!("CARGO_BIN_EXE_nova"));
    build.arg("build").arg(&source).arg("-o").arg(&binary);
    if !c_code.is_empty() {
        fs::write(&c_source, c_code).expect("écriture de la source C");
        build.arg("--link").arg(&c_source);
    }
    let build = build.output().expect("lancement de nova build");
    assert!(
        build.status.success(),
        "nova build a échoué\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&binary)
        .output()
        .expect("exécution du binaire");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&c_source);
    let _ = fs::remove_file(&binary);
    (
        run.status.code(),
        String::from_utf8_lossy(&run.stdout).into_owned(),
    )
}

#[test]
fn rappel_c_vers_une_fonction_nova_exportee() {
    // le C reçoit `extern fn` et l'appelle ; le NOVA appelle un pointeur
    // de fonction rendu par le C
    let (code, sortie) = construire_et_executer(
        "rappel",
        r#"
@extern("C")
fn c_apply(f: extern fn(i32) -> i32, value: i32) -> i32

@extern("C")
fn c_pick(which: i32) -> extern fn(i32) -> i32

@export("C")
fn nova_triple(value: i32) -> i32 {
    return value * 3
}

fn main() -> i32 {
    let mut via_c: i32 = 0
    let mut via_nova: i32 = 0
    unsafe {
        via_c = c_apply(nova_triple, 14)
        let op = c_pick(1)
        via_nova = op(20)
    }
    print(via_c, via_nova)
    return 0
}
"#,
        "static int c_negate(int v) { return -v; }\n\
         static int c_plus_one(int v) { return v + 1; }\n\
         int c_apply(int (*f)(int), int value) { return f(value) + 1; }\n\
         int (*c_pick(int which))(int) { return which ? c_plus_one : c_negate; }\n",
    );
    assert_eq!(code, Some(0), "{sortie}");
    assert_eq!(sortie, "43 21 \n");
}

#[test]
fn qsort_de_la_libc_trie_avec_un_comparateur_nova() {
    let (code, sortie) = construire_et_executer(
        "qsort",
        r#"
@extern("C")
fn qsort(base: *mut u8, count: u64, size: u64, compare: extern fn(*mut u8, *mut u8) -> i32)

@export("C")
fn compare_i64(a: *mut u8, b: *mut u8) -> i32 {
    let mut x: i64 = 0
    let mut y: i64 = 0
    unsafe {
        x = mem.read<i64>(mem.cast<i64>(a), 0)
        y = mem.read<i64>(mem.cast<i64>(b), 0)
    }
    if x < y {
        return -1
    }
    if x > y {
        return 1
    }
    return 0
}

fn main() -> i32 {
    let n: u64 = 5
    unsafe {
        let raw = mem.alloc(n * 8)
        let p = mem.cast<i64>(raw)
        mem.write(p, 0, 42)
        mem.write(p, 1, -7)
        mem.write(p, 2, 13)
        mem.write(p, 3, 0)
        mem.write(p, 4, 99)
        let compare = compare_i64
        qsort(raw, n, 8, compare)
        print(mem.read<i64>(p, 0), mem.read<i64>(p, 1), mem.read<i64>(p, 2), mem.read<i64>(p, 3), mem.read<i64>(p, 4))
        print(compare(raw, mem.cast<u8>(mem.addr<i64>(p, 4))))
        mem.free(raw)
    }
    return 0
}
"#,
        "",
    );
    assert_eq!(code, Some(0), "{sortie}");
    assert_eq!(sortie, "-7 0 13 42 99 \n-1 \n");
}

#[test]
fn header_declare_un_rappel_c_en_pointeur_de_fonction() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("horloge postérieure à l'epoch")
        .as_nanos();
    let dir = std::env::temp_dir();
    let source = dir.join(format!("nova_header_rappel_{nonce}.nx"));
    let header = dir.join(format!("nova_header_rappel_{nonce}.h"));
    fs::write(
        &source,
        r#"
@repr(C)
struct Handler { on_event: extern fn(i32, extern fn(i32) -> i32) -> i32 }

@export("C")
fn run(handler: *mut Handler, callback: extern fn(u8) -> bool) -> i32 {
    return 0
}

fn main() -> i32 {
    return 0
}
"#,
    )
    .expect("écriture de la source");
    let output = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("header")
        .arg(&source)
        .arg("-o")
        .arg(&header)
        .output()
        .expect("lancement de nova header");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = fs::read_to_string(&header).expect("lecture de l'en-tête");
    assert!(
        text.contains("int32_t (*on_event)(int32_t, int32_t (*)(int32_t));"),
        "{text}"
    );
    assert!(
        text.contains("int32_t run(struct Handler * handler, bool (*callback)(uint8_t));"),
        "{text}"
    );
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&header);
}
