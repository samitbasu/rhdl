//! The path check reports an output reached from an input through a single op.
use rhdl::prelude::*;

mod inverter {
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

#[cfg(test)]
mod common;

#[cfg(test)]
mod tests {
    use super::*;
    use common::*;

    #[test]
    fn a_path_through_one_op_is_reported() {
        let err = drc::no_combinatorial_paths(&inverter::U).unwrap_err();
        let report = diagnostic_report(err.as_ref());
        expect_test::expect_file!["expect/combinatorial_path_one_op.expect"].assert_eq(&report);
    }
}
