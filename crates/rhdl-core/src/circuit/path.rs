//! This module provides a search for the shortest path
//! between two sets of registers in the NTL graph.
//!
//! The path consists of the shortest sequence of opcodes (minimum 1)
//! that connects a register in the `from` set to a register in the `to` set.
//!
//! Note that if you pass the same register to both `from` and `to`,
//! the search will return a path that starts and ends at that
//! register, but that contains at least one opcode.  This is useful for
//! enumerating the loop path in a graph.
//!
use std::collections::{HashMap, HashSet, VecDeque};

use miette::{LabeledSpan, SourceSpan};

use crate::{
    common::symtab::RegisterId,
    ntl::{
        Object,
        object::LocatedOpCode,
        spec::{OpCode, WireKind},
        visit::visit_wires,
    },
};

/// A path between two registers in the NTL graph.
pub(crate) struct PathBetweenRegisters<'a> {
    /// The register that initiates the path
    pub(crate) from: RegisterId<WireKind>,
    /// The register that terminates the path
    pub(crate) to: RegisterId<WireKind>,
    /// The sequence of steps along the path
    pub(crate) steps: Vec<Step<'a>>,
}

/// A step in the path from one register to another in the
/// NTL graph.  It indicates which opcode is writing to the
/// register, and which of the arguments of that opcode
/// is on the shortest path.
pub(crate) struct Step<'a> {
    /// Which opcode is writing to the register
    pub(crate) op: &'a LocatedOpCode,
    /// The register `op` reads that is on the shortest path.
    pub(crate) from: RegisterId<WireKind>,
    /// The register `op` writes to that is on the shortest path.
    pub(crate) to: RegisterId<WireKind>,
}

/// Find the shortest path between two sets of registers that consists
/// of at least one opcode.
///
/// Takes a list of op codes from an object.  Searches
/// breadth first for the first path from `from` to `to`.  Returns
/// the path if it exists, and `None` if no path exists.  The path
/// returned will be the shortest path between any element of the
/// two sets of registers that contains at least one opcode.
///
/// It is legal to pass a register to both `from` and `to`, in which
/// case the search will return a path that starts and ends at the
/// same register but that contains at least one opcode.
pub(crate) fn find_shortest_path<'a>(
    ops: &'a [LocatedOpCode],
    from: &HashSet<RegisterId<WireKind>>,
    to: &HashSet<RegisterId<WireKind>>,
) -> Option<PathBetweenRegisters<'a>> {
    // Scan the ops.  For each op, record which
    // registers it reads, so that we have a map
    // from register to all ops that read it.
    // Exclude ops that write before reading, since they will not be part of a path.
    let mut readers: HashMap<RegisterId<WireKind>, Vec<&LocatedOpCode>> = HashMap::new();
    for op in ops.iter().filter(|lop| !lop.op.writes_before_reading()) {
        visit_wires(&op.op, |sense, wire| {
            if sense.is_read()
                && let Some(reg) = wire.reg()
            {
                readers.entry(reg).or_default().push(op);
            }
        });
    }
    let mut start = from.iter().copied().collect::<Vec<_>>();
    // Sort so we have a stable visit order.
    start.sort();
    // Initialize the BFS queue with the starting registers.
    let mut queue = VecDeque::from(start);
    // Steps tracks reg -> step that lead to it.  Doubles to track visited
    // registers.
    let mut steps = HashMap::<RegisterId<WireKind>, Step>::new();
    while let Some(node) = queue.pop_front() {
        // We can remove `from` from the readers map since we will only
        // visit each register at most once.
        for op in readers.remove(&node).unwrap_or_default() {
            let mut found = None;
            visit_wires(&op.op, |sense, wire| {
                if sense.is_write()
                    && let Some(reg) = wire.reg()
                    && !steps.contains_key(&reg)
                {
                    steps.insert(
                        reg,
                        Step {
                            op,
                            from: node,
                            to: reg,
                        },
                    );
                    queue.push_back(reg);
                    // Because of the case where we are called with
                    // [A], and [A] as the `from` and `to` sets (when doing
                    // loop analysis, for example), we can only test for
                    // success of a search when an op writes to a register
                    // in the `to` set.  If we tested when we popped from
                    // the FIFO, we would terminate immediately.
                    if to.contains(&reg) {
                        found.get_or_insert(reg);
                    }
                }
            });
            if let Some(end) = found {
                let mut path = vec![Step {
                    op,
                    from: node,
                    to: end,
                }];
                let mut current = node;
                while !from.contains(&current) {
                    let step = steps
                        .remove(&current)
                        .expect("We should have a step for every register we visited");
                    current = step.from;
                    path.push(step);
                }
                path.reverse();
                return Some(PathBetweenRegisters {
                    from: current,
                    to: end,
                    steps: path,
                });
            }
        }
    }
    None
}

