//! 1 Gbps SFP (1000BASE-X Optical & 1000BASE-T SGMII RJ-45) `8b/10b` PCS
//!
//! Implements the IEEE 802.3 Clause 36 Physical Coding Sublayer converting
//! between an 8-bit GMII interface (125 MHz = 1.0 Gbps) and a 10-bit `8b/10b`
//! SerDes symbol stream (1.25 Gbps line rate):
//!
//! - **TX**: GMII framing (`/S/` = `K27.7`, data, `/T/` = `K29.7`, `/R/` = `K23.7`,
//!   and disparity-correcting `/I1/` / `/I2/` idle ordered sets) + `8b/10b` encoder.
//! - **RX**: `K28.5` comma synchronization (`sync_status`), `8b/10b` decoder with
//!   code/disparity error detection, and GMII frame recovery (restoring the `0x55`
//!   preamble octet on `/S/`).
//!
//! # Schematic symbol
#![doc = badascii_doc::badascii_formal!("
        +---+Sfp1GPcs+----+      
 b8     |                 | b10  
+------>| txd      tx_sym +----->
 bool   |                 | b8   
+------>| tx_en       rxd +----->
 bool   |                 | bool 
+------>| tx_er     rx_dv +----->
 b10    |                 | bool 
+------>| rx_sym    rx_er +----->
        |                 | bool 
        |     sync_status +----->
        +-----------------+      
")]
use rhdl::prelude::*;

use crate::core::dff;
use crate::sfp::pcs8b10b::{decode_8b10b, encode_8b10b};

/// Input to [`Sfp1GPcs`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct I {
    /// GMII transmit octet (125 MHz).
    pub txd: b8,
    /// GMII transmit enable (`true` during Ethernet frame including preamble).
    pub tx_en: bool,
    /// GMII transmit error (`true` inserts `/V/` error propagation code).
    pub tx_er: bool,
    /// 10-bit `8b/10b` symbol received from the 1.25 Gbps SerDes.
    pub rx_sym: b10,
}

/// Output from [`Sfp1GPcs`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct O {
    /// 10-bit `8b/10b` symbol toward the 1.25 Gbps SerDes.
    pub tx_sym: b10,
    /// GMII received octet.
    pub rxd: b8,
    /// GMII receive data valid (`true` during received Ethernet frame).
    pub rx_dv: bool,
    /// GMII receive error.
    pub rx_er: bool,
    /// `true` once `K28.5` comma synchronization has been acquired.
    pub sync_status: bool,
    /// `true` if the current received symbol had an `8b/10b` code or disparity error.
    pub rx_code_err: bool,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
