//! The registers that hold a kernel's arguments keep the names the user gave them.
use rhdl::core::{CompilationMode, compile_design, rtl::spec::Operand};
use rhdl::prelude::*;

/// The name of each argument's register in the optimized RTL.
fn argument_names<K: DigitalFn>() -> Vec<Option<String>> {
    let object = compile_design::<K>(CompilationMode::Synchronous).unwrap();
    object
        .arguments
        .iter()
        .map(|arg| object.op_alias(Operand::Register(arg.unwrap())))
        .collect()
}

#[test]
fn arguments_keep_their_names() {
    #[kernel]
    fn kernel(_cr: ClockReset, i: b4, q: b4) -> b4 {
        i + q
    }
    assert_eq!(
        argument_names::<kernel>(),
        [Some("_cr".into()), Some("i".into()), Some("q".into())]
    );
}

/// However many copies are made of an argument, its register keeps its own name.
#[test]
fn copies_do_not_rename_an_argument() {
    #[kernel]
    fn copied(i: b4) -> b4 {
        let a = i;
        let b = a;
        b + 1
    }
    #[kernel]
    fn shadowed(i: b4) -> b4 {
        let a = i;
        let b = a;
        let i = b;
        let mut n = i;
        n += 1;
        n
    }
    #[kernel]
    fn returned(i: b4) -> b4 {
        i
    }
    assert_eq!(argument_names::<copied>(), [Some("i".into())]);
    assert_eq!(argument_names::<shadowed>(), [Some("i".into())]);
    assert_eq!(argument_names::<returned>(), [Some("i".into())]);
}

#[test]
fn a_callee_does_not_rename_an_argument() {
    #[kernel]
    fn callee(x: b4) -> b4 {
        x + 1
    }
    #[kernel]
    fn caller(i: b4) -> b4 {
        callee(i)
    }
    assert_eq!(argument_names::<caller>(), [Some("i".into())]);
}

#[test]
fn a_tuple_pattern_has_no_name() {
    #[kernel]
    fn kernel((a, b): (b4, b4)) -> b4 {
        a + b
    }
    assert_eq!(argument_names::<kernel>(), [None]);
}
