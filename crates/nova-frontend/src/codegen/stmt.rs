//! Instructions MIR : blocs, `let`, affectation, destructions (drop flags, glue de destruction), terminateurs.

use super::*;

pub(super) fn emit_block(block: &BasicBlock, gen: &mut FnGen) -> Result<(), CodegenError> {
    if !block.alive {
        let _ = writeln!(gen.out, "  unreachable");
        return Ok(());
    }
    for stmt in &block.statements {
        emit_statement(stmt, gen).map_err(|e| match statement_span(stmt) {
            Some(span) => e.at(span),
            None => e,
        })?;
    }
    gen.unwind = block.terminator_unwind.clone();
    emit_terminator(&block.terminator, gen).map_err(|e| match terminator_span(&block.terminator) {
        Some(span) => e.at(span),
        None => e,
    })
}

/// Position d'une instruction MIR pour situer une erreur du codegen : la
/// valeur d'un `let`, la cible et la valeur d'une affectation, l'expression
/// évaluée ; `None` pour les instructions synthétisées (destructions, drop
/// flags, extractions de variantes), situées par leur fonction.
fn statement_span(stmt: &MirStatement) -> Option<Span> {
    match stmt {
        MirStatement::Let { value, .. }
        | MirStatement::LetExc { value, .. }
        | MirStatement::LetReturn { value, .. } => Some(value.span),
        MirStatement::Assign { target, value } => Some(Span {
            start: target.span.start,
            end: value.span.end,
            start_position: target.span.start_position,
            end_position: value.span.end_position,
        }),
        MirStatement::Eval(expr) => Some(expr.span),
        _ => None,
    }
}

/// Position d'un terminateur : condition, valeur retournée ou levée,
/// message de `panic`.
fn terminator_span(term: &Terminator) -> Option<Span> {
    match term {
        Terminator::Branch { condition, .. } => Some(condition.span),
        Terminator::Return { value: Some(value) } | Terminator::Raise { value } => Some(value.span),
        Terminator::Panic { msg: Some(msg) } => Some(msg.span),
        _ => None,
    }
}

fn emit_statement(stmt: &MirStatement, gen: &mut FnGen) -> Result<(), CodegenError> {
    {
        match stmt {
            MirStatement::Let { name, value } => {
                emit_let(name, value, gen)?;
                store_drop_flag(name, true, gen);
            }
            MirStatement::SetDropFlag { name, value } => {
                store_drop_flag(name, *value, gen);
            }
            MirStatement::UnwindContext(context) => {
                gen.unwind = context.clone();
            }
            MirStatement::LetExc { name, value } => {
                emit_let_exc(name, value, gen)?;
            }
            MirStatement::LetReturn { name, value } => {
                emit_let_return(name, value, gen)?;
            }
            MirStatement::Assign { target, value } => {
                emit_assign(target, value, gen)?;
            }
            MirStatement::Eval(expr) => {
                let _ = eval_expr(expr, gen)?;
            }
            MirStatement::LetVariant {
                name,
                subject,
                variant,
                field,
            } => {
                emit_let_variant(name, subject, variant, *field, gen)?;
                store_drop_flag(name, true, gen);
            }
            MirStatement::Drop { name } => {
                emit_drop_local(name, gen)?;
            }
            MirStatement::LetVariantRef {
                name,
                subject,
                variant,
                field,
            } => {
                emit_let_variant_ref(name, subject, variant, *field, gen)?;
            }
            MirStatement::ForgetVariant { subject } => {
                emit_forget_variant(subject, gen)?;
            }
        }
    }
    Ok(())
}

/// Le sujet d'un `match` a remis tous ses champs non copiables à des
/// liaisons : son étiquette devient `-1`, qui ne désigne aucune variante.
/// Sa destruction (`emit_deep_free` aiguille sur l'étiquette) n'exécute alors
/// aucun destructeur sur ses champs désormais à zéro.
pub(super) fn emit_forget_variant(subject: &str, gen: &mut FnGen) -> Result<(), CodegenError> {
    let Some((alloca, lty)) = gen.lookup(subject) else {
        return Err(CodegenError::new(format!(
            "sujet de match '{}' inconnu",
            subject
        )));
    };
    let tag_ptr = gen.fresh_var("forgettag");
    let _ = writeln!(
        gen.out,
        "  {} = getelementptr {}, ptr {}, i32 0, i32 0",
        tag_ptr,
        lty.llvm(),
        alloca
    );
    let _ = writeln!(gen.out, "  store i64 -1, ptr {}", tag_ptr);
    Ok(())
}

/// Met à jour le drop flag de `name`, s'il en a un.
pub(super) fn store_drop_flag(name: &str, value: bool, gen: &mut FnGen) {
    if let Some(flag) = gen.drop_flags.get(name) {
        let _ = writeln!(gen.out, "  store i1 {value}, ptr {flag}");
    }
}

