//! Reachability analysis
//! This module contains a reachability analysis of every register in the
//! NTL graph from the inputs of the circuit.  It can be used to identify
//! combinatorial paths from inputs to outputs.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::{
    common::symtab::RegisterId,
    ntl::{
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

/// A step in the path from an input to a register in the
/// NTL graph.  It indicates which opcode is writing to the
/// register, and which of the arguments of that opcode
/// is the shortest path to the input.
pub(crate) struct Step<'a> {
    /// Which opcode is writing to the register
    pub(crate) op: &'a LocatedOpCode,
    /// The register `op` reads that is nearest to an input.
    pub(crate) from: RegisterId<WireKind>,
}

/// Some opcodes block propagation of reachability from inputs to outputs.
fn blocks_reachability(op: &LocatedOpCode) -> bool {
    match op.op {
        OpCode::BlackBox(_) => true,
        OpCode::Assign(_)
        | OpCode::Binary(_)
        | OpCode::Case(_)
        | OpCode::Not(_)
        | OpCode::Select(_)
        | OpCode::Noop
        | OpCode::Vector(_)
        | OpCode::Unary(_) => false,
    }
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
pub(crate) fn search<'a>(
    ops: &'a [LocatedOpCode],
    from: &HashSet<RegisterId<WireKind>>,
    to: &HashSet<RegisterId<WireKind>>,
) -> Option<PathBetweenRegisters<'a>> {
    // Scan the ops.  For each op, record which
    // registers it reads, so that we have a map
    // from register to all ops that read it.
    // Exclude ops that block reachability, since they will not be part of a path.
    let mut readers: HashMap<RegisterId<WireKind>, Vec<&LocatedOpCode>> = HashMap::new();
    for op in ops.iter().filter(|op| !blocks_reachability(op)) {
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
                    steps.insert(reg, Step { op, from: node });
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
                let mut path = vec![Step { op, from: node }];
                let mut current = node;
                while !from.contains(&current) {
                    let step = steps.remove(&current).unwrap();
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
