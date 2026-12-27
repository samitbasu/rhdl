// This component contains an intentional logic loop.
use rhdl::prelude::*;

mod inverter {
    use rhdl::prelude::*;

    #[derive(Clone, Debug, Synchronous, Default)]
    pub struct U;

    impl SynchronousIO for U {
        type I = bool;
        type O = bool;
        type Kernel = inverter;
    }

    impl SynchronousDQ for U {
        type D = ();
        type Q = ();
    }

    #[kernel]
    pub fn inverter(_cr: ClockReset, i: bool, _q: ()) -> (bool, ()) {
        (!i, ())
    }
}

#[derive(Clone, Debug, Synchronous, Default)]
pub struct U {
    left: inverter::U,
    right: inverter::U,
}

#[derive(PartialEq, Default, Clone, Copy, Digital)]
pub struct D {
    left: bool,
    right: bool,
}

#[derive(PartialEq, Default, Clone, Copy, Digital)]
pub struct Q {
    left: bool,
    right: bool,
}

impl SynchronousIO for U {
    type I = bool;
    type O = bool;
    type Kernel = logic_loop;
}

impl SynchronousDQ for U {
    type D = D;
    type Q = Q;
}

#[kernel]
pub fn logic_loop(_cr: ClockReset, i: bool, q: Q) -> (bool, D) {
    let mut d = D::default();
    if i {
        d.left = q.right;
        d.right = q.left;
    }
    (q.left, d)
}

#[cfg(test)]
mod common;

#[cfg(test)]
mod tests {
    use super::*;
    use common::*;

    /// The report lists kernels in the order of a hash of their `TypeId`s, which
    /// can differ between builds.  Put them in a fixed order instead.
    fn sorted_report(err: RHDLError) -> String {
        let report = miette_report(err);
        let (mut start, mut kernels, mut end) = (String::new(), Vec::new(), String::new());
        for line in report.split_inclusive('\n') {
            if line.trim_start().starts_with("╭─[") {
                kernels.push(std::mem::take(&mut end));
            }
            if kernels.is_empty() {
                start += line;
            } else {
                end += line;
            }
        }
        // The help text follows the last kernel.
        let split = end.find("  help:").unwrap_or(end.len());
        let help = end.split_off(split);
        kernels.push(end);
        kernels.sort_unstable();
        format!("{start}{}{help}", kernels.concat())
    }

    #[test]
    fn test_logic_loop() -> miette::Result<()> {
        let uut = U::default();
        let Err(err) = uut.descriptor("uut".into()) else {
            panic!("Expected this to fail with a logic loop error");
        };
        let report = sorted_report(err);
        expect_test::expect_file!["expect/logic_loop.expect"].assert_eq(&report);
        Ok(())
    }

    /// Two children that pass their input straight through, each feeding the other.
    mod wires {
        use rhdl::prelude::*;

        mod wire {
            use rhdl::prelude::*;

            #[derive(Clone, Debug, Synchronous, Default)]
            pub struct U;

            impl SynchronousIO for U {
                type I = bool;
                type O = bool;
                type Kernel = wire;
            }

            impl SynchronousDQ for U {
                type D = ();
                type Q = ();
            }

            #[kernel]
            pub fn wire(_cr: ClockReset, i: bool, _q: ()) -> (bool, ()) {
                (i, ())
            }
        }

        #[derive(Clone, Debug, Synchronous, Default)]
        pub struct U {
            left: wire::U,
            right: wire::U,
        }

        #[derive(PartialEq, Default, Clone, Copy, Digital)]
        pub struct D {
            left: bool,
            right: bool,
        }

        #[derive(PartialEq, Default, Clone, Copy, Digital)]
        pub struct Q {
            left: bool,
            right: bool,
        }

        impl SynchronousDQ for U {
            type D = D;
            type Q = Q;
        }

        impl SynchronousIO for U {
            type I = bool;
            type O = bool;
            type Kernel = kernel;
        }

        #[kernel]
        pub fn kernel(_cr: ClockReset, _i: bool, q: Q) -> (bool, D) {
            let mut d = D::dont_care();
            d.left = q.right;
            d.right = q.left;
            (q.left, d)
        }
    }

    #[test]
    fn a_loop_with_no_logic_is_reported() {
        let Err(err) = wires::U::default().descriptor("uut".into()) else {
            panic!("Expected this to fail with a logic loop error");
        };
        let report = sorted_report(err);
        expect_test::expect_file!["expect/logic_loop_copies.expect"].assert_eq(&report);
    }
}