/// Si `name` a un drop flag, ouvre un branchement « encore possédée ? » et
/// rend le label de sortie, à refermer par `close_drop_flag_guard`.
pub(super) fn open_drop_flag_guard(name: &str, gen: &mut FnGen) -> Option<String> {
    let flag = gen.drop_flags.get(name)?.clone();
    let owned = gen.fresh_var("dflag");
    let doit = gen.fresh_block("dflag_drop");
    let skip = gen.fresh_block("dflag_skip");
    let _ = writeln!(
        gen.out,
        "  {owned} = load i1, ptr {flag}\n  br i1 {owned}, label %{doit}, label %{skip}\n{doit}:"
    );
    Some(skip)
}

pub(super) fn close_drop_flag_guard(skip: Option<String>, gen: &mut FnGen) {
    if let Some(skip) = skip {
        let _ = writeln!(gen.out, "  br label %{skip}\n{skip}:");
    }
}

/// Destruction d'une liaison en fin de portée (ou sur un chemin de sortie) :
/// conditionnelle si la liaison porte un drop flag, qui repasse alors à faux.
pub(super) fn emit_drop_local(name: &str, gen: &mut FnGen) -> Result<(), CodegenError> {
    let guard = open_drop_flag_guard(name, gen);
    emit_drop_local_value(name, gen)?;
    store_drop_flag(name, false, gen);
    close_drop_flag_guard(guard, gen);
    Ok(())
}

pub(super) fn emit_drop_local_value(name: &str, gen: &mut FnGen) -> Result<(), CodegenError> {
    if let Some(ty) = gen.sem_ty(name) {
        if !ty.is_copyable() {
            if let Some((alloca, lty)) = gen.lookup(name) {
                let val = gen.fresh_var("dropv");
                let _ = writeln!(
                    gen.out,
                    "  {} = load {}, {} {}",
                    val,
                    lty.llvm(),
                    ptr_ty(&lty),
                    alloca
                );
                emit_deep_free(&ty, &lty, &val, gen)?;
            }
        }
    }
    Ok(())
}

/// Si `expr` est un `Path` vers une valeur non copiable, met son alloca
/// à zéro : la valeur a été déplacée, une réaffectation ultérieure ne
/// doit pas libérer une seconde fois les mêmes buffers.
pub(super) fn null_moved_string(expr: &Expr, gen: &mut FnGen) {
    let ExprKind::Path(path) = &expr.kind else {
        return;
    };
    if path.segments.len() != 1 {
        return;
    }
    let name = &path.segments[0].name;
    let Some(ty) = gen.binding_ty(name) else {
        return;
    };
    // une référence ne possède rien ; la garder intacte permet le
    // réemprunt implicite d'un `&mut` passé en argument (§23.9)
    if ty.is_copyable() || matches!(ty, Ty::Ref { .. }) {
        return;
    }
    if let Some((alloca, lty)) = gen.lookup(name) {
        let _ = writeln!(
            gen.out,
            "  store {} zeroinitializer, {} {}",
            lty.llvm(),
            ptr_ty(&lty),
            alloca
        );
    }
}

/// Appelle le destructeur utilisateur `drop(&mut self)` d'un type ADT
/// avant la destruction de ses champs (spec 22.6). `val` est la valeur
/// SSA ; elle est copiée dans un alloca temporaire pour obtenir le
/// `&mut self`, puis rechargée après l'appel (le destructeur peut
/// muter les champs). Retourne le nom SSA de la valeur à détruire.
pub(super) fn emit_user_drop(
    name: &str,
    args: &[Ty],
    lty: &LTy,
    val: &str,
    gen: &mut FnGen,
) -> Result<Option<String>, CodegenError> {
    let key = (name.to_string(), "drop".to_string());
    let Some(msig) = gen.program.methods.get(&key).cloned() else {
        return Ok(None);
    };
    let adt_ty = Ty::Adt {
        name: name.to_string(),
        args: args.to_vec(),
    };
    let inst_args = if msig.type_params.is_empty() {
        Vec::new()
    } else {
        let bound = impl_pre_bound(&msig, &adt_ty);
        msig.type_params
            .iter()
            .map(|p| bound.get(p).cloned())
            .collect::<Option<Vec<_>>>()
            .filter(|v| {
                v.iter()
                    .all(|t| !t.is_error() && !types::contains_type_param(t))
            })
            .ok_or_else(|| {
                CodegenError::new(format!("drop de '{name}' : arguments de type non inférés"))
            })?
    };
    let llvm_name = method_symbol(name, "drop", msig.is_export);
    let call_name = if msig.type_params.is_empty() {
        internal_call_name(&llvm_name, &msig)
    } else {
        instance_symbol(&llvm_name, &inst_args)
    };
    let slot = gen.fresh_var("dropslot");
    let _ = writeln!(gen.out, "  {} = alloca {}", slot, lty.llvm());
    let _ = writeln!(gen.out, "  store {} {}, ptr {}", lty.llvm(), val, slot);
    let exc = begin_exception_out_call(&msig, gen);
    let call_args = match &exc {
        Some(slot_exc) => format!("ptr {}, ptr {}", slot, slot_exc),
        None => format!("ptr {}", slot),
    };
    let _ = writeln!(gen.out, "  call void @{}({})", call_name, call_args);
    if let Some(slot_exc) = exc {
        // un destructeur ne peut pas lever : une exception ici est un
        // trap immédiat sans destruction (spec 22.6) — pas de
        // finish_exception_out_call qui déroulerait les drops en cours
        let pair = gen.fresh_var("dropexcpair");
        let tag = gen.fresh_var("dropexctag");
        let raised = gen.fresh_var("dropexcr");
        let trap_label = gen.fresh_block("drop_exc_trap");
        let cont_label = gen.fresh_block("drop_exc_cont");
        let _ = writeln!(
            gen.out,
            "  {} = load {{ ptr, i64 }}, ptr {}",
            pair, slot_exc
        );
        let _ = writeln!(
            gen.out,
            "  {} = extractvalue {{ ptr, i64 }} {}, 0",
            tag, pair
        );
        let _ = writeln!(gen.out, "  {} = icmp ne ptr {}, null", raised, tag);
        let _ = writeln!(
            gen.out,
            "  br i1 {}, label %{}, label %{}\n{}:",
            raised, trap_label, cont_label, trap_label
        );
        let _ = writeln!(
            gen.out,
            "  call void @nova_trap(ptr @.nova_msg_drop)\n  unreachable\n{}:",
            cont_label
        );
    }
    let reloaded = gen.fresh_var("dropval");
    let _ = writeln!(
        gen.out,
        "  {} = load {}, ptr {}",
        reloaded,
        lty.llvm(),
        slot
    );
    Ok(Some(reloaded))
}

