//! FTDI FT232H / FT2232H Synchronous 245 FIFO interface
//!
//! Implements the 60 MHz synchronous 245 FIFO protocol used by FTDI USB 2.0
//! High-Speed bridge chips on many FPGA development boards. Handles the
//! mandatory 1-cycle `oe_n` turnaround prior to `rd_n` assertion, back-to-back
//! streaming reads and writes, tristate data bus direction (`data_oe`), and
//! `siwu_n` flush signaling.
//!
//! # Schematic symbol
#![doc = badascii_doc::badascii_formal!("
         +--+Ftdi245Sync+---+         
 bool    |                  | bool    
+------->| rxf_n       oe_n +-------->
 bool    |                  | bool    
+------->| txe_n       rd_n +-------->
 b8      |                  | bool    
+------->| data_in     wr_n +-------->
 Opt<b8> |                  | bool    
+------->| tx_data   siwu_n +-------->
 bool    |                  | b8      
+------->| rx_ready data_out+-------->
 bool    |                  | bool    
+------->| flush    data_oe +-------->
         |                  | Opt<b8> 
         |          rx_data +-------->
         |                  | bool    
         |         tx_ready +-------->
         +------------------+         
")]
use rhdl::prelude::*;

use crate::core::dff;

/// Input to [`Ftdi245Sync`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct I {
    /// Active-low RX FIFO empty flag from FTDI (`false` = data available to read).
    pub rxf_n: bool,
    /// Active-low TX FIFO full flag from FTDI (`false` = space available to write).
    pub txe_n: bool,
    /// 8-bit data bus sampled from the FTDI pins.
    pub data_in: b8,
    /// Optional byte from user logic to transmit to the USB host.
    pub tx_data: Option<b8>,
    /// User logic is ready to accept a received byte.
    pub rx_ready: bool,
    /// Assert `true` to pulse `siwu_n` low (Send Immediate / flush USB packet).
    pub flush: bool,
}

/// Output from [`Ftdi245Sync`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct O {
    /// Active-low output enable to FTDI (asserted 1 cycle before `rd_n`).
    pub oe_n: bool,
    /// Active-low read strobe to FTDI.
    pub rd_n: bool,
    /// Active-low write strobe to FTDI.
    pub wr_n: bool,
    /// Active-low Send Immediate / Wake Up strobe to FTDI.
    pub siwu_n: bool,
    /// 8-bit data bus output toward FTDI pins.
    pub data_out: b8,
    /// Tristate direction control (`true` = FPGA drives bus, `false` = high-Z).
    pub data_oe: bool,
    /// Byte received from the USB host on this cycle.
    pub rx_data: Option<b8>,
    /// `true` on the cycle `tx_data` is accepted into the write pipeline.
    pub tx_ready: bool,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
#[doc(hidden)]
pub enum FtdiState {
    #[default]
    Idle,
    ReadSetup,
    Reading,
    Writing,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy)]
#[doc(hidden)]
pub struct FtdiRegs {
    pub state: FtdiState,
    pub oe_n: bool,
    pub rd_n: bool,
    pub wr_n: bool,
    pub data_out: b8,
    pub data_oe: bool,
    pub rx_data: Option<b8>,
}

impl Default for FtdiRegs {
    fn default() -> Self {
        Self {
            state: FtdiState::Idle,
            oe_n: true,
            rd_n: true,
            wr_n: true,
            data_out: b8(0),
            data_oe: false,
            rx_data: None,
        }
    }
}

/// Synchronous FTDI 245 FIFO controller (runs in FTDI `CLKOUT` domain).
#[derive(Clone, Debug, Synchronous, SynchronousDQ)]
#[rhdl(dq_no_prefix)]
pub struct Ftdi245Sync {
    regs: dff::DFF<FtdiRegs>,
}

impl Default for Ftdi245Sync {
    fn default() -> Self {
        Self {
            regs: dff::DFF::new(FtdiRegs::default()),
        }
    }
}

impl SynchronousIO for Ftdi245Sync {
    type I = I;
    type O = O;
    type Kernel = ftdi245_kernel;
}

