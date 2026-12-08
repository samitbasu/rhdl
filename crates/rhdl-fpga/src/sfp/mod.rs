//! 10 Gbps SFP+ (10GBASE-R / IEEE 802.3 Clause 49) PCS and Module Control
//!
//! Provides the complete synthesizable 10 Gbps Physical Coding Sublayer (PCS)
//! and SFP+ optical transceiver sideband controller designed to interface with
//! an FPGA's 10G SerDes transceiver + 64b/66b gearbox at 156.25 MHz
//! (`64 bits × 156.25 MHz = 10.0 Gbps` payload, `10.3125 Gbps` line rate):
//!
//! - [`scrambler`] — 64-bit/cycle 58-bit self-synchronizing scrambler & descrambler ($1 + x^{39} + x^{58}$)
//! - [`pcs64b66b`] — 64b/66b XGMII encoder, decoder, and Clause 49 `BlockLock66` synchronizer
//! - [`SfpPlus10G`] — integrated 10GBASE-R PCS + SFP+ sideband pin synchronizer/controller
//!   (supports 10G optical SFP+, DAC, and 10GBASE-T RJ-45 SFP+ modules)
//! - [`pcs8b10b`] — IEEE 802.3 Clause 36 `8b/10b` encoder & decoder
//! - [`sgmii`] — 1G 1000BASE-X / SGMII `Sfp1GPcs` core (supports 1G optical and 1G RJ-45 SFP modules)
//!
//! Pair with [`crate::i2c::I2cController`] for SFF-8472 SFP/SFP+ EEPROM, DOM, and copper PHY management.
//!
//! # Schematic symbol
#![doc = badascii_doc::badascii_formal!("
           +---+SfpPlus10G+----+           
 XgmiiWord |                   | Block66   
+--------->| xgmii_tx tx_block +---------->
 bool      |                   | XgmiiWord 
+--------->| tx_valid xgmii_rx +---------->
 Block66   |                   | bool      
+--------->| rx_block  bitslip +---------->
 bool      |                   | bool      
+--------->| rx_valid  link_up +---------->
 bool      |                   | bool      
+--------->| tx_enable  tx_dis +---------->
 bool      |                   | bool      
+--------->| mod_abs       rs0 +---------->
 bool      |                   | bool      
+--------->| rx_los        rs1 +---------->
 bool      |                   |           
+--------->| tx_fault          |           
           +-------------------+           
")]
pub mod pcs64b66b;
pub mod pcs8b10b;
pub mod scrambler;
pub mod sgmii;

use rhdl::prelude::*;

use crate::core::dff;
use pcs64b66b::{
    decode_64b66b, encode_64b66b, Block66, BlockLock66, BlockLockIn, XgmiiWord,
};
use scrambler::{Descrambler10G, Scrambler10G};

/// Input to [`SfpPlus10G`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct I {
    /// 64-bit XGMII word to transmit (156.25 MHz = 10 Gbps).
    pub xgmii_tx: XgmiiWord,
    /// `true` when the SerDes gearbox accepts a 66-bit TX block this cycle.
    pub tx_valid: bool,
    /// Raw (scrambled) 66-bit block received from the SerDes gearbox.
    pub rx_block: Block66,
    /// `true` when the SerDes gearbox presents a valid 66-bit RX block this cycle.
    pub rx_valid: bool,
    /// Enable the SFP+ optical transmitter (`tx_disable` is driven low when `true` and module present).
    pub tx_enable: bool,
    /// Drive SFP+ rate-select pins (`rs0`, `rs1`) high for 10G operation.
    pub rate_10g: bool,
    /// SFP+ `MOD_ABS` pin (`true` = transceiver absent).
    pub mod_abs: bool,
    /// SFP+ `RX_LOS` pin (`true` = optical loss of signal).
    pub rx_los: bool,
    /// SFP+ `TX_FAULT` pin (`true` = optical transmitter fault).
    pub tx_fault: bool,
}

