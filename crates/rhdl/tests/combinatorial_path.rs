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

/// `i` reaches the output in two steps through `near`, and in more through `a`.
mod long_and_short {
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
        let near = i + 5;
        let a = i + 1;
        let b = a ^ near;
        let c = b + 3;
        let d = c ^ a;
        let e = d + 7;
        (e & near, ())
    }
}

/// `i.data` reaches `result` in two steps.  Neither `valid` is on the path.
mod struct_fields {
    use rhdl::prelude::*;

    #[derive(PartialEq, Clone, Copy, Digital)]
    pub struct In {
        valid: bool,
        data: b4,
    }

    #[derive(PartialEq, Clone, Copy, Digital)]
    pub struct Out {
        valid: bool,
        result: b4,
    }

    #[derive(Clone, Debug, Synchronous, Default)]
    pub struct U;

    impl SynchronousIO for U {
        type I = In;
        type O = Out;
        type Kernel = kernel;
    }

    impl SynchronousDQ for U {
        type D = ();
        type Q = ();
    }

    #[kernel]
    pub fn kernel(_cr: ClockReset, i: In, _q: ()) -> (Out, ()) {
        let flipped = !i.data;
        let result = flipped ^ 5;
        let o = Out {
            valid: false,
            result,
        };
        (o, ())
    }
}

/// Every bit of an add feeds every bit of the next, so the chain from `i` to the
/// second output holds 8^12 routes, none of which leads to the first output.
mod long_dead_end {
    use rhdl::prelude::*;

    #[derive(Clone, Debug, Synchronous, Default)]
    pub struct U;

    impl SynchronousIO for U {
        type I = b8;
        type O = (b8, b8);
        type Kernel = kernel;
    }

    impl SynchronousDQ for U {
        type D = ();
        type Q = ();
    }

    #[kernel]
    pub fn kernel(_cr: ClockReset, i: b8, _q: ()) -> ((b8, b8), ()) {
        let near = i + 5;
        let a = i + 1;
        let a = a + 2;
        let a = a + 3;
        let a = a + 4;
        let a = a + 5;
        let a = a + 6;
        let a = a + 7;
        let a = a + 8;
        let a = a + 9;
        let a = a + 10;
        let a = a + 11;
        let a = a + 12;
        ((near, a), ())
    }
}

mod wire {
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
        (i, ())
    }
}

/// The output depends on reset, but on no data input.
mod reset_only {
    use rhdl::prelude::*;

    #[derive(Clone, Debug, Synchronous, Default)]
    pub struct U;

    impl SynchronousIO for U {
        type I = b4;
        type O = bool;
        type Kernel = kernel;
    }

    impl SynchronousDQ for U {
        type D = ();
        type Q = ();
    }

    #[kernel]
    pub fn kernel(cr: ClockReset, _i: b4, _q: ()) -> (bool, ()) {
        (!cr.reset.any(), ())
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

    #[test]
    fn the_shortest_path_is_reported() {
        let err = drc::no_combinatorial_paths(&long_and_short::U).unwrap_err();
        let report = diagnostic_report(err.as_ref());
        expect_test::expect_file!["expect/combinatorial_path_shortest.expect"].assert_eq(&report);
    }

    #[test]
    fn a_path_through_struct_fields_names_both_ends() {
        let err = drc::no_combinatorial_paths(&struct_fields::U).unwrap_err();
        let report = diagnostic_report(err.as_ref());
        expect_test::expect_file!["expect/combinatorial_path_struct_fields.expect"]
            .assert_eq(&report);
    }

    /// Trying each route in turn would not finish.
    #[test]
    fn a_dead_end_does_not_slow_the_search() {
        assert!(drc::no_combinatorial_paths(&long_dead_end::U).is_err());
    }

    #[test]
    fn an_input_wired_to_an_output_is_reported() {
        assert!(drc::no_combinatorial_paths(&wire::U).is_err());
    }

    #[test]
    fn a_path_from_reset_is_not_reported() {
        drc::no_combinatorial_paths(&reset_only::U).unwrap();
    }

    /// The kernel's netlist uses one register as both input and output.
    #[test]
    fn a_function_that_returns_its_input_is_reported() {
        #[kernel]
        fn identity(_cr: ClockReset, i: b4) -> b4 {
            i
        }

        let uut = Func::try_new::<identity>().unwrap();
        assert!(drc::no_combinatorial_paths(&uut).is_err());
    }

    #[test]
    fn the_order_of_the_ops_does_not_change_the_report() {
        /// The [long_and_short] circuit, with the ops of its netlist reversed.
        #[derive(Clone, Debug, Default)]
        struct Reversed(long_and_short::U);

        impl SynchronousIO for Reversed {
            type I = b4;
            type O = b4;
            type Kernel = long_and_short::kernel;
        }

        impl SynchronousDQ for Reversed {
            type D = ();
            type Q = ();
        }

        impl Synchronous for Reversed {
            type S = <long_and_short::U as Synchronous>::S;

            fn init(&self) -> Self::S {
                self.0.init()
            }

            fn sim(&self, cr: ClockReset, i: b4, state: &mut Self::S) -> b4 {
                self.0.sim(cr, i, state)
            }

            fn descriptor(
                &self,
                name: ScopedName,
            ) -> Result<Descriptor<rhdl::core::SyncKind>, RHDLError> {
                let mut descriptor = self.0.descriptor(name)?;
                descriptor.netlist.as_mut().unwrap().ops.reverse();
                Ok(descriptor)
            }
        }

        let err = drc::no_combinatorial_paths(&Reversed::default()).unwrap_err();
        let report = diagnostic_report(err.as_ref());
        expect_test::expect_file!["expect/combinatorial_path_shortest.expect"].assert_eq(&report);
    }
}
