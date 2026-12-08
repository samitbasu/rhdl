//! Inter-Integrated Circuit (I2C) controller
//!
//! A synchronous I2C controller supporting START, repeated START, STOP,
//! 8-bit Write with target ACK/NACK detection, 8-bit Read with controller
//! ACK/NACK generation, and target clock stretching.
//!
//! Uses an open-drain pin interface (`scl_oe`/`sda_oe` pull the line low when
//! `true` and release it to high-Z when `false`, with `scl_in`/`sda_in`
//! reading the actual bus levels).
//!
//! # Schematic symbol
#![doc = badascii_doc::badascii_formal!("
             +--+I2cController+--+              
 Opt<I2cCmd> |                   | bool         
+----------->| cmd        scl_oe +------------->
 bool        |                   | bool         
+----------->| scl_in     sda_oe +------------->
 bool        |                   | bool         
+----------->| sda_in      ready +------------->
             |                   | bool         
             |              done +------------->
             |                   | b8           
             |           rx_data +------------->
             |                   | bool         
             |      ack_received +------------->
             +-------------------+              
")]
use rhdl::prelude::*;

use crate::core::{constant, dff};

/// Command issued to [`I2cController`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub enum I2cCmd {
    /// Generate a START or repeated START condition.
    #[default]
    Start,
    /// Generate a STOP condition and release the bus.
    Stop,
    /// Transmit one byte (MSB-first) and sample the target's ACK/NACK bit.
    Write(b8),
    /// Receive one byte (MSB-first) and drive ACK (`ack = true`) or NACK (`ack = false`).
    Read {
        /// `true` to drive ACK (pull SDA low), `false` to drive NACK (release SDA).
        ack: bool,
    },
}

/// Input to [`I2cController`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct I {
    /// Command to execute; accepted when `ready` is `true`.
    pub cmd: Option<I2cCmd>,
    /// Sampled SCL bus level (`true` = high, `false` = low).
    pub scl_in: bool,
    /// Sampled SDA bus level (`true` = high, `false` = low).
    pub sda_in: bool,
}

/// Output from [`I2cController`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct O {
    /// Open-drain output enable for SCL (`true` pulls SCL low, `false` releases).
    pub scl_oe: bool,
    /// Open-drain output enable for SDA (`true` pulls SDA low, `false` releases).
    pub sda_oe: bool,
    /// `true` when idle and ready to accept a new command.
    pub ready: bool,
    /// Pulses `true` for one clock cycle when the current command completes.
    pub done: bool,
    /// Byte received by the most recent [`I2cCmd::Read`] command.
    pub rx_data: b8,
    /// `true` if the target ACKed (pulled SDA low) during the most recent [`I2cCmd::Write`].
    pub ack_received: bool,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
