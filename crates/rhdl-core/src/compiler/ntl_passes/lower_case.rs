use super::pass::Pass;

use crate::RHDLError;
use crate::compiler::ntl_passes::copy_groups::CopyGroups;
use crate::ntl::object::*;
use crate::ntl::spec::*;

pub struct LowerCase;

fn remove_case_with_equal_branches(copy_groups: &mut CopyGroups, op: &mut OpCode) {
    let OpCode::Case(case) = &op else {
        return;
    };
    let Some(first_guy) = case.entries.first() else {
        return;
    };
    if !case
        .entries
        .iter()
        .all(|entry| copy_groups.are_copies(entry.1, first_guy.1))
    {
        return;
    }
    // We have a case where all branches return the same value.
    *op = OpCode::Assign(Assign {
        lhs: case.lhs,
        rhs: first_guy.1,
    });
}

fn lower_case(op: &mut OpCode) {
    let OpCode::Case(case) = op else { return };
    if case.entries.len() != 2 {
        return;
    }
    if case.discriminant.len() != 1 {
        return;
    }
    let selector = case.discriminant[0];
    let arg0 = &case.entries[0];
    let arg1 = &case.entries[1];
    match (&arg0.0, &arg1.0) {
        (CaseEntry::Literal(l0), CaseEntry::Literal(l1)) => {
            if l0.is_ones() && l1.is_zero() {
                *op = OpCode::Select(Select {
                    lhs: case.lhs,
                    selector,
                    true_case: arg0.1,
                    false_case: arg1.1,
                });
            } else if l0.is_zero() && l1.is_ones() {
                *op = OpCode::Select(Select {
                    lhs: case.lhs,
                    selector,
                    true_case: arg1.1,
                    false_case: arg0.1,
                });
            }
        }
        (CaseEntry::Literal(l0), CaseEntry::WildCard) => {
            if l0.is_ones() {
                *op = OpCode::Select(Select {
                    lhs: case.lhs,
                    selector,
                    true_case: arg0.1,
                    false_case: arg1.1,
                });
            } else if l0.is_zero() {
                *op = OpCode::Select(Select {
                    lhs: case.lhs,
                    selector,
                    true_case: arg1.1,
                    false_case: arg0.1,
                });
            }
        }
        _ => {}
    }
}

