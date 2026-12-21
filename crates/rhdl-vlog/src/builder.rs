//! Builder functions for constructing Verilog AST nodes
//!
//! This module provides convenient constructor functions for building Verilog AST structures
//! with idiomatic Rust patterns. Functions follow these conventions:
//! - Expression constructors return `Expr`
//! - Statement constructors (suffixed with `_stmt`) return `StmtKind`
//! - Struct constructors return the specific struct type
//! - Collection parameters use `impl IntoIterator<Item=T>` for flexibility
//! - `impl From` traits provide idiomatic conversions for common cases

use syn::parse_quote;

use crate::{
    atoms::{ConstExpr, NegEdgeSensitivity, PosEdgeSensitivity, Sensitivity, SensitivityList},
    expr::{
        ExprBinary, ExprDynIndexInner, ExprFunction, ExprIndexAddress, ExprReplica,
        ExprReplicaInner, ExprTernary, ExprUnary,
    },
    stmt::{
        Always, Assign, AssignTarget, Block, Case, CaseItem, CaseLine, ConcatAssign, Connection,
        ContinuousAssign, Delay, DynamicSplice, ElseBranch, FunctionCall, If, Instance, LocalParam,
        NonblockAssign, StmtKind,
    },
    *,
};

/// Bit range specification in Verilog HDL: `start:end`
#[must_use]
pub fn bit_range(start: u32, end: u32) -> BitRange {
    BitRange { start, end }
}

/// Width specification in Verilog HDL: `[bit_range]`
#[must_use]
pub fn width_spec(bit_range: BitRange) -> WidthSpec {
    WidthSpec { bit_range }
}

/// Signed width specification in Verilog HDL: `signed width_spec`
#[must_use]
pub fn signed_width_spec(width_spec: WidthSpec) -> SignedWidth {
    SignedWidth::Signed(width_spec)
}

/// Unsigned width specification in Verilog HDL: `width_spec`
#[must_use]
pub fn unsigned_width_spec(width_spec: WidthSpec) -> SignedWidth {
    SignedWidth::Unsigned(width_spec)
}

/// Construct a declaration kind with an optional width.
#[must_use]
pub fn decl_kind(name: &str, width: Option<SignedWidth>) -> DeclKind {
    DeclKind {
        name: name.to_string(),
        width,
    }
}

/// Construct a connection for module instantiation.
#[must_use]
pub fn connection(target: &str, local: Expr) -> Connection {
    Connection {
        target: target.to_string(),
        local: Box::new(local),
    }
}

/// A literal value in Verilog HDL.
#[must_use]
pub fn lit_verilog(width: u32, value: &str) -> LitVerilog {
    LitVerilog {
        width,
        value: value.to_string(),
    }
}

/// Create an unsigned width specification from a bit width.
#[must_use]
pub fn unsigned_width(width: usize) -> SignedWidth {
    SignedWidth::Unsigned(WidthSpec {
        bit_range: BitRange {
            start: 0,
            end: width as u32 - 1,
        },
    })
}

/// Create a signed width specification from a bit width.
#[must_use]
pub fn signed_width(width: usize) -> SignedWidth {
    SignedWidth::Signed(WidthSpec {
        bit_range: BitRange {
            start: 0,
            end: width as u32 - 1,
        },
    })
}

// =============================================================================
// Impl From traits for idiomatic conversions
// =============================================================================

/// Convert a string slice into an expression identifier.
impl From<&str> for Expr {
    fn from(name: &str) -> Self {
        Expr::Ident(name.to_string())
    }
}

/// Convert a String into an expression identifier.
impl From<String> for Expr {
    fn from(name: String) -> Self {
        Expr::Ident(name)
    }
}

/// Convert a `LitVerilog` into an expression constant.
impl From<LitVerilog> for Expr {
    fn from(value: LitVerilog) -> Self {
        Expr::Constant(value)
    }
}

/// Convert a `StmtKind` into a `Stmt`.
impl From<StmtKind> for Stmt {
    fn from(kind: StmtKind) -> Self {
        Stmt { kind }
    }
}

/// Convert a `Stmt` into an `Initial` block.
impl From<Stmt> for Initial {
    fn from(statement: Stmt) -> Self {
        Initial { statement }
    }
}

/// Convert a u64 into a Delay statement.
impl From<u64> for Delay {
    fn from(length: u64) -> Self {
        Delay { length }
    }
}

/// Convert a `Stmt` into an `ElseBranch`.
impl From<Stmt> for ElseBranch {
    fn from(stmt: Stmt) -> Self {
        ElseBranch {
            stmt: Box::new(stmt),
        }
    }
}

