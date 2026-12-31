//! Runtime LLVM embarqué (traps, exceptions non rattrapées) et enveloppes `main`/`@export`.

use super::*;

/// Runtime minimal : `nova_trap` (diagnostic + abort) et les checks
/// de traps déterministes de la spec 22.5 (division, décalages).
pub(super) fn emit_runtime(out: &mut String) {
    const MSGS: &[(&str, &str)] = &[
        (".nova_msg_divzero", "NOVA trap: division par zéro\n"),
        (".nova_msg_divovf", "NOVA trap: dépassement entier\n"),
        (".nova_msg_shift", "NOVA trap: décalage hors limites\n"),
        (".nova_msg_alloc", "NOVA trap: allocation échouée\n"),
        (
            ".nova_msg_bounds",
            "NOVA trap: index de tableau hors limites\n",
        ),
        (
            ".nova_msg_drop",
            "NOVA trap: exception dans un destructeur\n",
        ),
        (".nova_fmt_msg", "%s"),
        (
            ".nova_fmt_exception",
            "NOVA exception non rattrapée: %s (%lld)\n",
        ),
        (".nova_str_atpanic", "@panic"),
        (".nova_fmt_panic", "NOVA panic\n"),
        (".nova_fmt_panic_msg", "NOVA panic: %s\n"),
    ];
    for (name, text) in MSGS {
        out.push_str(&format!(
            "@{name} = private unnamed_addr constant [{} x i8] c\"{}\\00\"\n",
            text.len() + 1,
            escape_c(text)
        ));
    }
    out.push_str(
        r#"define void @nova_trap(ptr %msg) {
bb0:
  call i32 (ptr, ...) @printf(ptr @.nova_fmt_msg, ptr %msg)
  call i32 @fflush(ptr null)
  call void @abort()
  unreachable
}

define void @nova_rt_unhandled(ptr %tag, i64 %payload) {
bb0:
  %peq = call i32 @strcmp(ptr %tag, ptr @.nova_str_atpanic)
  %isp = icmp eq i32 %peq, 0
  br i1 %isp, label %panic, label %generic
panic:
  %hasmsg = icmp ne i64 %payload, 0
  br i1 %hasmsg, label %pmsg, label %pdef
pmsg:
  %sptr = inttoptr i64 %payload to ptr
  call i32 (ptr, ...) @printf(ptr @.nova_fmt_panic_msg, ptr %sptr)
  call i32 @fflush(ptr null)
  call void @abort()
  unreachable
pdef:
  call i32 (ptr, ...) @printf(ptr @.nova_fmt_panic)
  call i32 @fflush(ptr null)
  call void @abort()
  unreachable
generic:
  call i32 (ptr, ...) @printf(ptr @.nova_fmt_exception, ptr %tag, i64 %payload)
  call i32 @fflush(ptr null)
  call void @abort()
  unreachable
}

define internal void @nova_rt_sdiv(i64 %a, i64 %b, i64 %min) {
bb0:
  %z = icmp eq i64 %b, 0
  br i1 %z, label %t0, label %c1
c1:
  %ismin = icmp eq i64 %a, %min
  %isn1 = icmp eq i64 %b, -1
  %ovf = and i1 %ismin, %isn1
  br i1 %ovf, label %t1, label %ok
ok:
  ret void
t0:
  call void @nova_trap(ptr @.nova_msg_divzero)
  unreachable
t1:
  call void @nova_trap(ptr @.nova_msg_divovf)
  unreachable
}

define internal void @nova_rt_udiv(i64 %a, i64 %b) {
bb0:
  %z = icmp eq i64 %b, 0
  br i1 %z, label %t0, label %ok
ok:
  ret void
t0:
  call void @nova_trap(ptr @.nova_msg_divzero)
  unreachable
}

define internal void @nova_rt_shift(i64 %n, i64 %w) {
bb0:
  %bad = icmp uge i64 %n, %w
  br i1 %bad, label %t0, label %ok
ok:
  ret void
t0:
  call void @nova_trap(ptr @.nova_msg_shift)
  unreachable
}

define internal void @nova_rt_bounds(i64 %i, i64 %n) {
bb0:
  %bad = icmp uge i64 %i, %n
  br i1 %bad, label %t0, label %ok
ok:
  ret void
t0:
  call void @nova_trap(ptr @.nova_msg_bounds)
  unreachable
}

define ptr @nova_rt_alloc(i64 %size) {
bb0:
  %p = call ptr @malloc(i64 %size)
  %z = icmp eq ptr %p, null
  br i1 %z, label %t0, label %ok
ok:
  ret ptr %p
t0:
  call void @nova_trap(ptr @.nova_msg_alloc)
  unreachable
}

define ptr @nova_rt_alloc_aligned(i64 %size, i64 %align) {
bb0:
  ; aligned_alloc exige size multiple de align → arrondi superior
  %r = srem i64 %size, %align
  %nz = icmp ne i64 %r, 0
  %pad = sub i64 %align, %r
  %extra = select i1 %nz, i64 %pad, i64 0
  %rounded = add i64 %size, %extra
  %p = call ptr @aligned_alloc(i64 %align, i64 %rounded)
  %z = icmp eq ptr %p, null
  br i1 %z, label %t0, label %ok
ok:
  ret ptr %p
t0:
  call void @nova_trap(ptr @.nova_msg_alloc)
  unreachable
}

define ptr @nova_rt_realloc(ptr %p, i64 %size) {
bb0:
  %np = call ptr @realloc(ptr %p, i64 %size)
  %z = icmp eq ptr %np, null
  br i1 %z, label %t0, label %ok
ok:
  ret ptr %np
t0:
  call void @nova_trap(ptr @.nova_msg_alloc)
  unreachable
}

; hachage structurel des clés (mem.hash / mem.equal) : mélange 64 bits
; (finalisation de MurmurHash3), combinaison, FNV-1a sur des octets
define internal i64 @nova_rt_mix64(i64 %x) {
bb0:
  %a = lshr i64 %x, 33
  %b = xor i64 %x, %a
  %c = mul i64 %b, -49064778989728563
  %d = lshr i64 %c, 33
  %e = xor i64 %c, %d
  %f = mul i64 %e, -4265267296055464877
  %g = lshr i64 %f, 33
  %h = xor i64 %f, %g
  ret i64 %h
}

define internal i64 @nova_rt_hash_combine(i64 %h, i64 %x) {
bb0:
  %m = call i64 @nova_rt_mix64(i64 %x)
  %t = xor i64 %h, %m
  %u = add i64 %t, -7046029254386353131
  %r = call i64 @nova_rt_mix64(i64 %u)
  ret i64 %r
}

define internal i64 @nova_rt_hash_bytes(ptr %p, i64 %n) {
entry:
  br label %loop
loop:
  %i = phi i64 [ 0, %entry ], [ %i2, %body ]
  %h = phi i64 [ -3750763034362895579, %entry ], [ %h2, %body ]
  %done = icmp uge i64 %i, %n
  br i1 %done, label %exit, label %body
body:
  %addr = getelementptr i8, ptr %p, i64 %i
  %b = load i8, ptr %addr
  %bz = zext i8 %b to i64
  %x = xor i64 %h, %bz
  %h2 = mul i64 %x, 1099511628211
  %i2 = add i64 %i, 1
  br label %loop
exit:
  %r = call i64 @nova_rt_mix64(i64 %h)
  ret i64 %r
}

define internal i1 @nova_rt_eq_bytes(ptr %a, i64 %la, ptr %b, i64 %lb) {
entry:
  %same = icmp eq i64 %la, %lb
  br i1 %same, label %cmp, label %no
cmp:
  %empty = icmp eq i64 %la, 0
  br i1 %empty, label %yes, label %compare
compare:
  %r = call i32 @memcmp(ptr %a, ptr %b, i64 %la)
  %e = icmp eq i32 %r, 0
  ret i1 %e
yes:
  ret i1 true
no:
  ret i1 false
}

"#,
    );
    // destruction d'une future quelconque : appel de son callback `drop`
    // (en-tête partagé avec `std/mod.c`, voir `abi`)
    out.push_str(&format!(
        r#"define internal void @nova_future_drop(ptr %future) {{
entry:
  %isnull = icmp eq ptr %future, null
  br i1 %isnull, label %done, label %drop
drop:
  %drop_slot = getelementptr {{ ptr, ptr }}, ptr %future, i32 0, i32 {}
  %drop_fn = load ptr, ptr %drop_slot
  call void %drop_fn(ptr %future)
  br label %done
done:
  ret void
}}