#[doc(hidden)]
pub enum I2cState {
    #[default]
    Idle,
    Start,
    Stop,
    Write,
    Read,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
#[doc(hidden)]
pub struct I2cRegs {
    pub state: I2cState,
    pub phase: b2,
    pub tick: b16,
    pub bit_idx: b4,
    pub shift: b8,
    pub send_ack: bool,
    pub scl_oe: bool,
    pub sda_oe: bool,
    pub done: bool,
    pub rx_data: b8,
    pub ack_received: bool,
}

/// Synchronous I2C controller with configurable quarter-bit clock divider.
#[derive(Clone, Debug, Synchronous, SynchronousDQ)]
#[rhdl(dq_no_prefix)]
pub struct I2cController {
    quarter_period: constant::Constant<b16>,
    regs: dff::DFF<I2cRegs>,
}

impl I2cController {
    /// Create a new [`I2cController`] where one SCL bit period is
    /// `4 * quarter_period` system clock cycles.
    ///
    /// Panics if `quarter_period == 0`.
    pub fn new(quarter_period: u16) -> Self {
        assert!(quarter_period >= 1, "quarter_period must be at least 1");
        Self {
            quarter_period: constant::Constant::new(b16(quarter_period as u128)),
            regs: dff::DFF::new(I2cRegs::default()),
        }
    }
}

impl SynchronousIO for I2cController {
    type I = I;
    type O = O;
    type Kernel = i2c_kernel;
}

#[kernel]
#[doc(hidden)]
pub fn i2c_kernel(cr: ClockReset, i: I, q: Q) -> (O, D) {
    let mut r = q.regs;
    r.done = false;
    let qp = q.quarter_period;

    match q.regs.state {
        I2cState::Idle => {
            if let Some(cmd) = i.cmd {
                r.phase = b2(0);
                r.tick = b16(0);
                r.bit_idx = b4(0);
                match cmd {
                    I2cCmd::Start => {
                        r.state = I2cState::Start;
                    }
                    I2cCmd::Stop => {
                        r.state = I2cState::Stop;
                    }
                    I2cCmd::Write(byte) => {
                        r.state = I2cState::Write;
                        r.shift = byte;
                    }
                    I2cCmd::Read { ack } => {
                        r.state = I2cState::Read;
                        r.shift = b8(0);
                        r.send_ack = ack;
                    }
                }
            }
        }
        I2cState::Start => {
            if q.regs.phase == b2(0) {
                // Release SDA first (safe while SCL is low, or already released when idle)
                r.sda_oe = false;
                if q.regs.tick >= qp - 1 {
                    r.tick = b16(0);
                    r.phase = b2(1);
                    r.scl_oe = false;
                } else {
                    r.tick = q.regs.tick + 1;
                }
            } else if q.regs.phase == b2(1) {
                // Release SCL and wait for clock stretching to finish
                r.scl_oe = false;
                if i.scl_in {
                    if q.regs.tick >= qp - 1 {
                        r.tick = b16(0);
                        r.phase = b2(2);
                        // Pull SDA low while SCL is high -> START condition
                        r.sda_oe = true;
                    } else {
                        r.tick = q.regs.tick + 1;
                    }
                }
            } else if q.regs.phase == b2(2) {
                r.sda_oe = true;
                if q.regs.tick >= qp - 1 {
                    r.tick = b16(0);
                    r.phase = b2(3);
                    r.scl_oe = true;
                } else {
                    r.tick = q.regs.tick + 1;
                }
            } else {
                // Hold SCL low for quarter period, then complete START
                r.scl_oe = true;
                if q.regs.tick >= qp - 1 {
                    r.tick = b16(0);
                    r.state = I2cState::Idle;
                    r.done = true;
                } else {
                    r.tick = q.regs.tick + 1;
                }
            }
        }
        I2cState::Stop => {
            if q.regs.phase == b2(0) {
                // Pull SDA low while SCL is low
                r.scl_oe = true;
                r.sda_oe = true;
                if q.regs.tick >= qp - 1 {
                    r.tick = b16(0);
                    r.phase = b2(1);
                    r.scl_oe = false;
                } else {
                    r.tick = q.regs.tick + 1;
                }
            } else if q.regs.phase == b2(1) {
                // Release SCL and wait for clock stretching to finish
                r.scl_oe = false;
                if i.scl_in {
                    if q.regs.tick >= qp - 1 {
                        r.tick = b16(0);
                        r.phase = b2(2);
                        // Release SDA while SCL is high -> STOP condition
                        r.sda_oe = false;
                    } else {
                        r.tick = q.regs.tick + 1;
                    }
                }
            } else {
                // Hold bus idle high for quarter period, then complete STOP
                r.scl_oe = false;
                r.sda_oe = false;
                if q.regs.tick >= qp - 1 {
                    r.tick = b16(0);
                    r.state = I2cState::Idle;
                    r.done = true;
                } else {
                    r.tick = q.regs.tick + 1;
                }
            }
        }
        I2cState::Write => {
            if q.regs.phase == b2(0) {
                r.scl_oe = true;
                if q.regs.bit_idx < b4(8) {
                    // Open-drain: pull SDA low to send 0, release to send 1
                    r.sda_oe = (q.regs.shift & b8(0x80)) == 0;
                } else {
                    // Release SDA for target ACK/NACK bit
                    r.sda_oe = false;
                }
                if q.regs.tick >= qp - 1 {
                    r.tick = b16(0);
                    r.phase = b2(1);
                    r.scl_oe = false;
                } else {
                    r.tick = q.regs.tick + 1;
                }
            } else if q.regs.phase == b2(1) {
                r.scl_oe = false;
                if i.scl_in {
                    if q.regs.tick >= qp - 1 {
                        r.tick = b16(0);
                        r.phase = b2(2);
                    } else {
                        r.tick = q.regs.tick + 1;
                    }
                }
            } else if q.regs.phase == b2(2) {
                r.scl_oe = false;
                if q.regs.tick >= qp - 1 {
                    if q.regs.bit_idx == b4(8) {
                        r.ack_received = !i.sda_in;
                    }
                    r.tick = b16(0);
                    r.phase = b2(3);
                    r.scl_oe = true;
                } else {
                    r.tick = q.regs.tick + 1;
                }
            } else {
                r.scl_oe = true;
                if q.regs.tick >= qp - 1 {
                    r.tick = b16(0);
                    if q.regs.bit_idx == b4(8) {
                        r.state = I2cState::Idle;
                        r.done = true;
                    } else {
                        r.shift = q.regs.shift << 1;
                        r.bit_idx = q.regs.bit_idx + 1;
                        r.phase = b2(0);
                    }
                } else {
                    r.tick = q.regs.tick + 1;
                }
            }
        }
        I2cState::Read => {
            if q.regs.phase == b2(0) {
                r.scl_oe = true;
                if q.regs.bit_idx < b4(8) {
                    r.sda_oe = false;
                } else {
                    r.sda_oe = q.regs.send_ack;
                }
                if q.regs.tick >= qp - 1 {
                    r.tick = b16(0);
                    r.phase = b2(1);
                    r.scl_oe = false;
                } else {
                    r.tick = q.regs.tick + 1;
                }
            } else if q.regs.phase == b2(1) {
                r.scl_oe = false;
                if i.scl_in {
                    if q.regs.tick >= qp - 1 {
                        r.tick = b16(0);
                        r.phase = b2(2);
                    } else {
                        r.tick = q.regs.tick + 1;
                    }
                }
            } else if q.regs.phase == b2(2) {
                r.scl_oe = false;
                if q.regs.tick >= qp - 1 {
                    if q.regs.bit_idx < b4(8) {
                        let bit = if i.sda_in { b8(1) } else { b8(0) };
                        r.shift = (q.regs.shift << 1) | bit;
                    }
                    r.tick = b16(0);
                    r.phase = b2(3);
                    r.scl_oe = true;
                } else {
                    r.tick = q.regs.tick + 1;
                }
            } else {
                r.scl_oe = true;
                if q.regs.tick >= qp - 1 {
                    r.tick = b16(0);
                    if q.regs.bit_idx == b4(8) {
                        r.rx_data = q.regs.shift;
                        r.sda_oe = false;
                        r.state = I2cState::Idle;
                        r.done = true;
                    } else {
                        r.bit_idx = q.regs.bit_idx + 1;
                        r.phase = b2(0);
                    }
                } else {
                    r.tick = q.regs.tick + 1;
                }
            }
        }
    }

    if cr.reset.any() {
        r = I2cRegs::default();
    }

    let mut d = D::dont_care();
    d.regs = r;
    let o = O {
        scl_oe: q.regs.scl_oe,
        sda_oe: q.regs.sda_oe,
        ready: q.regs.state == I2cState::Idle && !cr.reset.any(),
        done: q.regs.done,
        rx_data: q.regs.rx_data,
        ack_received: q.regs.ack_received,
    };
    (o, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Simple behavioral I2C target model for closed-loop bus simulation.
    struct MockI2cTarget {
        prev_scl: bool,
        prev_sda: bool,
        active: bool,
        bit_cnt: u8,
        rx_byte: u8,
        tx_byte: u8,
        is_read: bool,
        sda_oe: bool,
        scl_stretch_cycles: u8,
        received_bytes: Vec<u8>,
        seen_start: usize,
        seen_stop: usize,
        host_ack: Option<bool>,
    }

    impl MockI2cTarget {
        fn new(tx_byte: u8) -> Self {
            Self {
                prev_scl: true,
                prev_sda: true,
                active: false,
                bit_cnt: 0,
                rx_byte: 0,
                tx_byte,
                is_read: false,
                sda_oe: false,
                scl_stretch_cycles: 0,
                received_bytes: Vec::new(),
                seen_start: 0,
                seen_stop: 0,
                host_ack: None,
            }
        }

        fn step(&mut self, host_scl_oe: bool, host_sda_oe: bool) -> (bool, bool) {
            let target_scl_oe = self.scl_stretch_cycles > 0;
            if self.scl_stretch_cycles > 0 {
                self.scl_stretch_cycles -= 1;
            }
            let scl = !host_scl_oe && !target_scl_oe;
            let sda = !host_sda_oe && !self.sda_oe;

            // Detect START / STOP while SCL is high
            if scl && self.prev_scl {
                if self.prev_sda && !sda {
                    self.active = true;
                    self.bit_cnt = 0;
                    self.rx_byte = 0;
                    self.sda_oe = false;
                    self.seen_start += 1;
                } else if !self.prev_sda && sda {
                    self.active = false;
                    self.sda_oe = false;
                    self.seen_stop += 1;
                }
            }

            if self.active {
                // Sample on SCL rising edge
                if scl && !self.prev_scl {
                    if !self.is_read {
                        if self.bit_cnt < 8 {
                            self.rx_byte = (self.rx_byte << 1) | u8::from(sda);
                            self.bit_cnt += 1;
                        } else {
                            // ACK bit clocked
                            self.bit_cnt = 0;
                        }
                    } else if self.bit_cnt < 8 {
                        self.bit_cnt += 1;
                    } else {
                        // Host ACK/NACK sampled on 9th rising edge
                        self.host_ack = Some(!sda);
                        self.bit_cnt = 0;
                    }
                }
                // Update target SDA on SCL falling edge
                if !scl && self.prev_scl {
                    if !self.is_read {
                        if self.bit_cnt == 8 {
                            self.received_bytes.push(self.rx_byte);
                            // Switch to read mode if address byte had LSB == 1
                            if self.received_bytes.len() == 1 && (self.rx_byte & 1) == 1 {
                                // ACK address, then prepare to transmit on next byte
                                self.sda_oe = true;
                            } else {
                                self.sda_oe = true;
                            }
                        } else {
                            self.sda_oe = false;
                            if self.bit_cnt == 0
                                && self.received_bytes.len() == 1
                                && (self.received_bytes[0] & 1) == 1
                            {
                                self.is_read = true;
                                self.sda_oe = (self.tx_byte & 0x80) == 0;
                            }
                        }
                    } else if self.bit_cnt < 8 {
                        let bit = (self.tx_byte >> (7 - self.bit_cnt)) & 1;
                        self.sda_oe = bit == 0;
                    } else {
                        // Release SDA for host ACK/NACK
                        self.sda_oe = false;
                    }
                }
            }

            self.prev_scl = scl;
            self.prev_sda = sda;
            (scl, sda)
        }
    }

    fn run_transaction(
        uut: &I2cController,
        commands: &[I2cCmd],
        target: &mut MockI2cTarget,
        stretch_on_cycle: Option<usize>,
    ) -> (Vec<O>, Vec<I>) {
        let mut state = uut.init();
        let mut cmd_idx = 0usize;
        let mut scl_in = true;
        let mut sda_in = true;
        let mut outputs = Vec::new();
        let mut recorded_inputs = Vec::new();

        for cycle in 0..400 {
            if stretch_on_cycle == Some(cycle) {
                target.scl_stretch_cycles = 5;
            }
            let reset = cycle < 2;
            let cr_low = ClockReset {
                clock: clock(false),
                reset: rhdl::prelude::reset(reset),
            };
            let cr_high = ClockReset {
                clock: clock(true),
                reset: rhdl::prelude::reset(reset),
            };

            // Peek current output with no command to check ready
            let cur_out = uut.sim(
                cr_low,
                I {
                    cmd: None,
                    scl_in,
                    sda_in,
                },
                &mut state,
            );
            let next_cmd = if !reset && cur_out.ready && cmd_idx < commands.len() {
                let c = commands[cmd_idx];
                cmd_idx += 1;
                Some(c)
            } else {
                None
            };
            let inp = I {
                cmd: next_cmd,
                scl_in,
                sda_in,
            };
            recorded_inputs.push(inp);
            uut.sim(cr_low, inp, &mut state);
            let out = uut.sim(cr_high, inp, &mut state);
            outputs.push(out);

            let (new_scl, new_sda) = target.step(out.scl_oe, out.sda_oe);
            scl_in = new_scl;
            sda_in = new_sda;

            if cmd_idx == commands.len() && out.done {
                // Capture one more idle cycle
                let idle_in = I {
                    cmd: None,
                    scl_in,
                    sda_in,
                };
                recorded_inputs.push(idle_in);
                uut.sim(cr_low, idle_in, &mut state);
                outputs.push(uut.sim(cr_high, idle_in, &mut state));
                break;
            }
        }
        assert_eq!(cmd_idx, commands.len(), "not all commands completed");
        (outputs, recorded_inputs)
    }

    #[test]
    fn test_i2c_write_and_clock_stretch() -> miette::Result<()> {
        let uut = I2cController::new(2);
        let mut target = MockI2cTarget::new(0x00);
        let cmds = [
            I2cCmd::Start,
            I2cCmd::Write(b8(0xA0)), // 7-bit addr 0x50 + Write (0)
            I2cCmd::Write(b8(0x5C)), // Data byte
            I2cCmd::Stop,
        ];
        let (outputs, _) = run_transaction(&uut, &cmds, &mut target, Some(25));
        assert_eq!(target.seen_start, 1);
        assert_eq!(target.seen_stop, 1);
        assert_eq!(target.received_bytes, vec![0xA0, 0x5C]);
        let done_events: Vec<&O> = outputs.iter().filter(|o| o.done).collect();
        assert_eq!(done_events.len(), 4);
        assert!(done_events[1].ack_received);
        assert!(done_events[2].ack_received);
        Ok(())
    }

    #[test]
    fn test_i2c_read_and_verilog() -> miette::Result<()> {
        let uut = I2cController::new(2);
        let mut target = MockI2cTarget::new(0xD3);
        let cmds = [
            I2cCmd::Start,
            I2cCmd::Write(b8(0xA1)), // 7-bit addr 0x50 + Read (1)
            I2cCmd::Read { ack: false },
            I2cCmd::Stop,
        ];
        let (outputs, recorded_inputs) = run_transaction(&uut, &cmds, &mut target, None);
        assert_eq!(target.seen_start, 1);
        assert_eq!(target.seen_stop, 1);
        assert_eq!(target.received_bytes, vec![0xA1]);
        assert_eq!(target.host_ack, Some(false));
        let done_events: Vec<&O> = outputs.iter().filter(|o| o.done).collect();
        assert_eq!(done_events.len(), 4);
        assert!(done_events[1].ack_received);
        assert_eq!(done_events[2].rx_data, b8(0xD3));

        // Verify RTL and NTL Verilog via iverilog using the exact recorded stimulus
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