/// Convert a `BitRange` into a `WidthSpec`.
impl From<BitRange> for WidthSpec {
    fn from(bit_range: BitRange) -> Self {
        WidthSpec { bit_range }
    }
}

/// Convert a `WidthSpec` into an unsigned `SignedWidth`.
impl From<WidthSpec> for SignedWidth {
    fn from(width_spec: WidthSpec) -> Self {
        SignedWidth::Unsigned(width_spec)
    }
}

/// Convert a `std::ops::Range<usize>` into a `BitRange`.
impl From<std::ops::Range<usize>> for BitRange {
    fn from(value: std::ops::Range<usize>) -> Self {
        BitRange {
            start: value.start as u32,
            end: value.end.saturating_sub(1) as u32,
        }
    }
}

// Declaration constructors

/// Creates a declaration in Verilog HDL.
#[must_use]
pub fn declaration(kind: HDLKind, signed_width: Option<SignedWidth>, name: &str) -> Declaration {
    Declaration {
        kind,
        signed_width,
        name: name.to_string(),
    }
}

/// Creates a wire declaration in Verilog HDL.
#[must_use]
pub fn wire_decl(name: &str, width: SignedWidth) -> Declaration {
    Declaration {
        kind: HDLKind::Wire,
        signed_width: Some(width),
        name: name.to_string(),
    }
}

/// Creates a reg declaration in Verilog HDL.
#[must_use]
pub fn reg_decl(name: &str, width: SignedWidth) -> Declaration {
    Declaration {
        kind: HDLKind::Reg,
        signed_width: Some(width),
        name: name.to_string(),
    }
}

/// Creates a declaration list in Verilog HDL.
pub fn declaration_list(
    kind: HDLKind,
    signed_width: Option<SignedWidth>,
    items: impl IntoIterator<Item = DeclKind>,
) -> DeclarationList {
    DeclarationList {
        kind,
        signed_width,
        items: items.into_iter().collect(),
    }
}

/// Creates a port in Verilog HDL.
#[must_use]
pub fn port(direction: Direction, decl: Declaration) -> Port {
    Port { direction, decl }
}

/// Creates a positive edge sensitivity in Verilog HDL.
#[must_use]
pub fn posedge(ident: &str) -> PosEdgeSensitivity {
    PosEdgeSensitivity {
        ident: ident.to_string(),
    }
}

/// Creates a negative edge sensitivity in Verilog HDL.
#[must_use]
pub fn negedge(ident: &str) -> NegEdgeSensitivity {
    NegEdgeSensitivity {
        ident: ident.to_string(),
    }
}

/// Creates a sensitivity list in Verilog HDL.
pub fn sensitivity_list(elements: impl IntoIterator<Item = Sensitivity>) -> SensitivityList {
    SensitivityList {
        elements: elements.into_iter().collect(),
    }
}

/// Create a port if the number of bits is non-zero.
#[must_use]
pub fn maybe_port_wire(dir: Direction, num_bits: usize, name: &str) -> Option<Port> {
    (num_bits != 0).then(|| Port {
        direction: dir,
        decl: Declaration {
            kind: HDLKind::Wire,
            name: name.into(),
            signed_width: Some(unsigned_width(num_bits)),
        },
    })
}

/// Create a wire declaration if the number of bits is non-zero.
#[must_use]
pub fn maybe_decl_wire(num_bits: usize, name: &str) -> Option<Declaration> {
    (num_bits != 0).then(|| Declaration {
        kind: HDLKind::Wire,
        name: name.into(),
        signed_width: Some(unsigned_width(num_bits)),
    })
}

/// Create a reg declaration if the number of bits is non-zero.
#[must_use]
pub fn maybe_decl_reg(num_bits: usize, name: &str) -> Option<Declaration> {
    (num_bits != 0).then(|| Declaration {
        kind: HDLKind::Reg,
        name: name.into(),
        signed_width: Some(unsigned_width(num_bits)),
    })
}

