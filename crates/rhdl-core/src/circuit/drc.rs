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
use crate::{
    RHDLError, Synchronous,
    ast::SourcePool,
    circuit::{reachable::ReachabilityAnalysis, scoped_name::ScopedName},
    common::symtab::RegisterId,
    ntl::{
        Object,
        spec::{Wire, WireKind},
    },
};
use miette::{Diagnostic, LabeledSpan, SourceSpan};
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

fn port_name(ntl: &Object, port: &str, reg: RegisterId<WireKind>) -> Result<String, RHDLError> {
    let mut description = ntl.describe(Wire::Register(reg))?;
    description.root.get_or_insert_with(|| port.into());
    Ok(description.to_string())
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
    let reachability = ReachabilityAnalysis::new(&descriptor)?;
    let ntl = descriptor.netlist()?;
    let code = &ntl.code;
    for output in ntl.outputs.iter().copied().filter_map(Wire::reg) {
        if let Some(path) = reachability.path_from_input(output) {
            let mut labels: Vec<(SourceSpan, Vec<String>)> = vec![];
            for (ndx, loc) in path.ops.iter().filter_map(|lop| lop.loc).enumerate() {
                let number = (ndx + 1).to_string();
                let span = SourceSpan::from(code.span(loc));
                match labels.iter_mut().find(|(other, _)| *other == span) {
                    Some((_, numbers)) => numbers.push(number),
                    None => labels.push((span, vec![number])),
                }
            }
            let elements = labels
                .into_iter()
                .map(|(span, numbers)| {
                    LabeledSpan::new_primary_with_span(Some(numbers.join(", ")), span)
                })
                .collect();
            return Err(miette::Report::new(CombinatorialPath {
                from: port_name(ntl, "input", path.input)?,
                to: port_name(ntl, "output", output)?,
                src: code.source(),
                elements,
            }));
        }
    }
    Ok(())
}
