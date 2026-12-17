use rhdl::core::{
    rtl::spec::AluBinary, rtl::spec::Binary, sim::testbench::kernel::test_kernel_vm_and_verilog,
    sim::testbench::kernel::test_kernel_vm_and_verilog_synchronous,
};
use rhdl::prelude::*;
#[cfg(test)]
mod common;

use common::*;

#[test]
fn test_dynamic_vs_static_indexing_on_assign() -> miette::Result<()> {
    #[kernel]
    fn foo(mut a: [b4; 8]) -> b4 {
        let c = 3;
        let p = bits(4);
        a[c] = p; // Should compile down to a static index.
        a[c]
    }
    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;
    rtl.ops
        .iter()
        .for_each(|op| assert!(!matches!(op.op, rhdl::core::rtl::spec::OpCode::Case(_))));
    Ok(())
}

#[test]
fn test_dynamic_vs_static_indexing() -> miette::Result<()> {
    #[kernel]
    fn foo(a: [b4; 8]) -> b4 {
        let c = 3;
        a[c] // Should compile down to a static index.
    }
    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;
    rtl.ops
        .iter()
        .for_each(|op| assert!(!matches!(op.op, rhdl::core::rtl::spec::OpCode::Case(_))));
    Ok(())
}

#[test]
fn test_dynamic_indexing_lowers_with_multiple_dimensions() -> miette::Result<()> {
    #[kernel]
    fn foo(a: [[b4; 8]; 8]) -> b4 {
        let c = 3;
        let d = 4;
        a[c][d] // Should compile down to a static index.
    }
    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;
    rtl.ops
        .iter()
        .for_each(|op| assert!(!matches!(op.op, rhdl::core::rtl::spec::OpCode::Case(_))));
    Ok(())
}

#[test]
fn test_dynamic_splice_lowers_with_multiple_dimensions() -> miette::Result<()> {
    #[kernel]
    fn foo(mut a: [[b4; 8]; 8]) -> b4 {
        let c = 3;
        let d = 4;
        a[c][d] = bits(5); // Should compile down to a static splice.
        a[c][d]
    }
    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;
    rtl.ops
        .iter()
        .for_each(|op| assert!(!matches!(op.op, rhdl::core::rtl::spec::OpCode::Case(_))));
    Ok(())
}

#[test]
fn test_left_signed_shift_with_constant_argument() -> miette::Result<()> {
    #[kernel]
    fn foo(a: Signal<s8, Red>) -> Signal<s8, Red> {
        let a = a.val();
        let a = a << 2; // Should compile down to an indexing operation.
        signal(a)
    }
    let rtl = compile_design::<foo>(CompilationMode::Asynchronous)?;
    rtl.ops.iter().for_each(|op| {
        assert!(!matches!(
            op.op,
            rhdl::core::rtl::spec::OpCode::Binary(Binary {
                op: AluBinary::Shl,
                ..
            })
        ))
    });
    test_kernel_vm_and_verilog::<foo, _, _, _>(foo, s8_red())?;
    Ok(())
}

#[test]
fn test_left_shift_with_constant_argument() -> miette::Result<()> {
    #[kernel]
    fn foo(a: Signal<b8, Red>) -> Signal<b8, Red> {
        let a = a.val();
        let a = a << 2; // Should compile down to an indexing operation.
        signal(a)
    }
    let rtl = compile_design::<foo>(CompilationMode::Asynchronous)?;
    rtl.ops.iter().for_each(|op| {
        assert!(!matches!(
            op.op,
            rhdl::core::rtl::spec::OpCode::Binary(Binary {
                op: AluBinary::Shl,
                ..
            })
        ))
    });
    test_kernel_vm_and_verilog::<foo, _, _, _>(foo, tuple_exhaustive_red())?;
    Ok(())
}

#[test]
fn test_right_shift_with_constant_argument() -> miette::Result<()> {
    #[kernel]
    fn foo(a: Signal<b8, Red>) -> Signal<b8, Red> {
        let a = a.val();
        let a = a >> 2; // Should compile down to an indexing operation.
        signal(a)
    }
    let rtl = compile_design::<foo>(CompilationMode::Asynchronous)?;
    rtl.ops.iter().for_each(|op| {
        assert!(!matches!(
            op.op,
            rhdl::core::rtl::spec::OpCode::Binary(Binary {
                op: AluBinary::Shr,
                ..
            })
        ))
    });
    test_kernel_vm_and_verilog::<foo, _, _, _>(foo, tuple_exhaustive_red())?;
    Ok(())
}

