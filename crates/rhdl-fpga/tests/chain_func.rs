use expect_test::expect;
use rhdl::{core::circuit::chain::Chain, prelude::*};

mod auto_counter {
    use rhdl::prelude::*;
    use rhdl_fpga::core::dff;

    #[derive(Debug, Clone, Default, SynchronousDQ, Synchronous)]
    #[rhdl(dq_no_prefix)]
    pub struct U<const N: usize>
    where
        rhdl::bits::W<N>: BitWidth,
    {
        count: dff::DFF<Bits<N>>,
    }

    impl<const N: usize> SynchronousIO for U<N>
    where
        rhdl::bits::W<N>: BitWidth,
    {
        type I = ();
        type O = Bits<N>;
        type Kernel = auto_counter_kernel<N>;
    }

    #[kernel]
    pub fn auto_counter_kernel<const N: usize>(_cr: ClockReset, _i: (), q: Q<N>) -> (Bits<N>, D<N>)
    where
        rhdl::bits::W<N>: BitWidth,
    {
        (q.count, D::<N> { count: q.count + 1 })
    }
}

mod doubler {
    use rhdl::prelude::*;

    #[kernel]
    pub fn doubler<const N: usize>(_cr: ClockReset, i: Bits<N>) -> Bits<N>
    where
        rhdl::bits::W<N>: BitWidth,
    {
        i << 1
    }
}

#[test]
fn test_auto_counter_counts() -> miette::Result<()> {
    let input = std::iter::repeat_n((), 100)
        .with_reset(1)
        .clock_pos_edge(100);
    let uut = auto_counter::U::<4>::default();
    let vcd = uut.run(input)?.collect::<VcdFile>();
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("vcd")
        .join("chain_func");
    std::fs::create_dir_all(&root).unwrap();
    let expect = expect!["fd64b712f684a375502e2884b4f2f479b41117eeebc4e3cc3ca9f62ac2853bae"];
    let digest = vcd.dump_to_file(root.join("auto_counter.vcd")).unwrap();
    expect.assert_eq(&digest);
    Ok(())
}

#[test]
fn test_auto_counter_is_correct() -> miette::Result<()> {
    let input = std::iter::repeat_n((), 100)
        .with_reset(1)
        .clock_pos_edge(100);
    let uut = auto_counter::U::<4>::default();
    let output = uut
        .run(input)?
        .synchronous_sample()
        .map(|x| x.output)
        .skip(1)
        .collect::<Vec<_>>();
    let expected = (0..100).map(|x| bits(x % 16)).collect::<Vec<_>>();
    assert_eq!(output, expected);
    Ok(())
}

#[test]
fn test_chain_auto_counter() -> miette::Result<()> {
    let input = std::iter::repeat_n((), 100)
        .with_reset(1)
        .clock_pos_edge(100);
    let c1 = auto_counter::U::<4>::default();
    let c2 = Func::try_new::<doubler::doubler<4>>()?;
    let uut = Chain::new(c1, c2);
    let output = uut
        .run(input)?
        .synchronous_sample()
        .map(|x| x.output)
        .skip(1)
        .collect::<Vec<_>>();
    let expected = (0..100)
        .map(|x| bits(((x % 16) << 1) % 16))
        .collect::<Vec<_>>();
    assert_eq!(output, expected);
    Ok(())
}

#[test]
fn test_chain_verilog_matches_simulation() -> miette::Result<()> {
    let input = std::iter::repeat_n((), 100)
        .with_reset(1)
        .clock_pos_edge(100);
    let c1 = auto_counter::U::<4>::default();
    let c2 = Func::try_new::<doubler::doubler<4>>()?;
    let uut = Chain::new(c1, c2);
    let test_bench = uut.run(input)?.collect::<SynchronousTestBench<_, _>>();
    let options = TestBenchOptions::default().skip(2);
    test_bench.rtl(&uut, &options)?.run_iverilog()?;
    test_bench.ntl(&uut, &options)?.run_iverilog()?;
    Ok(())
}