"#,
        abi::FUTURE_DROP_SLOT
    ));
}

/// `@nova_str_cmp(a, la, b, lb)` : ordre des octets de deux textes
/// (`memcmp` sur la partie commune, puis le plus court d'abord) ; rend -1, 0
/// ou 1 (ou le signe de `memcmp`).
pub(super) fn emit_str_cmp(out: &mut String) {
    out.push_str(
        r#"define internal i32 @nova_str_cmp(ptr %a, i64 %la, ptr %b, i64 %lb) {
entry:
  %short = icmp ult i64 %la, %lb
  %n = select i1 %short, i64 %la, i64 %lb
  %empty = icmp eq i64 %n, 0
  br i1 %empty, label %bylen, label %bytes
bytes:
  %c = call i32 @memcmp(ptr %a, ptr %b, i64 %n)
  %differ = icmp ne i32 %c, 0
  br i1 %differ, label %done, label %bylen
done:
  ret i32 %c
bylen:
  %gt = icmp ugt i64 %la, %lb
  %r1 = select i1 %gt, i32 1, i32 0
  %r = select i1 %short, i32 -1, i32 %r1
  ret i32 %r
}

"#,
    );
}

/// `@nova_print_char(c)` : `print` d'un `char`, encodé en UTF-8 ici plutôt
/// que par `%lc`, qui dépend de la locale (en locale C, un caractère non
/// ASCII faisait échouer tout l'appel à `printf`).
pub(super) fn emit_print_char(out: &mut String) {
    out.push_str(
        r#"define internal void @nova_print_char(i32 %c) {
entry:
  %buf = alloca [5 x i8]
  %p1 = getelementptr inbounds [5 x i8], ptr %buf, i64 0, i64 1
  %p2 = getelementptr inbounds [5 x i8], ptr %buf, i64 0, i64 2
  %p3 = getelementptr inbounds [5 x i8], ptr %buf, i64 0, i64 3
  %p4 = getelementptr inbounds [5 x i8], ptr %buf, i64 0, i64 4
  %c6 = lshr i32 %c, 6
  %c12 = lshr i32 %c, 12
  %c18 = lshr i32 %c, 18
  %k0a = and i32 %c, 63
  %k0 = or i32 %k0a, 128
  %k6a = and i32 %c6, 63
  %k6 = or i32 %k6a, 128
  %k12a = and i32 %c12, 63
  %k12 = or i32 %k12a, 128
  %t0 = trunc i32 %k0 to i8
  %t6 = trunc i32 %k6 to i8
  %t12 = trunc i32 %k12 to i8
  %one = icmp ult i32 %c, 128
  br i1 %one, label %b1, label %m2
b1:
  %u1 = trunc i32 %c to i8
  store i8 %u1, ptr %buf
  store i8 0, ptr %p1
  br label %print
m2:
  %two = icmp ult i32 %c, 2048
  br i1 %two, label %b2, label %m3
b2:
  %h2a = or i32 %c6, 192
  %h2 = trunc i32 %h2a to i8
  store i8 %h2, ptr %buf
  store i8 %t0, ptr %p1
  store i8 0, ptr %p2
  br label %print
m3:
  %three = icmp ult i32 %c, 65536
  br i1 %three, label %b3, label %b4
b3:
  %h3a = or i32 %c12, 224
  %h3 = trunc i32 %h3a to i8
  store i8 %h3, ptr %buf
  store i8 %t6, ptr %p1
  store i8 %t0, ptr %p2
  store i8 0, ptr %p3
  br label %print
b4:
  %h4a = or i32 %c18, 240
  %h4 = trunc i32 %h4a to i8
  store i8 %h4, ptr %buf
  store i8 %t12, ptr %p1
  store i8 %t6, ptr %p2
  store i8 %t0, ptr %p3
  store i8 0, ptr %p4
  br label %print
print:
  call i32 (ptr, ...) @printf(ptr @.nova_fmt_s, ptr %buf)
  ret void
}

"#,
    );
}

