//! État de génération d'une fonction (`FnGen`), état partagé du module et utilitaires `dyn`/vtables.

use super::*;

pub(super) struct FnGen<'a> {
    pub(super) program: &'a Program,
    pub(super) fn_env: Option<&'a HashMap<String, Ty>>,
    pub(super) out: String,
    /// blocs LLVM supplémentaires (comparaisons en chaîne)
    pub(super) deferred: Vec<String>,
    pub(super) deferred_n: usize,
    pub(super) vars: HashMap<String, (String, LTy)>, // nom → (alloca, type)
    /// type sémantique des liaisons, y compris les temporaires MIR
    /// (`match_N`…) absents du TypeEnv
    pub(super) sem_vars: HashMap<String, Ty>,
    pub(super) ret_ty: LTy,
    /// type de retour sémantique (pour `?` : construire le Ret enrichi)
    pub(super) ret_sem: Ty,
    /// type attendu par le contexte (let annoté, return, argument…) :
    /// permet d-instancier les enums génériques (`None`, `Ok(5)`…)
    pub(super) expected: Option<Ty>,
    /// substitution de la monomorphisation en cours : les types AST
    /// (`as T`, arguments de type `f<T>(…)`) référencent les paramètres
    /// par leur nom — instanciés ici pour l'instance émise.
    pub(super) subst_params: Vec<String>,
    pub(super) subst_args: Vec<Ty>,
    pub(super) unwind: UnwindContext,
    /// drop flags de la fonction (`MirFunction::drop_flags`) : liaison →
    /// alloca `i1` « la valeur est encore possédée »
    pub(super) drop_flags: HashMap<String, String>,
    pub(super) exception_out: Option<String>,
    pub(super) globals: Vec<String>,
    /// compteur et tables de globals partagés entre fonctions
    /// (évite les collisions de noms `@.nova_str_N`/`@.nova_exc_N`)
    pub(super) shared: &'a mut GenShared,
}

/// État de génération partagé par tout le module.
#[derive(Default)]
pub(super) struct GenShared {
    pub(super) label: usize,
    pub(super) str_lits: HashMap<String, String>, // contenu → @glob
    pub(super) exc_tags: HashMap<String, (String, usize)>, // display(Ty) → (@glob, len)
    /// vtables d'objets-interface : `type|interface` → @glob
    pub(super) vtables: HashMap<String, String>,
    /// symboles déjà déclarés (`declare`) : préambule, runtime, puis chaque
    /// `@extern` — deux modules (ou la std et l'utilisateur) peuvent importer
    /// la même fonction C, mais LLVM refuse une seconde déclaration
    pub(super) declared: HashSet<String>,
}