/// Output from [`SfpPlus10G`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct O {
    /// Scrambled 66-bit block toward the SerDes 64b/66b gearbox.
    pub tx_block: Block66,
    /// Decoded 64-bit XGMII word (forced to Idle when `!link_up`).
    pub xgmii_rx: XgmiiWord,
    /// Pulses `true` to request a 1-bit slip from the RX SerDes gearbox.
    pub bitslip: bool,
    /// `true` when 64b/66b block lock is achieved.
    pub block_lock: bool,
    /// `true` when module is present, no `rx_los`/`tx_fault`, and `block_lock` is achieved.
    pub link_up: bool,
    /// Synchronized module-present flag (`!mod_abs`).
    pub module_present: bool,
    /// Synchronized `RX_LOS` flag.
    pub rx_los: bool,
    /// Synchronized `TX_FAULT` flag.
    pub tx_fault: bool,
    /// Active-high `TX_DISABLE` pin to SFP+ cage.
    pub tx_disable: bool,
    /// SFP+ `RS0` (RX rate select) pin.
    pub rs0: bool,
    /// SFP+ `RS1` (TX rate select) pin.
    pub rs1: bool,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy)]
#[doc(hidden)]
pub struct SfpCtrlRegs {
    pub mod_abs_s1: bool,
    pub mod_abs_s2: bool,
    pub rx_los_s1: bool,
    pub rx_los_s2: bool,
    pub tx_fault_s1: bool,
    pub tx_fault_s2: bool,
    pub tx_disable: bool,
    pub rs0: bool,
    pub rs1: bool,
}

impl Default for SfpCtrlRegs {
    fn default() -> Self {
        Self {
            mod_abs_s1: true,
            mod_abs_s2: true,
            rx_los_s1: true,
            rx_los_s2: true,
            tx_fault_s1: false,
            tx_fault_s2: false,
            tx_disable: true,
            rs0: true,
            rs1: true,
        }
    }
}

/// Integrated 10GBASE-R 64b/66b PCS + SFP+ sideband controller.
#[derive(Clone, Debug, Synchronous, SynchronousDQ)]
#[rhdl(dq_no_prefix)]
pub struct SfpPlus10G {
    tx_scrambler: Scrambler10G,
    rx_descrambler: Descrambler10G,
    block_lock: BlockLock66,
    ctrl: dff::DFF<SfpCtrlRegs>,
}

impl Default for SfpPlus10G {
    fn default() -> Self {
        Self::new(64)
    }
}

impl SfpPlus10G {
    /// Create a new [`SfpPlus10G`] with the given 64b/66b block-lock threshold
    /// (IEEE 802.3 Clause 49 specifies `64`).
    pub fn new(lock_threshold: u8) -> Self {
        Self {
            tx_scrambler: Scrambler10G::default(),
            rx_descrambler: Descrambler10G::default(),
            block_lock: BlockLock66::new(lock_threshold),
            ctrl: dff::DFF::new(SfpCtrlRegs::default()),
        }
    }
}

impl SynchronousIO for SfpPlus10G {
    type I = I;
    type O = O;
    type Kernel = sfp_plus_10g_kernel;
}

