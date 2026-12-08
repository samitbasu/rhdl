//! IEEE 802.3 Clause 49 10GBASE-R 58-bit Self-Synchronizing Scrambler & Descrambler
//!
//! Implements the $G(x) = 1 + x^{39} + x^{58}$ scrambler and descrambler at
//! 64 bits per clock cycle (10.0 Gbps payload throughput at 156.25 MHz).
//!
//! Because the descrambler is self-synchronizing, it automatically locks to
//! the transmitter's scrambler state after 58 bits (within a single 64-bit
//! clock cycle) with no out-of-band synchronization required.
use rhdl::prelude::*;

use crate::core::dff;

/// Combinational 64-bit step of the IEEE 802.3 Clause 49 scrambler ($1 + x^{39} + x^{58}$).
///
/// Returns `(scrambled_64b, next_state_58b)`.
#[kernel]
pub fn scramble_64(data: b64, state_in: Bits<58>) -> (b64, Bits<58>) {
    let mut state = state_in;
    let mut d = data;
    let mut out = b64(0);
    let tap38 = bits::<58>(0x0040_0000_0000);
    let tap57 = bits::<58>(0x0200_0000_0000_0000);
    let msb64 = b64(0x8000_0000_0000_0000);

    for _i in 0..64 {
        let in_bit = (d & b64(1)) != 0;
        let b38 = (state & tap38) != 0;
        let b57 = (state & tap57) != 0;
        let out_bit = in_bit ^ b38 ^ b57;
        let s_bit = if out_bit {
            bits::<58>(1)
        } else {
            bits::<58>(0)
        };
        state = (state << 1) | s_bit;
        let o_msb = if out_bit { msb64 } else { b64(0) };
        out = (out >> 1) | o_msb;
        d = d >> 1;
    }
    (out, state)
}

/// Combinational 64-bit step of the IEEE 802.3 Clause 49 descrambler ($1 + x^{39} + x^{58}$).
///
/// Returns `(descrambled_64b, next_state_58b)`.
#[kernel]
pub fn descramble_64(scrambled: b64, state_in: Bits<58>) -> (b64, Bits<58>) {
    let mut state = state_in;
    let mut s = scrambled;
    let mut out = b64(0);
    let tap38 = bits::<58>(0x0040_0000_0000);
    let tap57 = bits::<58>(0x0200_0000_0000_0000);
    let msb64 = b64(0x8000_0000_0000_0000);

    for _i in 0..64 {
        let in_bit = (s & b64(1)) != 0;
        let b38 = (state & tap38) != 0;
        let b57 = (state & tap57) != 0;
        let out_bit = in_bit ^ b38 ^ b57;
        let s_bit = if in_bit { bits::<58>(1) } else { bits::<58>(0) };
        state = (state << 1) | s_bit;
        let o_msb = if out_bit { msb64 } else { b64(0) };
        out = (out >> 1) | o_msb;
        s = s >> 1;
    }
    (out, state)
}

/// Input to [`Scrambler10G`] and [`Descrambler10G`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct I {
    /// 64-bit data payload.
    pub data: b64,
    /// When `true`, advances the 58-bit LFSR state with `data`.
    pub enable: bool,
}

/// Synchronous 64-bit/cycle 10GBASE-R scrambler.
#[derive(Clone, Debug, Synchronous, SynchronousDQ)]
pub struct Scrambler10G {
    state: dff::DFF<Bits<58>>,
}

impl Default for Scrambler10G {
    fn default() -> Self {
        // Non-zero seed (all 1s per IEEE 802.3 Clause 49)
        Self {
            state: dff::DFF::new(bits::<58>((1u128 << 58) - 1)),
        }
    }
}

impl SynchronousIO for Scrambler10G {
    type I = I;
    type O = b64;
    type Kernel = scrambler_kernel;
}

#[kernel]
#[doc(hidden)]
pub fn scrambler_kernel(cr: ClockReset, i: I, q: Scrambler10GQ) -> (b64, Scrambler10GD) {
    let (out, next_state) = scramble_64(i.data, q.state);
    let mut d = Scrambler10GD::dont_care();
    if cr.reset.any() {
        d.state = bits::<58>(0x03FF_FFFF_FFFF_FFFF);
    } else if i.enable {
        d.state = next_state;
    } else {
        d.state = q.state;
    }
    (out, d)
}

/// Synchronous 64-bit/cycle 10GBASE-R self-synchronizing descrambler.
#[derive(Clone, Debug, Synchronous, SynchronousDQ)]
pub struct Descrambler10G {
    state: dff::DFF<Bits<58>>,
}

impl Default for Descrambler10G {
    fn default() -> Self {
        Self {
            state: dff::DFF::new(bits::<58>(0)),
        }
    }
}

impl SynchronousIO for Descrambler10G {
    type I = I;
    type O = b64;
    type Kernel = descrambler_kernel;
}

#[kernel]
#[doc(hidden)]
pub fn descrambler_kernel(cr: ClockReset, i: I, q: Descrambler10GQ) -> (b64, Descrambler10GD) {
    let (out, next_state) = descramble_64(i.data, q.state);
    let mut d = Descrambler10GD::dont_care();
    if cr.reset.any() {
        d.state = bits::<58>(0);
    } else if i.enable {
        d.state = next_state;
    } else {
        d.state = q.state;
    }
    (out, d)
}
