//! Design Rule Checking for Circuits
//!
//! Eventually this module will contain various design rule checking functions to apply to RHDL circuits.
//! For now, it contains a single check for combinatorial paths in synchronous circuits.
//!
//! A combinatorial path is a path from an input to an output that does not terminate on any flip flops or
//! other black box components.  Some specifications discourage or even forbid combinatorial paths, as they can
//! lead to timing issues.  This module provides a function to check for such paths and report them.
//!
//! See the [book] for an example of how to use it.
use std::collections::HashSet;

use crate::{
    Synchronous,
    ast::SourcePool,
    circuit::{
        path::{build_numbered_labels, find_shortest_path},
        scoped_name::ScopedName,
    },
    common::symtab::RegisterId,
    ntl::{
        Object,
        object::WireOrigin,
        spec::{Wire, WireKind},
    },
};
use miette::{Diagnostic, LabeledSpan};
use thiserror::Error;

/// Diagnostic for combinatorial paths in synchronous circuits.
#[derive(Debug, Error)]
#[error("Combinatorial path from {from} to {to}")]
pub struct CombinatorialPath {
    src: SourcePool,
    from: String,
    to: String,
    elements: Vec<LabeledSpan>,
}

impl Diagnostic for CombinatorialPath {
    fn severity(&self) -> Option<miette::Severity> {
        Some(miette::Severity::Error)
    }
    fn source_code(&self) -> Option<&dyn miette::SourceCode> {
        Some(&self.src)
    }
    fn help<'a>(&'a self) -> Option<Box<dyn std::fmt::Display + 'a>> {
        Some(Box::new(format!(
            "This is a combinatorial pathway between {} and {}. Consider adding a flip flop or redesigning to eliminate the path.",
            self.from, self.to
        )))
    }
    fn labels<'a>(
        &'a self,
    ) -> Option<Box<dyn std::iter::Iterator<Item = miette::LabeledSpan> + 'a>> {
        Some(Box::new(self.elements.iter().cloned()))
    }
}

/// Name one bit of the circuit's input or output for the title of a report.
///
/// `port` replaces the instance path, since the report is only about one circuit.
/// If `reg` holds bit 3 of the `data` field of the input of `top`, then
/// `port_name(ntl, "input", reg)` returns `input.data[3]`, where
/// [`Object::describe`] would give `top.input.data[3]`.
fn port_name(ntl: &Object, port: &str, reg: RegisterId<WireKind>) -> String {
    let origin = &ntl.symtab[Wire::Register(reg)].origin;
    let mut description = ntl.describe(Wire::Register(reg));
    if description.root.is_none() || matches!(origin, WireOrigin::Port { .. }) {
        description.root = Some(port.into());
    }
    description.to_string()
}

/// Check that the given synchronous circuit has no combinatorial paths from inputs to outputs.
///
/// This function analyzes the netlist of the circuit and looks for paths from inputs to outputs
/// that do not pass through any flip flops or black box components.  If such paths are found,
/// it returns an error with a diagnostic that includes the source locations of the elements
/// involved in the path.
///
pub fn no_combinatorial_paths<T: Synchronous>(uut: &T) -> miette::Result<()> {
    let descriptor = uut.descriptor(ScopedName::top())?;
    let ntl = descriptor.netlist()?;
    // The first input to a Synchronous circuit is the
    // clock and reset signals, which do not count as combinatorial paths.
    let inputs = ntl
        .inputs
        .iter()
        .skip(1)
        .flatten()
        .copied()
        .collect::<HashSet<_>>();
    let outputs = ntl
        .outputs
        .iter()
        .copied()
        .filter_map(Wire::reg)
        .collect::<HashSet<_>>();
    // Special case. If an input is directly wired to an output because they are the
    // same wire, then this is an immediate combinatorial path.  The `shortest_path`
    // function won't find this, since it looks at reads and writes, not a direct connection.
    if let Some(wired_through) = inputs.intersection(&outputs).min() {
        return Err(miette::Report::new(CombinatorialPath {
            from: port_name(ntl, "input", *wired_through),
            to: port_name(ntl, "output", *wired_through),
            src: ntl.code.source(),
            elements: vec![],
        }));
    }
    let Some(path) = find_shortest_path(&ntl.ops, &inputs, &outputs) else {
        return Ok(());
    };
    let elements = build_numbered_labels(ntl, &path.steps);
    Err(miette::Report::new(CombinatorialPath {
        from: port_name(ntl, "input", path.from),
        to: port_name(ntl, "output", path.to),
        src: ntl.code.source(),
        elements,
    }))
}
