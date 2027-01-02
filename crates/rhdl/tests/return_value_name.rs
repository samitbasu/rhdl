//! A variable with the same name as its kernel is separate from the value that the
//! kernel returns.
use rhdl::core::sim::testbench::kernel::{
    test_kernel_vm_and_verilog, test_kernel_vm_and_verilog_synchronous,
};
use rhdl::prelude::*;

fn inputs() -> impl Iterator<Item = (b4, bool)> + Clone {
    (0..16).flat_map(|a| [(b4(a), false), (b4(a), true)])
}

#[test]
fn a_variable_before_an_early_return() -> miette::Result<()> {
    #[kernel]
    fn same(a: b4, early: bool) -> b4 {
        let same = a + 1;
        if early {
            return b4(9);
        }
        same
    }
    test_kernel_vm_and_verilog::<same, _, _, _>(same, inputs())?;
    Ok(())
}

#[test]
fn a_variable_assigned_after_an_early_return() -> miette::Result<()> {
    #[kernel]
    fn same(a: b4, early: bool) -> b4 {
        let mut same = a;
        if early {
            return same;
        }
        same += 3;
        same
    }
    test_kernel_vm_and_verilog::<same, _, _, _>(same, inputs())?;
    Ok(())
}

#[test]
fn a_variable_before_a_question_mark() -> miette::Result<()> {
    #[kernel]
    fn check(_cr: ClockReset, a: b4, good: bool) -> Option<b4> {
        if good { Some(a) } else { None }
    }
    #[kernel]
    fn same(cr: ClockReset, a: b4, good: bool) -> Option<b4> {
        let same = a + 1;
        let b = check(cr, a, good)?;
        Some(same + b)
    }
    let inputs = inputs().map(|(a, good)| (ClockReset::dont_care(), a, good));
    test_kernel_vm_and_verilog_synchronous::<same, _, _, _>(same, inputs)?;
    Ok(())
}

#[test]
fn an_argument_assigned_after_an_early_return() -> miette::Result<()> {
    #[kernel]
    fn same(mut same: b4, early: bool) -> b4 {
        if early {
            return b4(9);
        }
        same += 3;
        same
    }
    test_kernel_vm_and_verilog::<same, _, _, _>(same, inputs())?;
    Ok(())
}

#[test]
fn an_argument_of_another_type() -> miette::Result<()> {
    #[kernel]
    fn same(same: b4, early: bool) -> bool {
        if early {
            return true;
        }
        same == 3
    }
    test_kernel_vm_and_verilog::<same, _, _, _>(same, inputs())?;
    Ok(())
}