#[test]
fn test_right_signed_shift_with_constant_argument() -> miette::Result<()> {
    #[kernel]
    fn foo(a: Signal<s8, Red>) -> Signal<s8, Red> {
        let a = a.val();
        let a = a >> 2; // Should compile down to an indexing operation.
        signal(a)
    }
    let rtl = compile_design::<foo>(CompilationMode::Asynchronous)?;
    rtl.ops.iter().for_each(|op| {
        assert!(!matches!(
            op.op,
            rhdl::core::rtl::spec::OpCode::Binary(Binary {
                op: AluBinary::Shr,
                ..
            })
        ))
    });
    test_kernel_vm_and_verilog::<foo, _, _, _>(foo, s8_red())?;
    Ok(())
}

#[test]
fn test_constant_propagation_with_dynamic_indexing() -> miette::Result<()> {
    #[kernel]
    fn foo(a: [b4; 8]) -> b4 {
        let c = 3;
        a[c + 1] // Should compile down to a static index.
    }
    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;
    rtl.ops
        .iter()
        .for_each(|op| assert!(!matches!(op.op, rhdl::core::rtl::spec::OpCode::Case(_))));
    Ok(())
}

#[test]
fn test_constant_propagation_with_array() -> miette::Result<()> {
    #[kernel]
    fn foo(a: [b4; 8]) -> b4 {
        let c = [3, 4];
        a[c[0] + c[1]] // Should compile down to a static index.
    }
    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;

    rtl.ops
        .iter()
        .for_each(|op| assert!(!matches!(op.op, rhdl::core::rtl::spec::OpCode::Case(_))));
    Ok(())
}

#[test]
fn test_constant_propagation_with_tuple() -> miette::Result<()> {
    #[kernel]
    fn foo(a: [b4; 8]) -> b4 {
        let c = (3, 4);
        let d = c.0 + c.1;
        a[d] // Should compile down to a static index.
    }
    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;

    rtl.ops
        .iter()
        .for_each(|op| assert!(!matches!(op.op, rhdl::core::rtl::spec::OpCode::Case(_))));
    Ok(())
}

#[test]
fn test_constant_propogation_with_select() -> miette::Result<()> {
    #[kernel]
    fn foo(a: [b4; 8]) -> b4 {
        let mut c = [3, 4];
        c[1] = 2;
        let d = c[0] + c[1];
        let d = if d > 5 { d } else { 4 };
        a[d] // Should compile down to a static splice.
    }
    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;

    rtl.ops
        .iter()
        .for_each(|op| assert!(!matches!(op.op, rhdl::core::rtl::spec::OpCode::Case(_))));
    Ok(())
}

#[test]
fn test_constant_propogation_with_splice() -> miette::Result<()> {
    #[kernel]
    fn foo(a: [b4; 8]) -> b4 {
        let mut c = [3, 4];
        c[1] = 2;
        let d = c[0] + c[1];
        a[d] // Should compile down to a static splice.
    }
    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;

    rtl.ops
        .iter()
        .for_each(|op| assert!(!matches!(op.op, rhdl::core::rtl::spec::OpCode::Case(_))));
    Ok(())
}

#[test]
fn test_constant_propogation_with_struct() -> miette::Result<()> {
    #[derive(PartialEq, Clone, Digital, Copy)]
    struct FooStruct {
        a: b4,
        b: b4,
    }

    #[kernel]
    fn foo(a: [b4; 8]) -> b4 {
        let c = FooStruct {
            a: bits(3),
            b: bits(4),
        };
        let d = c.a + c.b;
        a[d] // Should compile down to a static splice.
    }
    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;

    rtl.ops
        .iter()
        .for_each(|op| assert!(!matches!(op.op, rhdl::core::rtl::spec::OpCode::Case(_))));
    Ok(())
}

#[test]
fn test_constant_propogation_with_struct_with_rest() -> miette::Result<()> {
    #[derive(PartialEq, Clone, Copy, Digital)]
    struct FooStruct {
        a: b4,
        b: b4,
    }

    #[kernel]
    fn foo(a: [b4; 8]) -> b4 {
        let q = FooStruct {
            a: bits(3),
            b: bits(4),
        };
        let c = FooStruct { a: bits(3), ..q };
        let d = c.a + c.b;
        a[d] // Should compile down to a static splice.
    }
    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;

    rtl.ops
        .iter()
        .for_each(|op| assert!(!matches!(op.op, rhdl::core::rtl::spec::OpCode::Case(_))));
    Ok(())
}

