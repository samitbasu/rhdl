use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

use miette::LabeledSpan;

use crate::{
    RHDLError,
    circuit::path::{build_numbered_labels, find_shortest_path},
    common::symtab::RegisterId,
    compiler::mir::error::ICE,
    error::rhdl_error,
    ntl::{
        Object,
        error::NetLoopError,
        spec::{Wire, WireKind},
        visit::visit_wires,
    },
};

use super::pass::Pass;

#[derive(Default, Debug, Clone)]
pub struct ReorderInstructions {}

fn raise_cycle_error(input: &Object, elements: Vec<LabeledSpan>) -> RHDLError {
    rhdl_error(NetLoopError {
        src: input.code.source(),
        elements,
    })
}

impl Pass for ReorderInstructions {
    fn run(mut input: Object) -> Result<Object, RHDLError> {
        // An implementation of Kahn's algorithm
        // The set N contains the set of register values that are
        // required for the reordering to be successful
        let mut needed = BTreeSet::<RegisterId<WireKind>>::new();
        needed.extend(input.outputs.iter().copied().filter_map(Wire::reg));
        // The set S contains the working set of defined register values.
        let mut satisfied = VecDeque::<RegisterId<WireKind>>::default();
        // The vector P contains the ordering of op codes
        let mut scheduled = Vec::<usize>::default();
        // The set L contains the completed set of register values
        let mut finished = BTreeSet::<RegisterId<WireKind>>::default();
        // We start by pre-populating the satisfied set with all of the inputs
        satisfied.extend(input.inputs.iter().flatten());
        // An op that blocks reachability is one that has a write-before-read
        // dependency.  These ops can be scheduled without waiting for any inputs.
        // Next we scan through all op-codes and pre-emit those that write-befor-reading.
        input
            .ops
            .iter()
            .filter(|lop| lop.op.writes_before_reading())
            .for_each(|lop| {
                visit_wires(&lop.op, |sense, wire| {
                    if sense.is_write() {
                        if let Some(reg) = wire.reg() {
                            satisfied.push_back(reg);
                        }
                    } else {
                        if let Some(reg) = wire.reg() {
                            needed.insert(reg);
                        }
                    }
                })
            });
        // Now, we create a pair of maps.  The first, maps each register to the set of
        // opcodes that depend on it.  The second maps each opcode to the set of registers
        // that it depends on.
        let mut reg_to_op = BTreeMap::<RegisterId<WireKind>, BTreeSet<usize>>::default();
        let mut op_to_read_regs = BTreeMap::<usize, BTreeSet<RegisterId<WireKind>>>::default();
        let mut write_regs_to_op = BTreeMap::<RegisterId<WireKind>, usize>::default();
        for (ndx, lop) in input.ops.iter().enumerate() {
            visit_wires(&lop.op, |sense, opnd| {
                if sense.is_read() {
                    if let Some(reg) = opnd.reg() {
                        reg_to_op.entry(reg).or_default().insert(ndx);
                        op_to_read_regs.entry(ndx).or_default().insert(reg);
                    }
                } else if let Some(reg) = opnd.reg() {
                    write_regs_to_op.insert(reg, ndx);
                }
            });
        }
        // Schedule any ops that do not depend on any inputs.  These are
        // op codes like comments, Noops, and op codes that take constants
        // as inputs (and probably should have been eliminated already).
        for (ndx, lop) in input.ops.iter().enumerate() {
            if !lop.op.writes_before_reading() && !op_to_read_regs.contains_key(&ndx) {
                scheduled.push(ndx);
                let op_code = &input.ops[ndx].op;
                visit_wires(op_code, |sense, operand| {
                    if sense.is_write()
                        && let Some(reg) = operand.reg()
                    {
                        satisfied.push_back(reg);
                    }
                });
            }
        }
        // Run the Kahn algorithm
        while let Some(n) = satisfied.pop_front() {
            finished.insert(n);
            let Some(dep_ops) = reg_to_op.remove(&n) else {
                // It is possible that no ops depend on a register
                continue;
            };
            for op in dep_ops {
                // The given opcode has a dependency on this register.
                // Remove the dependency
                let can_schedule = if let Some(deps) = op_to_read_regs.get_mut(&op) {
                    deps.remove(&n);
                    deps.is_empty()
                } else {
                    true
                };
                // If we can schedule this opcode, then add it to the scheduled list
                if can_schedule {
                    scheduled.push(op);
                    // Mark the outputs of this op code as satisfied, unless we are write-before-read
                    let op_code = &input.ops[op].op;
                    if !op_code.writes_before_reading() {
                        visit_wires(op_code, |sense, operand| {
                            if sense.is_write()
                                && let Some(reg) = operand.reg()
                            {
                                satisfied.push_back(reg);
                            }
                        });
                    }
                }
            }
        }
        // Hope springs eternal...
        if let Some(mut failed) = needed.iter().find(|r| !finished.contains(r)).copied() {
            // Isolate a loop
            let mut visited = HashSet::new();
            let on_loop = loop {
                visited.insert(failed);
                // This is the opcode that writes the missing reg
                let opc = write_regs_to_op[&failed];
                // That opcode must be missing an argument (or it would have been scheduled already)
                let Some(&next) = op_to_read_regs[&opc].iter().next() else {
                    // This is an error, since if the op had no unsatisfied inputs
                    // it should have been scheduled.
                    return Err(Self::raise_ice(
                        &input,
                        ICE::LoopIsolationAlgorithmFailed,
                        None,
                    ));
                };
                if visited.contains(&next) {
                    break next;
                }
                failed = next;
            };
            let on_loop = HashSet::from([on_loop]);
            let Some(path) = find_shortest_path(&input.ops, &on_loop, &on_loop) else {
                return Err(Self::raise_ice(
                    &input,
                    ICE::LoopIsolationAlgorithmFailed,
                    None,
                ));
            };
            let elements = build_numbered_labels(&input, &path.steps)?;
            return Err(raise_cycle_error(&input, elements));
        }
        // Reorder and select
        let reordered = scheduled
            .into_iter()
            .map(|ndx| input.ops[ndx].clone())
            .collect();
        input.ops = reordered;
        Ok(input)
    }

    fn description() -> &'static str {
        "Reorder instructions to create legal dataflow"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Kind,
        ntl::{
            object::{LocatedOpCode, WireDetails},
            spec::assign,
        },
    };

    /// The pass starts from an output, which here only depends on the loop.
    #[test]
    fn a_loop_upstream_of_the_output_is_reported() {
        let mut object = Object::default();
        let [a, b, near, output] = std::array::from_fn(|_| {
            let details = WireDetails {
                source_details: None,
                kind: Kind::Bits(1),
                bit: 0,
            };
            object.symtab.reg((), details)
        });
        object.ops = [(b, a), (a, b), (near, b), (output, near)]
            .map(|(lhs, rhs)| LocatedOpCode {
                op: assign(lhs, rhs),
                loc: None,
            })
            .to_vec();
        object.outputs = vec![output];
        let err = ReorderInstructions::run(object).err();
        assert!(matches!(err, Some(RHDLError::NetLoopError(_))));
    }
}
