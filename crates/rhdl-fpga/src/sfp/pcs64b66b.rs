//! IEEE 802.3 Clause 49 64b/66b PCS Encoder, Decoder, and Block-Lock Synchronizer
//!
//! Converts between a 64-bit XGMII interface (`XgmiiWord`, 156.25 MHz = 10 Gbps)
//! and 66-bit blocks (`Block66` = 2-bit sync header + 64-bit payload) for
//! 10GBASE-R SFP+ transceivers.
//!
//! Supported IEEE 802.3 Table 49-1 block types:
//! - Data block (`sync = 0b01`)
//! - All-Idle control block (`sync = 0b10`, `BTF = 0x1E`)
//! - Start-of-Frame in lane 0 (`sync = 0b10`, `BTF = 0x78`)
//! - Terminate in lanes 0–7 (`sync = 0b10`, `BTF = 0x87, 0x99, 0xAA, 0xB4, 0xCC, 0xD2, 0xE1, 0xFF`)
use rhdl::prelude::*;

use crate::core::{constant, dff};

/// XGMII 64-bit word (8 byte lanes + 8 control bits; 156.25 MHz = 10.0 Gbps).
///
/// Lane 0 is `data[7:0]` / `ctrl[0]`, lane 7 is `data[63:56]` / `ctrl[7]`.
/// Standard XGMII control characters: `0x07` = Idle, `0xFB` = Start,
/// `0xFD` = Terminate, `0xFE` = Error.
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct XgmiiWord {
    /// 8 byte lanes of XGMII data/control characters.
    pub data: b64,
    /// 1 control-enable bit per byte lane.
    pub ctrl: b8,
}

/// 66-bit 10GBASE-R PCS block (`sync` header + 64-bit payload).
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct Block66 {
    /// 2-bit sync header: `0b01` = Data, `0b10` = Control (`0b00`/`0b11` = invalid).
    pub sync: b2,
    /// 64-bit payload (unscrambled at encoder output / descrambled at decoder input).
    pub payload: b64,
}

/// Encode a 64-bit [`XgmiiWord`] into an unscrambled 66-bit [`Block66`].
#[kernel]
pub fn encode_64b66b(w: XgmiiWord) -> Block66 {
    if w.ctrl == b8(0x00) {
        // Pure data block
        Block66 {
            sync: b2(0b01),
            payload: w.data,
        }
    } else if w.ctrl == b8(0x01) && (w.data & b64(0xFF)) == b64(0xFB) {
        // Start of frame in lane 0 (S0 D1..D7) -> BTF 0x78
        Block66 {
            sync: b2(0b10),
            payload: (w.data & b64(0xFFFF_FFFF_FFFF_FF00)) | b64(0x78),
        }
    } else if w.ctrl == b8(0xFF) && (w.data & b64(0xFF)) == b64(0xFD) {
        // Terminate in lane 0 (T0 C1..C7) -> BTF 0x87
        Block66 {
            sync: b2(0b10),
            payload: b64(0x87),
        }
    } else if w.ctrl == b8(0xFE) && ((w.data >> 8) & b64(0xFF)) == b64(0xFD) {
        // Terminate in lane 1 (D0 T1 C2..C7) -> BTF 0x99
        Block66 {
            sync: b2(0b10),
            payload: ((w.data & b64(0xFF)) << 8) | b64(0x99),
        }
    } else if w.ctrl == b8(0xFC) && ((w.data >> 16) & b64(0xFF)) == b64(0xFD) {
        // Terminate in lane 2 (D0..D1 T2 C3..C7) -> BTF 0xAA
        Block66 {
            sync: b2(0b10),
            payload: ((w.data & b64(0xFFFF)) << 8) | b64(0xAA),
        }
    } else if w.ctrl == b8(0xF8) && ((w.data >> 24) & b64(0xFF)) == b64(0xFD) {
        // Terminate in lane 3 (D0..D2 T3 C4..C7) -> BTF 0xB4
        Block66 {
            sync: b2(0b10),
            payload: ((w.data & b64(0x00FF_FFFF)) << 8) | b64(0xB4),
        }
    } else if w.ctrl == b8(0xF0) && ((w.data >> 32) & b64(0xFF)) == b64(0xFD) {
        // Terminate in lane 4 (D0..D3 T4 C5..C7) -> BTF 0xCC
        Block66 {
            sync: b2(0b10),
            payload: ((w.data & b64(0xFFFF_FFFF)) << 8) | b64(0xCC),
        }
    } else if w.ctrl == b8(0xE0) && ((w.data >> 40) & b64(0xFF)) == b64(0xFD) {
        // Terminate in lane 5 (D0..D4 T5 C6..C7) -> BTF 0xD2
        Block66 {
            sync: b2(0b10),
            payload: ((w.data & b64(0x00FF_FFFF_FFFF)) << 8) | b64(0xD2),
        }
    } else if w.ctrl == b8(0xC0) && ((w.data >> 48) & b64(0xFF)) == b64(0xFD) {
        // Terminate in lane 6 (D0..D5 T6 C7) -> BTF 0xE1
        Block66 {
            sync: b2(0b10),
            payload: ((w.data & b64(0xFFFF_FFFF_FFFF)) << 8) | b64(0xE1),
        }
    } else if w.ctrl == b8(0x80) && ((w.data >> 56) & b64(0xFF)) == b64(0xFD) {
        // Terminate in lane 7 (D0..D6 T7) -> BTF 0xFF
        Block66 {
            sync: b2(0b10),
            payload: ((w.data & b64(0x00FF_FFFF_FFFF_FFFF)) << 8) | b64(0xFF),
        }
    } else {
        // All-Idle control block (BTF 0x1E)
        Block66 {
            sync: b2(0b10),
            payload: b64(0x1E),
        }
    }
}