/// Libération profonde d'une valeur SSA `val` de type sémantique `ty` :
/// `string` → free du buffer ; tableaux et structs → récursion sur les
/// éléments/champs non copiables. Les vues (`&str`, `&T`) ne libèrent rien.
/// Un `drop(&mut self)` utilisateur est appelé avant la destruction des
/// champs de chaque type qui en définit un.
pub(super) fn emit_deep_free(
    ty: &Ty,
    lty: &LTy,
    val: &str,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    match ty {
        Ty::String => {
            let p = gen.fresh_var("dropp");
            let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 0", p, val);
            let _ = writeln!(gen.out, "  call void @free(ptr {})", p);
        }
        Ty::Future(_) => {
            let _ = writeln!(gen.out, "  call void @nova_future_drop(ptr {})", val);
        }
        Ty::Array { elem, .. } => {
            if let LTy::Array(n, el) = lty {
                for i in 0..*n {
                    let sub = gen.fresh_var("dsub");
                    let _ = writeln!(
                        gen.out,
                        "  {} = extractvalue {} {}, {}",
                        sub,
                        lty.llvm(),
                        val,
                        i
                    );
                    emit_deep_free(elem, el, &sub, gen)?;
                }
            }
        }
        Ty::Adt { name, args } => {
            // destructeur utilisateur avant destruction des champs
            let owned;
            let val = match emit_user_drop(name, args, lty, val, gen)? {
                Some(v) => {
                    owned = v;
                    owned.as_str()
                }
                None => val,
            };
            // enum : seuls les payloads de la variante ACTIVE sont détruits.
            // Les cases des variantes inactives sont à zéro : `free(null)`
            // l'ignore, mais un destructeur utilisateur s'exécuterait sur
            // une valeur zéro (`Option<Res>::None` appellerait `Res::drop`).
            if gen.program.enums.contains_key(name) {
                return emit_enum_payload_free(name, args, val, gen);
            }
            emit_struct_fields_free(name, args, lty, val, gen)?;
        }
        _ => {}
    }
    Ok(())
}

/// Destruction d'un enum : seuls les payloads non copiables de la variante
/// ACTIVE sont détruits (dispatch sur le tag), en ordre inverse.
fn emit_enum_payload_free(
    name: &str,
    args: &[Ty],
    val: &str,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    let Ok(layout) = enum_layout(name, args, gen.program) else {
        return Ok(());
    };
    let tag = gen.fresh_var("dtag");
    let _ = writeln!(
        gen.out,
        "  {} = extractvalue {} {}, 0",
        tag,
        layout.lty.llvm(),
        val
    );
    for (variant_tag, _, slots) in &layout.variants {
        let to_drop: Vec<_> = slots
            .iter()
            .rev() // ordre inverse de déclaration
            .filter(|(_, _, fty)| !fty.is_copyable())
            .collect();
        if to_drop.is_empty() {
            continue;
        }
        let active = gen.fresh_var("dactive");
        let _ = writeln!(
            gen.out,
            "  {} = icmp eq i64 {}, {}",
            active, tag, variant_tag
        );
        let drop_label = gen.fresh_block("drop_variant");
        let after_label = gen.fresh_block("drop_variant_end");
        let _ = writeln!(
            gen.out,
            "  br i1 {}, label %{}, label %{}\n{}:",
            active, drop_label, after_label, drop_label
        );
        for (idx, flt, fty) in to_drop {
            let sub = gen.fresh_var("dsub");
            let _ = writeln!(
                gen.out,
                "  {} = extractvalue {} {}, {}",
                sub,
                layout.lty.llvm(),
                val,
                idx
            );
            emit_deep_free(fty, flt, &sub, gen)?;
        }
        let _ = writeln!(gen.out, "  br label %{}\n{}:", after_label, after_label);
    }
    Ok(())
}

