//! ULPI (UTMI+ Low Pin Interface) 1.1 Link Controller for USB 2.0 High-Speed PHYs
//!
//! Implements the 60 MHz, 8-bit SDR ULPI link layer for external USB 2.0
//! High-Speed PHYs (e.g., Microchip USB3300 / USB3340):
//!
//! - Turnaround handling on `dir` transitions
//! - Automatic `RXCMD` status byte decoding (`line_state`, `vbus_state`,
//!   `rx_event`, `id_gnd`, `alt_int`)
//! - Receive packet streaming (`rx_data`)
//! - Transmit packet streaming (`tx_pid` + `tx_data` with `nxt` flow control and `stp` framing)
//! - ULPI PHY register reads (`REGREAD`) and writes (`REGWRITE`)
//!
//! # Schematic symbol
#![doc = badascii_doc::badascii_formal!("
            +---+UlpiLink+---+              
 bool       |                | b8           
+---------->| dir   data_out +------------->
 bool       |                | bool         
+---------->| nxt    data_oe +------------->
 b8         |                | bool         
+---------->| data_in    stp +------------->
 Opt<b4>    |                | Opt<b8>      
+---------->| tx_pid rx_data +------------->
 Opt<b8>    |                | bool         
+---------->| tx_data tx_rdy +------------->
 Opt<RegOp> |                | UlpiStatus   
+---------->| reg_op  status +------------->
            |                | Opt<b8>      
            |      reg_rdata +------------->
            |                | bool         
            |       reg_done +------------->
            +----------------+              
")]
use rhdl::prelude::*;

use crate::core::dff;

/// ULPI PHY register access command.
#[derive(PartialEq, Debug, Digital, Clone, Copy)]
pub enum UlpiRegOp {
    /// Read a 6-bit immediate ULPI register address (`0x00..=0x3F`).
    Read {
        /// 6-bit ULPI register address.
        addr: b6,
    },
    /// Write a byte to a 6-bit immediate ULPI register address (`0x00..=0x3F`).
    Write {
        /// 6-bit ULPI register address.
        addr: b6,
        /// Byte value to write.
        value: b8,
    },
}

impl Default for UlpiRegOp {
    fn default() -> Self {
        Self::Read { addr: b6(0) }
    }
}

/// Decoded ULPI `RXCMD` status byte reported by the PHY.
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct UlpiStatus {
    /// USB line state (`RXCMD[1:0]`).
    pub line_state: b2,
    /// VBUS session status (`RXCMD[3:2]`).
    pub vbus_state: b2,
    /// Receiver event (`RXCMD[5:4]`: `0` = inactive, `1` = active, `3` = error, `2` = host disconnect).
    pub rx_event: b2,
    /// OTG ID pin status (`RXCMD[6]`).
    pub id_gnd: bool,
    /// Alternate interrupt indicator (`RXCMD[7]`).
    pub alt_int: bool,
}

/// Input to [`UlpiLink`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct I {
    /// ULPI `DIR` pin from PHY (`true` = PHY owns data bus).
    pub dir: bool,
    /// ULPI `NXT` pin from PHY (flow control / RX data qualifier).
    pub nxt: bool,
    /// ULPI `DATA[7:0]` sampled from the PHY.
    pub data_in: b8,
    /// Start a USB TX packet with the given 4-bit PID (`0x0..=0xF`).
    pub tx_pid: Option<b4>,
    /// Next payload byte for an active TX packet (`None` ends packet with `STP`).
    pub tx_data: Option<b8>,
    /// Optional PHY register read/write command (accepted when `ready` is `true`).
    pub reg_op: Option<UlpiRegOp>,
}

/// Output from [`UlpiLink`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct O {
    /// ULPI `DATA[7:0]` output toward PHY.
    pub data_out: b8,
    /// Tristate enable for `DATA[7:0]` (`true` = FPGA drives bus).
    pub data_oe: bool,
    /// ULPI `STP` pin toward PHY.
    pub stp: bool,
    /// Received USB packet byte from the PHY.
    pub rx_data: Option<b8>,
    /// `true` on the cycle `tx_data` is consumed.
    pub tx_ready: bool,
    /// `true` when idle and ready to start a TX packet or register access.
    pub ready: bool,
    /// Most recently decoded `RXCMD` status byte.
    pub status: UlpiStatus,
    /// Pulses `Some(byte)` when a register read completes.
    pub reg_rdata: Option<b8>,
    /// Pulses `true` for one cycle when a register read or write completes.
    pub reg_done: bool,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
