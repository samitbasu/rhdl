//! UART 8N1 Transmitter
//!
//! Serializes bytes (`b8`) as 1 start bit (low), 8 data bits (LSB first),
//! and 1 stop bit (high) at a configurable `clocks_per_bit` divider.
//!
//! # Schematic symbol
#![doc = badascii_doc::badascii_formal!("
         +--+UartTx+-----+      
 Opt<b8> |               | bool 
+------->| data       tx +----->
         |               | bool 
         |         ready +----->
         +---------------+      
")]
use rhdl::prelude::*;

use crate::core::{constant, dff};

/// Input to [`UartTx`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct I {
    /// Byte to transmit; accepted when `ready` is `true`.
    pub data: Option<b8>,
}

/// Output from [`UartTx`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct O {
    /// Serial TX line (idles high).
    pub tx: bool,
    /// `true` when idle and ready to accept a new byte.
    pub ready: bool,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
#[doc(hidden)]
pub enum TxState {
    #[default]
    Idle,
    Start,
    Data,
    Stop,
}

/// Synchronous 8N1 UART transmitter.
#[derive(Clone, Debug, Synchronous, SynchronousDQ)]
#[rhdl(dq_no_prefix)]
pub struct UartTx {
    clocks_per_bit: constant::Constant<b16>,
    state: dff::DFF<TxState>,
    baud_cnt: dff::DFF<b16>,
    bit_idx: dff::DFF<b3>,
    shift_reg: dff::DFF<b8>,
    tx_reg: dff::DFF<bool>,
}

impl UartTx {
    /// Create a new [`UartTx`] with the given clock divider (`clock_hz / baud_rate`).
    ///
    /// Panics if `clocks_per_bit < 2`.
    pub fn new(clocks_per_bit: u16) -> Self {
        assert!(clocks_per_bit >= 2, "clocks_per_bit must be at least 2");
        Self {
            clocks_per_bit: constant::Constant::new(bits(clocks_per_bit as u128)),
            state: dff::DFF::new(TxState::Idle),
            baud_cnt: dff::DFF::new(bits(0)),
            bit_idx: dff::DFF::new(bits(0)),
            shift_reg: dff::DFF::new(bits(0)),
            tx_reg: dff::DFF::new(true),
        }
    }
}

impl SynchronousIO for UartTx {
    type I = I;
    type O = O;
    type Kernel = uart_tx_kernel;
}

#[kernel]
#[doc(hidden)]
pub fn uart_tx_kernel(cr: ClockReset, i: I, q: Q) -> (O, D) {
    let mut d = D::dont_care();
    d.state = q.state;
    d.baud_cnt = q.baud_cnt;
    d.bit_idx = q.bit_idx;
    d.shift_reg = q.shift_reg;
    d.tx_reg = q.tx_reg;

    match q.state {
        TxState::Idle => {
            d.tx_reg = true;
            if let Some(byte) = i.data {
                d.state = TxState::Start;
                d.shift_reg = byte;
                d.baud_cnt = bits(0);
                d.bit_idx = bits(0);
                d.tx_reg = false;
            }
        }
        TxState::Start => {
            d.tx_reg = false;
            if q.baud_cnt >= q.clocks_per_bit - 1 {
                d.baud_cnt = bits(0);
                d.state = TxState::Data;
                d.tx_reg = (q.shift_reg & bits(1)) != 0;
            } else {
                d.baud_cnt = q.baud_cnt + 1;
            }
        }
        TxState::Data => {
            if q.baud_cnt >= q.clocks_per_bit - 1 {
                d.baud_cnt = bits(0);
                if q.bit_idx == bits(7) {
                    d.state = TxState::Stop;
                    d.tx_reg = true;
                } else {
                    d.bit_idx = q.bit_idx + 1;
                    let next_shift = q.shift_reg >> 1;
                    d.shift_reg = next_shift;
                    d.tx_reg = (next_shift & bits(1)) != 0;
                }
            } else {
                d.baud_cnt = q.baud_cnt + 1;
            }
        }
        TxState::Stop => {
            d.tx_reg = true;
            if q.baud_cnt >= q.clocks_per_bit - 1 {
                d.baud_cnt = bits(0);
                d.state = TxState::Idle;
            } else {
                d.baud_cnt = q.baud_cnt + 1;
            }
        }
    }

    if cr.reset.any() {
        d.state = TxState::Idle;
        d.baud_cnt = bits(0);
        d.bit_idx = bits(0);
        d.shift_reg = bits(0);
        d.tx_reg = true;
    }

    let o = O {
        tx: q.tx_reg,
        ready: q.state == TxState::Idle && !cr.reset.any(),
    };
    (o, d)
}