/// Destruction d'une struct : champs non copiables détruits dans l'ordre
/// inverse de déclaration ; les types de champs sont instanciés pour les génériques.
fn emit_struct_fields_free(
    name: &str,
    args: &[Ty],
    lty: &LTy,
    val: &str,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    let (Some(info), LTy::Struct(flts)) = (gen.program.structs.get(name), lty) else {
        return Ok(());
    };
    for (idx, (_, fty)) in info.fields.iter().enumerate().rev() {
        let fty = types::instantiate(fty, &info.type_params, args);
        if fty.is_copyable() {
            continue;
        }
        let Some(flt) = flts.get(idx) else { continue };
        let sub = gen.fresh_var("dsub");
        let _ = writeln!(
            gen.out,
            "  {} = extractvalue {} {}, {}",
            sub,
            lty.llvm(),
            val,
            idx
        );
        emit_deep_free(&fty, flt, &sub, gen)?;
    }
    Ok(())
}

/// `let name = value` avec type cible = TypeEnv ou type inféré.
pub(super) fn emit_let(name: &str, value: &Expr, gen: &mut FnGen) -> Result<(), CodegenError> {
    // type attendu : nécessaire pour instancier les enums (`None`…)
    let hint = gen.binding_ty(name).filter(|t| !t.is_error()).or_else(|| {
        let t = gen.env_ty(value);
        (!t.is_error()).then_some(t)
    });
    let sem = hint.clone().unwrap_or_else(|| gen.env_ty(value));
    gen.expected = hint;
    let r = eval_expr(value, gen);
    gen.expected = None;
    let (vty, val) = r?;
    let target_lt = target_lt(name, value, gen, &vty)?;
    // liaison depuis une paire d'exception vers un scalaire : extraire le payload
    let (vty, val) = if vty == LTy::ExcPair && target_lt != LTy::ExcPair {
        let t = gen.fresh_var("excpl");
        let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 1", t, val);
        (
            LTy::Int {
                bits: 64,
                signed: true,
            },
            t,
        )
    } else {
        (vty, val)
    };
    let val = coerce(&val, &vty, &target_lt, gen)
        .map_err(|e| CodegenError::new(format!("let {} : {}", name, e.message)))?;
    let alloca = gen.fresh_var(name);
    let alignment = explicit_alignment(&sem, gen.program)
        .map(|value| format!(", align {value}"))
        .unwrap_or_default();
    let _ = writeln!(
        gen.out,
        "  {} = alloca {}{}",
        alloca,
        target_lt.llvm(),
        alignment
    );
    let _ = writeln!(
        gen.out,
        "  store {} {}, {} {}",
        target_lt.llvm(),
        val,
        ptr_ty(&target_lt),
        alloca
    );
    gen.vars.insert(name.to_string(), (alloca, target_lt));
    gen.sem_vars.insert(name.to_string(), sem);
    // `let b = a` déplace la string : neutralise la source
    null_moved_string(value, gen);
    Ok(())
}

