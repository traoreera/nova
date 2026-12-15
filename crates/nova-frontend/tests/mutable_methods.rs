use nova_frontend::ownership::analyze;
use nova_frontend::parser::parse;
use nova_frontend::resolve;
use nova_frontend::source::SourceFile;
use nova_frontend::types;

#[test]
fn mutable_method_receiver_and_field_assignment_pass_frontend_checks() {
    let src = "struct S { v: i64 }\nimpl S { fn set(&mut self, x: i64) { self.v = x } }\nfn f() {\n    let mut s = S { v: 1 }\n    s.set(2)\n}\n";
    let file = SourceFile::new("test.nova", src.to_string());
    let output = parse(&file);
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    let (program, mut diags) = resolve::collect(&output.file);
    let (type_diags, env) = types::check_typed(&output.file, &program);
    diags.extend(type_diags);
    let own = analyze(&file, &output.file, Some(&env), Some(&program));
    assert!(diags.is_empty(), "type errors: {diags:?}");
    assert!(
        own.diagnostics.is_empty(),
        "ownership errors: {:?}",
        own.diagnostics
    );
    assert!(program.methods.contains_key(&("S".into(), "set".into())));
    assert!(env.contains_key("f"));
}
