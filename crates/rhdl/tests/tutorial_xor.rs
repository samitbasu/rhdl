use rhdl::prelude::*;

use rhdl_core::trace::{container::TraceContainer, session::Session};
use test_log::test;

#[derive(Circuit, Clone)]
struct XorGate;

impl CircuitDQ for XorGate {
    type D = ();
    type Q = ();
}

impl CircuitIO for XorGate {
    type I = Signal<(bool, bool), Red>;
    type O = Signal<bool, Red>;
    type Kernel = xor_gate;
}

#[kernel]
fn xor_gate(i: Signal<(bool, bool), Red>, _q: ()) -> (Signal<bool, Red>, ()) {
    let (a, b) = i.val();
    let c = a ^ b;
    (signal(c), ())
}

#[test]
fn test_all_inputs() {
    let inputs = [(false, false), (false, true), (true, false), (true, true)];
    let outputs = [false, true, true, false];
    inputs.iter().zip(outputs.iter()).for_each(|(inp, outp)| {
        let (y, ()) = xor_gate(signal(*inp), ());
        assert_eq!(y.val(), *outp);
    });
}

#[test]
fn test_verilog_output() -> miette::Result<()> {
    let expect = expect_test::expect![[r#"
        module xor_gate(input wire [1:0] i, output wire [0:0] o);
           wire [0:0] od;
           assign o = od[0:0];
           assign od = kernel_xor_gate(i);
           function [0:0] kernel_xor_gate(input reg [1:0] arg_0);
                 // i
                 reg [1:0] r0;
                 // i
                 reg [1:0] r1;
                 reg [1:0] r2;
                 reg [1:0] r3;
                 reg [0:0] r4;
                 // a
                 reg [0:0] r5;
                 reg [0:0] r6;
                 // b
                 reg [0:0] r7;
                 reg [0:0] r8;
                 reg [0:0] r9;
                 reg [0:0] r10;
                 // c
                 reg [0:0] r11;
                 reg [0:0] r12;
                 reg [0:0] r13;
                 reg [0:0] r14;
                 reg [0:0] r15;
                 // xor_gate
                 reg [0:0] r16;
                 begin
                    r1 = arg_0;
                    r0 = r1;
                    r2 = r0;
                    r3 = r2;
                    r4 = r3[0:0];
                    r5 = r4;
                    r6 = r3[1:1];
                    r7 = r6;
                    r8 = r5;
                    r9 = r7;
                    r10 = r8 ^ r9;
                    r11 = r10;
                    r12 = r11;
                    r13 = r12;
                    r14 = r13;
                    r15 = r14;
                    r16 = r15;
                    kernel_xor_gate = r16;
                 end
           endfunction
        endmodule
    "#]];
    let gate = XorGate;
    let descriptor = gate.descriptor("xor_gate".into())?;
    let hdl = descriptor.hdl()?;
    expect.assert_eq(&hdl.modules.to_string());
    Ok(())
}

#[test]
fn test_simulation() {
    let gate = XorGate;
    let inputs = [(false, false), (false, true), (true, false), (true, true)];
    let outputs = [false, true, true, false];
    let mut state = gate.init();
    for (inp, outp) in inputs.iter().zip(outputs.iter()) {
        let output = gate.sim(signal(*inp), &mut state);
        assert_eq!(output.val(), *outp);
    }
}

#[test]
fn test_svg() {
    let gate = XorGate;
    let inputs = [(false, false), (false, true), (true, false), (true, true)];
    let mut state = gate.init();
    let session = Session::default();
    let mut svg = SvgFile::default();
    for (time, inp) in inputs.iter().cycle().take(5).enumerate() {
        let sample = session.traced_at_time((time * 100) as u64, || {
            let _output = gate.sim(signal(*inp), &mut state);
        });
        eprintln!("{sample}");
        svg.record(&sample).unwrap();
    }
    expect_test::expect_file!["expect/xor.svg"]
        .assert_eq(&svg.to_string(&SvgOptions::default()).unwrap());
}

#[test]
fn test_vcd() {
    let gate = XorGate;
    let inputs = [(false, false), (false, true), (true, false), (true, true)];
    let mut state = gate.init();
    let session = Session::default();
    let mut vcd = VcdFile::default();
    for (time, inp) in inputs.iter().cycle().take(5).enumerate() {
        let sample = session.traced_at_time((time * 100) as u64, || {
            let _output = gate.sim(signal(*inp), &mut state);
        });
        vcd.record(&sample).unwrap();
    }
    let manifest_dir = std::env!("CARGO_MANIFEST_DIR");
    let vcd_path = std::path::Path::new(manifest_dir).join("tests/expect/xor.vcd");
    let hash = vcd.dump_to_file(&vcd_path).unwrap();
    expect_test::expect!["acf4ef6f779d2ce55c90a85b80f42f736e25170157cb653622790f674f3f2cea"]
        .assert_eq(&hash);
}
