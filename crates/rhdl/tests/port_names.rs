//! Every port register in a linked netlist is named for its circuit and port.
use rhdl::prelude::*;

/// Uses its clock and reset, so that all three of its ports stay in the netlist.
mod leaf {
    use rhdl::prelude::*;

    #[derive(PartialEq, Clone, Copy, Digital)]
    pub struct In {
        pub enable: bool,
        pub data: bool,
    }

    #[derive(Clone, Debug, Synchronous, Default)]
    pub struct U;

    impl SynchronousIO for U {
        type I = In;
        type O = bool;
        type Kernel = kernel;
    }

    impl SynchronousDQ for U {
        type D = ();
        type Q = ();
    }

    #[kernel]
    pub fn kernel(cr: ClockReset, i: In, _q: ()) -> (bool, ()) {
        ((i.enable & i.data) | cr.reset.any(), ())
    }
}

/// Two instances of the same child.
mod parent {
    use super::leaf;
    use rhdl::prelude::*;

    #[derive(Clone, Debug, Synchronous, SynchronousDQ, Default)]
    #[rhdl(dq_no_prefix)]
    pub struct U {
        left: leaf::U,
        right: leaf::U,
    }

    impl SynchronousIO for U {
        type I = leaf::In;
        type O = bool;
        type Kernel = kernel;
    }

    #[kernel]
    pub fn kernel(_cr: ClockReset, i: leaf::In, q: Q) -> (bool, D) {
        (q.left ^ q.right, D { left: i, right: i })
    }
}

mod inverter {
    use rhdl::prelude::*;

    #[derive(Clone, Debug, Synchronous, Default)]
    pub struct U;

    impl SynchronousIO for U {
        type I = bool;
        type O = bool;
        type Kernel = kernel;
    }

    impl SynchronousDQ for U {
        type D = ();
        type Q = ();
    }

    #[kernel]
    pub fn kernel(_cr: ClockReset, i: bool, _q: ()) -> (bool, ()) {
        (!i, ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rhdl::core::circuit::chain::Chain;
    use rhdl::core::ntl::{
        Object,
        object::{CircuitPort, WireOrigin},
        visit::visit_object_wires,
    };
    use std::collections::{BTreeSet, HashSet};

    /// The descriptions of all the port registers in use.
    fn port_names(ntl: &Object) -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        visit_object_wires(ntl, |_, &wire| {
            if wire.reg().is_some() && matches!(ntl.symtab[wire].origin, WireOrigin::Port { .. }) {
                names.insert(ntl.describe(wire).unwrap().to_string());
            }
        });
        names
    }

    /// The circuits that own an output port register.
    fn circuits(ntl: &Object) -> HashSet<ScopedName> {
        let mut circuits = HashSet::new();
        visit_object_wires(ntl, |_, &wire| {
            if let WireOrigin::Port {
                circuit,
                port: CircuitPort::Output,
            } = &ntl.symtab[wire].origin
            {
                circuits.insert(circuit.clone());
            }
        });
        circuits
    }

    #[test]
    fn two_instances_of_a_child_have_different_port_names() {
        let descriptor = parent::U::default().descriptor(ScopedName::top()).unwrap();
        let names = port_names(descriptor.netlist().unwrap());
        for child in ["left", "right"] {
            let prefix = format!("top.{child}.");
            let ports: Vec<_> = names
                .iter()
                .filter_map(|name| name.strip_prefix(&prefix))
                .collect();
            assert_eq!(
                ports,
                ["clk_rst.reset", "input.data", "input.enable", "output"],
                "{names:?}"
            );
        }
    }

    #[test]
    fn a_chain_in_an_array_keeps_its_whole_path() {
        let link = || Chain::new(inverter::U, inverter::U);
        let descriptor = [link(), link()].descriptor(ScopedName::top()).unwrap();
        let top = ScopedName::top();
        let mut expected = HashSet::from([top.clone()]);
        for element in ["c0", "c1"].map(|element| top.with(element)) {
            expected.extend([element.with("a"), element.with("b"), element]);
        }
        assert_eq!(circuits(descriptor.netlist().unwrap()), expected);
    }

    #[test]
    fn an_adapter_in_an_array_keeps_its_whole_path() {
        let adapter = || Adapter::<_, Red>::new(inverter::U);
        let descriptor = [adapter(), adapter()]
            .descriptor(ScopedName::top())
            .unwrap();
        let top = ScopedName::top();
        let mut expected = HashSet::from([top.clone()]);
        for element in ["c0", "c1"].map(|element| top.with(element)) {
            expected.extend([element.with("inner"), element]);
        }
        assert_eq!(circuits(descriptor.netlist().unwrap()), expected);
    }
}