#[doc(hidden)]
pub enum TxPcsState {
    #[default]
    IdleK285,
    IdleD,
    Frame,
    EndR,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
#[doc(hidden)]
pub struct Sfp1GRegs {
    pub tx_state: TxPcsState,
    pub tx_rd: bool,
    pub tx_sym: b10,
    pub rx_rd: bool,
    pub rx_in_frame: bool,
    pub sync_locked: bool,
    pub comma_cnt: b3,
    pub err_cnt: b3,
    pub rxd: b8,
    pub rx_dv: bool,
    pub rx_er: bool,
    pub rx_code_err: bool,
}

/// Synchronous 1G 1000BASE-X / SGMII `8b/10b` PCS core (125 MHz).
#[derive(Clone, Debug, Synchronous, SynchronousDQ)]
#[rhdl(dq_no_prefix)]
pub struct Sfp1GPcs {
    regs: dff::DFF<Sfp1GRegs>,
}

impl Default for Sfp1GPcs {
    fn default() -> Self {
        Self {
            regs: dff::DFF::new(Sfp1GRegs::default()),
        }
    }
}

impl SynchronousIO for Sfp1GPcs {
    type I = I;
    type O = O;
    type Kernel = sfp_1g_pcs_kernel;
}

#[kernel]
#[doc(hidden)]
pub fn sfp_1g_pcs_kernel(cr: ClockReset, i: I, q: Q) -> (O, D) {
    let mut r = q.regs;

    // 1) TX path: GMII -> 8b/10b ordered sets & data
    let (tx_byte, tx_is_k) = match q.regs.tx_state {
        TxPcsState::IdleK285 => {
            if i.tx_en {
                r.tx_state = TxPcsState::Frame;
                (b8(0xFB), true) // /S/ (K27.7) replaces first 0x55 preamble byte
            } else {
                r.tx_state = TxPcsState::IdleD;
                (b8(0xBC), true) // K28.5 comma
            }
        }
        TxPcsState::IdleD => {
            if i.tx_en {
                r.tx_state = TxPcsState::Frame;
                (b8(0xFB), true) // /S/ (K27.7)
            } else {
                r.tx_state = TxPcsState::IdleK285;
                // /I1/ (D5.6 = 0xC5) when RD+ to flip to RD-; /I2/ (D16.2 = 0x50) when RD-
                if q.regs.tx_rd {
                    (b8(0xC5), false)
                } else {
                    (b8(0x50), false)
                }
            }
        }
        TxPcsState::Frame => {
            if i.tx_en {
                if i.tx_er {
                    (b8(0xFE), true) // /V/ (K30.7)
                } else {
                    (i.txd, false)
                }
            } else {
                r.tx_state = TxPcsState::EndR;
                (b8(0xFD), true) // /T/ (K29.7)
            }
        }
        TxPcsState::EndR => {
            r.tx_state = TxPcsState::IdleK285;
            (b8(0xF7), true) // /R/ (K23.7)
        }
    };

    let enc = encode_8b10b(tx_byte, tx_is_k, q.regs.tx_rd);
    r.tx_sym = enc.symbol;
    r.tx_rd = enc.rd_out;

    // 2) RX path: 8b/10b decode + K28.5 comma sync + GMII recovery
    let is_comma = (i.rx_sym == b10(0b001111_1010)) || (i.rx_sym == b10(0b110000_0101));
    let dec = decode_8b10b(i.rx_sym, q.regs.rx_rd);
    r.rx_rd = dec.rd_out;
    r.rx_code_err = dec.code_err;

    if !q.regs.sync_locked {
        if dec.code_err {
            r.comma_cnt = b3(0);
        } else if is_comma {
            if q.regs.comma_cnt >= b3(2) {
                r.sync_locked = true;
                r.comma_cnt = b3(0);
                r.err_cnt = b3(0);
            } else {
                r.comma_cnt = q.regs.comma_cnt + 1;
            }
        }
    } else if dec.code_err {
        if q.regs.err_cnt >= b3(3) {
            r.sync_locked = false;
            r.err_cnt = b3(0);
            r.comma_cnt = b3(0);
        } else {
            r.err_cnt = q.regs.err_cnt + 1;
        }
    } else {
        r.err_cnt = b3(0);
    }

    r.rxd = b8(0);
    r.rx_dv = false;
    r.rx_er = false;

    if q.regs.sync_locked {
        if !q.regs.rx_in_frame {
            if dec.is_k && dec.data == b8(0xFB) && !dec.code_err {
                // /S/ detected -> restore first 0x55 preamble octet
                r.rx_in_frame = true;
                r.rxd = b8(0x55);
                r.rx_dv = true;
            }
        } else if !dec.is_k {
            r.rxd = dec.data;
            r.rx_dv = true;
            r.rx_er = dec.code_err;
        } else if dec.data == b8(0xFD) {
            // /T/ end of packet
            r.rx_in_frame = false;
        } else if dec.data == b8(0xFE) {
            // /V/ error propagation
            r.rx_dv = true;
            r.rx_er = true;
        } else {
            r.rx_in_frame = false;
        }
    } else {
        r.rx_in_frame = false;
    }

    if cr.reset.any() {
        r = Sfp1GRegs::default();
    }

    let mut d = D::dont_care();
    d.regs = r;
    let o = O {
        tx_sym: q.regs.tx_sym,
        rxd: q.regs.rxd,
        rx_dv: q.regs.rx_dv,
        rx_er: q.regs.rx_er,
        sync_status: q.regs.sync_locked,
        rx_code_err: q.regs.rx_code_err,
    };
    (o, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Loopback circuit connecting `Sfp1GPcs` TX 10-bit symbol directly to RX.
    #[derive(Clone, Debug, Synchronous, SynchronousDQ, Default)]
    #[rhdl(dq_no_prefix)]
    struct Sfp1GLoopback {
        pcs: Sfp1GPcs,
    }

    #[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
    struct LoopIn {
        txd: b8,
        tx_en: bool,
    }

    impl SynchronousIO for Sfp1GLoopback {
        type I = LoopIn;
        type O = O;
        type Kernel = sfp_1g_loopback_kernel;
    }

    #[kernel]
    fn sfp_1g_loopback_kernel(_cr: ClockReset, i: LoopIn, q: Q) -> (O, D) {
        let mut d = D::dont_care();
        d.pcs = I {
            txd: i.txd,
            tx_en: i.tx_en,
            tx_er: false,
            rx_sym: q.pcs.tx_sym,
        };
        (q.pcs, d)
    }

    #[test]
    fn test_sfp_1g_sgmii_loopback_and_verilog() -> miette::Result<()> {
        let uut = Sfp1GLoopback::default();
        let frame: &[u8] = &[0x55, 0x55, 0x55, 0xD5, 0x01, 0x23, 0x45, 0xDE, 0xAD, 0xBE, 0xEF];

        let mut inputs = Vec::new();
        // 12 idle cycles so K28.5 comma sync locks
        for _ in 0..12 {
            inputs.push(LoopIn {
                txd: b8(0),
                tx_en: false,
            });
        }
        // Transmit Ethernet frame
        for &b in frame {
            inputs.push(LoopIn {
                txd: b8(b as u128),
                tx_en: true,
            });
        }
        // Trailing idles
        for _ in 0..8 {
            inputs.push(LoopIn {
                txd: b8(0),
                tx_en: false,
            });
        }

        let stream = inputs.with_reset(2).clock_pos_edge(100);
        let samples: Vec<O> = uut
            .run(stream.clone())
            .synchronous_sample()
            .map(|s| s.output)
            .collect();

        assert!(samples.last().unwrap().sync_status, "expected K28.5 sync lock");
        let received: Vec<u8> = samples
            .iter()
            .filter(|o| o.rx_dv)
            .map(|o| {
                assert!(!o.rx_er, "unexpected rx_er");
                o.rxd.raw() as u8
            })
            .collect();
        assert_eq!(received, frame);

        // Verify RTL and NTL Verilog via iverilog
        let tb = uut.run(stream).collect::<SynchronousTestBench<_, _>>();
        let tm = tb.rtl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        let tm = tb.ntl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        Ok(())
    }
}
