//! Reachability analysis
//! This module contains a reachability analysis of every register in the
//! NTL graph from the inputs of the circuit.  It can be used to identify
//! combinatorial paths from inputs to outputs.

use std::collections::{HashMap, HashSet};

use crate::{
    Descriptor, RHDLError, SyncKind,
    common::symtab::RegisterId,
    compiler::mir::error::{ICE, RHDLCompileError},
    error::rhdl_error,
    ntl::{
        Object,
        object::LocatedOpCode,
        spec::{OpCode, WireKind},
        visit::visit_wires,
    },
};

/// A path from the input to a register in the NTL graph.
/// Includes the input register that initiates the path.
pub(crate) struct PathFromInput<'a> {
    /// The input register that initiates the path
    pub(crate) input: RegisterId<WireKind>,
    /// The sequence of opcodes from the input to the register
    pub(crate) ops: Vec<&'a LocatedOpCode>,
}

/// A step in the path from an input to a register in the
/// NTL graph.  It indicates which opcode is writing to the
/// register, and which of the arguments of that opcode
/// is the shortest path to the input.
pub(crate) struct Step<'a> {
    /// Minimum depth from input to a register
    depth: usize,
    /// Which opcode is writing to the register
    op: &'a LocatedOpCode,
    /// The register `op` reads that is nearest to an input.
    from: RegisterId<WireKind>,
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

/// An analysis of the reachability of registers from inputs in the
/// NTL graph.
pub(crate) struct ReachabilityAnalysis<'a> {
    object: &'a Object,
    inputs: HashSet<RegisterId<WireKind>>,
    steps: HashMap<RegisterId<WireKind>, Step<'a>>,
}

// TODO - this check should be removed when Object is gauranteed to be ordered.
fn first_unordered_op(object: &Object) -> Option<&LocatedOpCode> {
    // All of the inputs are assumed to be written
    let mut written_set = object
        .inputs
        .iter()
        .flatten()
        .copied()
        .collect::<HashSet<_>>();
    // Scan the ops.  Any op that blocks the reachability,
    // should have it's outputs added to the inputs set.
    for lop in object.ops.iter().filter(|lop| blocks_reachability(lop)) {
        visit_wires(&lop.op, |sense, wire| {
            if sense.is_write()
                && let Some(reg) = wire.reg()
            {
                written_set.insert(reg);
            }
        })
    }
    // Now scan every op in sequence.  Every op should have all of it's reads
    // in the written set.  The writes of that op should then be added to the
    // written set.
    for lop in &object.ops {
        let mut reads_ok = true;
        visit_wires(&lop.op, |sense, wire| {
            if sense.is_read()
                && let Some(reg) = wire.reg()
                && !written_set.contains(&reg)
            {
                reads_ok = false;
            }
        });
        if !reads_ok {
            return Some(lop);
        }
        visit_wires(&lop.op, |sense, wire| {
            if sense.is_write()
                && let Some(reg) = wire.reg()
            {
                written_set.insert(reg);
            }
        });
    }
    None
}

impl<'a> ReachabilityAnalysis<'a> {
    fn depth(&self, reg: RegisterId<WireKind>) -> Option<usize> {
        if self.inputs.contains(&reg) {
            Some(0)
        } else {
            self.steps.get(&reg).map(|step| step.depth)
        }
    }
    fn forward_pass(&mut self) {
        for op in self.object.ops.iter().filter(|op| !blocks_reachability(op)) {
            let mut shortest_input = None;
            let mut shortest_depth = usize::MAX;
            // Scan the arguments of the op, and for each read, find out which
            // argument is a register with a path to the input.  Retain the
            // shortest.
            visit_wires(&op.op, |sense, wire| {
                if sense.is_read()
                    && let Some(reg) = wire.reg()
                    && let Some(depth) = self.depth(reg)
                    && depth < shortest_depth
                {
                    shortest_depth = depth;
                    shortest_input = Some(reg);
                }
            });
            // If none of the arguments are reachable from an input, then this op is not reachable either.
            let Some(shortest_input) = shortest_input else {
                continue;
            };
            // Each output of this op is reachable from the input and the depth is one more
            // than the depth of the shortest input.
            let depth = shortest_depth + 1;
            visit_wires(&op.op, |sense, wire| {
                if sense.is_write()
                    && let Some(reg) = wire.reg()
                {
                    self.steps.insert(
                        reg,
                        Step {
                            depth,
                            op,
                            from: shortest_input,
                        },
                    );
                }
            });
        }
    }
    pub(crate) fn new(descriptor: &'a Descriptor<SyncKind>) -> Result<Self, RHDLError> {
        let object = descriptor.netlist()?;
        if let Some(lop) = first_unordered_op(object) {
            let err_span = lop.loc.map_or(0..0, |loc| object.code.span(loc));
            return Err(rhdl_error(RHDLCompileError {
                cause: ICE::DRCChecksRequireOrderedNetlist,
                src: object.code.source(),
                err_span: err_span.into(),
            }));
        }
        let inputs = object
            .inputs
            .iter()
            .skip(1) // This is the clock/reset inputs, which we don't consider for reachability
            .flat_map(|r| r.iter())
            .copied()
            .collect();
        let mut me = Self {
            object,
            inputs,
            steps: HashMap::new(),
        };
        me.forward_pass();
        Ok(me)
    }
    /// Compute the shortest path from the input
    /// to the given register, if one exists.  If the
    /// given register is an input the path is empty (not None).
    pub(crate) fn path_from_input(&self, reg: RegisterId<WireKind>) -> Option<PathFromInput<'a>> {
        let mut path = Vec::new();
        // Start with the current register pointing to the requested target
        let mut current = reg;
        // Chase until we reach an input, or until we reach a register
        // that is not reachable.
        while !self.inputs.contains(&current) {
            // If the current register is not in the
            // steps map, then it is not reachable from an input.
            let step = self.steps.get(&current)?;
            path.push(step.op);
            current = step.from;
        }
        path.reverse();
        Some(PathFromInput {
            input: current,
            ops: path,
        })
    }
}