/// Create a connection if the specified range is non-empty.
#[must_use]
pub fn maybe_connect(
    target: &str,
    source: &str,
    range: std::ops::Range<usize>,
) -> Option<Connection> {
    (range.start != range.end).then(|| {
        let target = format_ident!("{target}");
        let source = format_ident!("{source}");
        let range: BitRange = range.into();
        parse_quote!(.#target(#source[#range]))
    })
}

// =============================================================================
// Expression constructor functions
// =============================================================================

/// Creates a repeat expression {count{target}}
#[must_use]
pub fn repeat(target: Expr, count: usize) -> Expr {
    Expr::Replica(ExprReplica {
        inner: ExprReplicaInner {
            count: count as u32,
            concatenation: ExprConcat {
                elements: vec![target],
            },
        },
    })
}

/// Creates a single bit index expression `target[bit]`
#[must_use]
pub fn index_bit(target: &str, bit: usize) -> Expr {
    Expr::Index(ExprIndex {
        target: target.to_string(),
        address: ExprIndexAddress {
            msb: Box::new(Expr::Literal(bit as i32)),
            lsb: None,
        },
    })
}

/// Creates a binary expression with an operator
#[must_use]
pub fn binary(op: BinaryOp, lhs: Expr, rhs: Expr) -> Expr {
    Expr::Binary(ExprBinary {
        lhs: Box::new(lhs),
        op,
        rhs: Box::new(rhs),
    })
}

/// Creates a unary expression with an operator
#[must_use]
pub fn unary(op: UnaryOp, expr: Expr) -> Expr {
    Expr::Unary(ExprUnary {
        op,
        arg: Box::new(expr),
    })
}

/// Creates a concatenation expression from multiple expressions
pub fn concatenate(args: impl IntoIterator<Item = Expr>) -> Expr {
    Expr::Concat(ExprConcat {
        elements: args.into_iter().collect(),
    })
}

/// Creates an index expression for array/bit access
#[must_use]
pub fn index_expr(target: &str, msb: Expr, lsb: Option<Box<Expr>>) -> Expr {
    Expr::Index(ExprIndex {
        target: target.to_string(),
        address: ExprIndexAddress {
            msb: Box::new(msb),
            lsb,
        },
    })
}

/// Create an index expression from a range (non-inclusive)
#[must_use]
pub fn index_range(target: &str, range: std::ops::Range<usize>) -> Expr {
    Expr::Index(ExprIndex {
        target: target.to_string(),
        address: ExprIndexAddress {
            msb: Box::new(Expr::Literal((range.end - 1) as i32)),
            lsb: Some(Box::new(Expr::Literal(range.start as i32))),
        },
    })
}

/// Creates a ternary expression (condition ? `true_expr` : `false_expr`)
#[must_use]
pub fn ternary(condition: Expr, true_expr: Expr, false_expr: Expr) -> Expr {
    Expr::Ternary(ExprTernary {
        lhs: Box::new(condition),
        mhs: Box::new(true_expr),
        rhs: Box::new(false_expr),
    })
}

/// Creates a function call expression
pub fn function_expr(name: &str, args: impl IntoIterator<Item = Expr>) -> Expr {
    Expr::Function(ExprFunction {
        name: name.to_string(),
        args: args.into_iter().collect(),
    })
}

/// Creates a parenthesized expression
#[must_use]
pub fn paren(expr: Expr) -> Expr {
    Expr::Paren(Box::new(expr))
}

/// Creates a dynamic index expression
#[must_use]
pub fn dyn_index(target: &str, base: Expr, op: DynOp, width: Expr) -> Expr {
    Expr::DynIndex(ExprDynIndex {
        target: target.to_string(),
        address: ExprDynIndexInner {
            base: Box::new(base),
            op,
            width: Box::new(width),
        },
    })
}

/// Creates a replica expression {count{expr}}
#[must_use]
pub fn replica_expr(count: u32, inner: ExprConcat) -> Expr {
    Expr::Replica(ExprReplica {
        inner: ExprReplicaInner {
            count,
            concatenation: inner,
        },
    })
}

/// Creates a literal integer expression
#[must_use]
pub fn literal(value: i32) -> Expr {
    Expr::Literal(value)
}

/// Creates a string expression
#[must_use]
pub fn string_expr(value: &str) -> Expr {
    Expr::String(value.to_string())
}

/// Creates a case line in Verilog HDL.
#[must_use]
pub fn case_line(item: CaseItem, stmt: Stmt) -> CaseLine {
    CaseLine {
        item,
        stmt: Box::new(stmt),
    }
}

// =============================================================================
// Statement constructor functions
// =============================================================================

/// Creates an assign target from an identifier
#[must_use]
pub fn target_name(name: &str) -> AssignTarget {
    AssignTarget::Ident(name.to_string())
}

/// Creates an assign statement
#[must_use]
pub fn assign_stmt(target: AssignTarget, rhs: Expr) -> StmtKind {
    StmtKind::Assign(Assign {
        target,
        rhs: Box::new(rhs),
    })
}

/// Creates a function call statement
pub fn function_call_stmt(name: &str, args: impl IntoIterator<Item = Expr>) -> StmtKind {
    StmtKind::FunctionCall(FunctionCall {
        name: name.to_string(),
        args: args.into_iter().collect(),
    })
}

/// Creates a delay statement
#[must_use]
pub fn delay_stmt(length: u64) -> StmtKind {
    StmtKind::Delay(Delay { length })
}

/// Creates a nonblocking assign statement
#[must_use]
pub fn nonblock_assign_stmt(target: AssignTarget, rhs: Expr) -> StmtKind {
    StmtKind::NonblockAssign(NonblockAssign {
        target,
        rhs: Box::new(rhs),
    })
}

/// Creates a case statement
pub fn case_stmt(discriminant: Expr, lines: impl IntoIterator<Item = CaseLine>) -> StmtKind {
    StmtKind::Case(Case {
        discriminant: Box::new(discriminant),
        lines: lines.into_iter().collect(),
    })
}

/// Creates a local parameter declaration
#[must_use]
pub fn local_param_stmt(target: &str, rhs: ConstExpr) -> StmtKind {
    StmtKind::LocalParam(LocalParam {
        target: target.to_string(),
        rhs,
    })
}

/// Creates a continuous assign statement
#[must_use]
pub fn continuous_assign_stmt(target: AssignTarget, rhs: Expr) -> StmtKind {
    StmtKind::ContinuousAssign(ContinuousAssign {
        assign: Assign {
            target,
            rhs: Box::new(rhs),
        },
    })
}

/// Creates a block statement (begin...end)
pub fn block_stmt(body: impl IntoIterator<Item = Stmt>) -> StmtKind {
    StmtKind::Block(Block {
        body: body.into_iter().collect(),
    })
}

/// Creates an instance statement for module instantiation
pub fn instance_stmt(
    module: &str,
    instance_name: &str,
    connections: impl IntoIterator<Item = Connection>,
) -> StmtKind {
    StmtKind::Instance(Instance {
        module: module.to_string(),
        parameters: vec![],
        instance: instance_name.to_string(),
        connections: connections.into_iter().collect(),
    })
}

/// Creates a concat assign statement
#[must_use]
pub fn concat_assign_stmt(target: ExprConcat, rhs: Expr) -> StmtKind {
    StmtKind::ConcatAssign(ConcatAssign {
        target,
        rhs: Box::new(rhs),
    })
}

/// Creates a dynamic splice statement
#[must_use]
pub fn dynamic_splice_stmt(lhs: ExprDynIndex, rhs: Expr) -> StmtKind {
    StmtKind::DynamicSplice(DynamicSplice {
        lhs: Box::new(lhs),
        rhs: Box::new(rhs),
    })
}

/// Creates an if statement  
#[must_use]
pub fn if_stmt(condition: Expr, true_stmt: Stmt, else_branch: Option<ElseBranch>) -> StmtKind {
    StmtKind::If(If {
        condition: Box::new(condition),
        true_stmt: Box::new(true_stmt),
        else_branch,
    })
}

/// Creates an always statement
#[must_use]
pub fn always_stmt(sensitivity: SensitivityList, body: Stmt) -> StmtKind {
    StmtKind::Always(Always {
        sensitivity,
        body: Box::new(body),
    })
}

/// Creates a no-operation statement
#[must_use]
pub fn noop_stmt() -> StmtKind {
    StmtKind::Noop
}

/// Creates a function call statement
pub fn function_call(name: &str, args: impl IntoIterator<Item = Expr>) -> FunctionCall {
    FunctionCall {
        name: name.to_string(),
        args: args.into_iter().collect(),
    }
}

/// Creates a module list in Verilog HDL.
pub fn module_list(modules: impl IntoIterator<Item = ModuleDef>) -> ModuleList {
    ModuleList {
        modules: modules.into_iter().collect(),
    }
}

/// Creates a module definition in Verilog HDL.
pub fn module_def(
    name: &str,
    args: impl IntoIterator<Item = Port>,
    items: impl IntoIterator<Item = Item>,
) -> ModuleDef {
    ModuleDef {
        name: name.to_string(),
        args: args.into_iter().collect(),
        items: items.into_iter().collect(),
    }
}

/// Creates a function definition in Verilog HDL.
pub fn function_def(
    signed_width: SignedWidth,
    name: &str,
    args: impl IntoIterator<Item = Port>,
    items: impl IntoIterator<Item = Item>,
) -> FunctionDef {
    FunctionDef {
        signed_width,
        name: name.to_string(),
        args: args.into_iter().collect(),
        items: items.into_iter().collect(),
    }
}
