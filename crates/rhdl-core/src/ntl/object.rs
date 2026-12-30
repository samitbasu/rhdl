use crate::{
    BitX, HDLDescriptor, Kind, RHDLError,
    ast::{SourceLocation, spanned_source::SpannedSourceSet},
    common::symtab::{RegisterId, SymbolTable},
    compiler::mir::error::RHDLCompileError,
    error::rhdl_error,
    ntl::{
        hdl::build_hdl,
        spec::{OpCode, Wire, WireKind},
        visit::visit_object_wires_mut,
    },
    rhif::object::SourceDetails,
    types::path::{BitName, bit_name},
};
use std::hash::Hash;
use std::hash::Hasher;

use fnv::FnvHasher;

#[derive(Clone, Hash, PartialEq, Copy, Debug)]
pub enum BlackBoxMode {
    Synchronous,
    Asynchronous,
}

#[derive(Clone, Hash)]
pub struct BlackBox {
    pub code: HDLDescriptor,
    pub mode: BlackBoxMode,
}

#[derive(Clone, Hash)]
pub struct WireDetails {
    pub source_details: Option<SourceDetails>,
    pub kind: Kind,
    pub bit: usize,
}

#[derive(Clone, Default, Hash)]
pub struct Object {
    pub name: String,
    pub inputs: Vec<Vec<RegisterId<WireKind>>>,
    pub outputs: Vec<Wire>,
    pub ops: Vec<LocatedOpCode>,
    pub code: SpannedSourceSet,
    pub black_boxes: Vec<BlackBox>,
    pub symtab: SymbolTable<BitX, (), WireDetails, WireKind>,
}

#[derive(Clone, PartialEq)]
pub struct BitDescription {
    pub root: Option<String>,
    pub bit_name: BitName,
}

impl std::fmt::Display for BitDescription {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(root) = &self.root {
            write!(f, "{}", root)?;
        }
        write!(f, "{}", self.bit_name)?;
        Ok(())
    }
}

impl Object {
    /// Link another netlist, and return the offset added
    /// to registers
    pub fn import(&mut self, other: &Object) -> impl Fn(Wire) -> Wire + use<> {
        let mut other = other.clone();
        let remap = self.symtab.merge(std::mem::take(&mut other.symtab));
        visit_object_wires_mut(&mut other, |_sense, wire| *wire = remap(*wire));
        // Fix up black box references
        let bb_offset = self.black_boxes.len();
        for lop in &mut other.ops {
            if let OpCode::BlackBox(blackbox) = &mut lop.op {
                blackbox.code = blackbox.code.offset(bb_offset);
            }
        }
        self.ops.extend(other.ops);
        self.code.extend(other.code.sources.clone());
        self.black_boxes.extend(other.black_boxes.clone());
        remap
    }
    #[must_use]
    pub fn hash_value(&self) -> u64 {
        let mut hasher = FnvHasher::default();
        self.hash(&mut hasher);
        hasher.finish()
    }
    #[must_use]
    pub fn bitx(&self, wire: Wire) -> Option<BitX> {
        wire.lit().map(|lid| self.symtab[lid])
    }
    pub fn as_vlog(&self, name: &str) -> Result<HDLDescriptor, RHDLError> {
        build_hdl(name, self)
    }
    pub fn describe(&self, wire: Wire) -> Result<BitDescription, RHDLError> {
        let details = &self.symtab[wire];
        let root = details.source_details.as_ref().and_then(|d| d.name.clone());
        let bit = bit_name(details.kind, details.bit).map_err(|inner| {
            rhdl_error(RHDLCompileError {
                cause: Box::new(inner).into(),
                src: self.code.source(),
                err_span: details
                    .source_details
                    .as_ref()
                    .map_or(0..0, |source| self.code.span(source.location))
                    .into(),
            })
        })?;
        Ok(BitDescription {
            root,
            bit_name: bit,
        })
    }
}

#[derive(Clone, Hash)]
pub struct LocatedOpCode {
    pub op: OpCode,
    pub loc: Option<SourceLocation>,
}

#[cfg(test)]
mod tests {
    use crate::{compiler::mir::error::ICE, types::path::PathError};

    use super::*;

    fn describe(kind: Kind, bit: usize) -> Result<BitDescription, RHDLError> {
        let mut object = Object::default();
        let wire = object.symtab.reg(
            (),
            WireDetails {
                source_details: None,
                kind,
                bit,
            },
        );
        object.describe(wire)
    }

    #[test]
    fn a_wire_with_no_name_is_described_by_its_bit() {
        let description = describe(Kind::make_bits(2), 1).unwrap();
        assert!(description.root.is_none());
        assert_eq!(description.to_string(), "[1]");
    }

    #[test]
    fn a_wire_past_the_end_of_its_kind_is_an_ice() {
        let Err(RHDLError::RHDLInternalCompilerError(err)) = describe(Kind::make_bits(2), 2) else {
            panic!("Expected an ICE");
        };
        let ICE::RHDLError(inner) = err.cause else {
            panic!("Expected an ICE that wraps an error");
        };
        let RHDLError::RHDLErrorPath(inner) = inner.as_ref() else {
            panic!("Expected a PathError");
        };
        let PathError::BitIndexOutOfBounds { bit, kind } = inner.as_ref() else {
            panic!("Expected a PathError::BitIndexOutOfBounds");
        };
        assert_eq!(kind, &Kind::make_bits(2));
        assert_eq!(bit, &2);
    }
}
