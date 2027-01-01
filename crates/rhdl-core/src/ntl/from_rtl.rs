use std::collections::BTreeSet;
use std::collections::HashMap;
use std::sync::Arc;

use crate::BitX;
use crate::ast::SourceLocation;
use crate::ntl;
use crate::ntl::object::WireDetails;
use crate::ntl::object::WireOrigin;
use crate::ntl::spec::Binary;
use crate::ntl::spec::Not;
use crate::ntl::spec::Select;
use crate::ntl::spec::Unary;
use crate::ntl::spec::Vector;
use crate::ntl::spec::Wire;
use crate::ntl::visit::visit_wires;
use crate::rhif::object::SourceDetails;
use crate::rtl;

use ntl::spec as bt;
use rtl::spec as tl;

struct NtlBuilder<'a> {
    object: &'a rtl::Object,
    btl: ntl::object::Object,
    operand_map: HashMap<tl::Operand, Vec<bt::Wire>>,
}

#[must_use]
pub fn build_ntl_from_rtl(object: &rtl::Object) -> ntl::object::Object {
    let mut bob = NtlBuilder::new(object);
    for lop in &object.ops {
        bob.op(lop);
    }
    let inputs = object
        .arguments
        .iter()
        .map(|x| match x {
            Some(id) => bob
                .operand(tl::Operand::Register(*id))
                .iter()
                .map(|x| match x {
                    bt::Wire::Register(rid) => *rid,
                    _ => panic!("Argument mapped to a constant!"),
                })
                .collect(),
            None => vec![],
        })
        .collect();
    let outputs = bob.operand(object.return_register);
    bob.btl.inputs = inputs;
    bob.btl.outputs = outputs;
    log::debug!("NTL built: {ntl:?}", ntl = bob.btl);
    bob.btl
}