#[kernel]
#[doc(hidden)]
pub fn sfp_plus_10g_kernel(cr: ClockReset, i: I, q: Q) -> (O, D) {
    // 1) Synchronize asynchronous SFP+ sideband status pins
    let mut ctrl = q.ctrl;
    ctrl.mod_abs_s1 = i.mod_abs;
    ctrl.mod_abs_s2 = q.ctrl.mod_abs_s1;
    ctrl.rx_los_s1 = i.rx_los;
    ctrl.rx_los_s2 = q.ctrl.rx_los_s1;
    ctrl.tx_fault_s1 = i.tx_fault;
    ctrl.tx_fault_s2 = q.ctrl.tx_fault_s1;
    ctrl.tx_disable = !i.tx_enable || q.ctrl.mod_abs_s2;
    ctrl.rs0 = i.rate_10g;
    ctrl.rs1 = i.rate_10g;

    if cr.reset.any() {
        ctrl = SfpCtrlRegs::default();
    }

    // 2) TX path: XGMII -> 64b/66b encode -> 58-bit scrambler (sync header bypasses scrambler)
    let encoded = encode_64b66b(i.xgmii_tx);
    let mut d = D::dont_care();
    d.tx_scrambler = scrambler::I {
        data: encoded.payload,
        enable: i.tx_valid,
    };
    let tx_block = Block66 {
        sync: encoded.sync,
        payload: q.tx_scrambler,
    };

    // 3) RX path: BlockLock66 + 58-bit descrambler -> 64b/66b decode -> XGMII
    d.block_lock = BlockLockIn {
        sync: i.rx_block.sync,
        valid: i.rx_valid && !q.ctrl.rx_los_s2 && !q.ctrl.mod_abs_s2,
    };
    d.rx_descrambler = scrambler::I {
        data: i.rx_block.payload,
        enable: i.rx_valid,
    };
    d.ctrl = ctrl;

    let module_present = !q.ctrl.mod_abs_s2;
    let link_up = module_present && !q.ctrl.rx_los_s2 && !q.ctrl.tx_fault_s2 && q.block_lock.block_lock;

    let decoded = decode_64b66b(Block66 {
        sync: i.rx_block.sync,
        payload: q.rx_descrambler,
    });
    let xgmii_rx = if link_up {
        decoded
    } else {
        XgmiiWord {
            data: b64(0x0707_0707_0707_0707),
            ctrl: b8(0xFF),
        }
    };

    let o = O {
        tx_block,
        xgmii_rx,
        bitslip: q.block_lock.bitslip,
        block_lock: q.block_lock.block_lock,
        link_up,
        module_present,
        rx_los: q.ctrl.rx_los_s2,
        tx_fault: q.ctrl.tx_fault_s2,
        tx_disable: q.ctrl.tx_disable,
        rs0: q.ctrl.rs0,
        rs1: q.ctrl.rs1,
    };
    (o, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_64b66b_encode_decode_roundtrip() {
        let idle = XgmiiWord {
            data: b64(0x0707_0707_0707_0707),
            ctrl: b8(0xFF),
        };
        let start = XgmiiWord {
            data: b64(0xD555_5555_5555_55FB),
            ctrl: b8(0x01),
        };
        let data = XgmiiWord {
            data: b64(0x0123_4567_89AB_CDEF),
            ctrl: b8(0x00),
        };
        let term_cases = [
            XgmiiWord {
                data: b64(0x0707_0707_0707_07FD),
                ctrl: b8(0xFF),
            },
            XgmiiWord {
                data: b64(0x0707_0707_0707_FD11),
                ctrl: b8(0xFE),
            },
            XgmiiWord {
                data: b64(0x0707_0707_07FD_2211),
                ctrl: b8(0xFC),
            },
            XgmiiWord {
                data: b64(0x0707_0707_FD33_2211),
                ctrl: b8(0xF8),
            },
            XgmiiWord {
                data: b64(0x0707_07FD_4433_2211),
                ctrl: b8(0xF0),
            },
            XgmiiWord {
                data: b64(0x0707_FD55_4433_2211),
                ctrl: b8(0xE0),
            },
            XgmiiWord {
                data: b64(0x07FD_6655_4433_2211),
                ctrl: b8(0xC0),
            },
            XgmiiWord {
                data: b64(0xFD77_6655_4433_2211),
                ctrl: b8(0x80),
            },
        ];

        for word in [idle, start, data].into_iter().chain(term_cases) {
            let enc = encode_64b66b(word);
            assert!(enc.sync == b2(0b01) || enc.sync == b2(0b10));
            let dec = decode_64b66b(enc);
            assert_eq!(dec, word);
        }
    }

    #[test]
    fn test_scrambler_self_synchronization() {
        let mut tx_state = bits::<58>((1u128 << 58) - 1);
        let mut rx_state = bits::<58>(0); // Completely different initial state!
        let words = [
            b64(0x0123_4567_89AB_CDEF),
            b64(0xFEDC_BA98_7654_3210),
            b64(0xDEAD_BEEF_CAFE_BABE),
            b64(0x0000_0000_0000_0000),
            b64(0xFFFF_FFFF_FFFF_FFFF),
        ];
        for (idx, &w) in words.iter().enumerate() {
            let (s, next_tx) = scrambler::scramble_64(w, tx_state);
            let (d, next_rx) = scrambler::descramble_64(s, rx_state);
            tx_state = next_tx;
            rx_state = next_rx;
            // After the 1st 64-bit word (>58 bits), descrambler is 100% locked!
            if idx >= 1 {
                assert_eq!(d, w, "descrambler mismatch at word {idx}");
            }
        }
    }

    /// Loopback circuit connecting `SfpPlus10G` TX 66-bit blocks back to RX via a 1-cycle register
    /// (modeling the SerDes pipeline delay).
    #[derive(Clone, Debug, Synchronous, SynchronousDQ)]
    #[rhdl(dq_no_prefix)]
    struct SfpLoopback {
        sfp: SfpPlus10G,
        pipe: dff::DFF<Block66>,
    }

    #[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
    struct LoopIn {
        xgmii_tx: XgmiiWord,
        inject_bad_sync: bool,
    }

    impl SynchronousIO for SfpLoopback {
        type I = LoopIn;
        type O = O;
        type Kernel = sfp_loopback_kernel;
    }

    #[kernel]
    fn sfp_loopback_kernel(cr: ClockReset, i: LoopIn, q: Q) -> (O, D) {
        let mut d = D::dont_care();
        let rx_block = if i.inject_bad_sync {
            Block66 {
                sync: b2(0b00),
                payload: q.pipe.payload,
            }
        } else {
            q.pipe
        };
        d.sfp = I {
            xgmii_tx: i.xgmii_tx,
            tx_valid: true,
            rx_block,
            rx_valid: true,
            tx_enable: true,
            rate_10g: true,
            mod_abs: false,
            rx_los: false,
            tx_fault: false,
        };
        d.pipe = if cr.reset.any() {
            Block66::default()
        } else {
            q.sfp.tx_block
        };
        (q.sfp, d)
    }

    #[test]
    fn test_sfp_plus_10g_loopback_and_verilog() -> miette::Result<()> {
        // Use a smaller lock_threshold (8) for fast simulation & iverilog testbench
        let uut = SfpLoopback {
            sfp: SfpPlus10G::new(8),
            pipe: dff::DFF::new(Block66::default()),
        };

        let idle = XgmiiWord {
            data: b64(0x0707_0707_0707_0707),
            ctrl: b8(0xFF),
        };
        let frame = [
            XgmiiWord {
                data: b64(0xD555_5555_5555_55FB), // Start + preamble + SFD
                ctrl: b8(0x01),
            },
            XgmiiWord {
                data: b64(0x0123_4567_89AB_CDEF),
                ctrl: b8(0x00),
            },
            XgmiiWord {
                data: b64(0xDEAD_BEEF_CAFE_BABE),
                ctrl: b8(0x00),
            },
            XgmiiWord {
                data: b64(0x0707_07FD_4433_2211), // Terminate in lane 4
                ctrl: b8(0xF0),
            },
        ];

        let mut inputs = Vec::new();
        // Cycles 0..3: wait for 2-FF synchronizers on mod_abs/rx_los to clear
        for _ in 0..3 {
            inputs.push(LoopIn {
                xgmii_tx: idle,
                inject_bad_sync: false,
            });
        }
        // Cycles 3..5: inject bad sync to verify bitslip triggers before lock
        for _ in 0..2 {
            inputs.push(LoopIn {
                xgmii_tx: idle,
                inject_bad_sync: true,
            });
        }
        // Cycles 2..16: idle blocks to achieve 64b/66b block lock & scrambler sync
        for _ in 0..14 {
            inputs.push(LoopIn {
                xgmii_tx: idle,
                inject_bad_sync: false,
            });
        }
        // Transmit 10GbE frame
        for &w in &frame {
            inputs.push(LoopIn {
                xgmii_tx: w,
                inject_bad_sync: false,
            });
        }
        // Trailing idles
        for _ in 0..4 {
            inputs.push(LoopIn {
                xgmii_tx: idle,
                inject_bad_sync: false,
            });
        }

        let stream = inputs.with_reset(2).clock_pos_edge(100);
        let samples: Vec<O> = uut
            .run(stream.clone())
            .synchronous_sample()
            .map(|s| s.output)
            .collect();

        assert!(samples.iter().any(|o| o.bitslip), "expected bitslip on bad sync");
        assert!(samples.last().unwrap().link_up, "expected 10G link_up");
        assert!(samples.last().unwrap().module_present);
        assert!(!samples.last().unwrap().tx_disable);
        assert!(samples.last().unwrap().rs0 && samples.last().unwrap().rs1);

        // Verify the entire 10GbE frame arrived intact on xgmii_rx
        let rx_words: Vec<XgmiiWord> = samples.iter().map(|o| o.xgmii_rx).collect();
        let found = rx_words.windows(frame.len()).any(|win| win == frame);
        assert!(found, "10GbE frame not found in xgmii_rx output");

        // Verify RTL and NTL Verilog via iverilog
        let tb = uut.run(stream).collect::<SynchronousTestBench<_, _>>();
        let tm = tb.rtl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        let tm = tb.ntl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        Ok(())
    }
}