/// Wrapper d'entrée C : `i32 @main(argc, argv)` confie les arguments au
/// runtime (`std::env::args`), appelle `@nova_main` et retourne son code de
/// sortie (void → 0).
pub(super) fn emit_main_wrapper(ret: &LTy, out: &mut String) {
    out.push_str("define i32 @main(i32 %argc, ptr %argv) {\nbb0:\n");
    out.push_str("  call void @nova_rt_set_args(i32 %argc, ptr %argv)\n");
    out.push_str(
        "  %main_exc_out = alloca { ptr, i64 }\n  store { ptr, i64 } zeroinitializer, ptr %main_exc_out\n",
    );
    match ret {
        LTy::Void => {
            out.push_str("  call void @nova_main(ptr %main_exc_out)\n");
            emit_boundary_exception_check(out, "main_exc_out", "main");
            out.push_str("main_ok:\n  call void @nova_rt_shutdown()\n  ret i32 0\n}\n\n");
        }
        LTy::Int { bits, signed } => {
            let _ = writeln!(
                out,
                "  %r = call {} @nova_main(ptr %main_exc_out)",
                ret.llvm()
            );
            emit_boundary_exception_check(out, "main_exc_out", "main");
            out.push_str("main_ok:\n  call void @nova_rt_shutdown()\n");
            let cv = if *bits == 32 {
                "%r".to_string()
            } else if *bits < 32 {
                let op = if *signed { "sext" } else { "zext" };
                let _ = writeln!(out, "  %r32 = {} {} %r to i32", op, ret.llvm());
                "%r32".to_string()
            } else {
                let _ = writeln!(out, "  %r32 = trunc {} %r to i32", ret.llvm());
                "%r32".to_string()
            };
            let _ = writeln!(out, "  ret i32 {}", cv);
            out.push_str("}\n\n");
        }
        _ => {
            // type de retour exotique : appel ignoré, code 0
            let _ = writeln!(out, "  call {} @nova_main(ptr %main_exc_out)", ret.llvm());
            emit_boundary_exception_check(out, "main_exc_out", "main");
            out.push_str("main_ok:\n  call void @nova_rt_shutdown()\n  ret i32 0\n}\n\n");
        }
    }
}