#[kernel]
#[doc(hidden)]
pub fn ftdi245_kernel(cr: ClockReset, i: I, q: Q) -> (O, D) {
    let mut r = q.regs;
    r.rx_data = None;
    let mut tx_ready = false;

    match q.regs.state {
        FtdiState::Idle => {
            r.oe_n = true;
            r.rd_n = true;
            r.wr_n = true;
            r.data_oe = false;
            if !i.rxf_n && i.rx_ready {
                // Assert OE# for one cycle before asserting RD#
                r.oe_n = false;
                r.state = FtdiState::ReadSetup;
            } else if !i.txe_n {
                if let Some(byte) = i.tx_data {
                    tx_ready = true;
                    r.data_out = byte;
                    r.data_oe = true;
                    r.wr_n = false;
                    r.state = FtdiState::Writing;
                }
            }
        }
        FtdiState::ReadSetup => {
            if !i.rxf_n && i.rx_ready {
                r.oe_n = false;
                r.rd_n = false;
                r.state = FtdiState::Reading;
            } else {
                r.oe_n = true;
                r.rd_n = true;
                r.state = FtdiState::Idle;
            }
        }
        FtdiState::Reading => {
            if !i.rxf_n && i.rx_ready {
                r.rx_data = Some(i.data_in);
                r.oe_n = false;
                r.rd_n = false;
            } else {
                r.oe_n = true;
                r.rd_n = true;
                r.state = FtdiState::Idle;
            }
        }
        FtdiState::Writing => {
            if !i.txe_n {
                // Current byte was latched by FTDI on this clock edge
                let rx_pending = !i.rxf_n && i.rx_ready;
                if !rx_pending {
                    if let Some(byte) = i.tx_data {
                        tx_ready = true;
                        r.data_out = byte;
                        r.data_oe = true;
                        r.wr_n = false;
                    } else {
                        r.wr_n = true;
                        r.data_oe = false;
                        r.state = FtdiState::Idle;
                    }
                } else {
                    r.wr_n = true;
                    r.data_oe = false;
                    r.state = FtdiState::Idle;
                }
            }
        }
    }

    if cr.reset.any() {
        r = FtdiRegs::default();
        tx_ready = false;
    }

    let mut d = D::dont_care();
    d.regs = r;
    let o = O {
        oe_n: q.regs.oe_n,
        rd_n: q.regs.rd_n,
        wr_n: q.regs.wr_n,
        siwu_n: !i.flush || cr.reset.any(),
        data_out: q.regs.data_out,
        data_oe: q.regs.data_oe,
        rx_data: q.regs.rx_data,
        tx_ready,
    };
    (o, d)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    #[test]
    fn test_ftdi245_read_write_and_verilog() -> miette::Result<()> {
        let uut = Ftdi245Sync::default();
        let mut state = uut.init();
        let mut host_to_fpga: VecDeque<u8> = VecDeque::from([0x11, 0x22, 0x33]);
        let mut fpga_to_host_queue: VecDeque<u8> = VecDeque::from([0xA1, 0xB2, 0xC3]);
        let mut fpga_received = Vec::new();
        let mut host_received = Vec::new();
        let mut recorded_inputs = Vec::new();
        let mut prev_oe_n = true;

        for cycle in 0..40 {
            let reset = cycle < 2;
            let cr_low = ClockReset {
                clock: clock(false),
                reset: rhdl::prelude::reset(reset),
            };
            let cr_high = ClockReset {
                clock: clock(true),
                reset: rhdl::prelude::reset(reset),
            };

            let rxf_n = host_to_fpga.is_empty();
            let txe_n = false;
            let data_in = b8(*host_to_fpga.front().unwrap_or(&0) as u128);
            let tx_data = fpga_to_host_queue.front().map(|&b| b8(b as u128));
            let inp = I {
                rxf_n,
                txe_n,
                data_in,
                tx_data,
                rx_ready: true,
                flush: cycle == 30,
            };
            recorded_inputs.push(inp);

            let comb_out = uut.sim(cr_low, inp, &mut state);
            if !reset && comb_out.tx_ready {
                fpga_to_host_queue.pop_front();
            }
            // Real FTDI samples oe_n/rd_n/wr_n at the rising clock edge (before registers update)
            if !reset && !comb_out.oe_n && !comb_out.rd_n && !rxf_n {
                host_to_fpga.pop_front();
            }
            if !reset && !comb_out.wr_n && !txe_n {
                host_received.push(comb_out.data_out.raw() as u8);
            }
            let out = uut.sim(cr_high, inp, &mut state);

            // Verify protocol rule: rd_n may only be low if oe_n was already low
            if !out.rd_n {
                assert!(!prev_oe_n, "rd_n asserted without prior oe_n setup cycle");
                assert!(!out.data_oe, "bus contention: data_oe high during read");
            }
            if !out.wr_n {
                assert!(out.data_oe, "data_oe must be high during write");
                assert!(out.oe_n && out.rd_n, "oe_n/rd_n must be high during write");
            }

            if let Some(rx) = out.rx_data {
                fpga_received.push(rx.raw() as u8);
            }
            prev_oe_n = out.oe_n;
        }

        assert_eq!(fpga_received, vec![0x11, 0x22, 0x33]);
        assert_eq!(host_received, vec![0xA1, 0xB2, 0xC3]);

        // Verify RTL and NTL Verilog via iverilog
        let stream = recorded_inputs
            .into_iter()
            .skip(2)
            .with_reset(2)
            .clock_pos_edge(100);
        let tb = uut.run(stream).collect::<SynchronousTestBench<_, _>>();
        let tm = tb.rtl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        let tm = tb.ntl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        Ok(())
    }
}
