//! Fonctions `async` : future paresseuse, callbacks poll/drop et fibre (disposition partagée avec le runtime `std/mod.c`).

use super::*;

pub(super) struct AsyncFnInfo<'a> {
    pub(super) llvm_name: &'a str,
    pub(super) body_name: &'a str,
    pub(super) param_names: &'a [String],
    pub(super) param_tys: &'a [LTy],
    pub(super) param_sem_tys: &'a [Ty],
    pub(super) result_sem: &'a Ty,
    pub(super) result_ty: &'a LTy,
}

/// Noms et disposition de l'état d'une future async : type LLVM de
/// l'état, symboles des callbacks, index des cases résultat/arguments.
struct FutureLayout {
    state_ty: String,
    poll_name: String,
    drop_name: String,
    entry_name: String,
    args_start: usize,
    result_field: Option<usize>,
    /// case `i1` « résultat présent » (après les arguments) : vraie une fois
    /// le résultat écrit par le corps, remise à faux quand `poll` le prend ;
    /// seul un résultat présent est détruit avec la future
    live_field: Option<usize>,
}

pub(super) fn emit_async_future(
    function: AsyncFnInfo<'_>,
    program: &Program,
    shared: &mut GenShared,
    out: &mut String,
) -> Result<(), CodegenError> {
    let suffix = symbol_stem(function.llvm_name);
    let has_result = *function.result_ty != LTy::Void;
    let layout = FutureLayout {
        state_ty: format!("%nova_future_state_{suffix}"),
        poll_name: format!("nova_async_poll_{suffix}"),
        drop_name: format!("nova_async_drop_{suffix}"),
        entry_name: format!("nova_async_entry_{suffix}"),
        args_start: if has_result { 6 } else { 5 },
        result_field: has_result.then_some(5),
        live_field: has_result.then_some(6 + function.param_tys.len()),
    };
    emit_future_constructor(&function, &layout, out);
    emit_future_poll(&function, &layout, out);
    emit_future_entry(&function, &layout, out);
    emit_future_drop(&function, &layout, program, shared, out)
}

/// Émet le type d'état et la fonction publique qui alloue et initialise
/// la future (callbacks, fibre nulle, arguments recopiés).
fn emit_future_constructor(function: &AsyncFnInfo<'_>, layout: &FutureLayout, out: &mut String) {
    let FutureLayout {
        state_ty,
        poll_name,
        drop_name,
        args_start,
        ..
    } = layout;
    let args_start = *args_start;
    let has_result = layout.result_field.is_some();
    let mut fields = vec![
        "ptr".to_string(),
        "ptr".to_string(),
        "ptr".to_string(),
        "i1".to_string(),
    ];
    fields.push("{ ptr, i64 }".to_string());
    if has_result {
        fields.push(function.result_ty.llvm());
    }
    fields.extend(function.param_tys.iter().map(LTy::llvm));
    if layout.live_field.is_some() {
        fields.push("i1".to_string());
    }
    let _ = writeln!(out, "{} = type {{ {} }}", state_ty, fields.join(", "));

    let _ = write!(out, "define ptr @{}(", function.llvm_name);
    for (index, name) in function.param_names.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        let ty = function.param_tys.get(index).unwrap_or(&LTy::Ptr);
        let _ = write!(out, "{} %{}", ty.llvm(), sanitize(name));
    }
    out.push_str(") {\nbb0:\n");
    let _ = writeln!(
        out,
        "  %future_size_ptr = getelementptr {}, ptr null, i32 1",
        state_ty
    );
    out.push_str("  %future_size = ptrtoint ptr %future_size_ptr to i64\n");
    out.push_str("  %future = call ptr @nova_rt_alloc(i64 %future_size)\n");
    let _ = writeln!(out, "  store {} zeroinitializer, ptr %future", state_ty);
    let _ = writeln!(
        out,
        "  %future_poll_slot = getelementptr {}, ptr %future, i32 0, i32 {}",
        state_ty,
        abi::FUTURE_POLL_SLOT
    );
    let _ = writeln!(out, "  store ptr @{}, ptr %future_poll_slot", poll_name);
    let _ = writeln!(
        out,
        "  %future_drop_slot = getelementptr {}, ptr %future, i32 0, i32 {}",
        state_ty,
        abi::FUTURE_DROP_SLOT
    );
    let _ = writeln!(out, "  store ptr @{}, ptr %future_drop_slot", drop_name);
    let _ = writeln!(
        out,
        "  %future_fiber_slot = getelementptr {}, ptr %future, i32 0, i32 2",
        state_ty
    );
    out.push_str("  store ptr null, ptr %future_fiber_slot\n");
    let _ = writeln!(
        out,
        "  %future_done_slot = getelementptr {}, ptr %future, i32 0, i32 3",
        state_ty
    );
    out.push_str("  store i1 false, ptr %future_done_slot\n");
    let _ = writeln!(
        out,
        "  %future_exception_slot = getelementptr {}, ptr %future, i32 0, i32 4",
        state_ty
    );
    out.push_str("  store { ptr, i64 } zeroinitializer, ptr %future_exception_slot\n");
    for (index, name) in function.param_names.iter().enumerate() {
        let ty = function.param_tys.get(index).unwrap_or(&LTy::Ptr);
        let field = index + args_start;
        let _ = writeln!(
            out,
            "  %future_arg_slot_{index} = getelementptr {}, ptr %future, i32 0, i32 {}",
            state_ty, field
        );
        let _ = writeln!(
            out,
            "  store {} %{}, ptr %future_arg_slot_{index}",
            ty.llvm(),
            sanitize(name)
        );
    }
    out.push_str("  ret ptr %future\n}\n\n");
}