impl FnGen<'_> {
    /// Numéro unique dans le module, pour nommer une famille de valeurs.
    pub(super) fn fresh_id(&mut self) -> usize {
        self.shared.label += 1;
        self.shared.label
    }

    pub(super) fn fresh_var(&mut self, base: &str) -> String {
        self.shared.label += 1;
        format!("%{}_{}", sanitize(base), self.shared.label)
    }

    pub(super) fn fresh_block(&mut self, prefix: &str) -> String {
        self.deferred_n += 1;
        format!("{}_{}", prefix, self.deferred_n)
    }

    pub(super) fn lookup(&self, name: &str) -> Option<(String, LTy)> {
        self.vars.get(name).cloned()
    }

    /// Type statique d'une liaison (TypeEnv) ou inférence locale.
    pub(super) fn binding_ty(&self, name: &str) -> Option<Ty> {
        self.fn_env.and_then(|e| e.get(name)).cloned()
    }

    /// Type sémantique d'une liaison : temporaires MIR puis TypeEnv.
    pub(super) fn sem_ty(&self, name: &str) -> Option<Ty> {
        self.sem_vars
            .get(name)
            .cloned()
            .or_else(|| self.binding_ty(name))
    }

    /// Type AST (`as T`, argument de type) vu depuis l'instance
    /// monomorphisée : les paramètres de la fonction générique sont
    /// remplacés par les arguments concrets de l'instance.
    pub(super) fn ty_of(&self, ast_ty: &crate::ast::Type) -> Ty {
        let ty = types::ty_of(ast_ty);
        if self.subst_params.is_empty() {
            ty
        } else {
            types::instantiate(&ty, &self.subst_params, &self.subst_args)
        }
    }

    pub(super) fn env_ty(&self, expr: &Expr) -> Ty {
        expr_ty(expr, self)
    }

    /// Alloue un global `c"…"` pour un littéral chaîne ; retourne (@nom, len).
    pub(super) fn string_global(&mut self, text: &str) -> (String, usize) {
        if let Some(name) = self.shared.str_lits.get(text) {
            return (name.clone(), text.len() + 1);
        }
        self.shared.label += 1;
        let name = format!("@.nova_str_{}", self.shared.label);
        let escaped = escape_c(text);
        self.globals.push(format!(
            "{} = private unnamed_addr constant [{} x i8] c\"{}\\00\"",
            name,
            text.len() + 1,
            escaped
        ));
        self.shared.str_lits.insert(text.to_string(), name.clone());
        (name, text.len() + 1)
    }

    /// Fonction `void (ptr)` qui détruit une valeur de type `source` rangée à
    /// l'adresse reçue (destructeur utilisateur, puis champs) — l'entrée 0 d'une
    /// vtable, appelée par `Box<dyn I>`. `None` si le type n'a rien à détruire.
    pub(super) fn drop_glue(&mut self, source: &Ty) -> Result<Option<String>, CodegenError> {
        if !needs_drop(source, self.program, &mut Vec::new()) {
            return Ok(None);
        }
        let lty = ty_llvm(source, self.program)?;
        self.shared.label += 1;
        let name = format!(".nova_dropglue_{}", self.shared.label);
        // le corps s'émet comme celui d'un `drop_in_place`, dans un tampon à part
        let saved = std::mem::take(&mut self.out);
        let _ = writeln!(self.out, "define internal void @{name}(ptr %obj) {{");
        let value = self.fresh_var("glue_val");
        let _ = writeln!(self.out, "  {value} = load {}, ptr %obj", lty.llvm());
        let freed = emit_deep_free(source, &lty, &value, self);
        let _ = writeln!(self.out, "  ret void\n}}");
        let body = std::mem::replace(&mut self.out, saved);
        freed?;
        self.globals.push(body);
        Ok(Some(name))
    }

    /// Vtable de `source` pour l'objet-interface `dyn_ty` : constante
    /// `[N x ptr]` — destructeur (null), taille, puis les méthodes de
    /// l'interface (voir `dyn_slot_index`). Émise une seule fois.
    pub(super) fn vtable_global(
        &mut self,
        source: &Ty,
        dyn_ty: &Ty,
    ) -> Result<String, CodegenError> {
        let Ty::Dyn { interface, args } = dyn_ty else {
            return Err(CodegenError {
                message: format!(
                    "vtable : '{}' n'est pas un objet-interface",
                    dyn_ty.display()
                ),
            });
        };
        let key = format!("{}|{}", source.display(), dyn_ty.display());
        if let Some(name) = self.shared.vtables.get(&key) {
            return Ok(name.clone());
        }
        let methods = vtable_methods(self.program, source, interface, args)?;
        let source_llvm = ty_llvm(source, self.program)?.llvm();
        let glue = self.drop_glue(source)?;
        let mut entries = vec![
            glue.map_or_else(|| "ptr null".to_string(), |name| format!("ptr @{name}")),
            format!(
                "ptr inttoptr (i64 ptrtoint (ptr getelementptr ({source_llvm}, ptr null, i32 1) to i64) to ptr)"
            ),
        ];
        for (_, _, symbol) in &methods {
            entries.push(format!("ptr @{symbol}"));
        }
        self.shared.label += 1;
        let name = format!("@.nova_vtable_{}", self.shared.label);
        self.globals.push(format!(
            "{name} = private unnamed_addr constant [{} x ptr] [{}]",
            entries.len(),
            entries.join(", ")
        ));
        self.shared.vtables.insert(key, name.clone());
        Ok(name)
    }

    /// Global pour le tag d'exception (display du Ty, NUL-terminé).
    /// Retourne (nom, taille du tableau).
    pub(super) fn exc_tag_global(&mut self, ty_display: &str) -> (String, usize) {
        if let Some((name, len)) = self.shared.exc_tags.get(ty_display) {
            return (name.clone(), *len);
        }
        self.shared.label += 1;
        let name = format!("@.nova_exc_{}", self.shared.label);
        let len = ty_display.len() + 1;
        self.globals.push(format!(
            "{} = private unnamed_addr constant [{} x i8] c\"{}\\00\"",
            name,
            len,
            escape_c(ty_display)
        ));
        self.shared
            .exc_tags
            .insert(ty_display.to_string(), (name.clone(), len));
        (name, len)
    }
}