pub(super) fn emit_boundary_exception_check(out: &mut String, slot: &str, prefix: &str) {
    let _ = writeln!(
        out,
        "  %{prefix}_exc_pair = load {{ ptr, i64 }}, ptr %{slot}\n  %{prefix}_exc_tag = extractvalue {{ ptr, i64 }} %{prefix}_exc_pair, 0\n  %{prefix}_has_exc = icmp ne ptr %{prefix}_exc_tag, null\n  br i1 %{prefix}_has_exc, label %{prefix}_unhandled, label %{prefix}_ok\n{prefix}_unhandled:\n  %{prefix}_exc_payload = extractvalue {{ ptr, i64 }} %{prefix}_exc_pair, 1\n  call void @nova_rt_unhandled(ptr %{prefix}_exc_tag, i64 %{prefix}_exc_payload)\n  unreachable"
    );
}

pub(super) fn emit_export_wrapper(
    llvm_name: &str,
    body_name: &str,
    param_names: &[String],
    param_tys: &[LTy],
    ret_ty: &LTy,
    out: &mut String,
) {
    let args = param_names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            format!(
                "{} %{}",
                param_tys.get(index).unwrap_or(&LTy::Ptr).llvm(),
                sanitize(name)
            )
        })
        .collect::<Vec<_>>();
    let signature = args.join(", ");
    let body_args = if signature.is_empty() {
        "ptr %export_exc_out".to_string()
    } else {
        format!("{}, ptr %export_exc_out", signature)
    };
    let _ = writeln!(
        out,
        "define {} @{}({}) {{",
        ret_ty.llvm(),
        llvm_name,
        signature
    );
    out.push_str(
        "entry:\n  %export_exc_out = alloca { ptr, i64 }\n  store { ptr, i64 } zeroinitializer, ptr %export_exc_out\n",
    );
    if *ret_ty == LTy::Void {
        let _ = writeln!(out, "  call void @{}({})", body_name, body_args);
    } else {
        let _ = writeln!(
            out,
            "  %export_result = call {} @{}({})",
            ret_ty.llvm(),
            body_name,
            body_args
        );
    }
    emit_boundary_exception_check(out, "export_exc_out", "export");
    if *ret_ty == LTy::Void {
        out.push_str("export_ok:\n  ret void\n}\n\n");
    } else {
        let _ = writeln!(
            out,
            "export_ok:\n  ret {} %export_result\n}}\n",
            ret_ty.llvm()
        );
    }
}

// ------------------------------------------------------------------
// monomorphisation des fonctions génériques
// ------------------------------------------------------------------