impl<'a> NtlBuilder<'a> {
    fn new(object: &'a rtl::Object) -> Self {
        let btl = ntl::object::Object {
            code: object.symbols.source_set.clone(),
            name: object.name.as_str().into(),
            ..Default::default()
        };
        Self {
            object,
            btl,
            operand_map: HashMap::default(),
        }
    }
    fn reg(&mut self, details: impl Into<WireDetails>) -> Wire {
        self.btl.symtab.reg((), details.into())
    }
    fn lit(&mut self, value: BitX, details: impl Into<WireDetails>) -> Wire {
        self.btl.symtab.lit(value, details.into())
    }
    /// Add an op at the given location, and
    /// record the assigned locations for any registers written by this op.
    fn lop_assigned_at(
        &mut self,
        loc: SourceLocation,
        op: bt::OpCode,
        assigned_locations: Arc<[SourceLocation]>,
    ) {
        // Set the locations of registers written by this op to
        // the provided list
        visit_wires(&op, |sense, wire| {
            if sense.is_write()
                && let WireOrigin::Kernel {
                    source: _,
                    assigned_at,
                } = &mut self.btl.symtab[wire].origin
            {
                *assigned_at = assigned_locations.clone()
            }
        });
        self.btl
            .ops
            .push(ntl::object::LocatedOpCode { loc: Some(loc), op });
    }
    fn lop(&mut self, loc: SourceLocation, op: bt::OpCode) {
        self.lop_assigned_at(loc, op, Arc::new([loc]));
    }
    fn op(&mut self, lop: &rtl::object::LocatedOpCode) {
        // TODO - maybe keep the LocatedOpCode intact and
        // pass it to the children, or store it in `self`.
        let loc = lop.loc;
        match &lop.op {
            tl::OpCode::Noop => {}
            tl::OpCode::Assign(assign) => self.build_assign(loc, assign),
            tl::OpCode::Binary(binary) => self.build_binary(loc, binary),
            tl::OpCode::Case(case) => self.build_case(loc, case),
            tl::OpCode::Cast(cast) => self.build_cast(loc, cast),
            tl::OpCode::Concat(concat) => self.build_concat(loc, concat),
            tl::OpCode::Index(index) => self.build_index(loc, index),
            tl::OpCode::Select(select) => self.build_select(loc, select),
            tl::OpCode::Splice(splice) => self.build_splice(loc, splice),
            tl::OpCode::Unary(unary) => self.build_unary(loc, unary),
        }
    }
    fn operand(&mut self, operand: tl::Operand) -> Vec<bt::Wire> {
        if let Some(port) = self.operand_map.get(&operand) {
            return port.clone();
        }
        let kind = self.object.kind(operand);
        let details = &self.object.symtab[operand];
        let operands = match operand {
            tl::Operand::Literal(literal_id) => {
                let bs = &self.object.symtab[&literal_id];
                bs.iter()
                    .enumerate()
                    .map(|(ndx, &b)| {
                        let wd = WireDetails {
                            origin: WireOrigin::kernel(details),
                            kind,
                            bit: ndx,
                        };
                        self.lit(b, wd)
                    })
                    .collect::<Vec<_>>()
            }
            tl::Operand::Register(_) => {
                let reg = kind.bits();
                (0..reg)
                    .map(|ndx| {
                        let wd = WireDetails {
                            origin: WireOrigin::kernel(details),
                            kind,
                            bit: ndx,
                        };
                        self.reg(wd)
                    })
                    .collect::<Vec<_>>()
            }
        };
        self.operand_map.insert(operand, operands.clone());
        operands
    }
    fn build_assign(&mut self, loc: SourceLocation, assign: &tl::Assign) {
        let rhs = self.operand(assign.rhs);
        let lhs = self.operand(assign.lhs);
        for (&lhs, &rhs) in lhs.iter().zip(rhs.iter()) {
            self.lop(loc, bt::assign(lhs, rhs));
        }
    }
    fn build_binary(&mut self, loc: SourceLocation, binary: &tl::Binary) {
        let arg1 = self.operand(binary.arg1);
        let arg2 = self.operand(binary.arg2);
        let lhs = self.operand(binary.lhs);
        let signed = self.object.kind(binary.lhs).is_signed()
            || (self.object.kind(binary.arg1).is_signed()
                && self.object.kind(binary.arg2).is_signed());
        match classify_binary(binary.op) {
            BinOpClass::Bitwise(binop) => {
                for (&lhs, (&arg1, &arg2)) in lhs.iter().zip(arg1.iter().zip(arg2.iter())) {
                    self.lop(
                        loc,
                        bt::OpCode::Binary(Binary {
                            op: binop,
                            lhs,
                            arg1,
                            arg2,
                        }),
                    );
                }
            }
            BinOpClass::Vector(vectorop) => self.lop(
                loc,
                bt::OpCode::Vector(Vector {
                    op: vectorop,
                    lhs,
                    arg1,
                    arg2,
                    signed,
                }),
            ),
        }
    }
    /// Merge locations from multiple wires into a single list.
    ///
    /// When we have certain operators, like an if-then-else, we end
    /// up with structure like this:
    /// ```text
    /// let mut a = 0;
    /// if cond {
    ///   a = x
    /// } else {
    ///   a = y
    /// };
    /// ```
    /// At the NTL level, this will be represented as a select
    /// operator
    /// ```text
    /// r_a = select(cond, r_x, r_y)
    /// ```
    /// In this case, the register `r_a` is actually "written" at
    /// two locations, corresponding to the two assignments in the
    /// if-then-else.  When processing the `select` operation, we
    /// thus need to merge the locations where `r_x` and `r_y` were
    /// written into the output of the `select` operation to preserve
    /// context for the user.  This function provides a fallback
    /// location for constants (which don't record where they were
    /// assigned).
    ///
    /// Similarly, if we have a case statement, each bit of the output
    /// will merge from the corresponding bit of each arm of the case
    /// statement.
    fn merge_locations(
        &self,
        wires: impl IntoIterator<Item = Wire>,
        loc: SourceLocation,
    ) -> Arc<[SourceLocation]> {
        let mut assigned_locations = BTreeSet::new();
        for wire in wires {
            assigned_locations.extend(self.btl.locations_of(wire, loc).iter());
        }
        assigned_locations.into_iter().collect()
    }
    fn build_case(&mut self, loc: SourceLocation, case: &tl::Case) {
        let lhs = self.operand(case.lhs);
        let discriminant = self.operand(case.discriminant);
        let table = case
            .table
            .iter()
            .map(|(x, _)| {
                if let tl::CaseArgument::Literal(lit_id) = x {
                    bt::CaseEntry::Literal((&self.object.symtab[lit_id]).into())
                } else {
                    bt::CaseEntry::WildCard
                }
            })
            .collect::<Vec<_>>();
        let arguments = case
            .table
            .iter()
            .map(|(_, x)| self.operand(*x))
            .collect::<Vec<_>>();
        let num_bits = lhs.len();
        for bit in 0..num_bits {
            let entries = table
                .iter()
                .cloned()
                .zip(arguments.iter())
                .map(|(case_entry, argument)| (case_entry, argument[bit]))
                .collect();
            // Take the `bit` of each argument and merge their locations.
            let assigned_locations = self.merge_locations(arguments.iter().map(|x| x[bit]), loc);
            self.lop_assigned_at(
                loc,
                bt::OpCode::Case(bt::Case {
                    lhs: lhs[bit],
                    discriminant: discriminant.clone(),
                    entries,
                }),
                assigned_locations,
            );
        }
    }
    fn build_cast(&mut self, loc: SourceLocation, cast: &tl::Cast) {
        let lhs = self.operand(cast.lhs);
        let arg = self.operand(cast.arg);
        for (&lhs, &rhs) in lhs.iter().zip(arg.iter()) {
            self.lop(loc, bt::assign(lhs, rhs));
        }
        let lhs_signed = self.object.kind(cast.lhs).is_signed();
        let use_unsigned = matches!(cast.kind, tl::CastKind::Unsigned)
            || (matches!(cast.kind, tl::CastKind::Resize) && !lhs_signed);
        let details: SourceDetails = loc.into();
        let wd = WireDetails {
            origin: WireOrigin::kernel(&details),
            kind: self.object.kind(cast.arg),
            bit: 0,
        };
        let zero = self.lit(BitX::Zero, wd);
        if use_unsigned {
            for &lhs in lhs.iter().skip(arg.len()) {
                self.lop(loc, bt::assign(lhs, zero));
            }
        } else {
            let &msb = arg.last().unwrap();
            for &lhs in lhs.iter().skip(arg.len()) {
                self.lop(loc, bt::assign(lhs, msb));
            }
        }
    }
    fn build_concat(&mut self, loc: SourceLocation, concat: &tl::Concat) {
        let lhs = self.operand(concat.lhs);
        let args = concat
            .args
            .iter()
            .map(|x| self.operand(*x))
            .collect::<Vec<_>>();
        for (&lhs, &rhs) in lhs.iter().zip(args.iter().flatten()) {
            self.lop(loc, bt::assign(lhs, rhs));
        }
    }
    fn build_index(&mut self, loc: SourceLocation, index: &tl::Index) {
        let lhs = self.operand(index.lhs);
        let arg = self.operand(index.arg);
        for (&lhs, &rhs) in lhs.iter().zip(arg.iter().skip(index.bit_range.start)) {
            self.lop(loc, bt::assign(lhs, rhs));
        }
    }
    fn build_select(&mut self, loc: SourceLocation, select: &tl::Select) {
        let lhs = self.operand(select.lhs);
        let cond = self.operand(select.cond);
        let true_case = self.operand(select.true_value);
        let false_case = self.operand(select.false_value);
        for (&lhs, (&true_case, &false_case)) in
            lhs.iter().zip(true_case.iter().zip(false_case.iter()))
        {
            let assigned_locations = self.merge_locations([true_case, false_case], loc);
            self.lop_assigned_at(
                loc,
                bt::OpCode::Select(Select {
                    lhs,
                    selector: cond[0],
                    true_case,
                    false_case,
                }),
                assigned_locations,
            );
        }
    }
    fn build_splice(&mut self, loc: SourceLocation, splice: &tl::Splice) {
        let lhs = self.operand(splice.lhs);
        let orig = self.operand(splice.orig);
        let value = self.operand(splice.value);
        let lsb_iter = orig.iter().take(splice.bit_range.start);
        let center_iter = value.iter();
        let msb_iter = orig.iter().skip(splice.bit_range.end);
        let rhs = lsb_iter.chain(center_iter).chain(msb_iter);
        for (bit, (&lhs, &rhs)) in lhs.iter().zip(rhs).enumerate() {
            // TODO - once constant propagation does not lose source
            // location information, we can remove the special cases for constants.
            if splice.bit_range.contains(&bit) {
                self.lop(loc, bt::assign(lhs, rhs))
            } else if rhs.lit().is_some() {
                // A constant doesn't record where it was assigned, and it wasn't here.
                self.lop_assigned_at(loc, bt::assign(lhs, rhs), Arc::new([]));
            } else {
                self.lop_assigned_at(loc, bt::assign(lhs, rhs), self.btl.locations_of(rhs, loc));
            }
        }
    }
    fn build_unary(&mut self, loc: SourceLocation, unary: &tl::Unary) {
        let lhs = self.operand(unary.lhs);
        let arg = self.operand(unary.arg1);
        match classify_unary(unary.op) {
            UnaryOpClass::Not => {
                for (&lhs, arg) in lhs.iter().zip(arg) {
                    self.lop(loc, bt::OpCode::Not(Not { lhs, arg }));
                }
            }
            UnaryOpClass::Copy => {
                for (&lhs, arg) in lhs.iter().zip(arg) {
                    self.lop(loc, bt::assign(lhs, arg));
                }
            }
            UnaryOpClass::Unary(unary_op) => self.lop(
                loc,
                bt::OpCode::Unary(Unary {
                    op: unary_op,
                    lhs,
                    arg,
                }),
            ),
        }
    }
}