/// Émet le callback de poll : crée ou reprend la fibre, puis recopie
/// l'exception et le résultat éventuels une fois la future terminée.
fn emit_future_poll(function: &AsyncFnInfo<'_>, layout: &FutureLayout, out: &mut String) {
    let FutureLayout {
        state_ty,
        poll_name,
        entry_name,
        result_field,
        ..
    } = layout;

    let _ = writeln!(
        out,
        "define internal i1 @{}(ptr %future, ptr %out, ptr %exc_out) {{",
        poll_name
    );
    out.push_str("bb0:\n");
    out.push_str(&format!(
        "  %poll_done_slot = getelementptr {}, ptr %future, i32 0, i32 3\n  %poll_done = load i1, ptr %poll_done_slot\n  br i1 %poll_done, label %ready, label %start\nstart:\n",
        state_ty
    ));
    let _ = writeln!(
        out,
        "  %poll_fiber_slot = getelementptr {}, ptr %future, i32 0, i32 2",
        state_ty
    );
    out.push_str("  %poll_fiber = load ptr, ptr %poll_fiber_slot\n");
    out.push_str("  %poll_fiber_null = icmp eq ptr %poll_fiber, null\n");
    out.push_str(
        "  br i1 %poll_fiber_null, label %create_fiber, label %resume_existing\ncreate_fiber:\n",
    );
    let _ = writeln!(
        out,
        "  %new_fiber = call ptr @nova_rt_fiber_create(ptr @{}, ptr %future)",
        entry_name
    );
    out.push_str("  store ptr %new_fiber, ptr %poll_fiber_slot\n");
    out.push_str("  call void @nova_rt_fiber_resume(ptr %new_fiber)\n");
    out.push_str("  br label %check_done\nresume_existing:\n");
    out.push_str("  call void @nova_rt_fiber_resume(ptr %poll_fiber)\n");
    out.push_str("  br label %check_done\ncheck_done:\n");
    out.push_str("  %poll_completed = load i1, ptr %poll_done_slot\n");
    out.push_str("  br i1 %poll_completed, label %ready, label %pending\npending:\n");
    out.push_str("  ret i1 false\nready:\n");
    out.push_str(
        "  %poll_exc_out_is_null = icmp eq ptr %exc_out, null\n  br i1 %poll_exc_out_is_null, label %ready_result, label %ready_copy_exception\nready_copy_exception:\n",
    );
    let _ = writeln!(
        out,
        "  %poll_exception_slot = getelementptr {}, ptr %future, i32 0, i32 4",
        state_ty
    );
    out.push_str(
        "  %poll_exception = load { ptr, i64 }, ptr %poll_exception_slot\n  store { ptr, i64 } %poll_exception, ptr %exc_out\n  br label %ready_result\nready_result:\n",
    );
    if let Some(result_field) = result_field {
        out.push_str(
            "  %out_is_null = icmp eq ptr %out, null\n  br i1 %out_is_null, label %ready_unread, label %ready_take\nready_take:\n",
        );
        let _ = writeln!(
            out,
            "  %poll_result_slot = getelementptr {}, ptr %future, i32 0, i32 {}",
            state_ty, result_field
        );
        let _ = writeln!(
            out,
            "  %poll_result = load {}, ptr %poll_result_slot",
            function.result_ty.llvm()
        );
        let _ = writeln!(
            out,
            "  store {} %poll_result, ptr %out",
            function.result_ty.llvm()
        );
        let _ = writeln!(
            out,
            "  store {} zeroinitializer, ptr %poll_result_slot",
            function.result_ty.llvm()
        );
        if let Some(live_field) = layout.live_field {
            let _ = writeln!(
                out,
                "  %poll_live_slot = getelementptr {}, ptr %future, i32 0, i32 {}",
                state_ty, live_field
            );
            out.push_str("  store i1 false, ptr %poll_live_slot\n");
        }
        out.push_str("  ret i1 true\nready_unread:\n  ret i1 true\n}\n\n");
    } else {
        out.push_str("  ret i1 true\n}\n\n");
    }
}