/// `name = sujet.variante[field]` : extraction d'un champ payload
/// d'enum dans un bras de `match` (le tag a déjà été vérifié).
pub(super) fn emit_let_variant(
    name: &str,
    subject: &str,
    variant: &str,
    field: usize,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    let sty = gen.sem_ty(subject).unwrap_or(Ty::Error);
    let Some((ename, args)) = as_enum(&sty, gen.program) else {
        return Err(CodegenError::new(format!(
            "motif de variante sur '{}' qui n'est pas un enum",
            subject
        )));
    };
    let layout = enum_layout(&ename, &args, gen.program)?;
    let Some((_, _, slots)) = layout.variants.iter().find(|(_, vn, _)| vn == variant) else {
        return Err(CodegenError::new(format!(
            "variante '{}.{}' inconnue",
            ename, variant
        )));
    };
    let Some((slot_idx, slot_lt, slot_ty)) = slots.get(field) else {
        return Err(CodegenError::new(format!(
            "variante '{}.{}' : champ {} inexistant",
            ename, variant, field
        )));
    };
    let (slot_idx, slot_lt, slot_ty) = (*slot_idx, slot_lt.clone(), slot_ty.clone());
    let Some((salloca, slty)) = gen.lookup(subject) else {
        return Err(CodegenError::new(format!(
            "sujet de match '{}' inconnu",
            subject
        )));
    };
    let whole = gen.fresh_var("mval");
    let _ = writeln!(
        gen.out,
        "  {} = load {}, {} {}",
        whole,
        slty.llvm(),
        ptr_ty(&slty),
        salloca
    );
    let v = gen.fresh_var("mfld");
    let _ = writeln!(
        gen.out,
        "  {} = extractvalue {} {}, {}",
        v,
        slty.llvm(),
        whole,
        slot_idx
    );
    let alloca = gen.fresh_var(name);
    let alignment = explicit_alignment(&slot_ty, gen.program)
        .map(|value| format!(", align {value}"))
        .unwrap_or_default();
    let _ = writeln!(
        gen.out,
        "  {} = alloca {}{}",
        alloca,
        slot_lt.llvm(),
        alignment
    );
    let _ = writeln!(
        gen.out,
        "  store {} {}, {} {}",
        slot_lt.llvm(),
        v,
        ptr_ty(&slot_lt),
        alloca
    );
    gen.vars.insert(name.to_string(), (alloca, slot_lt.clone()));
    gen.sem_vars.insert(name.to_string(), slot_ty);
    // déplacement : le payload appartient désormais à `name` — on
    // neutralise son slot dans le sujet pour qu'un Drop ultérieur du
    // sujet (fin de scope) ne libère pas deux fois le même buffer
    let slot_ptr = gen.fresh_var("mslot");
    let _ = writeln!(
        gen.out,
        "  {} = getelementptr {}, ptr {}, i32 0, i32 {}",
        slot_ptr,
        slty.llvm(),
        salloca,
        slot_idx
    );
    let _ = writeln!(
        gen.out,
        "  store {} zeroinitializer, {} {}",
        slot_lt.llvm(),
        ptr_ty(&slot_lt),
        slot_ptr
    );
    Ok(())
}

/// Liaison par référence d'un champ de variante, sur un sujet emprunté
/// (motif emprunté, `subject: &Enum`) : la liaison reçoit l'adresse de
/// l'emplacement du champ dans l'enum référencé. Rien n'est déplacé : le
/// sujet garde son contenu et sa destruction reste à son propriétaire.
pub(super) fn emit_let_variant_ref(
    name: &str,
    subject: &str,
    variant: &str,
    field: usize,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    let Some(Ty::Ref { mutable, inner }) = gen.sem_ty(subject) else {
        return Err(CodegenError::new(format!(
            "motif emprunté sur '{}' qui n'est pas une référence",
            subject
        )));
    };
    let Some((ename, args)) = as_enum(&inner, gen.program) else {
        return Err(CodegenError::new(format!(
            "motif de variante sur '{}' qui n'est pas un enum",
            subject
        )));
    };
    let layout = enum_layout(&ename, &args, gen.program)?;
    let Some((slot_idx, _, slot_ty)) = layout
        .variants
        .iter()
        .find(|(_, vn, _)| vn == variant)
        .and_then(|(_, _, slots)| slots.get(field))
        .cloned()
    else {
        return Err(CodegenError::new(format!(
            "variante '{}.{}' : champ {} inexistant",
            ename, variant, field
        )));
    };
    let enum_lt = ty_llvm(&inner, gen.program)?;
    let Some((salloca, _)) = gen.lookup(subject) else {
        return Err(CodegenError::new(format!(
            "sujet de match '{}' inconnu",
            subject
        )));
    };
    let target = gen.fresh_var("mref");
    let _ = writeln!(gen.out, "  {} = load ptr, ptr {}", target, salloca);
    let field_ptr = gen.fresh_var("mfldp");
    let _ = writeln!(
        gen.out,
        "  {} = getelementptr {}, ptr {}, i32 0, i32 {}",
        field_ptr,
        enum_lt.llvm(),
        target,
        slot_idx
    );
    let alloca = gen.fresh_var(name);
    let _ = writeln!(gen.out, "  {} = alloca ptr", alloca);
    let _ = writeln!(gen.out, "  store ptr {}, ptr {}", field_ptr, alloca);
    gen.vars.insert(name.to_string(), (alloca, LTy::Ptr));
    gen.sem_vars.insert(
        name.to_string(),
        Ty::Ref {
            mutable,
            inner: Box::new(slot_ty),
        },
    );
    Ok(())
}

/// Type cible d'une liaison : TypeEnv prioritaire, sinon type de l'expr.
pub(super) fn target_lt(
    name: &str,
    value: &Expr,
    gen: &FnGen,
    fallback: &LTy,
) -> Result<LTy, CodegenError> {
    if let Some(ty) = gen.binding_ty(name) {
        if !ty.is_error() {
            return ty_llvm(&ty, gen.program);
        }
    }
    let ty = gen.env_ty(value);
    if ty.is_error() {
        Ok(fallback.clone())
    } else {
        ty_llvm(&ty, gen.program)
    }
}