/// Decode a descrambled 66-bit [`Block66`] into a 64-bit [`XgmiiWord`].
#[kernel]
pub fn decode_64b66b(b: Block66) -> XgmiiWord {
    if b.sync == b2(0b01) {
        XgmiiWord {
            data: b.payload,
            ctrl: b8(0x00),
        }
    } else if b.sync == b2(0b10) {
        let btf = b.payload & b64(0xFF);
        let shifted = b.payload >> 8;
        if btf == b64(0x1E) {
            XgmiiWord {
                data: b64(0x0707_0707_0707_0707),
                ctrl: b8(0xFF),
            }
        } else if btf == b64(0x78) {
            XgmiiWord {
                data: (b.payload & b64(0xFFFF_FFFF_FFFF_FF00)) | b64(0xFB),
                ctrl: b8(0x01),
            }
        } else if btf == b64(0x87) {
            XgmiiWord {
                data: b64(0x0707_0707_0707_07FD),
                ctrl: b8(0xFF),
            }
        } else if btf == b64(0x99) {
            XgmiiWord {
                data: b64(0x0707_0707_0707_FD00) | (shifted & b64(0xFF)),
                ctrl: b8(0xFE),
            }
        } else if btf == b64(0xAA) {
            XgmiiWord {
                data: b64(0x0707_0707_07FD_0000) | (shifted & b64(0xFFFF)),
                ctrl: b8(0xFC),
            }
        } else if btf == b64(0xB4) {
            XgmiiWord {
                data: b64(0x0707_0707_FD00_0000) | (shifted & b64(0x00FF_FFFF)),
                ctrl: b8(0xF8),
            }
        } else if btf == b64(0xCC) {
            XgmiiWord {
                data: b64(0x0707_07FD_0000_0000) | (shifted & b64(0xFFFF_FFFF)),
                ctrl: b8(0xF0),
            }
        } else if btf == b64(0xD2) {
            XgmiiWord {
                data: b64(0x0707_FD00_0000_0000) | (shifted & b64(0x00FF_FFFF_FFFF)),
                ctrl: b8(0xE0),
            }
        } else if btf == b64(0xE1) {
            XgmiiWord {
                data: b64(0x07FD_0000_0000_0000) | (shifted & b64(0xFFFF_FFFF_FFFF)),
                ctrl: b8(0xC0),
            }
        } else if btf == b64(0xFF) {
            XgmiiWord {
                data: b64(0xFD00_0000_0000_0000) | (shifted & b64(0x00FF_FFFF_FFFF_FFFF)),
                ctrl: b8(0x80),
            }
        } else {
            // Unknown BTF -> XGMII Error across all lanes
            XgmiiWord {
                data: b64(0xFEFE_FEFE_FEFE_FEFE),
                ctrl: b8(0xFF),
            }
        }
    } else {
        // Invalid sync header (0b00 or 0b11) -> XGMII Error
        XgmiiWord {
            data: b64(0xFEFE_FEFE_FEFE_FEFE),
            ctrl: b8(0xFF),
        }
    }
}