enum UnaryOpClass {
    Not,
    Copy,
    Unary(bt::UnaryOp),
}

fn classify_unary(op: tl::AluUnary) -> UnaryOpClass {
    match op {
        tl::AluUnary::Neg => UnaryOpClass::Unary(bt::UnaryOp::Neg),
        tl::AluUnary::Not => UnaryOpClass::Not,
        tl::AluUnary::All => UnaryOpClass::Unary(bt::UnaryOp::All),
        tl::AluUnary::Any => UnaryOpClass::Unary(bt::UnaryOp::Any),
        tl::AluUnary::Xor => UnaryOpClass::Unary(bt::UnaryOp::Xor),
        tl::AluUnary::Signed => UnaryOpClass::Copy,
        tl::AluUnary::Unsigned => UnaryOpClass::Copy,
        tl::AluUnary::Val => UnaryOpClass::Copy,
    }
}

enum BinOpClass {
    Bitwise(bt::BinaryOp),
    Vector(bt::VectorOp),
}

fn classify_binary(op: tl::AluBinary) -> BinOpClass {
    match op {
        tl::AluBinary::BitAnd => BinOpClass::Bitwise(bt::BinaryOp::And),
        tl::AluBinary::BitXor => BinOpClass::Bitwise(bt::BinaryOp::Xor),
        tl::AluBinary::BitOr => BinOpClass::Bitwise(bt::BinaryOp::Or),
        tl::AluBinary::Add => BinOpClass::Vector(bt::VectorOp::Add),
        tl::AluBinary::Sub => BinOpClass::Vector(bt::VectorOp::Sub),
        tl::AluBinary::Eq => BinOpClass::Vector(bt::VectorOp::Eq),
        tl::AluBinary::Mul => BinOpClass::Vector(bt::VectorOp::Mul),
        tl::AluBinary::Shl => BinOpClass::Vector(bt::VectorOp::Shl),
        tl::AluBinary::Shr => BinOpClass::Vector(bt::VectorOp::Shr),
        tl::AluBinary::Lt => BinOpClass::Vector(bt::VectorOp::Lt),
        tl::AluBinary::Le => BinOpClass::Vector(bt::VectorOp::Le),
        tl::AluBinary::Ne => BinOpClass::Vector(bt::VectorOp::Ne),
        tl::AluBinary::Ge => BinOpClass::Vector(bt::VectorOp::Ge),
        tl::AluBinary::Gt => BinOpClass::Vector(bt::VectorOp::Gt),
    }
}
