//! In-Circuit Logic Analyzer (ILA) trace capture core
//!
//! A synchronous, BRAM-backed ring-buffer logic analyzer parameterized by
//! probe width `W` (bits) and address width `A` (capture depth `2^A` samples).
//!
//! - Assert `arm` to begin continuously recording `probe` into the ring buffer.
//! - When `(probe & trigger_mask) == (trigger_pattern & trigger_mask)`, the
//!   core records `post_trigger` additional samples and freezes the buffer.
//! - Once in [`IlaState::Done`], assert `read_next` to stream all `2^A`
//!   captured samples out in chronological order (oldest pre-trigger sample
//!   first) for readout over UART, FTDI 245 FIFO, or USB.
//!
//! # Schematic symbol
#![doc = badascii_doc::badascii_formal!("
         +----+Ila<W,A>+----+           
 B<W>    |                  | IlaState  
+------->| probe      state +---------->
 bool    |                  | bool      
+------->| arm    triggered +---------->
 B<W>    |                  | Opt<B<W>> 
+------->| trigger_mask out +---------->
 B<W>    |                  | bool      
+------->| trigger_pat done +---------->
 B<A>    |                  |           
+------->| post_trigger     |           
 bool    |                  |           
+------->| read_next        |           
         +------------------+           
")]
use rhdl::prelude::*;

use crate::core::{
    dff,
    ram::synchronous::{self, SyncBRAM},
};

/// Operating state of the [`Ila`] capture core.
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub enum IlaState {
    /// Waiting for `arm` to be asserted.
    #[default]
    Idle,
    /// Continuously recording into ring buffer, waiting for trigger match.
    Armed,
    /// Trigger matched; recording remaining `post_trigger` samples.
    Capturing,
    /// Capture frozen; ready for chronological readout via `read_next`.
    Done,
}

/// Input to the [`Ila`] core.
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct I<const W: usize, const A: usize>
where
    rhdl::bits::W<W>: BitWidth,
    rhdl::bits::W<A>: BitWidth,
{
    /// Live internal signal bus to monitor and capture.
    pub probe: Bits<W>,
    /// Pulse `true` to arm the trigger and start ring-buffer recording.
    pub arm: bool,
    /// Bitmask of probe bits compared against `trigger_pattern`.
    pub trigger_mask: Bits<W>,
    /// Target pattern that fires the trigger when masked probe bits match.
    pub trigger_pattern: Bits<W>,
    /// Number of samples to capture after the trigger cycle.
    pub post_trigger: Bits<A>,
    /// In [`IlaState::Done`], assert `true` to read the next chronological sample.
    pub read_next: bool,
}