#[test]
fn test_constant_propogation_with_enum() -> miette::Result<()> {
    #[derive(PartialEq, Default, Clone, Copy, Digital)]
    enum FooEnum {
        #[default]
        A,
        B(b4),
    }

    #[kernel]
    fn foo(a: [b4; 8]) -> b4 {
        let c = FooEnum::A;
        let d = match c {
            FooEnum::A => 3,
            FooEnum::B(_x) => 5,
        };
        a[d] // Should compile down to a static splice.
    }
    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;

    rtl.ops
        .iter()
        .for_each(|op| assert!(!matches!(op.op, rhdl::core::rtl::spec::OpCode::Case(_))));
    Ok(())
}

#[test]
#[allow(unused_assignments)]
fn test_constant_propagation_through_assigns() -> miette::Result<()> {
    #[kernel]
    fn foo(a: [b4; 8]) -> b4 {
        let mut c = 3;
        c = 4;
        let d = c;
        a[d] // Should compile down to a static index.
    }
    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;

    rtl.ops
        .iter()
        .for_each(|op| assert!(!matches!(op.op, rhdl::core::rtl::spec::OpCode::Case(_))));
    Ok(())
}

#[test]
fn test_constant_propagation_through_loops() -> miette::Result<()> {
    #[kernel]
    fn foo(a: [b4; 8]) -> b4 {
        let mut c = 3;
        for _k in 0..4 {
            c += 1;
        }
        a[c] // Should compile down to a static index.
    }
    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;

    rtl.ops
        .iter()
        .for_each(|op| assert!(!matches!(op.op, rhdl::core::rtl::spec::OpCode::Case(_))));
    Ok(())
}

#[test]
fn test_constant_propagation_through_sub_kernels() -> miette::Result<()> {
    #[kernel]
    fn foo(a: [b4; 8]) -> b4 {
        let c = bits(3);
        let d = bar(c);
        a[d]
    }

    #[kernel]
    fn bar(a: b4) -> b4 {
        a + 1
    }

    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;

    rtl.ops
        .iter()
        .for_each(|op| assert!(!matches!(op.op, rhdl::core::rtl::spec::OpCode::Case(_))));
    Ok(())
}

fn no_empty_operands(rtl: &Object) -> bool {
    rtl.symtab.iter_lit().all(|(_lid, (tb, _))| !tb.is_empty())
        && rtl
            .symtab
            .iter_reg()
            .all(|(_rid, (kind, _))| !kind.is_empty())
}

/*
Object foo
  fn_id FnID(d86f2bbbdf22045f)
  arguments [Some(r1)]
  return_register r4
Reg r0 : b0
Reg r1 : b1
Reg r2 : b1
Reg r3 : b0
Reg r4 : b1
// let (c, d, ) = a;

r0 <- r1[0..0]
r2 <- r1[0..1]
// let q = (c, c, );

r3 <- { r0, r0 }
// (q, d, )

r4 <- { r3, r2 }


*/
#[test]
fn test_empty_expressions_dropped() -> miette::Result<()> {
    #[kernel]
    fn foo(a: ((), bool)) -> (((), ()), bool) {
        let (c, d) = a;
        let p = ();
        let q = (c, p);
        (q, d)
    }

    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;
    assert!(no_empty_operands(&rtl));
    Ok(())
}

#[test]
fn test_empty_splices_dropped() -> miette::Result<()> {
    #[derive(PartialEq, Clone, Copy, Digital)]
    struct Foo {
        a: b1,
        b: (),
    }

    #[kernel]
    fn foo(mut a: Foo, c: ()) -> Foo {
        a.b = c;
        a
    }

    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;
    assert!(no_empty_operands(&rtl));
    Ok(())
}

#[test]
#[allow(clippy::let_unit_value)]
fn test_empty_index_dropped() -> miette::Result<()> {
    #[kernel]
    fn foo(a: ([(); 8], b1), b: b1) -> ((), b1) {
        let c = a.0[3];
        (c, b)
    }

    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;
    assert!(no_empty_operands(&rtl));
    Ok(())
}

#[test]
fn test_empty_dynamic_splices_dropped() -> miette::Result<()> {
    #[kernel]
    fn foo(mut a: ([(); 8], b1), b: b3) -> ([(); 8], b1) {
        a.0[b] = ();
        a
    }

    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;
    assert!(no_empty_operands(&rtl));
    Ok(())
}

