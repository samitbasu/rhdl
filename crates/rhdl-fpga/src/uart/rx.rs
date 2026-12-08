//! UART 8N1 Receiver
//!
//! Deserializes 8N1 serial frames (1 start bit, 8 data bits LSB-first, 1 stop bit)
//! using a 2-flip-flop input synchronizer and mid-bit sampling.
//!
//! # Schematic symbol
#![doc = badascii_doc::badascii_formal!("
       +--+UartRx+-------+         
 bool  |                 | Opt<b8> 
+----->| rx         data +-------->
       |                 | bool    
       |   framing_error +-------->
       |                 | bool    
       |            busy +-------->
       +-----------------+         
")]
use rhdl::prelude::*;

use crate::core::{constant, dff};

/// Input to [`UartRx`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct I {
    /// Serial RX line (idles high).
    pub rx: bool,
}

/// Output from [`UartRx`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct O {
    /// Pulses `Some(byte)` for one clock cycle when a valid frame is received.
    pub data: Option<b8>,
    /// Pulses `true` for one clock cycle if the stop bit was sampled low.
    pub framing_error: bool,
    /// `true` while actively receiving a frame.
    pub busy: bool,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
#[doc(hidden)]
pub enum RxState {
    #[default]
    Idle,
    Start,
    Data,
    Stop,
}

/// Synchronous 8N1 UART receiver.
#[derive(Clone, Debug, Synchronous, SynchronousDQ)]
#[rhdl(dq_no_prefix)]
pub struct UartRx {
    clocks_per_bit: constant::Constant<b16>,
    half_bit: constant::Constant<b16>,
    rx_sync1: dff::DFF<bool>,
    rx_sync2: dff::DFF<bool>,
    state: dff::DFF<RxState>,
    baud_cnt: dff::DFF<b16>,
    bit_idx: dff::DFF<b3>,
    shift_reg: dff::DFF<b8>,
    out_data: dff::DFF<Option<b8>>,
    framing_err: dff::DFF<bool>,
}

impl UartRx {
    /// Create a new [`UartRx`] with the given clock divider (`clock_hz / baud_rate`).
    ///
    /// Panics if `clocks_per_bit < 4`.
    pub fn new(clocks_per_bit: u16) -> Self {
        assert!(clocks_per_bit >= 4, "clocks_per_bit must be at least 4");
        Self {
            clocks_per_bit: constant::Constant::new(bits(clocks_per_bit as u128)),
            half_bit: constant::Constant::new(bits((clocks_per_bit / 2) as u128)),
            rx_sync1: dff::DFF::new(true),
            rx_sync2: dff::DFF::new(true),
            state: dff::DFF::new(RxState::Idle),
            baud_cnt: dff::DFF::new(bits(0)),
            bit_idx: dff::DFF::new(bits(0)),
            shift_reg: dff::DFF::new(bits(0)),
            out_data: dff::DFF::new(None),
            framing_err: dff::DFF::new(false),
        }
    }
}

impl SynchronousIO for UartRx {
    type I = I;
    type O = O;
    type Kernel = uart_rx_kernel;
}

#[kernel]
#[doc(hidden)]
pub fn uart_rx_kernel(cr: ClockReset, i: I, q: Q) -> (O, D) {
    let mut d = D::dont_care();
    d.rx_sync1 = i.rx;
    d.rx_sync2 = q.rx_sync1;
    d.state = q.state;
    d.baud_cnt = q.baud_cnt;
    d.bit_idx = q.bit_idx;
    d.shift_reg = q.shift_reg;
    d.out_data = None;
    d.framing_err = false;

    match q.state {
        RxState::Idle => {
            if !q.rx_sync2 {
                d.state = RxState::Start;
                d.baud_cnt = bits(0);
            }
        }
        RxState::Start => {
            if q.baud_cnt >= q.half_bit - 1 {
                d.baud_cnt = bits(0);
                if !q.rx_sync2 {
                    d.state = RxState::Data;
                    d.bit_idx = bits(0);
                    d.shift_reg = bits(0);
                } else {
                    d.state = RxState::Idle;
                }
            } else {
                d.baud_cnt = q.baud_cnt + 1;
            }
        }
        RxState::Data => {
            if q.baud_cnt >= q.clocks_per_bit - 1 {
                d.baud_cnt = bits(0);
                let msb_in = if q.rx_sync2 {
                    bits::<8>(0x80)
                } else {
                    bits::<8>(0)
                };
                d.shift_reg = (q.shift_reg >> 1) | msb_in;
                if q.bit_idx == bits(7) {
                    d.state = RxState::Stop;
                } else {
                    d.bit_idx = q.bit_idx + 1;
                }
            } else {
                d.baud_cnt = q.baud_cnt + 1;
            }
        }
        RxState::Stop => {
            if q.baud_cnt >= q.clocks_per_bit - 1 {
                d.baud_cnt = bits(0);
                d.state = RxState::Idle;
                if q.rx_sync2 {
                    d.out_data = Some(q.shift_reg);
                } else {
                    d.framing_err = true;
                }
            } else {
                d.baud_cnt = q.baud_cnt + 1;
            }
        }
    }

    if cr.reset.any() {
        d.rx_sync1 = true;
        d.rx_sync2 = true;
        d.state = RxState::Idle;
        d.baud_cnt = bits(0);
        d.bit_idx = bits(0);
        d.shift_reg = bits(0);
        d.out_data = None;
        d.framing_err = false;
    }

    let o = O {
        data: q.out_data,
        framing_error: q.framing_err,
        busy: q.state != RxState::Idle,
    };
    (o, d)
}
