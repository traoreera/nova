//! Émission d'une fonction : signature LLVM, prologue (paramètres, slots d'exception, drop flags), blocs.

use super::*;

pub(super) fn emit_function(
    function: &MirFunction,
    program: &Program,
    env: &TypeEnv,
    globals: &mut Vec<String>,
    shared: &mut GenShared,
    out: &mut String,
    instance: Option<&Instance>,
) -> Result<(), CodegenError> {
    let instance_args = instance.map(|i| i.args.as_slice()).unwrap_or(&[]);
    let sig_name = instance.map(|i| i.orig.as_str()).unwrap_or(&function.name);
    let (sig, is_method, llvm_name0) = sig_of(sig_name, program)?;
    // `main` NOVA devient `nova_main` ; un wrapper C `i32 @main`
    // (code de sortie) est émis par generate().
    let llvm_name = if let Some(inst) = instance {
        instance_symbol(&llvm_name0, &inst.args)
    } else if function.name == "main" {
        "nova_main".to_string()
    } else {
        llvm_name0
    };
    // self est le premier paramètre MIR des méthodes mais absent de sig.params
    let has_self = is_method && function.params.first().is_some_and(|p| p == "self");
    let type_name = sig_name.rsplit_once("::").map(|(t, _)| t).unwrap_or("");
    let self_param = has_self.then_some(type_name);
    let param_tys = param_llvm_types(sig, self_param, instance_args, program)?;
    let body_sem = body_return_ty(sig, sig_name, &function.name)?;
    let body_sem = types::instantiate(&body_sem, &sig.type_params, instance_args);
    let ret_ty = ty_llvm(&body_sem, program)?;
    let callable_ret_ty = if sig.is_async {
        LTy::Ptr
    } else {
        ret_ty.clone()
    };
    let needs_exception_out = !sig.is_extern;
    let body_name = body_symbol(sig, &llvm_name);

    let param_sem_tys = param_semantic_types(sig, self_param, instance_args);

    // @extern : import C sans corps — déclaration seule, le symbole
    // est résolu à l'édition de liens (jamais de stub local).
    if sig.is_extern {
        if shared.declared.insert(llvm_name.clone()) {
            emit_extern_declaration(&callable_ret_ty, &llvm_name, &param_tys, out);
        }
        return Ok(());
    }

    // Pour async, cette définition est le corps paresseux ; le symbole
    // public construit ensuite une Future sans exécuter ce corps.
    emit_define_header(
        &ret_ty,
        &body_name,
        &function.params,
        &param_tys,
        needs_exception_out,
        out,
    );

    let mut gen = FnGen {
        program,
        fn_env: env.get(&function.name),
        out: String::new(),
        deferred: Vec::new(),
        deferred_n: 0,
        vars: HashMap::new(),
        sem_vars: HashMap::new(),
        ret_ty: ret_ty.clone(),
        ret_sem: body_sem.clone(),
        expected: None,
        subst_params: sig.type_params.clone(),
        subst_args: instance_args.to_vec(),
        unwind: UnwindContext::default(),
        drop_flags: HashMap::new(),
        exception_out: needs_exception_out.then(|| "%nova_exc_out".to_string()),
        globals: Vec::new(),
        shared,
    };

    let prologue = emit_prologue(function, &param_tys, &param_sem_tys, &mut gen);

    emit_body_blocks(function, &prologue, &mut gen)?;
    // littéraux et tags d'exception de la fonction
    globals.extend(std::mem::take(&mut gen.globals));
    out.push_str(&gen.out);
    let _ = writeln!(out, "}}\n");
    if sig.is_export && !sig.is_async {
        emit_export_wrapper(
            &llvm_name,
            &body_name,
            &function.params,
            &param_tys,
            &ret_ty,
            out,
        );
    }
    if sig.is_async {
        emit_async_future(
            AsyncFnInfo {
                llvm_name: &llvm_name,
                body_name: &body_name,
                param_names: &function.params,
                param_tys: &param_tys,
                param_sem_tys: &param_sem_tys,
                result_sem: &body_sem,
                result_ty: &ret_ty,
            },
            program,
            shared,
            out,
        )?;
    }
    Ok(())
}