impl Pass for LowerCase {
    fn description() -> &'static str {
        "Lower Case opcodes where possible"
    }

    fn run(mut input: Object) -> Result<Object, RHDLError> {
        let mut copy_groups = CopyGroups::new(&input);
        input.ops.iter_mut().for_each(|lop| {
            lower_case(&mut lop.op);
            remove_case_with_equal_branches(&mut copy_groups, &mut lop.op);
        });
        Ok(input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        BitX, Kind,
        ast::{SourceLocation, ast_impl::FunctionId, ast_impl::NodeId},
        compiler::optimize_ntl,
        types::bit_string::BitString,
    };

    fn details() -> WireDetails {
        WireDetails {
            source_details: None,
            kind: Kind::Bits(1),
            bit: 0,
        }
    }

    fn reg(object: &mut Object) -> Wire {
        object.symtab.reg((), details())
    }

    fn lit(object: &mut Object, value: BitX) -> Wire {
        object.symtab.lit(value, details())
    }

    fn object_with_inputs<const N: usize>() -> (Object, [Wire; N]) {
        let mut object = Object::default();
        let inputs = std::array::from_fn(|_| reg(&mut object));
        object.inputs = vec![inputs.iter().copied().filter_map(Wire::reg).collect()];
        (object, inputs)
    }

    fn push(object: &mut Object, op: OpCode) {
        object.ops.push(LocatedOpCode { op, loc: None });
    }

    /// An entry for each arm, numbered from zero, with one discriminant bit per wire.
    fn case_op(lhs: Wire, discriminant: &[Wire], arms: &[Wire]) -> OpCode {
        let pattern = |ndx: usize| {
            BitString::Unsigned(
                (0..discriminant.len())
                    .map(|bit| BitX::from((ndx >> bit) & 1 == 1))
                    .collect(),
            )
        };
        OpCode::Case(Case {
            lhs,
            discriminant: discriminant.to_vec(),
            entries: arms
                .iter()
                .enumerate()
                .map(|(ndx, &arm)| (CaseEntry::Literal(pattern(ndx)), arm))
                .collect(),
        })
    }

    fn with_wildcard(op: OpCode, arm: Wire) -> OpCode {
        let OpCode::Case(mut case) = op else {
            panic!("Expected a case")
        };
        case.entries.push((CaseEntry::WildCard, arm));
        OpCode::Case(case)
    }

    fn select_op(lhs: Wire, selector: Wire, true_case: Wire, false_case: Wire) -> OpCode {
        OpCode::Select(Select {
            lhs,
            selector,
            true_case,
            false_case,
        })
    }

    fn lower(object: Object) -> Vec<OpCode> {
        let object = LowerCase::run(object).unwrap();
        object.ops.into_iter().map(|lop| lop.op).collect()
    }

    /// The optimized object only copies its first input to its only output.
    fn assert_output_is_first_input(object: &Object) {
        let only_copies = object
            .ops
            .iter()
            .all(|lop| matches!(lop.op, OpCode::Assign(_)));
        assert!(only_copies, "{object:?}");
        let input = Wire::Register(object.inputs[0][0]);
        let [output] = object.outputs[..] else {
            panic!("Expected one output: {object:?}")
        };
        assert!(
            CopyGroups::new(object).are_copies(output, input),
            "{object:?}"
        );
    }

    #[test]
    fn equal_arms_become_an_assign() {
        for arm_count in 1..=4 {
            let (mut object, [a, s0, s1]) = object_with_inputs();
            let out = reg(&mut object);
            push(&mut object, case_op(out, &[s0, s1], &vec![a; arm_count]));
            assert_eq!(lower(object), [assign(out, a)], "{arm_count} arms");
        }
    }

    #[test]
    fn equal_arms_with_a_wildcard_become_an_assign() {
        let (mut object, [a, s0, s1]) = object_with_inputs();
        let out = reg(&mut object);
        let op = with_wildcard(case_op(out, &[s0, s1], &[a, a]), a);
        push(&mut object, op);
        assert_eq!(lower(object), [assign(out, a)]);
    }

    #[test]
    fn equal_literal_arms_become_an_assign() {
        for value in [BitX::Zero, BitX::One, BitX::X] {
            let (mut object, [s0, s1]) = object_with_inputs();
            let out = reg(&mut object);
            let arm = lit(&mut object, value);
            push(&mut object, case_op(out, &[s0, s1], &[arm; 3]));
            assert_eq!(lower(object), [assign(out, arm)]);
        }
    }

    #[test]
    fn one_different_arm_keeps_the_case() {
        for different in 0..3 {
            let (mut object, [a, b, s0, s1]) = object_with_inputs();
            let out = reg(&mut object);
            let mut arms = [a; 3];
            arms[different] = b;
            let op = case_op(out, &[s0, s1], &arms);
            push(&mut object, op.clone());
            assert_eq!(lower(object), [op], "arm {different}");
        }
    }

    #[test]
    fn a_different_wildcard_arm_keeps_the_case() {
        let (mut object, [a, b, s0, s1]) = object_with_inputs();
        let out = reg(&mut object);
        let op = with_wildcard(case_op(out, &[s0, s1], &[a, a]), b);
        push(&mut object, op.clone());
        assert_eq!(lower(object), [op]);
    }

    #[test]
    fn a_case_with_no_arms_is_unchanged() {
        let (mut object, [s0, s1]) = object_with_inputs();
        let out = reg(&mut object);
        let op = case_op(out, &[s0, s1], &[]);
        push(&mut object, op.clone());
        assert_eq!(lower(object), [op]);
    }

    #[test]
    fn only_the_reducible_op_changes_and_it_keeps_its_location() {
        let loc = Some(SourceLocation {
            func: FunctionId::from(1),
            node: NodeId::new(7),
        });
        let (mut object, [a, b, s0, s1]) = object_with_inputs();
        let [out0, out1, out2] = std::array::from_fn(|_| reg(&mut object));
        let mixed = case_op(out0, &[s0, s1], &[a, b, a]);
        let select = select_op(out2, s0, a, a);
        push(&mut object, mixed.clone());
        object.ops.push(LocatedOpCode {
            op: case_op(out1, &[s0, s1], &[b; 3]),
            loc,
        });
        push(&mut object, select.clone());
        let object = LowerCase::run(object).unwrap();
        assert_eq!(object.ops[1].loc, loc);
        let ops = object.ops.into_iter().map(|lop| lop.op).collect::<Vec<_>>();
        assert_eq!(ops, [mixed, assign(out1, b), select]);
    }

    #[test]
    fn two_way_case_with_equal_arms_is_removed() {
        let (mut object, [a, s]) = object_with_inputs();
        let out = reg(&mut object);
        push(&mut object, case_op(out, &[s], &[a, a]));
        object.outputs = vec![out];
        assert_output_is_first_input(&optimize_ntl(object).unwrap());
    }

    #[test]
    fn arms_that_are_copies_of_one_wire_are_equal() {
        let (mut object, [a, s0, s1]) = object_with_inputs();
        let [copy, copy_of_copy, out] = std::array::from_fn(|_| reg(&mut object));
        push(
            &mut object,
            case_op(out, &[s0, s1], &[a, copy, copy_of_copy]),
        );
        push(&mut object, assign(copy_of_copy, copy));
        push(&mut object, assign(copy, a));
        object.outputs = vec![out];
        assert_output_is_first_input(&optimize_ntl(object).unwrap());
    }

    /// The pass must see through the copies itself, without another pass merging them.
    #[test]
    fn arms_that_are_copies_become_an_assign() {
        let (mut object, [a, s0, s1]) = object_with_inputs();
        let [copy, copy_of_copy, out] = std::array::from_fn(|_| reg(&mut object));
        let copies = [assign(copy, a), assign(copy_of_copy, copy)];
        for op in copies.clone() {
            push(&mut object, op);
        }
        push(
            &mut object,
            case_op(out, &[s0, s1], &[copy_of_copy, a, copy]),
        );
        let [first, second] = copies;
        assert_eq!(lower(object), [first, second, assign(out, copy_of_copy)]);
    }

    #[test]
    fn arms_with_separate_literals_of_one_value_are_equal() {
        let (mut object, [s0, s1]) = object_with_inputs();
        let out = reg(&mut object);
        let arms: [Wire; 3] = std::array::from_fn(|_| lit(&mut object, BitX::One));
        assert_ne!(arms[0], arms[1]);
        push(&mut object, case_op(out, &[s0, s1], &arms));
        object.outputs = vec![out];
        let object = optimize_ntl(object).unwrap();
        assert!(object.ops.is_empty(), "{object:?}");
        assert_eq!(object.bitx(object.outputs[0]), Some(BitX::One));
    }

    /// The shape found in the AXI read switch. Only the innermost case has equal
    /// arms to begin with, and `innermost_arm` is the last of them. The selector
    /// above it reads the output, so there is a loop until everything collapses.
    fn nested_case_in_a_loop(innermost_arm: fn(a: Wire, b: Wire) -> Wire) -> Object {
        let (mut object, [a, b, s0, s1, t0, t1, u]) = object_with_inputs();
        let [inner, middle, upper, outer, not_outer] = std::array::from_fn(|_| reg(&mut object));
        push(&mut object, case_op(outer, &[s0, s1], &[a, upper, a]));
        push(&mut object, select_op(upper, u, middle, a));
        push(&mut object, select_op(middle, not_outer, inner, a));
        push(
            &mut object,
            case_op(inner, &[t0, t1], &[a, a, innermost_arm(a, b)]),
        );
        push(
            &mut object,
            OpCode::Not(Not {
                lhs: not_outer,
                arg: outer,
            }),
        );
        object.outputs = vec![outer];
        object
    }

    #[test]
    fn nested_equal_arms_collapse_and_break_a_false_loop() {
        let object = nested_case_in_a_loop(|a, _b| a);
        assert_output_is_first_input(&optimize_ntl(object).unwrap());
    }

    #[test]
    fn a_real_loop_through_a_case_is_still_reported() {
        let object = nested_case_in_a_loop(|_a, b| b);
        let Err(err) = optimize_ntl(object) else {
            panic!("Expected a logic loop");
        };
        assert!(format!("{err:?}").contains("NetLoopError"), "{err:?}");
    }

    /// This used to panic, as the copies were deleted before the loop was reported.
    #[test]
    fn a_loop_of_copies_is_reported() {
        let (mut object, []) = object_with_inputs();
        let [a, b] = std::array::from_fn(|_| reg(&mut object));
        push(&mut object, assign(a, b));
        push(&mut object, assign(b, a));
        object.outputs = vec![a];
        let Err(err) = optimize_ntl(object) else {
            panic!("Expected a logic loop");
        };
        assert!(format!("{err:?}").contains("NetLoopError"), "{err:?}");
    }
}