/// Output from the [`Ila`] core.
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct O<const W: usize>
where
    rhdl::bits::W<W>: BitWidth,
{
    /// Current capture FSM state.
    pub state: IlaState,
    /// `true` once the trigger has fired (`Capturing` or `Done`).
    pub triggered: bool,
    /// Captured sample emitted one cycle after `read_next` is accepted.
    pub sample: Option<Bits<W>>,
    /// `true` once all `2^A` samples have been read out.
    pub readout_done: bool,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
#[doc(hidden)]
pub struct IlaRegs<const A: usize>
where
    rhdl::bits::W<A>: BitWidth,
{
    pub state: IlaState,
    pub wr_ptr: Bits<A>,
    pub post_rem: Bits<A>,
    pub rd_ptr: Bits<A>,
    pub rd_count: Bits<A>,
    pub rd_valid: bool,
    pub readout_done: bool,
}

/// Synchronous BRAM-backed In-Circuit Logic Analyzer.
///
/// - `W`: width of the probe vector in bits.
/// - `A`: address width of the ring buffer (stores `2^A` samples).
#[derive(Clone, Debug, Synchronous, SynchronousDQ)]
#[rhdl(dq_no_prefix)]
pub struct Ila<const W: usize, const A: usize>
where
    rhdl::bits::W<W>: BitWidth,
    rhdl::bits::W<A>: BitWidth,
{
    ram: SyncBRAM<Bits<W>, A>,
    regs: dff::DFF<IlaRegs<A>>,
}

impl<const W: usize, const A: usize> Default for Ila<W, A>
where
    rhdl::bits::W<W>: BitWidth,
    rhdl::bits::W<A>: BitWidth,
{
    fn default() -> Self {
        Self {
            ram: SyncBRAM::default(),
            regs: dff::DFF::new(IlaRegs::default()),
        }
    }
}

impl<const W: usize, const A: usize> SynchronousIO for Ila<W, A>
where
    rhdl::bits::W<W>: BitWidth,
    rhdl::bits::W<A>: BitWidth,
{
    type I = I<W, A>;
    type O = O<W>;
    type Kernel = ila_kernel<W, A>;
}

#[kernel]
#[doc(hidden)]
pub fn ila_kernel<const W: usize, const A: usize>(
    cr: ClockReset,
    i: I<W, A>,
    q: Q<W, A>,
) -> (O<W>, D<W, A>)
where
    rhdl::bits::W<W>: BitWidth,
    rhdl::bits::W<A>: BitWidth,
{
    let mut r = q.regs;
    r.rd_valid = false;
    let mut wr_en = false;
    let wr_addr = q.regs.wr_ptr;
    let rd_addr = q.regs.rd_ptr;

    match q.regs.state {
        IlaState::Idle => {
            if i.arm {
                r.state = IlaState::Armed;
                r.wr_ptr = bits::<A>(0);
                r.rd_count = bits::<A>(0);
                r.readout_done = false;
            }
        }
        IlaState::Armed => {
            wr_en = true;
            let next_wr = q.regs.wr_ptr + 1;
            r.wr_ptr = next_wr;
            let trigger_hit = (i.probe & i.trigger_mask) == (i.trigger_pattern & i.trigger_mask);
            if trigger_hit {
                if i.post_trigger == bits::<A>(0) {
                    r.state = IlaState::Done;
                    r.rd_ptr = next_wr;
                    r.rd_count = bits::<A>(0);
                    r.readout_done = false;
                } else {
                    r.state = IlaState::Capturing;
                    r.post_rem = i.post_trigger - 1;
                }
            }
        }
        IlaState::Capturing => {
            wr_en = true;
            let next_wr = q.regs.wr_ptr + 1;
            r.wr_ptr = next_wr;
            if q.regs.post_rem == bits::<A>(0) {
                r.state = IlaState::Done;
                r.rd_ptr = next_wr;
                r.rd_count = bits::<A>(0);
                r.readout_done = false;
            } else {
                r.post_rem = q.regs.post_rem - 1;
            }
        }
        IlaState::Done => {
            if i.arm {
                r.state = IlaState::Armed;
                r.wr_ptr = bits::<A>(0);
                r.rd_count = bits::<A>(0);
                r.readout_done = false;
            } else if i.read_next && !q.regs.readout_done {
                r.rd_valid = true;
                r.rd_ptr = q.regs.rd_ptr + 1;
                let max_count = !bits::<A>(0);
                if q.regs.rd_count == max_count {
                    r.readout_done = true;
                } else {
                    r.rd_count = q.regs.rd_count + 1;
                }
            }
        }
    }

    if cr.reset.any() {
        r = IlaRegs::<A>::default();
        wr_en = false;
    }

    let mut d = D::<W, A>::dont_care();
    d.ram = synchronous::In::<Bits<W>, A> {
        read_addr: rd_addr,
        write: synchronous::Write::<Bits<W>, A> {
            addr: wr_addr,
            value: i.probe,
            enable: wr_en,
        },
    };
    d.regs = r;

    let o = O::<W> {
        state: q.regs.state,
        triggered: q.regs.state == IlaState::Capturing || q.regs.state == IlaState::Done,
        sample: if q.regs.rd_valid { Some(q.ram) } else { None },
        readout_done: q.regs.readout_done,
    };
    (o, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ila_pre_and_post_trigger_capture_and_verilog() -> miette::Result<()> {
        // 8-bit probe, 4-bit address -> 16-sample ring buffer
        let uut = Ila::<8, 4>::default();
        // Feed a ramp 1, 2, 3, ..., 60; arm on cycle 0; trigger on probe == 30 with post_trigger = 10
        // Expected 16 captured samples: 5 pre-trigger (25..=29) + trigger (30) + 10 post-trigger (31..=40) = 25..=40!
        let mut inputs = Vec::new();
        for cycle in 0..80u128 {
            let probe = bits::<8>(cycle + 1);
            inputs.push(I::<8, 4> {
                probe,
                arm: cycle == 0,
                trigger_mask: bits::<8>(0xFF),
                trigger_pattern: bits::<8>(30),
                post_trigger: bits::<4>(10),
                read_next: cycle >= 50,
            });
        }
        let stream = inputs.with_reset(2).clock_pos_edge(100);
        let captured: Vec<u128> = uut
            .run(stream.clone())
            .synchronous_sample()
            .filter_map(|s| s.output.sample.map(|v| v.raw()))
            .collect();
        let expected: Vec<u128> = (25..=40).collect();
        assert_eq!(captured, expected);

        let tb = uut.run(stream).collect::<SynchronousTestBench<_, _>>();
        let tm = tb.rtl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        let tm = tb.ntl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        Ok(())
    }
}
