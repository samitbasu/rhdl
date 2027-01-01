//! Each register in a netlist records the source lines that assign it, before
//! any optimization.
use rhdl::prelude::*;
use rhdl_core::ntl::{
    Object, from_rtl::build_ntl_from_rtl, object::WireOrigin, visit::visit_wires,
};

/// The source text of each assignment to the last register called `name`, such
/// as `d.a[0]`.  A variable gets a new register each time any part of it is
/// assigned.
fn assigned_at(ntl: &Object, name: &str) -> Vec<String> {
    let mut last = None;
    for lop in &ntl.ops {
        visit_wires(&lop.op, |sense, &wire| {
            if sense.is_write() && ntl.describe(wire).to_string() == name {
                last = Some(wire);
            }
        });
    }
    let wire = last.unwrap_or_else(|| panic!("nothing writes {name}"));
    let WireOrigin::Kernel { assigned_at, .. } = &ntl.symtab[wire].origin else {
        panic!("{name} is not from a kernel");
    };
    assigned_at
        .iter()
        .map(|loc| ntl.code.sources[&loc.func].text(loc.node).to_string())
        .collect()
}

fn netlist<K: DigitalFn>() -> Object {
    build_ntl_from_rtl(&compile_design::<K>(CompilationMode::Synchronous).unwrap())
}

#[derive(PartialEq, Clone, Copy, Debug, Digital)]
pub struct Pair {
    a: b2,
    b: b2,
}

#[test]
fn a_field_keeps_its_own_assignment() {
    #[kernel]
    fn kernel(x: b2, y: b2) -> Pair {
        let mut d = Pair::dont_care();
        d.a = x;
        d.b = y;
        d
    }
    let ntl = netlist::<kernel>();
    assert_eq!(assigned_at(&ntl, "d.a[0]"), ["d.a = x"]);
    assert_eq!(assigned_at(&ntl, "d.b[0]"), ["d.b = y"]);
}

#[test]
fn a_mux_has_the_assignments_from_both_arms_for_that_field_only() {
    #[kernel]
    fn kernel(s: bool, x: b2, y: b2) -> Pair {
        let mut d = Pair::dont_care();
        if s {
            d.a = x;
            d.b = y;
        } else {
            d.a = y;
            d.b = x;
        }
        d
    }
    let ntl = netlist::<kernel>();
    assert_eq!(assigned_at(&ntl, "d.a[0]"), ["d.a = x", "d.a = y"]);
    assert_eq!(assigned_at(&ntl, "d.b[0]"), ["d.b = y", "d.b = x"]);
}

#[test]
fn a_nested_mux_has_every_assignment() {
    #[kernel]
    fn kernel(s: bool, t: bool, x: b2, y: b2) -> Pair {
        let mut d = Pair::dont_care();
        d.b = x;
        d.a = x;
        if s {
            if t {
                d.a = y;
            } else {
                d.a = x + y;
            }
        }
        d
    }
    let ntl = netlist::<kernel>();
    assert_eq!(
        assigned_at(&ntl, "d.a[0]"),
        ["d.a = x", "d.a = y", "d.a = x + y"]
    );
    assert_eq!(assigned_at(&ntl, "d.b[0]"), ["d.b = x"]);
}

#[test]
fn a_case_has_the_assignments_from_every_arm_for_that_field_only() {
    #[kernel]
    fn kernel(s: b2, x: b2, y: b2) -> Pair {
        let mut d = Pair::dont_care();
        d.b = y;
        match s {
            Bits::<2>(0) => d.a = x,
            Bits::<2>(1) => d.a = y,
            _ => d.a = x + y,
        }
        d
    }
    let ntl = netlist::<kernel>();
    assert_eq!(
        assigned_at(&ntl, "d.a[0]"),
        ["d.a = x", "d.a = y", "d.a = x + y"]
    );
    assert_eq!(assigned_at(&ntl, "d.b[0]"), ["d.b = y"]);
}

#[test]
fn assigned_constants_keep_their_own_assignments() {
    #[kernel]
    fn kernel(s: bool, x: b2) -> Pair {
        let mut d = Pair::dont_care();
        d.b = x;
        if s {
            d.a = b2(3);
        } else {
            d.a = b2(0);
        }
        d
    }
    let ntl = netlist::<kernel>();
    assert_eq!(assigned_at(&ntl, "d.a[0]"), ["d.a = b2(3)", "d.a = b2(0)"]);
}

/// The initial value is folded into one constant, which doesn't record where
/// each field was assigned.
#[test]
fn a_field_left_at_its_constant_value_is_not_credited_to_another_field() {
    #[kernel]
    fn kernel(x: b2) -> Pair {
        let mut d = Pair { a: b2(0), b: b2(0) };
        d.a = x;
        d
    }
    let ntl = netlist::<kernel>();
    assert_eq!(assigned_at(&ntl, "d.a[0]"), ["d.a = x"]);
    assert!(assigned_at(&ntl, "d.b[0]").is_empty());
}