/// Émet le point d'entrée de la fibre : charge les arguments depuis
/// l'état, appelle le corps et marque la future terminée.
fn emit_future_entry(function: &AsyncFnInfo<'_>, layout: &FutureLayout, out: &mut String) {
    let FutureLayout {
        state_ty,
        entry_name,
        args_start,
        result_field,
        ..
    } = layout;
    let args_start = *args_start;

    let _ = writeln!(out, "define internal void @{}(ptr %future) {{", entry_name);
    out.push_str("bb0:\n");
    let mut args = Vec::new();
    for (index, ty) in function.param_tys.iter().enumerate() {
        let field = index + args_start;
        let _ = writeln!(
            out,
            "  %entry_arg_slot_{index} = getelementptr {}, ptr %future, i32 0, i32 {}",
            state_ty, field
        );
        let _ = writeln!(
            out,
            "  %entry_arg_{index} = load {}, ptr %entry_arg_slot_{index}",
            ty.llvm()
        );
        if function
            .param_sem_tys
            .get(index)
            .is_some_and(|sem_ty| !sem_ty.is_copyable())
        {
            let _ = writeln!(
                out,
                "  store {} zeroinitializer, ptr %entry_arg_slot_{index}",
                ty.llvm()
            );
        }
        args.push(format!("{} %entry_arg_{index}", ty.llvm()));
    }
    let _ = writeln!(
        out,
        "  %entry_exception_slot = getelementptr {}, ptr %future, i32 0, i32 4",
        state_ty
    );
    args.push("ptr %entry_exception_slot".to_string());
    if *function.result_ty == LTy::Void {
        let _ = writeln!(
            out,
            "  call void @{}({})",
            function.body_name,
            args.join(", ")
        );
    } else {
        let _ = writeln!(
            out,
            "  %entry_result = call {} @{}({})",
            function.result_ty.llvm(),
            function.body_name,
            args.join(", ")
        );
        let _ = writeln!(
            out,
            "  %entry_result_slot = getelementptr {}, ptr %future, i32 0, i32 {}",
            state_ty,
            result_field.expect("non-void futures have a result slot")
        );
        let _ = writeln!(
            out,
            "  store {} %entry_result, ptr %entry_result_slot",
            function.result_ty.llvm()
        );
        // une exception laisse le résultat absent : la case reste à faux
        if let Some(live_field) = layout.live_field {
            let _ = writeln!(
                out,
                "  %entry_live_slot = getelementptr {}, ptr %future, i32 0, i32 {}",
                state_ty, live_field
            );
            out.push_str("  %entry_exc = load { ptr, i64 }, ptr %entry_exception_slot\n");
            out.push_str("  %entry_exc_tag = extractvalue { ptr, i64 } %entry_exc, 0\n");
            out.push_str("  %entry_ok = icmp eq ptr %entry_exc_tag, null\n");
            out.push_str("  store i1 %entry_ok, ptr %entry_live_slot\n");
        }
    }
    let _ = writeln!(
        out,
        "  %entry_done_slot = getelementptr {}, ptr %future, i32 0, i32 3",
        state_ty
    );
    out.push_str("  store i1 true, ptr %entry_done_slot\n  ret void\n}\n\n");
}