/// `let __exc = value` dans un `try` : enveloppe {tag, payload}.
pub(super) fn emit_let_exc(name: &str, value: &Expr, gen: &mut FnGen) -> Result<(), CodegenError> {
    let pair = eval_exception(value, gen)?;
    // réutilise l'alloca si le dispatch SwitchType l'a déjà créée
    // (le bloc dispatch peut être émis avant le raise)
    let alloca = match gen.lookup(name) {
        Some((a, LTy::ExcPair)) => a,
        _ => {
            let a = gen.fresh_var(name);
            let _ = writeln!(gen.out, "  {} = alloca {{ ptr, i64 }}", a);
            gen.vars.insert(name.to_string(), (a.clone(), LTy::ExcPair));
            a
        }
    };
    let _ = writeln!(
        gen.out,
        "  store {{ ptr, i64 }} {}, {{ ptr, i64 }}* {}",
        pair, alloca
    );
    Ok(())
}

pub(super) fn eval_exception(value: &Expr, gen: &mut FnGen) -> Result<String, CodegenError> {
    let (vty, val) = eval_expr(value, gen)?;
    if vty == LTy::ExcPair {
        return Ok(val);
    }
    let ty = gen.env_ty(value);
    let tag_ty = if ty.is_error() {
        vty.llvm()
    } else {
        ty.display()
    };
    let (tag_name, tag_len) = gen.exc_tag_global(&tag_ty);
    let payload = to_i64(&val, &vty, gen)?;
    let tag_ptr = gen.fresh_var("tagp");
    let _ = writeln!(
        gen.out,
        "  {} = getelementptr [{} x i8], ptr {}, i64 0, i64 0",
        tag_ptr, tag_len, tag_name
    );
    let p0 = gen.fresh_var("exc0");
    let _ = writeln!(
        gen.out,
        "  {} = insertvalue {{ ptr, i64 }} undef, ptr {}, 0",
        p0, tag_ptr
    );
    let pair = gen.fresh_var("exc");
    let _ = writeln!(
        gen.out,
        "  {} = insertvalue {{ ptr, i64 }} {}, i64 {}, 1",
        pair, p0, payload
    );
    Ok(pair)
}

/// Message de `panic` : copie les octets dans un buffer alloué qui
/// n'est jamais libéré (le programme s'arrête de toute façon après
/// l'affichage) — la source `string`/`&str` peut être détruite
/// pendant le déroulement. Retourne le payload i64 (ptrtoint).
pub(super) fn emit_panic_message(expr: &Expr, gen: &mut FnGen) -> Result<String, CodegenError> {
    let (t, v) = eval_expr(expr, gen)?;
    let (src, len) = if is_str_fat(&t) {
        let p = gen.fresh_var("psrc");
        let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 0", p, v);
        let l = gen.fresh_var("plen");
        let _ = writeln!(gen.out, "  {} = extractvalue {{ ptr, i64 }} {}, 1", l, v);
        (p, l)
    } else if t == LTy::Ptr {
        // repli : pointeur C NUL-terminé
        let l = gen.fresh_var("plen");
        let _ = writeln!(gen.out, "  {} = call i64 @strlen(ptr {})", l, v);
        (v.clone(), l)
    } else {
        return Err(CodegenError::new("panic attend un message &str ou string"));
    };
    let size = gen.fresh_var("psz");
    let _ = writeln!(gen.out, "  {} = add i64 {}, 1", size, len);
    let buf = gen.fresh_var("pbuf");
    let _ = writeln!(gen.out, "  {} = call ptr @nova_rt_alloc(i64 {})", buf, size);
    let _ = writeln!(
        gen.out,
        "  call ptr @memcpy(ptr {}, ptr {}, i64 {})",
        buf, src, len
    );
    let end = gen.fresh_var("pend");
    let _ = writeln!(
        gen.out,
        "  {} = getelementptr i8, ptr {}, i64 {}",
        end, buf, len
    );
    let _ = writeln!(gen.out, "  store i8 0, ptr {}", end);
    let pi = gen.fresh_var("pptr");
    let _ = writeln!(gen.out, "  {} = ptrtoint ptr {} to i64", pi, buf);
    Ok(pi)
}

