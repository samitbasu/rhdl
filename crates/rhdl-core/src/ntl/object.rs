use crate::{
    BitX, HDLDescriptor, Kind, RHDLError, ScopedName,
    ast::{SourceLocation, spanned_source::SpannedSourceSet},
    common::{
        copy_groups::CopyGroups,
        symtab::{RegisterId, Symbol, SymbolTable},
    },
    ntl::{
        hdl::build_hdl,
        spec::{OpCode, Wire, WireKind},
        visit::visit_object_wires_mut,
    },
    rhif::object::SourceDetails,
    types::path::{BitName, bit_name},
};
use std::hash::Hasher;
use std::{hash::Hash, sync::Arc};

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

#[derive(Clone, Hash, Copy, Debug)]
pub enum CircuitPort {
    ClockReset,
    Input,
    Output,
}

#[derive(Clone, Hash, Debug)]
pub enum WireOrigin {
    Kernel {
        source: SourceDetails,
        assigned_at: Arc<[SourceLocation]>,
    },
    Port {
        circuit: ScopedName,
        port: CircuitPort,
    },
    Constant(ScopedName),
}

impl From<&SourceDetails> for WireOrigin {
    fn from(source: &SourceDetails) -> Self {
        WireOrigin::Kernel {
            source: source.clone(),
            assigned_at: Arc::new([]),
        }
    }
}

#[derive(Clone, Hash)]
pub struct WireDetails {
    pub origin: WireOrigin,
    pub kind: Kind,
    pub bit: usize,
}

#[derive(Clone, Default, Hash)]
pub struct Object {
    pub name: ScopedName,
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
        write!(f, "{}", self.root.as_deref().unwrap_or("(temp)"))?;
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
    /// Lookup a wire in the symbol table.
    /// If the wire is a literal, return the corresponding BitX value.  Otherwise, return None.
    #[must_use]
    pub fn bitx(&self, wire: Wire) -> Option<BitX> {
        wire.lit().map(|lid| self.symtab[lid])
    }
    pub fn as_vlog(&self, name: &str) -> Result<HDLDescriptor, RHDLError> {
        build_hdl(name, self)
    }
    pub fn describe(&self, wire: Wire) -> BitDescription {
        let details = &self.symtab[wire];
        let root = match &details.origin {
            WireOrigin::Constant(name) => Some(name.dotted()),
            WireOrigin::Port { circuit, port } => Some(format!(
                "{}.{}",
                circuit.dotted(),
                match port {
                    CircuitPort::ClockReset => "cr",
                    CircuitPort::Input => "i",
                    CircuitPort::Output => "o",
                }
            )),
            WireOrigin::Kernel {
                source,
                assigned_at: _,
            } => source.name.clone(),
        };
        let bit = bit_name(details.kind, details.bit).expect("WireDetails has a valid bit index");
        BitDescription {
            root,
            bit_name: bit,
        }
    }
    /// Helper function to compute the location of
    /// a wire.  For a register, returns the set of
    /// assigned_at locations.  For a constant, returns
    /// the passed in location (as the fallback).  For
    /// a dont-care, returns nothing.
    pub(crate) fn locations_of(
        &self,
        wire: Symbol<WireKind>,
        fallback: SourceLocation,
    ) -> Arc<[SourceLocation]> {
        match self.bitx(wire) {
            Some(BitX::X) => Arc::new([]),
            Some(_) => Arc::new([fallback]),
            None => match &self.symtab[wire].origin {
                WireOrigin::Kernel { assigned_at, .. } => assigned_at.clone(),
                _ => Arc::new([]),
            },
        }
    }
    /// Build a `CopyGroups` for this object
    /// A couple of warnings on its use.  It assumes the ops are in place (if you
    /// `std::mem::take` the ops, the result is empty).  There is no mechanism to
    /// tie it to the lifetime of `self`.  So if you modify the object
    /// you need to rebuild it.
    #[must_use]
    pub(crate) fn copy_groups(&self) -> CopyGroups<WireKind> {
        let equivs = self.ops.iter().filter_map(|lop| match &lop.op {
            OpCode::Assign(assign) => Some((assign.lhs, assign.rhs)),
            _ => None,
        });
        CopyGroups::new(equivs)
    }
}

#[derive(Clone, Hash)]
pub struct LocatedOpCode {
    pub op: OpCode,
    pub loc: Option<SourceLocation>,
}

#[cfg(test)]
impl WireDetails {
    /// A wire for tests that don't care where it came from.
    pub(crate) fn for_test(kind: Kind, bit: usize) -> Self {
        Self {
            origin: WireOrigin::Port {
                circuit: "test".into(),
                port: CircuitPort::Input,
            },
            kind,
            bit,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::ast::ast_impl::{FunctionId, NodeId};

    use super::*;

    fn describe(details: WireDetails) -> BitDescription {
        let mut object = Object::default();
        let wire = object.symtab.reg((), details);
        object.describe(wire)
    }

    #[test]
    fn a_wire_with_no_name_is_described_by_its_bit() {
        let loc = SourceLocation {
            func: FunctionId::from(1),
            node: NodeId::new(7),
        };
        let details: SourceDetails = loc.into();
        let description = describe(WireDetails {
            origin: (&details).into(),
            ..WireDetails::for_test(Kind::make_bits(2), 1)
        });
        assert_eq!(description.to_string(), "(temp)[1]");
    }

    #[test]
    #[should_panic(expected = "WireDetails has a valid bit index")]
    fn a_wire_past_the_end_of_its_kind_panics() {
        let _ = describe(WireDetails::for_test(Kind::make_bits(2), 2));
    }

    #[test]
    fn a_dont_care_has_no_locations() {
        let loc = SourceLocation {
            func: FunctionId::from(1),
            node: NodeId::new(7),
        };
        let mut object = Object::default();
        let mut lit = |value| {
            object
                .symtab
                .lit(value, WireDetails::for_test(Kind::Bits(1), 0))
        };
        let (x, zero) = (lit(BitX::X), lit(BitX::Zero));
        assert!(object.locations_of(x, loc).is_empty());
        assert_eq!(*object.locations_of(zero, loc), [loc]);
    }
}
