//! A match whose arms all leave a value alone must not make that value depend on
//! what was matched.
use rhdl::prelude::*;

#[cfg(test)]
mod common;

#[derive(PartialEq, Default, Clone, Copy, Debug, Digital)]
pub enum Mode {
    #[default]
    Idle,
    Busy,
    Stop,
}

#[derive(PartialEq, Clone, Copy, Debug, Digital)]
pub struct In {
    mode: Mode,
    command: Mode,
    data: b4,
}

mod echo {
    use rhdl::prelude::*;

    #[derive(Clone, Debug, Synchronous, Default)]
    pub struct U;

    impl SynchronousIO for U {
        type I = b4;
        type O = b4;
        type Kernel = kernel;
    }

    impl SynchronousDQ for U {
        type D = ();
        type Q = ();
    }

    #[kernel]
    pub fn kernel(_cr: ClockReset, i: b4, _q: ()) -> (b4, ()) {
        (!i, ())
    }
}

/// `d.echo` is set once, but the inner match is reached through `q.echo`, which
/// is computed from it.
mod false_loop {
    use super::*;

    #[derive(Clone, Debug, Synchronous, SynchronousDQ, Default)]
    #[rhdl(dq_no_prefix)]
    pub struct U {
        echo: echo::U,
        next: echo::U,
    }

    impl SynchronousIO for U {
        type I = In;
        type O = (b4, b4);
        type Kernel = kernel;
    }

    #[kernel]
    pub fn kernel(_cr: ClockReset, i: In, q: Q) -> ((b4, b4), D) {
        let mut d = D::dont_care();
        d.echo = i.data;
        d.next = bits(0);
        match i.mode {
            Mode::Idle => {}
            Mode::Busy => {
                if q.echo == 5 {
                    match i.command {
                        Mode::Idle => d.next = bits(1),
                        Mode::Busy => d.next = bits(2),
                        Mode::Stop => d.next = bits(3),
                    }
                }
            }
            Mode::Stop => d.next = bits(4),
        }
        ((q.echo, q.next), d)
    }
}

/// As above, but one inner arm feeds `q.echo` back to `d.echo`.
mod real_loop {
    use super::*;

    #[derive(Clone, Debug, Synchronous, SynchronousDQ, Default)]
    #[rhdl(dq_no_prefix)]
    pub struct U {
        echo: echo::U,
        next: echo::U,
    }

    impl SynchronousIO for U {
        type I = In;
        type O = (b4, b4);
        type Kernel = kernel;
    }

    #[kernel]
    pub fn kernel(_cr: ClockReset, i: In, q: Q) -> ((b4, b4), D) {
        let mut d = D::dont_care();
        d.echo = i.data;
        d.next = bits(0);
        match i.mode {
            Mode::Idle => {}
            Mode::Busy => {
                if q.echo == 5 {
                    match i.command {
                        Mode::Idle => d.next = bits(1),
                        Mode::Busy => d.next = bits(2),
                        Mode::Stop => d.echo = q.echo,
                    }
                }
            }
            Mode::Stop => d.next = bits(4),
        }
        ((q.echo, q.next), d)
    }
}

/// Only a circuit with a parent has its netlist optimized.
mod parent {
    use super::*;
    use rhdl::core::circuit::function::synchronous::Func;

    #[derive(Clone, Synchronous, SynchronousDQ)]
    #[rhdl(dq_no_prefix)]
    pub struct U {
        pub func: Func<Mode, b4>,
    }

    impl SynchronousIO for U {
        type I = Mode;
        type O = b4;
        type Kernel = kernel;
    }

    #[kernel]
    pub fn kernel(_cr: ClockReset, i: Mode, q: Q) -> (b4, D) {
        (q.func, D { func: i })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::{exhaustive, miette_report};
    use rhdl::core::circuit::function::synchronous::Func;

    const MODES: [Mode; 3] = [Mode::Idle, Mode::Busy, Mode::Stop];

    fn every_input() -> impl Iterator<Item = In> + Clone {
        MODES.into_iter().flat_map(|mode| {
            MODES.into_iter().flat_map(move |command| {
                exhaustive::<4>().into_iter().map(move |data| In {
                    mode,
                    command,
                    data,
                })
            })
        })
    }

    fn expected(i: In) -> (b4, b4) {
        let next = match (i.mode, i.command) {
            (Mode::Busy, command) if i.data == 10 => match command {
                Mode::Idle => 1,
                Mode::Busy => 2,
                Mode::Stop => 3,
            },
            (Mode::Stop, _) => 4,
            _ => 0,
        };
        (!i.data, !b4(next))
    }

    #[test]
    fn untouched_field_does_not_make_a_loop() -> miette::Result<()> {
        let uut = false_loop::U::default();
        let inputs = every_input().with_reset(1).clock_pos_edge(100);
        let outputs = uut
            .run(inputs.clone())?
            .synchronous_sample()
            .filter(|s| !s.input.0.reset.any())
            .map(|s| (s.input.1, s.output))
            .collect::<Vec<_>>();
        assert_eq!(outputs.len(), every_input().count());
        for (input, output) in outputs {
            assert_eq!(output, expected(input), "{input:?}");
        }
        let test_bench = uut.run(inputs)?.collect::<SynchronousTestBench<_, _>>();
        let options = TestBenchOptions::default();
        test_bench.rtl(&uut, &options)?.run_iverilog()?;
        test_bench.ntl(&uut, &options)?.run_iverilog()?;
        Ok(())
    }

    #[test]
    fn feedback_in_one_arm_is_a_loop() {
        let Err(err) = real_loop::U::default().descriptor("uut".into()) else {
            panic!("Expected a logic loop");
        };
        let report = miette_report(err);
        assert!(report.contains("Logic Loop"), "{report}");
    }

    #[test]
    fn equal_constant_arms_do_not_depend_on_the_input() -> miette::Result<()> {
        #[kernel]
        fn equal(_cr: ClockReset, i: Mode) -> b4 {
            let x = match i {
                Mode::Idle => b4(3),
                Mode::Busy => b4(3),
                Mode::Stop => b4(3),
            };
            !x
        }
        #[kernel]
        fn different(_cr: ClockReset, i: Mode) -> b4 {
            let x = match i {
                Mode::Idle => b4(3),
                Mode::Busy => b4(3),
                Mode::Stop => b4(5),
            };
            !x
        }
        drc::no_combinatorial_paths(&parent::U {
            func: Func::try_new::<equal>()?,
        })?;
        let uut = parent::U {
            func: Func::try_new::<different>()?,
        };
        assert!(drc::no_combinatorial_paths(&uut).is_err());
        Ok(())
    }
}