/// Label each source span with the numbers of the steps that
/// go through it.
///
/// Leaves out steps that have no source location, and copies
/// that only carry a value along under the same name (e.g.,
/// when a struct is copied, it will generate copies for each field).
pub fn build_numbered_labels(ntl: &Object, steps: &[Step]) -> Vec<LabeledSpan> {
    let mut labels: Vec<(SourceSpan, Vec<String>)> = vec![];
    let mut number = 0;
    for step in steps {
        // TODO - Note that we will ultimately label all
        // ops so that there are no missing steps.
        let Some(loc) = step.op.loc else {
            continue;
        };
        if is_carried_copy(ntl, step) {
            continue;
        }
        number += 1;
        let span = SourceSpan::from(ntl.code.span(loc));
        match labels.iter_mut().find(|(other, _)| *other == span) {
            Some((_, numbers)) => numbers.push(number.to_string()),
            None => labels.push((span, vec![number.to_string()])),
        }
    }
    labels
        .into_iter()
        .map(|(span, numbers)| LabeledSpan::new_primary_with_span(Some(numbers.join(", ")), span))
        .collect()
}

/// A carried copy is one that "rides" along with a value that is already
/// being copied.  For example, if a struct is copied, each field will be copied
/// as well, but we don't want to label those copies as part of the path.
fn is_carried_copy(ntl: &Object, step: &Step) -> bool {
    if !matches!(step.op.op, OpCode::Assign(_)) {
        return false;
    }
    let from = ntl.describe(step.from.into());
    let to = ntl.describe(step.to.into());
    from.root.is_some() && from == to
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Kind,
        ast::{
            SourceLocation,
            ast_impl::{FunctionId, NodeId},
        },
        ntl::{
            Object,
            object::{WireDetails, WireOrigin},
            spec::{BlackBox, BlackBoxId, Wire, assign},
        },
        rhif::object::SourceDetails,
    };

    fn regs<const N: usize>(object: &mut Object) -> [Wire; N] {
        std::array::from_fn(|_| {
            let details = WireDetails::for_test(Kind::Bits(1), 0);
            object.symtab.reg((), details)
        })
    }

    /// Each `(lhs, rhs)` is a copy from `rhs` to `lhs`.
    fn copies(copies: &[(Wire, Wire)]) -> Vec<LocatedOpCode> {
        copies
            .iter()
            .map(|&(lhs, rhs)| LocatedOpCode {
                op: assign(lhs, rhs),
                loc: None,
            })
            .collect()
    }

    fn set(wires: &[Wire]) -> HashSet<RegisterId<WireKind>> {
        wires.iter().copied().filter_map(Wire::reg).collect()
    }

    /// The registers the path passes through, including both ends.
    fn route(ops: &[LocatedOpCode], from: &[Wire], to: &[Wire]) -> Option<Vec<Wire>> {
        let path = find_shortest_path(ops, &set(from), &set(to))?;
        assert_eq!(path.steps[0].from, path.from);
        for pair in path.steps.windows(2) {
            assert_eq!(pair[0].to, pair[1].from);
        }
        assert_eq!(path.steps.last().unwrap().to, path.to);
        let regs = path.steps.iter().map(|step| step.from);
        Some(
            regs.chain(std::iter::once(path.to))
                .map(Wire::Register)
                .collect(),
        )
    }

    #[test]
    fn the_shortest_route_is_found_in_any_op_order() {
        let [a, b, c, d] = regs(&mut Object::default());
        let mut ops = copies(&[(b, a), (c, b), (d, c)]);
        assert_eq!(route(&ops, &[a], &[d]), Some(vec![a, b, c, d]));
        ops.reverse();
        assert_eq!(route(&ops, &[a], &[d]), Some(vec![a, b, c, d]));
        ops.extend(copies(&[(d, b)]));
        assert_eq!(route(&ops, &[a], &[d]), Some(vec![a, b, d]));
    }

    #[test]
    fn the_nearest_pair_of_ends_is_chosen() {
        let [a, b, c, x, y] = regs(&mut Object::default());
        let ops = copies(&[(b, a), (c, b), (y, x)]);
        assert_eq!(route(&ops, &[a, x], &[c, y]), Some(vec![x, y]));
    }

    #[test]
    fn a_search_does_not_run_backwards() {
        let [a, b] = regs(&mut Object::default());
        let ops = copies(&[(b, a)]);
        assert_eq!(route(&ops, &[b], &[a]), None);
    }

    #[test]
    fn a_register_on_a_loop_leads_back_to_itself() {
        let [a, b, c, tail] = regs(&mut Object::default());
        let ops = copies(&[(b, a), (c, b), (a, c), (tail, b)]);
        assert_eq!(route(&ops, &[a], &[a]), Some(vec![a, b, c, a]));
        assert_eq!(route(&ops, &[c], &[c]), Some(vec![c, a, b, c]));
        // Downstream of the loop, but not on it.
        assert_eq!(route(&ops, &[tail], &[tail]), None);
    }

    #[test]
    fn the_shorter_of_two_loops_is_found() {
        let [a, b, c, d] = regs(&mut Object::default());
        let mut ops = copies(&[(b, a), (c, b), (a, c), (d, a), (a, d)]);
        assert_eq!(route(&ops, &[a], &[a]), Some(vec![a, d, a]));
        ops.reverse();
        assert_eq!(route(&ops, &[a], &[a]), Some(vec![a, d, a]));
    }

    #[test]
    fn a_register_copied_to_itself_is_a_loop() {
        let [a] = regs(&mut Object::default());
        assert_eq!(route(&copies(&[(a, a)]), &[a], &[a]), Some(vec![a, a]));
    }

    #[test]
    fn a_register_no_op_writes_has_no_path_to_itself() {
        let [a, b] = regs(&mut Object::default());
        assert_eq!(route(&copies(&[(b, a)]), &[a], &[a]), None);
    }

    #[test]
    fn a_black_box_stops_the_search() {
        let [a, b, c] = regs(&mut Object::default());
        let mut ops = copies(&[(b, a)]);
        ops.push(LocatedOpCode {
            op: OpCode::BlackBox(BlackBox {
                lhs: vec![c],
                arg: vec![vec![b]],
                code: BlackBoxId::new(0),
            }),
            loc: None,
        });
        assert_eq!(route(&ops, &[a], &[c]), None);
    }

    /// Unnamed values have nothing to say that they hold the same variable.
    #[test]
    fn a_copy_between_unnamed_values_is_not_a_carried_copy() {
        let mut object = Object::default();
        let [a, b] = std::array::from_fn(|_| {
            let loc = SourceLocation {
                func: FunctionId::from(1),
                node: NodeId::new(7),
            };
            let source_details: SourceDetails = loc.into();
            let details = WireDetails {
                origin: WireOrigin::kernel(&source_details),
                ..WireDetails::for_test(Kind::Bits(1), 0)
            };
            object.symtab.reg((), details)
        });
        let ops = copies(&[(b, a)]);
        let step = Step {
            op: &ops[0],
            from: a.reg().unwrap(),
            to: b.reg().unwrap(),
        };
        assert!(!is_carried_copy(&object, &step));
    }
}