/// Émet le callback de destruction : détruit la fibre, puis les
/// arguments non copiables si le corps n'a jamais démarré (sinon ils lui
/// appartiennent déjà), et le résultat s'il est présent (écrit sans
/// exception et pas encore pris par `poll`), et libère la future.
fn emit_future_drop(
    function: &AsyncFnInfo<'_>,
    layout: &FutureLayout,
    program: &Program,
    shared: &mut GenShared,
    out: &mut String,
) -> Result<(), CodegenError> {
    let FutureLayout {
        state_ty,
        drop_name,
        args_start,
        result_field,
        live_field,
        ..
    } = layout;
    let args_start = *args_start;

    let _ = writeln!(out, "define internal void @{}(ptr %future) {{", drop_name);
    out.push_str("bb0:\n");
    let _ = writeln!(
        out,
        "  %drop_fiber_slot = getelementptr {}, ptr %future, i32 0, i32 2",
        state_ty
    );
    out.push_str("  %drop_fiber = load ptr, ptr %drop_fiber_slot\n");
    out.push_str("  call void @nova_rt_fiber_destroy(ptr %drop_fiber)\n");
    let mut drop_gen = FnGen {
        program,
        fn_env: None,
        out: String::new(),
        deferred: Vec::new(),
        deferred_n: 0,
        vars: HashMap::new(),
        sem_vars: HashMap::new(),
        ret_ty: LTy::Void,
        ret_sem: Ty::Void,
        expected: None,
        subst_params: Vec::new(),
        subst_args: Vec::new(),
        unwind: UnwindContext::default(),
        drop_flags: HashMap::new(),
        exception_out: None,
        globals: Vec::new(),
        shared,
    };
    let owned_args: Vec<usize> = (0..function.param_tys.len())
        .filter(|index| {
            function
                .param_sem_tys
                .get(*index)
                .is_some_and(|sem_ty| !sem_ty.is_copyable())
        })
        .collect();
    if !owned_args.is_empty() {
        drop_gen
            .out
            .push_str("  %drop_unstarted = icmp eq ptr %drop_fiber, null\n");
        drop_gen.out.push_str(
            "  br i1 %drop_unstarted, label %drop_args, label %drop_args_done\ndrop_args:\n",
        );
        for index in owned_args {
            let ty = &function.param_tys[index];
            let field = index + args_start;
            let _ = writeln!(
                drop_gen.out,
                "  %drop_arg_slot_{index} = getelementptr {}, ptr %future, i32 0, i32 {}",
                state_ty, field
            );
            let _ = writeln!(
                drop_gen.out,
                "  %drop_arg_{index} = load {}, ptr %drop_arg_slot_{index}",
                ty.llvm()
            );
            emit_deep_free(
                &function.param_sem_tys[index],
                ty,
                &format!("%drop_arg_{index}"),
                &mut drop_gen,
            )?;
        }
        drop_gen
            .out
            .push_str("  br label %drop_args_done\ndrop_args_done:\n");
    }
    if let (Some(result_field), Some(live_field)) = (result_field, live_field) {
        if !function.result_sem.is_copyable() {
            let _ = writeln!(
                drop_gen.out,
                "  %drop_live_slot = getelementptr {}, ptr %future, i32 0, i32 {}",
                state_ty, live_field
            );
            drop_gen
                .out
                .push_str("  %drop_live = load i1, ptr %drop_live_slot\n");
            drop_gen.out.push_str(
                "  br i1 %drop_live, label %drop_result_live, label %drop_result_done\ndrop_result_live:\n",
            );
            let _ = writeln!(
                drop_gen.out,
                "  %drop_result_slot = getelementptr {}, ptr %future, i32 0, i32 {}",
                state_ty, result_field
            );
            let _ = writeln!(
                drop_gen.out,
                "  %drop_result = load {}, ptr %drop_result_slot",
                function.result_ty.llvm()
            );
            emit_deep_free(
                function.result_sem,
                function.result_ty,
                "%drop_result",
                &mut drop_gen,
            )?;
            drop_gen
                .out
                .push_str("  br label %drop_result_done\ndrop_result_done:\n");
        }
    }
    out.push_str(&drop_gen.out);
    out.push_str("  call void @free(ptr %future)\n  ret void\n}\n\n");
    Ok(())
}
