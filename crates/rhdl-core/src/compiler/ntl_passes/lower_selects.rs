use super::pass::Pass;

use crate::BitX;
use crate::RHDLError;
use crate::compiler::ntl_passes::copy_groups::CopyGroups;
use crate::ntl::object::*;
use crate::ntl::spec::*;

pub struct LowerSelects;

fn rewrite_select_with_hardwired_selector(object: &Object, op: &mut OpCode) {
    let OpCode::Select(select) = &op else {
        return;
    };
    let Some(bitx) = object.bitx(select.selector) else {
        return;
    };
    let Some(sel) = bitx.to_bool() else {
        return;
    };
    *op = OpCode::Assign(Assign {
        lhs: select.lhs,
        rhs: if sel {
            select.true_case
        } else {
            select.false_case
        },
    });
}

fn rewrite_select_with_equal_branches(copy_groups: &mut CopyGroups, op: &mut OpCode) {
    let OpCode::Select(select) = &op else {
        return;
    };
    if !copy_groups.are_copies(select.false_case, select.true_case) {
        return;
    }
    *op = OpCode::Assign(Assign {
        lhs: select.lhs,
        rhs: select.true_case,
    });
}

fn rewrite_select_with_not(object: &Object, op: &mut OpCode) {
    let OpCode::Select(select) = &op else {
        return;
    };
    let Some(BitX::One) = object.bitx(select.false_case) else {
        return;
    };
    let Some(BitX::Zero) = object.bitx(select.true_case) else {
        return;
    };
    *op = OpCode::Not(Not {
        lhs: select.lhs,
        arg: select.selector,
    });
}

// a <- s ? b : X
// a <- b
fn rewrite_select_with_dont_care_in_false(object: &Object, op: &mut OpCode) {
    let OpCode::Select(select) = &op else {
        return;
    };
    let Some(BitX::X) = object.bitx(select.false_case) else {
        return;
    };
    *op = OpCode::Assign(Assign {
        lhs: select.lhs,
        rhs: select.true_case,
    });
}

// a <- s ? X : b
// a <- b
fn rewrite_select_with_dont_care_in_true(object: &Object, op: &mut OpCode) {
    let OpCode::Select(select) = &op else {
        return;
    };
    let Some(BitX::X) = object.bitx(select.true_case) else {
        return;
    };
    *op = OpCode::Assign(Assign {
        lhs: select.lhs,
        rhs: select.false_case,
    });
}

fn rewrite_select_with_assign(object: &Object, op: &mut OpCode) {
    let OpCode::Select(select) = &op else {
        return;
    };
    let Some(BitX::Zero) = object.bitx(select.false_case) else {
        return;
    };
    let Some(BitX::One) = object.bitx(select.true_case) else {
        return;
    };
    *op = OpCode::Assign(Assign {
        lhs: select.lhs,
        rhs: select.selector,
    });
}

fn rewrite_select_with_zero_false(object: &Object, op: &mut OpCode) {
    let OpCode::Select(select) = &op else {
        return;
    };
    let Some(BitX::Zero) = object.bitx(select.false_case) else {
        return;
    };
    *op = OpCode::Binary(Binary {
        op: BinaryOp::And,
        lhs: select.lhs,
        arg1: select.selector,
        arg2: select.true_case,
    });
}

fn lower_select(copy_groups: &mut CopyGroups, input: &Object, op: &mut OpCode) {
    rewrite_select_with_equal_branches(copy_groups, op);
    rewrite_select_with_hardwired_selector(input, op);
    rewrite_select_with_not(input, op);
    rewrite_select_with_assign(input, op);
    rewrite_select_with_dont_care_in_false(input, op);
    rewrite_select_with_dont_care_in_true(input, op);
    rewrite_select_with_zero_false(input, op);
}

impl Pass for LowerSelects {
    fn description() -> &'static str {
        "Lower Select opcodes where possible"
    }

    fn run(mut input: Object) -> Result<Object, RHDLError> {
        let mut copy_groups = CopyGroups::new(&input);
        let mut ops = std::mem::take(&mut input.ops);
        ops.iter_mut().for_each(|lop| {
            lower_select(&mut copy_groups, &input, &mut lop.op);
        });
        input.ops = ops;
        Ok(input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;

    fn details() -> WireDetails {
        WireDetails {
            source_details: None,
            kind: Kind::Bits(1),
            bit: 0,
        }
    }

    fn regs<const N: usize>(object: &mut Object) -> [Wire; N] {
        std::array::from_fn(|_| object.symtab.reg((), details()))
    }

    fn push(object: &mut Object, op: OpCode) {
        object.ops.push(LocatedOpCode { op, loc: None });
    }

    /// Lower `out <- s ? x : y`, where `x` is a copy of `a` and `y` is a copy of `source`.
    fn lower_with_copies(source: fn(a: Wire, b: Wire) -> Wire) -> (OpCode, OpCode, OpCode) {
        let mut object = Object::default();
        let [a, b, s, x, y, out] = regs(&mut object);
        object.inputs = vec![[a, b, s].into_iter().filter_map(Wire::reg).collect()];
        object.outputs = vec![out];
        let select = OpCode::Select(Select {
            lhs: out,
            selector: s,
            true_case: x,
            false_case: y,
        });
        push(&mut object, assign(x, a));
        push(&mut object, assign(y, source(a, b)));
        push(&mut object, select.clone());
        let mut object = LowerSelects::run(object).unwrap();
        assert_eq!(object.ops.len(), 3);
        (object.ops.pop().unwrap().op, select, assign(out, x))
    }

    #[test]
    fn branches_that_are_copies_of_one_wire_are_equal() {
        let (lowered, _, copy) = lower_with_copies(|a, _b| a);
        assert_eq!(lowered, copy);
    }

    #[test]
    fn branches_that_are_copies_of_different_wires_keep_the_select() {
        let (lowered, select, _) = lower_with_copies(|_a, b| b);
        assert_eq!(lowered, select);
    }
}
