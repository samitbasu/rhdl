//! An analysis helper that determines equivalent
//! sets of symbols.  Uses the union-find algorithm
//! to unify symbols that are connected by copy instructions,
//! and then provides a query interface that can be used
//! by later passes.

use std::collections::HashMap;

use ena::unify::InPlaceUnificationTable;

use crate::common::{
    symtab::{Symbol, SymbolKind},
    unify_key::EnaKey,
};

/// A helper struct that tracks equivalent registers in an object
pub struct CopyGroups<K: SymbolKind> {
    table: InPlaceUnificationTable<EnaKey>,
    symbol_map: HashMap<Symbol<K>, EnaKey>,
}

impl<K: SymbolKind> CopyGroups<K> {
    pub fn new(equivs: impl Iterator<Item = (Symbol<K>, Symbol<K>)>) -> Self {
        let mut table = InPlaceUnificationTable::<EnaKey>::default();
        let mut symbol_map = HashMap::<Symbol<K>, EnaKey>::default();
        for (sym1, sym2) in equivs {
            let key1 = *symbol_map.entry(sym1).or_insert_with(|| table.new_key(()));
            let key2 = *symbol_map.entry(sym2).or_insert_with(|| table.new_key(()));
            table.union(key1, key2)
        }
        CopyGroups { table, symbol_map }
    }
    pub fn are_copies(&mut self, sym1: Symbol<K>, sym2: Symbol<K>) -> bool {
        if sym1 == sym2 {
            return true;
        }
        let (Some(&key1), Some(&key2)) = (self.symbol_map.get(&sym1), self.symbol_map.get(&sym2))
        else {
            return false;
        };
        self.table.find(key1) == self.table.find(key2)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        BitX, Kind,
        ntl::{
            Object,
            object::{LocatedOpCode, WireDetails},
            spec::{Not, OpCode, Wire, assign},
        },
    };

    fn details() -> WireDetails {
        WireDetails::for_test(Kind::Bits(1), 0)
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
        let mut groups = object.copy_groups();
        assert!(groups.are_copies(a, d));
        assert!(groups.are_copies(d, a));
    }

    #[test]
    fn two_copies_of_one_register_are_equal() {
        let mut object = Object::default();
        let [a, b, c] = regs(&mut object);
        push(&mut object, assign(b, a));
        push(&mut object, assign(c, a));
        assert!(object.copy_groups().are_copies(b, c));
    }

    #[test]
    fn logic_does_not_join_groups() {
        let mut object = Object::default();
        let [a, b, c, d] = regs(&mut object);
        push(&mut object, assign(b, a));
        push(&mut object, OpCode::Not(Not { lhs: c, arg: b }));
        push(&mut object, assign(d, c));
        let mut groups = object.copy_groups();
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
        let mut groups = object.copy_groups();
        assert!(groups.are_copies(a, one));
        assert!(!groups.are_copies(a, b));
    }

    #[test]
    fn a_loop_of_copies_is_one_group() {
        let mut object = Object::default();
        let [a, b] = regs(&mut object);
        push(&mut object, assign(a, b));
        push(&mut object, assign(b, a));
        assert!(object.copy_groups().are_copies(a, b));
    }

    #[test]
    fn a_register_that_is_never_copied_equals_only_itself() {
        let mut object = Object::default();
        let [a, b, c, d] = regs(&mut object);
        push(&mut object, assign(b, a));
        let mut groups = object.copy_groups();
        assert!(groups.are_copies(c, c));
        assert!(!groups.are_copies(c, d));
        assert!(!groups.are_copies(a, c));
        assert!(!groups.are_copies(c, a));
    }
}
