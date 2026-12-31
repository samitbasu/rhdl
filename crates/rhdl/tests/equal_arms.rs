//! An `if` whose arms have the same value must not leave a mux behind, however
//! many copies that value goes through on the way.
use rhdl::core::rtl::spec::OpCode;
use rhdl::prelude::*;

#[kernel]
fn copies_of_one_register(c: bool, a: b8) -> b8 {
    let x = a;
    let y = a;
    if c { x } else { y }
}

#[kernel]
fn equal_literals(c: bool) -> b8 {
    let x = b8(0);
    let y = b8(0);
    if c { x } else { y }
}

#[kernel]
fn copies_of_equal_literals(c: bool) -> b8 {
    let x = b8(0);
    let x1 = x;
    let x2 = x1;
    let y = b8(0);
    if c { x2 } else { y }
}

#[kernel]
fn different_literals(c: bool) -> b8 {
    let x = b8(0);
    let y = b8(1);
    if c { x } else { y }
}

#[kernel]
fn a_literal_and_a_register(c: bool, a: b8) -> b8 {
    let x = b8(0);
    let y = a;
    if c { x } else { y }
}

fn has_mux(object: &Object) -> bool {
    object
        .ops
        .iter()
        .any(|lop| matches!(lop.op, OpCode::Select(_) | OpCode::Case(_)))
}

#[test]
fn equal_arms_leave_no_mux() -> miette::Result<()> {
    let mode = CompilationMode::Synchronous;
    for object in [
        compile_design::<copies_of_one_register>(mode)?,
        compile_design::<equal_literals>(mode)?,
        compile_design::<copies_of_equal_literals>(mode)?,
    ] {
        assert!(!has_mux(&object), "{object:?}");
    }
    Ok(())
}

#[test]
fn different_arms_keep_the_mux() -> miette::Result<()> {
    let mode = CompilationMode::Synchronous;
    for object in [
        compile_design::<different_literals>(mode)?,
        compile_design::<a_literal_and_a_register>(mode)?,
    ] {
        assert!(has_mux(&object), "{object:?}");
    }
    Ok(())
}