/// Type de retour du corps (avant instanciation) : `T` pour une fonction
/// async `-> Future<T>`, après les contrôles propres aux fonctions async.
fn body_return_ty(sig: &FnSig, sig_name: &str, function_name: &str) -> Result<Ty, CodegenError> {
    if sig.is_async && function_name == "main" {
        return Err(CodegenError {
            message: "la fonction d'entrée main ne peut pas être async".into(),
        });
    }
    if sig.is_async && (sig.is_extern || sig.is_export) {
        return Err(CodegenError {
            message: "une fonction async ne peut pas franchir l'ABI C".into(),
        });
    }
    if sig.is_async {
        sig.ret.as_future().cloned().ok_or_else(|| CodegenError {
            message: format!(
                "la signature async '{}' ne retourne pas Future<T>",
                sig_name
            ),
        })
    } else {
        Ok(sig.ret.clone())
    }
}

/// Symbole de la définition du corps : distinct du symbole public pour
/// les fonctions async (future) et exportées (wrapper C).
fn body_symbol(sig: &FnSig, llvm_name: &str) -> String {
    if sig.is_async {
        format!("nova_async_body_{}", symbol_stem(llvm_name))
    } else if sig.is_export {
        format!("nova_body_{}", sanitize(llvm_name))
    } else {
        llvm_name.to_string()
    }
}

/// Émet les blocs MIR (prologue injecté dans `bb0`) puis les blocs
/// différés (chaînes de comparaisons match/except).
fn emit_body_blocks(
    function: &MirFunction,
    prologue: &[String],
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    for (i, block) in function.blocks.iter().enumerate() {
        let _ = writeln!(gen.out, "bb{}:", i);
        if i == 0 {
            for line in prologue {
                gen.out.push_str(line);
            }
        }
        emit_block(block, gen)?;
    }
    for d in std::mem::take(&mut gen.deferred) {
        gen.out.push_str(&d);
    }
    Ok(())
}

/// Types LLVM des paramètres ; `self_param` = nom du type quand la
/// méthode reçoit `self` (`&self`/`&mut self` → pointeur, `self` → valeur ADT
/// de l'impl instancié : `Box<T>` → `Box<i64>`).
fn param_llvm_types(
    sig: &FnSig,
    self_param: Option<&str>,
    instance_args: &[Ty],
    program: &Program,
) -> Result<Vec<LTy>, CodegenError> {
    let mut param_tys: Vec<LTy> = Vec::new();
    if let Some(type_name) = self_param {
        let self_lt = if sig.self_ref.is_some() {
            LTy::Ptr
        } else {
            ty_llvm(&self_sem_ty(sig, type_name, instance_args), program)?
        };
        param_tys.push(self_lt);
    }
    for p in &sig.params {
        let cty = types::instantiate(p, &sig.type_params, instance_args);
        param_tys.push(ty_llvm(&cty, program)?);
    }
    Ok(param_tys)
}

/// Types sémantiques des paramètres (le `self` par référence devient `&Self`).
fn param_semantic_types(sig: &FnSig, self_param: Option<&str>, instance_args: &[Ty]) -> Vec<Ty> {
    let mut param_sem_tys = Vec::new();
    if let Some(type_name) = self_param {
        let self_sem = self_sem_ty(sig, type_name, instance_args);
        let self_sem = match sig.self_ref {
            Some(mutable) => Ty::Ref {
                mutable,
                inner: Box::new(self_sem),
            },
            None => self_sem,
        };
        param_sem_tys.push(self_sem);
    }
    param_sem_tys.extend(
        sig.params
            .iter()
            .map(|p| types::instantiate(p, &sig.type_params, instance_args)),
    );
    param_sem_tys
}

/// `declare` d'une fonction `@extern` (import C sans corps).
fn emit_extern_declaration(ret_ty: &LTy, llvm_name: &str, param_tys: &[LTy], out: &mut String) {
    let _ = write!(out, "declare {} @{}(", ret_ty.llvm(), llvm_name);
    for (i, ty) in param_tys.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        let _ = write!(out, "{}", ty.llvm());
    }
    out.push_str(")\n\n");
}