/// Convertit une valeur scalaire en i64 (payload d'exception).
pub(super) fn to_i64(val: &str, ty: &LTy, gen: &mut FnGen) -> Result<String, CodegenError> {
    match ty {
        LTy::Bool => {
            let t = gen.fresh_var("zext");
            let _ = writeln!(gen.out, "  {} = zext i1 {} to i64", t, val);
            Ok(t)
        }
        LTy::Int { bits, signed } => {
            if *bits == 64 {
                return Ok(val.to_string());
            }
            let t = gen.fresh_var("ext");
            let op = if *signed { "sext" } else { "zext" };
            let _ = writeln!(gen.out, "  {} = {} i{} {} to i64", t, op, bits, val);
            Ok(t)
        }
        LTy::Float { bits } => {
            if *bits == 64 {
                let t = gen.fresh_var("bc");
                let _ = writeln!(gen.out, "  {} = bitcast double {} to i64", t, val);
                return Ok(t);
            }
            let t = gen.fresh_var("ext");
            let _ = writeln!(gen.out, "  {} = fpext float {} to double", t, val);
            let b = gen.fresh_var("bc");
            let _ = writeln!(gen.out, "  {} = bitcast double {} to i64", b, t);
            Ok(b)
        }
        other => Err(CodegenError::new(format!(
            "raise d'un type non scalaire non supporté ({})",
            other.llvm()
        ))),
    }
}

pub(super) fn emit_assign(
    target: &Expr,
    value: &Expr,
    gen: &mut FnGen,
) -> Result<(), CodegenError> {
    // type attendu : type de la cible (réaffectation d'enum…)
    let hint = match &target.kind {
        ExprKind::Path(path) if path.segments.len() == 1 => gen
            .binding_ty(&path.segments[0].name)
            .filter(|t| !t.is_error()),
        _ => {
            let t = expr_ty(target, gen);
            (!t.is_error()).then_some(t)
        }
    };
    gen.expected = hint;
    let r = eval_expr(value, gen);
    gen.expected = None;
    let (vty, val) = r?;
    if let ExprKind::Path(path) = &target.kind {
        if path.segments.len() == 1 {
            let name = &path.segments[0].name;
            if let Some((alloca, ty)) = gen.lookup(name) {
                let val = coerce(&val, &vty, &ty, gen)?;
                null_moved_string(value, gen);
                // réaffectation d'une valeur possédée : détruire
                // l'ancienne valeur en profondeur (la nouvelle est
                // déjà évaluée) — seulement si elle est encore possédée
                // quand la liaison porte un drop flag
                if let Some(bty) = gen.binding_ty(name) {
                    if !bty.is_copyable() {
                        let guard = open_drop_flag_guard(name, gen);
                        let old = gen.fresh_var("aold");
                        let _ = writeln!(
                            gen.out,
                            "  {} = load {}, {} {}",
                            old,
                            ty.llvm(),
                            ptr_ty(&ty),
                            alloca
                        );
                        emit_deep_free(&bty, &ty, &old, gen)?;
                        close_drop_flag_guard(guard, gen);
                    }
                }
                let _ = writeln!(
                    gen.out,
                    "  store {} {}, {} {}",
                    ty.llvm(),
                    val,
                    ptr_ty(&ty),
                    alloca
                );
                store_drop_flag(name, true, gen);
                return Ok(());
            }
        }
    }
    // `p.f = v`, `a[i] = v`, `(*p).f = v`, `*p = v` : adresse de
    // l'emplacement puis store (libère l'ancienne valeur si possédée)
    let (tlty, tptr, tsem) = place_ptr(target, gen)?;
    null_moved_string(value, gen);
    let val = coerce(&val, &vty, &tlty, gen)?;
    if !tsem.is_copyable() {
        let old = gen.fresh_var("aold");
        let _ = writeln!(
            gen.out,
            "  {} = load {}, {} {}",
            old,
            tlty.llvm(),
            ptr_ty(&tlty),
            tptr
        );
        emit_deep_free(&tsem, &tlty, &old, gen)?;
    }
    let _ = writeln!(
        gen.out,
        "  store {} {}, {} {}",
        tlty.llvm(),
        val,
        ptr_ty(&tlty),
        tptr
    );
    Ok(())
}

/// Valeur d'un `return` calculée avant les destructions de fin de fonction :
/// évaluée au type de retour, comme dans `emit_return`, puis rangée.
fn emit_let_return(name: &str, value: &Expr, gen: &mut FnGen) -> Result<(), CodegenError> {
    gen.expected = Some(gen.ret_sem.clone());
    let r = eval_expr(value, gen);
    gen.expected = None;
    let (vty, val) = r?;
    let ret_ty = gen.ret_ty.clone();
    let val = coerce(&val, &vty, &ret_ty, gen)
        .map_err(|e| CodegenError::new(format!("return : {}", e.message)))?;
    let alloca = gen.fresh_var(name);
    let _ = writeln!(gen.out, "  {} = alloca {}", alloca, ret_ty.llvm());
    let _ = writeln!(
        gen.out,
        "  store {} {}, {} {}",
        ret_ty.llvm(),
        val,
        ptr_ty(&ret_ty),
        alloca
    );
    gen.vars.insert(name.to_string(), (alloca, ret_ty));
    gen.sem_vars.insert(name.to_string(), gen.ret_sem.clone());
    Ok(())
}

