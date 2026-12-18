#![allow(unused_variables)]
#![allow(unused_assignments)]
#![allow(unused_mut)]
#![allow(unreachable_code)]
#![allow(unused_must_use)]
#![allow(dead_code)]

use rhdl::prelude::*;
use rhdl_core::trace::{container::TraceContainer, session::Session};

#[test]
#[allow(dead_code)]
#[allow(clippy::just_underscores_and_digits)]
fn test_derive() {
    #[derive(PartialEq, Default, Clone, Copy, Digital)]
    enum Test {
        A,
        B(Bits<16>),
        C {
            a: Bits<32>,
            b: Bits<8>,
        },
        #[default]
        D,
    }
    trace("test", &Test::A);
}

#[test]
#[allow(dead_code)]
fn test_derive_no_payload() {
    #[derive(PartialEq, Default, Clone, Copy, Digital)]
    pub enum State {
        Init,
        Boot,
        Running,
        Stop,
        Boom,
        #[default]
        Unknown,
    }
    trace("state", &State::Running);
}

#[test]
fn test_derive_digital_simple_struct() {
    use rhdl::bits::alias::*;

    #[derive(PartialEq, Debug, Digital, Clone, Copy)]
    struct Test {
        a: bool,
        b: b8,
    }

    let foo_test = Test {
        a: true,
        b: b8::from(0b10101011),
    };

    println!("foo val: {}", foo_test.binary_string());
    let test_kind = Test::static_kind();
    let (range, kind) = bit_range(test_kind, &Path::default().field("b")).unwrap();
    println!("range: {range:?}");
    println!("kind: {kind:?}");
    assert_eq!(range, 1..9);
    assert_eq!(kind, Kind::make_bits(8));
    let bits = foo_test.bin();
    let bits = &bits[range];
    assert_eq!(bits.len(), 8);
    assert_eq!(
        *bits,
        *bitx_vec(&[true, true, false, true, false, true, false, true])
    );
}

#[test]
#[allow(dead_code)]
fn test_derive_complex_enum_and_decode_with_path() -> anyhow::Result<()> {
    use rhdl::bits::alias::*;
    use rhdl::core::types::path::*;

    #[derive(PartialEq, Debug, Default, Clone, Copy, Digital)]
    enum Test {
        A,
        B(b2, b3),
        C {
            a: b8,
            b: b8,
        },
        #[default]
        D,
    }

    let foo_test = Test::B(b2::from(0b10), b3::from(0b101));
    let disc = Path::default().payload(stringify!(B)).tuple_index(1);
    let index = bit_range(Test::static_kind(), &disc)?;
    println!("{index:?}");
    let bits = foo_test.bin();
    let bits = &bits[index.0];
    println!("Extracted bits: {}", bitx_string(bits));
    let (disc_range, disc_kind) = bit_range(Test::static_kind(), &Path::default().discriminant())?;
    println!("{disc_range:?}");
    println!("{disc_kind:?}");
    let disc_bits = foo_test.bin();
    let disc_bits = &disc_bits[disc_range];
    assert_eq!(disc_bits, [BitX::One, BitX::Zero]);
    Ok(())
}

#[test]
fn test_derive_digital_complex_enum() {
    use rhdl::bits::alias::*;

    #[derive(PartialEq, Debug, Default, Clone, Copy, Digital)]
    enum Test {
        A,
        B(b2, b3),
        C {
            a: b8,
            b: b8,
        },
        #[default]
        D,
    }

    let foo_1 = Test::C {
        a: b8::from(0b10101010),
        b: b8::from(0b11010111),
    };

    println!("foo val: {}", foo_1.binary_string());

    let foo_2 = Test::B(b2::from(0b10), b3::from(0b101));

    println!("foo val: {}", foo_2.binary_string());

    let foo_3 = Test::A;
    let session = Session::default();
    let mut vcd_file = VcdFile::new();
    let t0 = session.traced_at_time(0, || trace("test", &foo_1));
    vcd_file.record(&t0).unwrap();
    let t1 = session.traced_at_time(1_000, || trace("test", &foo_2));
    vcd_file.record(&t1).unwrap();
    let t2 = session.traced_at_time(2_000, || trace("test", &foo_3));
    vcd_file.record(&t2).unwrap();
    let t3 = session.traced_at_time(3_000, || trace("test", &foo_1));
    vcd_file.record(&t3).unwrap();
    let manifest_dir = std::env!("CARGO_MANIFEST_DIR");
    let vcd_path = std::path::Path::new(manifest_dir).join("tests/expect/vcd_ng_enum.vcd");
    let hash = vcd_file.dump_to_file(&vcd_path).unwrap();
    expect_test::expect!["4975c2d1c4c686d797a316de76445703538e2a888ed73bd36a3e88b65ad0140b"]
        .assert_eq(&hash);
}

#[test]
fn test_derive_enum_explicit_discriminant_width() {
    use rhdl::bits::alias::*;

    #[derive(PartialEq, Debug, Default, Clone, Copy, Digital)]
    #[rhdl(discriminant_width = 4)]
    enum Test {
        A,
        B(b2, b3),
        C {
            a: b8,
            b: b8,
        },
        #[default]
        D,
    }

    let (range, kind) = bit_range(Test::static_kind(), &Path::default().discriminant()).unwrap();
    assert_eq!(range.len(), 4);
    assert_eq!(kind, Kind::make_bits(4));
}

#[test]
fn test_derive_enum_alignment_lsb() {
    use rhdl::bits::alias::*;

    #[derive(PartialEq, Debug, Default, Clone, Copy, Digital)]
    #[rhdl(discriminant_align = "lsb")]
    enum Test {
        A,
        B(b2, b3),
        C {
            a: b8,
            b: b8,
        },
        #[default]
        D,
    }
    let (range, kind) = bit_range(Test::static_kind(), &Path::default().discriminant()).unwrap();
    assert_eq!(range, 0..2);
    assert_eq!(kind, Kind::make_bits(2));
}

// The derive takes the max of the variants' widths with `const_max!`, one
// argument per variant. When that expansion grew exponentially, an enum this
// size never finished compiling, so this test guards build time as well.
#[test]
fn test_derive_enum_with_many_variants() {
    use rhdl::bits::alias::*;

    #[derive(PartialEq, Debug, Default, Clone, Copy, Digital)]
    enum Test {
        #[default]
        V0,
        V1(b1),
        V2(b2),
        V3(b3),
        V4(b4),
        V5(b5),
        V6(b6),
        V7(b7),
        V8(b8),
        V9(b9),
        V10(b10),
        V11(b11),
        V12(b12),
        V13(b13),
        V14(b14),
        V15(b15),
        V16(b16),
        V17(b17),
        V18(b18),
        V19(b19),
        V20(b20),
        V21(b21),
        V22(b22),
        V23(b23),
        V24(b24),
        V25(b25),
        V26(b26),
        V27(b27),
        V28(b28),
        V29(b29),
        V30(b30),
        V31(b1),
    }

    let (range, _) = bit_range(Test::static_kind(), &Path::default().discriminant()).unwrap();
    assert_eq!(range.len(), 5);
    assert_eq!(Test::BITS, 5 + 30);
}

#[test]
fn test_derive_generic_struct() {
    #[derive(Copy, Clone, PartialEq, Digital)]
    pub struct Request<T, const N: usize>
    where
        T: Digital,
        rhdl_bits::W<N>: BitWidth,
    {
        data: T,
        address: Bits<N>,
    }
}