#[doc(hidden)]
pub enum UlpiState {
    #[default]
    Idle,
    TxActive,
    TxStop,
    RegWriteAddr,
    RegWriteData,
    RegWriteStop,
    RegReadAddr,
    RegReadWaitDir,
    RegReadData,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
#[doc(hidden)]
pub struct UlpiRegs {
    pub state: UlpiState,
    pub prev_dir: bool,
    pub data_out: b8,
    pub stp: bool,
    pub reg_wdata: b8,
    pub status: UlpiStatus,
    pub rx_data: Option<b8>,
    pub reg_rdata: Option<b8>,
    pub reg_done: bool,
}

/// Synchronous 60 MHz ULPI 1.1 link-layer controller.
#[derive(Clone, Debug, Synchronous, SynchronousDQ)]
#[rhdl(dq_no_prefix)]
pub struct UlpiLink {
    regs: dff::DFF<UlpiRegs>,
}

impl Default for UlpiLink {
    fn default() -> Self {
        Self {
            regs: dff::DFF::new(UlpiRegs::default()),
        }
    }
}

impl SynchronousIO for UlpiLink {
    type I = I;
    type O = O;
    type Kernel = ulpi_kernel;
}

#[kernel]
#[doc(hidden)]
pub fn ulpi_kernel(cr: ClockReset, i: I, q: Q) -> (O, D) {
    let mut r = q.regs;
    r.rx_data = None;
    r.reg_rdata = None;
    r.reg_done = false;
    r.prev_dir = i.dir;

    let turnaround = i.dir != q.regs.prev_dir;
    let mut tx_ready = false;

    if i.dir {
        // PHY owns the bus
        r.stp = false;
        r.data_out = b8(0);
        match q.regs.state {
            UlpiState::RegReadWaitDir => {
                // Turnaround cycle on DIR 0->1; register data arrives on the next cycle
                r.state = UlpiState::RegReadData;
            }
            UlpiState::RegReadData => {
                r.reg_rdata = Some(i.data_in);
                r.reg_done = true;
                r.state = UlpiState::Idle;
            }
            _ => {
                // Abort any link-driven state if PHY takes ownership
                r.state = UlpiState::Idle;
                if !turnaround {
                    if i.nxt {
                        r.rx_data = Some(i.data_in);
                    } else {
                        // Decode ULPI RXCMD status byte
                        r.status = UlpiStatus {
                            line_state: (i.data_in & b8(0x03)).resize(),
                            vbus_state: ((i.data_in >> 2) & b8(0x03)).resize(),
                            rx_event: ((i.data_in >> 4) & b8(0x03)).resize(),
                            id_gnd: (i.data_in & b8(0x40)) != 0,
                            alt_int: (i.data_in & b8(0x80)) != 0,
                        };
                    }
                }
            }
        }
    } else if turnaround {
        // DIR 1->0 turnaround cycle: keep outputs idle
        r.stp = false;
        r.data_out = b8(0);
    } else {
        // Link owns the bus
        match q.regs.state {
            UlpiState::Idle => {
                r.stp = false;
                r.data_out = b8(0);
                if let Some(pid) = i.tx_pid {
                    // TXCMD = 01_00_PPPP
                    let pid_ext: b8 = pid.resize();
                    r.data_out = b8(0x40) | pid_ext;
                    r.state = UlpiState::TxActive;
                } else if let Some(op) = i.reg_op {
                    match op {
                        UlpiRegOp::Write { addr, value } => {
                            let addr_ext: b8 = addr.resize();
                            r.data_out = b8(0x80) | addr_ext;
                            r.reg_wdata = value;
                            r.state = UlpiState::RegWriteAddr;
                        }
                        UlpiRegOp::Read { addr } => {
                            let addr_ext: b8 = addr.resize();
                            r.data_out = b8(0xC0) | addr_ext;
                            r.state = UlpiState::RegReadAddr;
                        }
                    }
                }
            }
            UlpiState::TxActive => {
                if i.nxt {
                    if let Some(byte) = i.tx_data {
                        tx_ready = true;
                        r.data_out = byte;
                        r.stp = false;
                    } else {
                        r.data_out = b8(0);
                        r.stp = true;
                        r.state = UlpiState::TxStop;
                    }
                }
            }
            UlpiState::TxStop => {
                r.stp = false;
                r.data_out = b8(0);
                r.state = UlpiState::Idle;
            }
            UlpiState::RegWriteAddr => {
                if i.nxt {
                    r.data_out = q.regs.reg_wdata;
                    r.state = UlpiState::RegWriteData;
                }
            }
            UlpiState::RegWriteData => {
                if i.nxt {
                    r.data_out = b8(0);
                    r.stp = true;
                    r.state = UlpiState::RegWriteStop;
                }
            }
            UlpiState::RegWriteStop => {
                r.stp = false;
                r.data_out = b8(0);
                r.reg_done = true;
                r.state = UlpiState::Idle;
            }
            UlpiState::RegReadAddr => {
                if i.nxt {
                    r.data_out = b8(0);
                    r.state = UlpiState::RegReadWaitDir;
                }
            }
            UlpiState::RegReadWaitDir => {
                r.data_out = b8(0);
            }
            UlpiState::RegReadData => {
                r.data_out = b8(0);
            }
        }
    }

    if cr.reset.any() {
        r = UlpiRegs::default();
        tx_ready = false;
    }

    let mut d = D::dont_care();
    d.regs = r;
    let o = O {
        data_out: q.regs.data_out,
        data_oe: !i.dir && !turnaround && !cr.reset.any(),
        stp: q.regs.stp,
        rx_data: q.regs.rx_data,
        tx_ready,
        ready: q.regs.state == UlpiState::Idle && !i.dir && !turnaround && !cr.reset.any(),
        status: q.regs.status,
        reg_rdata: q.regs.reg_rdata,
        reg_done: q.regs.reg_done,
    };
    (o, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ulpi_rxcmd_rx_tx_and_regs_with_verilog() -> miette::Result<()> {
        let uut = UlpiLink::default();
        let mut inputs = Vec::new();

        // 1) Idle (2 cycles)
        inputs.push(I::default());
        inputs.push(I::default());

        // 2) PHY asserts DIR=1 (turnaround), then RXCMD = 0b10_01_11_01 (alt_int=1, id=0, rx_event=1, vbus=3, line=1),
        //    then 2 RX packet bytes (0xC3, 0x55), then DIR=0 (turnaround)
        inputs.push(I {
            dir: true,
            nxt: false,
            data_in: b8(0xFF), // ignored during turnaround
            ..Default::default()
        });
        inputs.push(I {
            dir: true,
            nxt: false,
            data_in: b8(0b1001_1101),
            ..Default::default()
        });
        inputs.push(I {
            dir: true,
            nxt: true,
            data_in: b8(0xC3),
            ..Default::default()
        });
        inputs.push(I {
            dir: true,
            nxt: true,
            data_in: b8(0x55),
            ..Default::default()
        });
        // DIR 1->0 turnaround
        inputs.push(I::default());

        // 3) Register Write: addr = 0x04 (Function Control), value = 0x45
        inputs.push(I {
            reg_op: Some(UlpiRegOp::Write {
                addr: b6(0x04),
                value: b8(0x45),
            }),
            ..Default::default()
        });
        // PHY accepts TXCMD (nxt=1)
        inputs.push(I {
            nxt: true,
            ..Default::default()
        });
        // PHY accepts data byte (nxt=1)
        inputs.push(I {
            nxt: true,
            ..Default::default()
        });
        // STP cycle
        inputs.push(I::default());
        // Idle after reg write
        inputs.push(I::default());

        // 4) Register Read: addr = 0x00 (Vendor ID Low), PHY returns 0x24
        inputs.push(I {
            reg_op: Some(UlpiRegOp::Read { addr: b6(0x00) }),
            ..Default::default()
        });
        // PHY accepts TXCMD (nxt=1)
        inputs.push(I {
            nxt: true,
            ..Default::default()
        });
        // PHY asserts DIR=1 (turnaround)
        inputs.push(I {
            dir: true,
            ..Default::default()
        });
        // PHY drives register data 0x24
        inputs.push(I {
            dir: true,
            data_in: b8(0x24),
            ..Default::default()
        });
        // DIR 1->0 turnaround
        inputs.push(I::default());

        // 5) TX Packet: PID = 0x3 (DATA0 -> TXCMD 0x43), bytes [0xDE, 0xAD], with 1 stall cycle (nxt=0)
        inputs.push(I {
            tx_pid: Some(b4(0x3)),
            ..Default::default()
        });
        // PHY stalls 1 cycle
        inputs.push(I {
            nxt: false,
            tx_data: Some(b8(0xDE)),
            ..Default::default()
        });
        // PHY accepts PID -> link drives 0xDE
        inputs.push(I {
            nxt: true,
            tx_data: Some(b8(0xDE)),
            ..Default::default()
        });
        // PHY accepts 0xDE -> link drives 0xAD
        inputs.push(I {
            nxt: true,
            tx_data: Some(b8(0xAD)),
            ..Default::default()
        });
        // PHY accepts 0xAD -> tx_data=None -> link drives STP
        inputs.push(I {
            nxt: true,
            tx_data: None,
            ..Default::default()
        });
        // Idle
        inputs.push(I::default());
        inputs.push(I::default());

        let stream = inputs.with_reset(2).clock_pos_edge(100);
        let samples: Vec<O> = uut
            .run(stream.clone())
            .synchronous_sample()
            .map(|s| s.output)
            .collect();

        // Check RXCMD status decoding
        let final_status = samples.last().unwrap().status;
        assert_eq!(final_status.line_state, b2(0b01));
        assert_eq!(final_status.vbus_state, b2(0b11));
        assert_eq!(final_status.rx_event, b2(0b01));
        assert!(!final_status.id_gnd);
        assert!(final_status.alt_int);

        // Check RX packet bytes
        let rx_bytes: Vec<u8> = samples
            .iter()
            .filter_map(|o| o.rx_data.map(|b| b.raw() as u8))
            .collect();
        assert_eq!(rx_bytes, vec![0xC3, 0x55]);

        // Check Register Read data and done pulses (1 write + 1 read = 2)
        let reg_reads: Vec<u8> = samples
            .iter()
            .filter_map(|o| o.reg_rdata.map(|b| b.raw() as u8))
            .collect();
        assert_eq!(reg_reads, vec![0x24]);
        assert_eq!(samples.iter().filter(|o| o.reg_done).count(), 2);

        // Check TX sequence appeared on data_out (0x43, 0xDE, 0xAD) and STP pulsed twice (reg write + TX)
        let tx_out_bytes: Vec<u8> = samples
            .iter()
            .filter(|o| o.data_oe && o.data_out != b8(0))
            .map(|o| o.data_out.raw() as u8)
            .collect();
        assert!(tx_out_bytes.contains(&0x84)); // REGWRITE 0x04
        assert!(tx_out_bytes.contains(&0x45)); // REGWRITE data
        assert!(tx_out_bytes.contains(&0xC0)); // REGREAD 0x00
        assert!(tx_out_bytes.contains(&0x43)); // TXCMD DATA0
        assert!(tx_out_bytes.contains(&0xDE)); // TX byte 0
        assert!(tx_out_bytes.contains(&0xAD)); // TX byte 1
        assert_eq!(samples.iter().filter(|o| o.stp).count(), 2);

        // Verify RTL and NTL Verilog via iverilog
        let tb = uut.run(stream).collect::<SynchronousTestBench<_, _>>();
        let tm = tb.rtl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        let tm = tb.ntl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        Ok(())
    }
}