/// En-tête `define … @corps(params…, ptr %nova_exc_out) {`.
fn emit_define_header(
    ret_ty: &LTy,
    body_name: &str,
    params: &[String],
    param_tys: &[LTy],
    needs_exception_out: bool,
    out: &mut String,
) {
    let _ = write!(out, "define {} @{}(", ret_ty.llvm(), body_name);
    let mut first = true;
    for (i, pname) in params.iter().enumerate() {
        let ty = param_tys.get(i).cloned().unwrap_or(LTy::Int {
            bits: 64,
            signed: true,
        });
        if !first {
            out.push_str(", ");
        }
        first = false;
        let _ = write!(out, "{} %{}", ty.llvm(), sanitize(pname));
    }
    if needs_exception_out {
        if !first {
            out.push_str(", ");
        }
        out.push_str("ptr %nova_exc_out");
    }
    let _ = writeln!(out, ") {{");
}

/// Prologue de `bb0` : alloca des paramètres, des paires d'exception et
/// des drop flags (enregistrés dans `gen`), dans cet ordre.
fn emit_prologue(
    function: &MirFunction,
    param_tys: &[LTy],
    param_sem_tys: &[Ty],
    gen: &mut FnGen,
) -> Vec<String> {
    // paramètres → alloca, prologue injecté dans bb0
    let mut prologue: Vec<String> = function
        .params
        .iter()
        .enumerate()
        .map(|(i, pname)| {
            let ty = param_tys.get(i).cloned().unwrap_or(LTy::Int {
                bits: 64,
                signed: true,
            });
            let alignment = param_sem_tys
                .get(i)
                .and_then(|semantic_ty| explicit_alignment(semantic_ty, gen.program))
                .map(|value| format!(", align {value}"))
                .unwrap_or_default();
            let alloca = gen.fresh_var(pname);
            gen.vars.insert(pname.clone(), (alloca.clone(), ty.clone()));
            format!(
                "  {} = alloca {}{}\n  store {} %{}, {} {}\n",
                alloca,
                ty.llvm(),
                alignment,
                ty.llvm(),
                sanitize(pname),
                ptr_ty(&ty),
                alloca
            )
        })
        .collect();

    // pré-allocation des paires d'exception dans bb0 : le bloc dispatch
    // SwitchType et les sites de raise sont dans des blocs qui ne se
    // dominent pas mutuellement — l'alloca doit être dans l'entrée.
    let mut exc_names: Vec<String> = Vec::new();
    for b in &function.blocks {
        for st in &b.statements {
            if let MirStatement::LetExc { name, .. } = st {
                if !exc_names.contains(name) {
                    exc_names.push(name.clone());
                }
            }
        }
        if let Terminator::SwitchType { subject, .. } = &b.terminator {
            if !exc_names.contains(subject) {
                exc_names.push(subject.clone());
            }
        }
    }
    for name in exc_names {
        let alloca = gen.fresh_var(&name);
        prologue.push(format!("  {} = alloca {}\n", alloca, LTy::ExcPair.llvm()));
        gen.vars.insert(name, (alloca, LTy::ExcPair));
    }

    // drop flags : vrai pour un paramètre (possédé dès l'entrée), faux
    // sinon jusqu'à l'initialisation de la liaison
    for name in &function.drop_flags {
        let alloca = gen.fresh_var(&format!("dflag_{name}"));
        let initial = function.params.contains(name);
        prologue.push(format!(
            "  {alloca} = alloca i1\n  store i1 {initial}, ptr {alloca}\n"
        ));
        gen.drop_flags.insert(name.clone(), alloca);
    }
    prologue
}

pub(super) fn explicit_alignment(ty: &Ty, program: &Program) -> Option<u64> {
    match ty {
        Ty::Adt { name, .. } => program.structs.get(name).and_then(|info| info.align),
        _ => None,
    }
}