#[test]
fn test_empty_dynamic_index_dropped() -> miette::Result<()> {
    #[kernel]
    fn foo(a: ([(); 8], b1), b: b3) -> ((), b1) {
        (a.0[b], a.1)
    }

    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;
    assert!(no_empty_operands(&rtl));
    Ok(())
}

#[test]
fn test_lower_multiplies_to_shifts() -> miette::Result<()> {
    #[kernel]
    fn foo(a: [[bool; 8]; 8], b: b3, c: b3) -> bool {
        a[b][c]
    }

    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;
    assert!(rtl.ops.iter().all(|op| !matches!(
        op.op,
        rhdl::core::rtl::spec::OpCode::Binary(Binary {
            op: AluBinary::Mul,
            ..
        })
    )));
    Ok(())
}

#[test]
#[allow(unused_variables)]
fn test_empty_indices_dropped() -> miette::Result<()> {
    #[derive(PartialEq, Clone, Copy, Digital)]
    struct Foo {
        a: b1,
        b: (),
    }

    #[kernel]
    fn foo(a: Foo) -> b1 {
        let () = a.b;
        let _c = (a.b, ());
        a.a
    }
    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;
    assert!(no_empty_operands(&rtl));
    Ok(())
}

#[test]
#[allow(clippy::let_unit_value)]
#[allow(unused_variables)]
fn test_empty_case_dropped() -> miette::Result<()> {
    #[derive(PartialEq, Default, Clone, Copy, Digital)]
    enum Color {
        #[default]
        Red,
        Green,
        Blue,
        Black,
    }

    #[kernel]
    fn foo(a: Color) -> b4 {
        let ret;
        let _mt = match a {
            Color::Red => {
                ret = bits(1);
            }
            Color::Green => {
                ret = bits(2);
            }
            Color::Blue => {
                ret = bits(3);
            }
            Color::Black => {
                ret = bits(4);
            }
        };
        ret
    }
    let rtl = compile_design::<foo>(CompilationMode::Synchronous)?;
    assert!(no_empty_operands(&rtl));
    Ok(())
}

#[test]
fn test_two_way_match_becomes_select() -> miette::Result<()> {
    #[kernel]
    fn on_bool(a: bool, x: b4, y: b4) -> b4 {
        match a {
            true => x,
            false => y,
        }
    }
    #[kernel]
    fn on_option(a: Option<b4>, y: b4) -> b4 {
        match a {
            Some(x) => x,
            None => y,
        }
    }
    for object in [
        compile_design_stage1::<on_bool>(CompilationMode::Synchronous)?,
        compile_design_stage1::<on_option>(CompilationMode::Synchronous)?,
    ] {
        let count = |test: fn(&OpCode) -> bool| object.ops.iter().filter(|x| test(&x.op)).count();
        assert_eq!(count(|op| matches!(op, OpCode::Case(_))), 0, "{object:?}");
        assert_eq!(count(|op| matches!(op, OpCode::Select(_))), 1, "{object:?}");
    }
    let inputs = exhaustive::<1>()
        .into_iter()
        .flat_map(|a| exhaustive::<4>().into_iter().map(move |x| (a == 1, x, !x)));
    test_kernel_vm_and_verilog_synchronous::<on_bool, _, _, _>(on_bool, inputs)?;
    let inputs = exhaustive::<4>()
        .into_iter()
        .flat_map(|x| [(Some(x), !x), (None, !x)]);
    test_kernel_vm_and_verilog_synchronous::<on_option, _, _, _>(on_option, inputs)?;
    Ok(())
}

#[test]
fn test_select_between_equal_constants_is_removed() -> miette::Result<()> {
    #[kernel]
    #[allow(clippy::if_same_then_else)]
    fn same(a: bool) -> b4 {
        if a { b4(3) } else { b4(3) }
    }
    #[kernel]
    fn different(a: bool) -> b4 {
        if a { b4(3) } else { b4(5) }
    }
    let has_select = |object: rhdl::core::rhif::Object| {
        object.ops.iter().any(|x| matches!(x.op, OpCode::Select(_)))
    };
    assert!(!has_select(compile_design_stage1::<same>(
        CompilationMode::Synchronous
    )?));
    assert!(has_select(compile_design_stage1::<different>(
        CompilationMode::Synchronous
    )?));
    Ok(())
}
