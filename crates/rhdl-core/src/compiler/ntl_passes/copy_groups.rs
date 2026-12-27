//! An analysis helper that determines equivalent
//! sets of registers.  Uses the union-find algorithm
//! to unify registers that are connected by copy instructions,
//! and then provides a query interface that can be used
//! by later passes.

use std::collections::HashMap;

use ena::unify::InPlaceUnificationTable;

use crate::{
    common::{symtab::Symbol, unify_key::EnaKey},
    ntl::{
        Object,
        spec::{OpCode, WireKind},
        visit::visit_object_wires,
    },
};

/// A helper struct that tracks equivalent registers in an object
///
/// A couple of warnings on its use:
/// - The object passed to the constructor must have it's ops in place.
/// - There is no mechanism to tie it to the lifetime of the object.
pub(crate) struct CopyGroups {
    table: InPlaceUnificationTable<EnaKey>,
    symbol_map: HashMap<Symbol<WireKind>, EnaKey>,
}

impl CopyGroups {
    pub(crate) fn new(object: &Object) -> Self {
        let mut table = InPlaceUnificationTable::<EnaKey>::default();
        let mut symbol_map = HashMap::<Symbol<WireKind>, EnaKey>::default();
        visit_object_wires(object, |_sense, wire| {
            symbol_map.entry(*wire).or_insert_with(|| table.new_key(()));
        });
        for op in &object.ops {
            if let OpCode::Assign(assign) = &op.op {
                let lhs_key = symbol_map[&assign.lhs];
                let rhs_key = symbol_map[&assign.rhs];
                table.union(lhs_key, rhs_key);
            }
        }
        CopyGroups { table, symbol_map }
    }
    pub(crate) fn are_copies(&mut self, sym1: Symbol<WireKind>, sym2: Symbol<WireKind>) -> bool {
        let key1 = self.symbol_map[&sym1];
        let key2 = self.symbol_map[&sym2];
        self.table.find(key1) == self.table.find(key2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        BitX, Kind,
        ntl::{
            object::{LocatedOpCode, WireDetails},
            spec::{Not, Wire, assign},
        },
    };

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

    #[test]
    fn a_chain_of_copies_is_one_group_in_any_order() {
        let mut object = Object::default();
        let [a, b, c, d] = regs(&mut object);
        push(&mut object, assign(d, c));
        push(&mut object, assign(b, a));
        push(&mut object, assign(c, b));
        let mut groups = CopyGroups::new(&object);
        assert!(groups.are_copies(a, d));
        assert!(groups.are_copies(d, a));
    }

    #[test]
    fn two_copies_of_one_register_are_equal() {
        let mut object = Object::default();
        let [a, b, c] = regs(&mut object);
        push(&mut object, assign(b, a));
        push(&mut object, assign(c, a));
        assert!(CopyGroups::new(&object).are_copies(b, c));
    }

    #[test]
    fn logic_does_not_join_groups() {
        let mut object = Object::default();
        let [a, b, c, d] = regs(&mut object);
        push(&mut object, assign(b, a));
        push(&mut object, OpCode::Not(Not { lhs: c, arg: b }));
        push(&mut object, assign(d, c));
        let mut groups = CopyGroups::new(&object);
        assert!(!groups.are_copies(a, c));
        assert!(!groups.are_copies(b, d));
    }

    #[test]
    fn a_register_copied_from_a_literal_equals_it() {
        let mut object = Object::default();
        let [a, b] = regs(&mut object);
        let one = object.symtab.lit(BitX::One, details());
        let zero = object.symtab.lit(BitX::Zero, details());
        push(&mut object, assign(a, one));
        push(&mut object, assign(b, zero));
        let mut groups = CopyGroups::new(&object);
        assert!(groups.are_copies(a, one));
        assert!(!groups.are_copies(a, b));
    }

    #[test]
    fn a_loop_of_copies_is_one_group() {
        let mut object = Object::default();
        let [a, b] = regs(&mut object);
        push(&mut object, assign(a, b));
        push(&mut object, assign(b, a));
        assert!(CopyGroups::new(&object).are_copies(a, b));
    }
}
