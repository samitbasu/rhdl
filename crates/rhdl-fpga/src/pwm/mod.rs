//! Pulse Width Modulation (PWM) generator
//!
//! A synchronous, glitch-free PWM generator parameterized by counter width `N`.
//!
//! - When `enable` is `false`, the counter resets to `0` and `pwm` is driven low.
//! - When `enable` is `true`, the internal counter increments from `0` up to
//!   `period - 1` (or wraps at `2^N - 1` if `period == 0`), asserting `pwm`
//!   whenever `count < duty`.
//! - `period_done` pulses high for one clock cycle at the end of each period.
//!
//! # Schematic symbol
#![doc = badascii_doc::badascii_formal!("
       +---+Pwm+---------+      
 bool  |                 | bool 
+----->| enable      pwm +----->
 B<N>  |                 | bool 
+----->| duty period_done+----->
 B<N>  |                 |      
+----->| period          |      
       +-----------------+      
")]
use rhdl::prelude::*;

use crate::core::dff;

/// Input to the [`Pwm`] core.
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct I<const N: usize>
where
    rhdl::bits::W<N>: BitWidth,
{
    /// Enable the PWM generator. When `false`, output is low and counter resets.
    pub enable: bool,
    /// Duty cycle threshold: output is high while internal counter `< duty`.
    pub duty: Bits<N>,
    /// Period in clock cycles. `0` selects the full `2^N` counter range.
    pub period: Bits<N>,
}

/// Output from the [`Pwm`] core.
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct O {
    /// Registered, glitch-free PWM output signal.
    pub pwm: bool,
    /// Pulses `true` for one cycle at the end of each PWM period.
    pub period_done: bool,
}

/// Synchronous PWM generator with `N`-bit counter resolution.
#[derive(Clone, Debug, Synchronous, SynchronousDQ)]
#[rhdl(dq_no_prefix)]
pub struct Pwm<const N: usize>
where
    rhdl::bits::W<N>: BitWidth,
{
    count: dff::DFF<Bits<N>>,
    out: dff::DFF<bool>,
    done: dff::DFF<bool>,
}

impl<const N: usize> Default for Pwm<N>
where
    rhdl::bits::W<N>: BitWidth,
{
    fn default() -> Self {
        Self {
            count: dff::DFF::new(bits(0)),
            out: dff::DFF::new(false),
            done: dff::DFF::new(false),
        }
    }
}

impl<const N: usize> SynchronousIO for Pwm<N>
where
    rhdl::bits::W<N>: BitWidth,
{
    type I = I<N>;
    type O = O;
    type Kernel = pwm_kernel<N>;
}

#[kernel]
#[doc(hidden)]
pub fn pwm_kernel<const N: usize>(cr: ClockReset, i: I<N>, q: Q<N>) -> (O, D<N>)
where
    rhdl::bits::W<N>: BitWidth,
{
    let mut d = D::<N>::dont_care();
    if !i.enable || cr.reset.any() {
        d.count = bits(0);
        d.out = false;
        d.done = false;
    } else {
        d.out = q.count < i.duty;
        let max_val = !bits::<N>(0);
        let at_end = if i.period == 0 {
            q.count == max_val
        } else {
            q.count >= i.period - 1
        };
        d.count = if at_end { bits(0) } else { q.count + 1 };
        d.done = at_end;
    }
    let o = O {
        pwm: q.out,
        period_done: q.done,
    };
    (o, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pwm_duty_cycles() -> miette::Result<()> {
        let uut = Pwm::<8>::default();
        // Test 0%, 30%, and 100% duty cycles over period = 10
        for (duty, expected_high) in [(0u128, 0usize), (3, 3), (7, 7), (10, 10)] {
            let inputs = std::iter::repeat_n(
                I {
                    enable: true,
                    duty: bits(duty),
                    period: bits(10),
                },
                32,
            )
            .with_reset(2)
            .clock_pos_edge(100);
            let samples: Vec<O> = uut
                .run(inputs)
                .synchronous_sample()
                .map(|x| x.output)
                .collect();
            // Skip reset (2 cycles) + 1 cycle output register latency, then inspect 2 full periods
            let period1 = &samples[3..13];
            let period2 = &samples[13..23];
            assert_eq!(
                period1.iter().filter(|o| o.pwm).count(),
                expected_high,
                "duty={duty} period 1"
            );
            assert_eq!(
                period2.iter().filter(|o| o.pwm).count(),
                expected_high,
                "duty={duty} period 2"
            );
            // period_done should pulse once per period on the last cycle
            assert_eq!(period1.iter().filter(|o| o.period_done).count(), 1);
            assert!(period1[9].period_done);
            assert!(period2[9].period_done);
        }
        Ok(())
    }

    #[test]
    fn test_pwm_full_range_and_disable() -> miette::Result<()> {
        let uut = Pwm::<4>::default();
        // period == 0 uses full 2^4 = 16 cycle period; duty = 4 -> 25%
        let enabled = std::iter::repeat_n(
            I {
                enable: true,
                duty: bits(4),
                period: bits(0),
            },
            20,
        );
        let disabled = std::iter::repeat_n(
            I {
                enable: false,
                duty: bits(4),
                period: bits(0),
            },
            6,
        );
        let inputs = enabled.chain(disabled).with_reset(2).clock_pos_edge(100);
        let samples: Vec<O> = uut
            .run(inputs)
            .synchronous_sample()
            .map(|x| x.output)
            .collect();
        let period = &samples[3..19];
        assert_eq!(period.iter().filter(|o| o.pwm).count(), 4);
        assert!(period[15].period_done);
        // After disabling, pwm must stay low
        for o in &samples[24..] {
            assert!(!o.pwm);
            assert!(!o.period_done);
        }
        Ok(())
    }

    #[test]
    fn test_pwm_verilog() -> miette::Result<()> {
        let uut = Pwm::<8>::default();
        let inputs = (0..40)
            .map(|idx| I {
                enable: idx >= 2,
                duty: bits(if idx < 20 { 3 } else { 7 }),
                period: bits(10),
            })
            .with_reset(2)
            .clock_pos_edge(100);
        let tb = uut.run(inputs).collect::<SynchronousTestBench<_, _>>();
        let tm = tb.rtl(&uut, &Default::default())?;
        tm.run_iverilog()?;
        let tm = tb.ntl(&uut, &Default::default())?;
        tm.run_iverilog()?;
        Ok(())
    }
}