/// `return [valeur]` : la valeur est convertie vers le type de retour.
fn emit_return(value: Option<&Expr>, gen: &mut FnGen) -> Result<(), CodegenError> {
    match value {
        Some(expr) => {
            gen.expected = Some(gen.ret_sem.clone());
            let r = eval_expr(expr, gen);
            gen.expected = None;
            let (vty, val) = r?;
            let val = coerce(&val, &vty, &gen.ret_ty.clone(), gen)
                .map_err(|e| CodegenError::new(format!("return : {}", e.message)))?;
            let _ = writeln!(gen.out, "  ret {} {}", gen.ret_ty.llvm(), val);
        }
        None => {
            if gen.ret_ty == LTy::Void {
                let _ = writeln!(gen.out, "  ret void");
            } else {
                let _ = writeln!(gen.out, "  unreachable");
            }
        }
    }
    Ok(())
}

/// Range la paire d'exception `pair` dans le slot `exception_out` puis
/// retourne une valeur neutre (`ret void` ou `zeroinitializer`).
fn emit_store_exception_and_return(pair: &str, exception_out: &str, gen: &mut FnGen) {
    let _ = writeln!(
        gen.out,
        "  store {{ ptr, i64 }} {}, ptr {}",
        pair, exception_out
    );
    if gen.ret_ty == LTy::Void {
        gen.out.push_str("  ret void\n");
    } else {
        let _ = writeln!(gen.out, "  ret {} zeroinitializer", gen.ret_ty.llvm());
    }
}

/// `raise valeur` : propage l'exception par le slot de sortie.
fn emit_raise(value: &Expr, gen: &mut FnGen) -> Result<(), CodegenError> {
    let pair = eval_exception(value, gen)?;
    let Some(exception_out) = gen.exception_out.clone() else {
        return Err(CodegenError::new(
            "la propagation d'exception async exige un stockage de Future",
        ));
    };
    emit_store_exception_and_return(&pair, &exception_out, gen);
    Ok(())
}

/// panic : paire { tag "@panic", payload = copie du message } injectée dans
/// le canal d'exception — aucun `except` ne peut la capturer (tag hors de
/// tout Ty::display), les destructeurs ont déjà été émis par exit_scopes_to
/// dans le MIR.
fn emit_panic(msg: Option<&Expr>, gen: &mut FnGen) -> Result<(), CodegenError> {
    let payload = match msg {
        Some(e) => emit_panic_message(e, gen)?,
        None => "0".to_string(),
    };
    let (tag_name, tag_len) = gen.exc_tag_global("@panic");
    let tag_ptr = gen.fresh_var("tagp");
    let _ = writeln!(
        gen.out,
        "  {} = getelementptr [{} x i8], ptr {}, i64 0, i64 0",
        tag_ptr, tag_len, tag_name
    );
    let p0 = gen.fresh_var("exc0");
    let _ = writeln!(
        gen.out,
        "  {} = insertvalue {{ ptr, i64 }} undef, ptr {}, 0",
        p0, tag_ptr
    );
    let pair = gen.fresh_var("exc");
    let _ = writeln!(
        gen.out,
        "  {} = insertvalue {{ ptr, i64 }} {}, i64 {}, 1",
        pair, p0, payload
    );
    let Some(exception_out) = gen.exception_out.clone() else {
        return Err(CodegenError::new("panic exige un stockage d'exception"));
    };
    emit_store_exception_and_return(&pair, &exception_out, gen);
    Ok(())
}

pub(super) fn emit_terminator(term: &Terminator, gen: &mut FnGen) -> Result<(), CodegenError> {
    match term {
        Terminator::Goto(target) => {
            let _ = writeln!(gen.out, "  br label %bb{}", target);
        }
        Terminator::Branch {
            condition,
            then_block,
            else_block,
        } => {
            let (ty, val) = eval_expr(condition, gen)?;
            let (bval, needs_phi_block) = if ty == LTy::Bool {
                (val, false)
            } else {
                let t = gen.fresh_var("cond");
                let _ = writeln!(gen.out, "  {} = icmp ne {} {}, 0", t, ty.llvm(), val);
                (t, false)
            };
            let _ = needs_phi_block;
            let _ = writeln!(
                gen.out,
                "  br i1 {}, label %bb{}, label %bb{}",
                bval, then_block, else_block
            );
        }
        Terminator::Return { value } => emit_return(value.as_ref(), gen)?,
        Terminator::Raise { value } => emit_raise(value, gen)?,
        Terminator::Panic { msg } => emit_panic(msg.as_ref(), gen)?,
        Terminator::Switch {
            subject,
            arms,
            otherwise,
        } => emit_switch(subject, arms, *otherwise, gen)?,
        Terminator::SwitchType {
            subject,
            arms,
            otherwise,
        } => emit_switch_type(subject, arms, *otherwise, gen)?,
        Terminator::Unreachable => {
            let _ = writeln!(gen.out, "  unreachable");
        }
    }
    Ok(())
}

// ------------------------------------------------------------------
// match : Switch
// ------------------------------------------------------------------
