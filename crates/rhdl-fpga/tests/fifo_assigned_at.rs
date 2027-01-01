//! The netlists of the FIFO kernels record where each output is assigned.
use rhdl::core::ntl::{from_rtl::build_ntl_from_rtl, object::WireOrigin, visit::visit_wires};
use rhdl::prelude::*;
use rhdl_fpga::fifo::{synchronous::fifo_kernel, write_logic::write_logic};

/// The source text of each assignment to the last register called `name`.
fn assigned_at<K: DigitalFn>(name: &str) -> Vec<String> {
    let ntl = build_ntl_from_rtl(&compile_design::<K>(CompilationMode::Synchronous).unwrap());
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

#[test]
fn write_enable_is_assigned_in_both_branches_of_the_if_let() {
    assert_eq!(
        assigned_at::<fifo_kernel<b8, 3>>("d.write_logic.write_enable"),
        [
            "d.write_logic.write_enable = true",
            "d.write_logic.write_enable = false"
        ]
    );
}

#[test]
fn each_output_of_the_write_logic_is_assigned_once_and_then_by_the_reset() {
    for (name, assignments) in [
        (
            "d.write_address[0]",
            [
                "d.write_address = write_address",
                "d.write_address = bits(0)",
            ],
        ),
        ("o.full", ["o.full = full", "o.full = false"]),
        (
            "o.ram_write_address[0]",
            [
                "o.ram_write_address = q.write_address",
                "o.ram_write_address = bits(0)",
            ],
        ),
    ] {
        assert_eq!(assigned_at::<write_logic<3>>(name), assignments, "{name}");
    }
}
