use crate::source::Span;

#[derive(Clone, Debug)]
pub struct AstFile {
    pub span: Span,
    pub items: Vec<TopLevelItem>,
    /// Interfaces dont les méthodes s'appellent directement (`x.m()`) dans ce
    /// fichier : celles qu'il déclare ou importe par `use`. `None` : toutes
    /// (analyse d'un fichier isolé). Renseigné par `project::resolve_imports`.
    pub visible_interfaces: Option<std::collections::HashSet<String>>,
}

#[derive(Clone, Debug)]
pub struct ModDecl {
    pub span: Span,
    pub name: Identifier,
}

#[derive(Clone, Debug)]
pub struct Path {
    pub span: Span,
    pub segments: Vec<PathSegment>,
}

#[derive(Clone, Debug)]
pub struct PathSegment {
    pub name: String,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum TopLevelItem {
    Mod(ModDecl),
    Use(UseDecl),
    Struct(StructDecl),
    Enum(EnumDecl),
    Interface(InterfaceDecl),
    Impl(ImplDecl),
    Function(FunctionDecl),
}

impl TopLevelItem {
    pub fn span(&self) -> Span {
        match self {
            Self::Mod(decl) => decl.span,
            Self::Use(decl) => decl.span,
            Self::Struct(decl) => decl.span,
            Self::Enum(decl) => decl.span,
            Self::Interface(decl) => decl.span,
            Self::Impl(decl) => decl.span,
            Self::Function(decl) => decl.span,
        }
    }
}

impl Type {
    pub fn as_path_name(&self) -> Option<String> {
        match self {
            Type::Path { path, .. } => path.segments.last().map(|s| s.name.clone()),
            Type::SelfType { .. } => Some("Self".to_string()),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct UseDecl {
    pub span: Span,
    pub path: Path,
    pub alias: Option<Identifier>,
}

#[derive(Clone, Debug)]
pub struct Identifier {
    pub name: String,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Attribute {
    pub span: Span,
    pub name: Identifier,
    pub args: Vec<AttributeArg>,
}

#[derive(Clone, Debug)]
pub enum AttributeArg {
    Identifier(Identifier),
    IntegerLiteral(Literal),
    StringLiteral(Literal),
}

#[derive(Clone, Debug)]
pub struct StructDecl {
    pub span: Span,
    pub attributes: Vec<Attribute>,
    pub name: Identifier,
    pub type_params: Vec<TypeParam>,
    pub fields: Vec<StructField>,
}

#[derive(Clone, Debug)]
pub struct StructField {
    pub span: Span,
    pub name: Identifier,
    pub ty: Type,
}

#[derive(Clone, Debug)]
pub struct EnumDecl {
    pub span: Span,
    pub name: Identifier,
    pub type_params: Vec<TypeParam>,
    pub variants: Vec<EnumVariant>,
}

#[derive(Clone, Debug)]
pub struct EnumVariant {
    pub span: Span,
    pub name: Identifier,
    pub fields: Option<Vec<Type>>,
}

/// `interface Nom<P> { fn m(&self) -> R ; fn d(&self) { … } }` : un
/// comportement que des types implémentent. Une méthode sans corps est
/// requise ; une méthode avec corps est fournie par défaut.
#[derive(Clone, Debug)]
pub struct InterfaceDecl {
    pub span: Span,
    pub name: Identifier,
    pub type_params: Vec<TypeParam>,
    pub methods: Vec<FunctionDecl>,
}

#[derive(Clone, Debug)]
pub struct ImplDecl {
    pub span: Span,
    pub type_params: Vec<TypeParam>,
    /// `impl Interface<A> for Type` : l'interface implémentée, ou `None`
    /// pour un `impl Type` inhérent
    pub interface: Option<Type>,
    pub ty: Type,
    pub methods: Vec<FunctionDecl>,
}

#[derive(Clone, Debug)]
pub struct FunctionDecl {
    pub span: Span,
    pub attributes: Vec<Attribute>,
    pub is_async: bool,
    pub is_unsafe: bool,
    pub name: Identifier,
    pub type_params: Vec<TypeParam>,
    pub params: Vec<Param>,
    pub return_type: Option<Type>,
    pub body: Option<Block>,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub span: Span,
    pub kind: ParamKind,
}

#[derive(Clone, Debug)]
pub enum ParamKind {
    Receiver(Receiver),
    Named { name: Identifier, ty: Type },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiverKind {
    Value,
    Ref { mutable: bool },
}

#[derive(Clone, Debug)]
pub struct Receiver {
    pub span: Span,
    pub lifetime: Option<Lifetime>,
    pub kind: ReceiverKind,
}

#[derive(Clone, Debug)]
pub struct Lifetime {
    pub name: String,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub span: Span,
    pub statements: Vec<Statement>,
}

#[derive(Clone, Debug)]
pub struct Statement {
    pub span: Span,
    pub kind: StatementKind,
}

#[derive(Clone, Debug)]
pub enum StatementKind {
    Let {
        mutable: bool,
        name: Identifier,
        ty: Option<Type>,
        value: Expr,
    },
    Assignment {
        target: Expr,
        op: AssignmentOp,
        op_span: Span,
        value: Expr,
    },
    Return {
        value: Option<Expr>,
    },
    If {
        condition: Expr,
        then_branch: Block,
        else_branch: Option<ElseBranch>,
    },
    While {
        condition: Expr,
        body: Block,
    },
    For {
        name: Identifier,
        iterable: Expr,
        end: Expr,
        body: Block,
    },
    Match {
        scrutinee: Expr,
        arms: Vec<MatchArm>,
    },
    Break,
    Continue,
    UnsafeBlock(Block),
    Try {
        body: Block,
        handlers: Vec<ExceptClause>,
    },
    Raise {
        value: Expr,
    },
    Expr(Expr),
}

#[derive(Clone, Debug)]
pub enum ElseBranch {
    Block(Block),
    If(Box<Statement>),
}

#[derive(Clone, Debug)]
pub struct ExceptClause {
    pub span: Span,
    pub ty: Option<Type>,
    pub binding: Option<Identifier>,
    pub body: Block,
}

#[derive(Clone, Debug)]
pub struct MatchArm {
    pub span: Span,
    pub pattern: Pattern,
    /// garde `motif if condition =>` (nova.md §23.8)
    pub guard: Option<Expr>,
    pub body: MatchArmBody,
}

#[derive(Clone, Debug)]
pub enum MatchArmBody {
    Block(Block),
    Expr(Expr),
}

#[derive(Clone, Debug)]
pub enum Pattern {
    Wildcard {
        span: Span,
    },
    Literal {
        literal: Literal,
        span: Span,
    },
    Binding {
        name: Identifier,
    },
    Path(Path),
    TupleVariant {
        path: Path,
        args: Vec<Pattern>,
        span: Span,
    },
    /// `Nom { a, b: motif, .. }` : champs nommés d'une structure ; `rest`
    /// vaut vrai si `..` ignore les champs non cités.
    Struct {
        path: Path,
        fields: Vec<FieldPattern>,
        rest: bool,
        span: Span,
    },
    /// `a..b` (fin exclue) ou `a..=b` (fin incluse) : bornes littérales
    /// entières ou `char` (nova.md §23.18).
    Range {
        start: Literal,
        end: Literal,
        inclusive: bool,
        span: Span,
    },
}

/// Champ d'un motif de structure : `a` (abrégé de `a: a`) ou `a: motif`.
#[derive(Clone, Debug)]
pub struct FieldPattern {
    pub name: Identifier,
    pub pattern: Pattern,
}

impl Pattern {
    pub fn span(&self) -> Span {
        match self {
            Self::Wildcard { span } => *span,
            Self::Literal { span, .. } => *span,
            Self::Binding { name } => name.span,
            Self::Path(path) => path.span,
            Self::TupleVariant { span, .. } => *span,
            Self::Struct { span, .. } => *span,
            Self::Range { span, .. } => *span,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignmentOp {
    Assign,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub span: Span,
    pub kind: ExprKind,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    Literal(Literal),
    Path(Path),
    Call {
        callee: Box<Expr>,
        type_args: Vec<TypeArg>,
        args: Vec<Expr>,
    },
    FieldAccess {
        base: Box<Expr>,
        field: Identifier,
    },
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
    },
    Try {
        expr: Box<Expr>,
        question_span: Span,
    },
    Await {
        expr: Box<Expr>,
        await_span: Span,
    },
    Unary {
        op: UnaryOp,
        op_span: Span,
        expr: Box<Expr>,
    },
    Borrow {
        mutable: bool,
        expr: Box<Expr>,
        amp_span: Span,
    },
    Binary {
        op: BinaryOp,
        op_span: Span,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Cast {
        expr: Box<Expr>,
        ty: Type,
        as_span: Span,
    },
    StructLiteral {
        path: Path,
        fields: Vec<StructLiteralField>,
    },
    ArrayLiteral {
        elements: Vec<Expr>,
    },
    Paren(Box<Expr>),
}

#[derive(Clone, Debug)]
pub struct StructLiteralField {
    pub span: Span,
    pub name: Identifier,
    pub value: Expr,
}

#[derive(Clone, Debug)]
pub enum Literal {
    Bool { value: bool, span: Span },
    Integer { text: String, span: Span },
    Float { text: String, span: Span },
    Char { text: String, span: Span },
    String { text: String, span: Span },
    CString { text: String, span: Span },
}

impl Literal {
    pub fn span(&self) -> Span {
        match self {
            Self::Bool { span, .. }
            | Self::Integer { span, .. }
            | Self::Float { span, .. }
            | Self::Char { span, .. }
            | Self::String { span, .. }
            | Self::CString { span, .. } => *span,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Neg,
    BitNot,
    Deref,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    Or,
    And,
    Eq,
    NotEq,
    Less,
    LessEq,
    Greater,
    GreaterEq,
    BitOr,
    BitXor,
    BitAnd,
    Shl,
    Shr,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

#[derive(Clone, Debug)]
pub enum Type {
    Void {
        span: Span,
    },
    Bool {
        span: Span,
    },
    Char {
        span: Span,
    },
    Int {
        name: String,
        span: Span,
    },
    Float {
        name: String,
        span: Span,
    },
    String {
        span: Span,
    },
    Str {
        span: Span,
    },
    SelfType {
        span: Span,
    },
    Path {
        path: Path,
        type_args: Vec<TypeArg>,
    },
    Ref {
        lifetime: Option<Lifetime>,
        mutable: bool,
        inner: Box<Type>,
        span: Span,
    },
    RawPtr {
        mutable: bool,
        inner: Box<Type>,
        span: Span,
    },
    Array {
        elem: Box<Type>,
        len: String,
        len_span: Span,
        span: Span,
    },
    /// pointeur de fonction `fn(A, B) -> R` (sans capture) ; `extern fn(A) -> R`
    /// (`c_abi`) : pointeur vers une fonction d'ABI C (rappel C, nova.md §23.15)
    FnPtr {
        params: Vec<Type>,
        ret: Option<Box<Type>>,
        c_abi: bool,
        span: Span,
    },
    /// objet-interface `dyn Interface<A>` : toujours derrière une référence
    /// ou un pointeur (`&dyn I`, `&mut dyn I`, `Box<dyn I>`)
    Dyn {
        interface: Box<Type>,
        span: Span,
    },
}

impl Type {
    pub fn span(&self) -> Span {
        match self {
            Self::Void { span }
            | Self::Bool { span }
            | Self::Char { span }
            | Self::Int { span, .. }
            | Self::Float { span, .. }
            | Self::String { span }
            | Self::Str { span }
            | Self::SelfType { span }
            | Self::Ref { span, .. }
            | Self::RawPtr { span, .. }
            | Self::Array { span, .. }
            | Self::FnPtr { span, .. }
            | Self::Dyn { span, .. } => *span,
            Self::Path { path, .. } => path.span,
        }
    }
}

#[derive(Clone, Debug)]
pub enum TypeParam {
    Lifetime(Lifetime),
    /// `T` ou `T: Interface + Autre<A>` : le nom et ses bornes
    Ident(Identifier, Vec<Type>),
}

#[derive(Clone, Debug)]
pub enum TypeArg {
    Lifetime(Lifetime),
    Type(Type),
}