// ---------------------------------------------------------------------------
// IEEE 802.3 Clause 49 66-bit Block-Lock Synchronizer
// ---------------------------------------------------------------------------

/// Input to [`BlockLock66`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct BlockLockIn {
    /// 2-bit sync header from the SerDes 64b/66b gearbox.
    pub sync: b2,
    /// `true` when the gearbox presents a valid 66-bit block this cycle.
    pub valid: bool,
}

/// Output from [`BlockLock66`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct BlockLockOut {
    /// `true` once `lock_threshold` consecutive valid sync headers have been seen.
    pub block_lock: bool,
    /// Pulses `true` for 1 cycle to request a 1-bit slip from the SerDes gearbox.
    pub bitslip: bool,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
#[doc(hidden)]
pub struct BlockLockRegs {
    pub locked: bool,
    pub sh_cnt: b8,
    pub sh_invalid_cnt: b8,
    pub bitslip: bool,
    pub cooldown: bool,
}

/// IEEE 802.3 Clause 49 66-bit block-lock synchronizer.
#[derive(Clone, Debug, Synchronous, SynchronousDQ)]
pub struct BlockLock66 {
    lock_threshold: constant::Constant<b8>,
    regs: dff::DFF<BlockLockRegs>,
}

impl Default for BlockLock66 {
    fn default() -> Self {
        // IEEE 802.3 Clause 49 specifies 64 consecutive valid sync headers
        Self::new(64)
    }
}

impl BlockLock66 {
    /// Create a [`BlockLock66`] with a custom consecutive valid-header threshold (`>= 1`).
    pub fn new(lock_threshold: u8) -> Self {
        assert!(lock_threshold >= 1, "lock_threshold must be at least 1");
        Self {
            lock_threshold: constant::Constant::new(b8(lock_threshold as u128)),
            regs: dff::DFF::new(BlockLockRegs::default()),
        }
    }
}

impl SynchronousIO for BlockLock66 {
    type I = BlockLockIn;
    type O = BlockLockOut;
    type Kernel = block_lock_kernel;
}

#[kernel]
#[doc(hidden)]
pub fn block_lock_kernel(
    cr: ClockReset,
    i: BlockLockIn,
    q: BlockLock66Q,
) -> (BlockLockOut, BlockLock66D) {
    let mut r = q.regs;
    r.bitslip = false;

    if i.valid {
        if q.regs.cooldown {
            r.cooldown = false;
        } else {
            let sh_valid = (i.sync == b2(0b01)) || (i.sync == b2(0b10));
            if !q.regs.locked {
                if sh_valid {
                    if q.regs.sh_cnt >= q.lock_threshold - 1 {
                        r.locked = true;
                        r.sh_cnt = b8(0);
                        r.sh_invalid_cnt = b8(0);
                    } else {
                        r.sh_cnt = q.regs.sh_cnt + 1;
                    }
                } else {
                    r.sh_cnt = b8(0);
                    r.bitslip = true;
                    r.cooldown = true;
                }
            } else {
                // Locked: check for 16 invalid headers within a 64-block window
                let next_invalid = if sh_valid {
                    q.regs.sh_invalid_cnt
                } else {
                    q.regs.sh_invalid_cnt + 1
                };
                if next_invalid >= b8(16) {
                    r.locked = false;
                    r.sh_cnt = b8(0);
                    r.sh_invalid_cnt = b8(0);
                    r.bitslip = true;
                    r.cooldown = true;
                } else if q.regs.sh_cnt >= b8(63) {
                    r.sh_cnt = b8(0);
                    r.sh_invalid_cnt = b8(0);
                } else {
                    r.sh_cnt = q.regs.sh_cnt + 1;
                    r.sh_invalid_cnt = next_invalid;
                }
            }
        }
    }

    if cr.reset.any() {
        r = BlockLockRegs::default();
    }

    let mut d = BlockLock66D::dont_care();
    d.regs = r;
    let o = BlockLockOut {
        block_lock: q.regs.locked,
        bitslip: q.regs.bitslip,
    };
    (o, d)
}