/// `true` si détruire une valeur de ce type fait quelque chose : destructeur
/// utilisateur, chaîne ou future possédées, ou champ qui en a besoin.
pub(super) fn needs_drop(ty: &Ty, program: &Program, seen: &mut Vec<String>) -> bool {
    match ty {
        Ty::String | Ty::Future(_) => true,
        Ty::Array { elem, .. } => needs_drop(elem, program, seen),
        Ty::Adt { name, args } => {
            if program
                .methods
                .contains_key(&(name.clone(), "drop".to_string()))
            {
                return true;
            }
            let key = format!("{name}<{}>", instance_argsig(args));
            if seen.contains(&key) {
                return false;
            }
            seen.push(key);
            if let Some(info) = program.enums.get(name) {
                return info.variants.iter().any(|(_, payloads)| {
                    payloads.iter().any(|p| {
                        needs_drop(
                            &types::instantiate(p, &info.type_params, args),
                            program,
                            seen,
                        )
                    })
                });
            }
            if let Some(info) = program.structs.get(name) {
                return info.fields.iter().any(|(_, f)| {
                    needs_drop(
                        &types::instantiate(f, &info.type_params, args),
                        program,
                        seen,
                    )
                });
            }
            false
        }
        _ => false,
    }
}

/// Pointeur gras d'un objet-interface : `{ ptr donnée, ptr vtable }`.
pub(super) fn dyn_fat() -> LTy {
    LTy::Struct(vec![LTy::Ptr, LTy::Ptr])
}

/// Entrées de vtable avant les méthodes : destructeur (ou null) et taille.
pub(super) const VTABLE_HEADER: usize = 2;

/// Indice, dans la vtable de `interface`, de la méthode `method` (les
/// entrées d'en-tête comprises) — seules les méthodes appelables à travers un
/// objet-interface (`types::dyn_dispatchable`) y figurent, dans l'ordre de
/// déclaration de l'interface.
pub(super) fn dyn_slot_index(program: &Program, interface: &str, method: &str) -> Option<usize> {
    let info = program.interfaces.get(interface)?;
    let mut index = VTABLE_HEADER;
    for (name, sig, _) in &info.methods {
        if !types::dyn_dispatchable(sig) {
            continue;
        }
        if name == method {
            return Some(index);
        }
        index += 1;
    }
    None
}

/// Méthodes de l'impl de `interface` pour `source` que la vtable référence :
/// `(nom MIR « Type::slot », arguments d'instance, symbole LLVM)`.
pub(super) fn vtable_methods(
    program: &Program,
    source: &Ty,
    interface: &str,
    args: &[Ty],
) -> Result<Vec<(String, Vec<Ty>, String)>, CodegenError> {
    let info = program
        .interfaces
        .get(interface)
        .ok_or_else(|| CodegenError {
            message: format!("interface '{interface}' inconnue"),
        })?;
    let imp = program
        .find_impl(source, interface, args)
        .ok_or_else(|| CodegenError {
            message: format!(
                "'{}' n'implémente pas '{interface}' : vtable impossible",
                source.display()
            ),
        })?;
    let type_key = types::method_owner_key(source);
    let mut out = Vec::new();
    for (name, sig, _) in &info.methods {
        if !types::dyn_dispatchable(sig) {
            continue;
        }
        let slot = imp.slot(name);
        let msig = program
            .methods
            .get(&(type_key.clone(), slot.clone()))
            .ok_or_else(|| CodegenError {
                message: format!(
                    "méthode '{name}' de '{interface}' introuvable pour '{}'",
                    source.display()
                ),
            })?;
        let llvm_name = method_symbol(&type_key, &slot, msig.is_export);
        let (inst_args, symbol) = if msig.type_params.is_empty() {
            (Vec::new(), internal_call_name(&llvm_name, msig))
        } else {
            let pre = impl_pre_bound(msig, source);
            let inst: Vec<Ty> = msig
                .type_params
                .iter()
                .map(|p| pre.get(p).cloned())
                .collect::<Option<Vec<_>>>()
                .filter(|v| {
                    v.iter()
                        .all(|t| !t.is_error() && !types::contains_type_param(t))
                })
                .ok_or_else(|| CodegenError {
                    message: format!(
                        "arguments de type de '{name}' non inférés pour la vtable de '{}'",
                        source.display()
                    ),
                })?;
            let symbol = instance_symbol(&llvm_name, &inst);
            (inst, symbol)
        };
        out.push((format!("{type_key}::{slot}"), inst_args, symbol));
    }
    Ok(out)
}

pub(super) fn escape_c(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            // LLVM ne connaît que `\XX` dans `c"…"` : `\"` fermerait la chaîne
            0x20..=0x7e if b != b'"' && b != b'\\' => out.push(b as char),
            _ => {
                let _ = write!(out, "\\{:02X}", b);
            }
        }
    }
    out
}

// ------------------------------------------------------------------
// blocs et instructions
// ------------------------------------------------------------------
