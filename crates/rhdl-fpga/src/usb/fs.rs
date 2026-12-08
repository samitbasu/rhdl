//! USB 1.1 Full-Speed (12 Mbps) PHY and Packet SIE
//!
//! Pure-gateware USB 1.1 Full-Speed transceiver designed for a 48 MHz clock
//! (4× oversampling of the 12 Mbps bit rate):
//!
//! - [`UsbFsTx`] — prepends the 8-bit `SYNC` pattern, performs LSB-first
//!   serialization, USB bit-stuffing (inserts `0` after 6 consecutive `1`s),
//!   NRZI encoding, and appends `EOP` (`SE0`×2 + `J`).
//! - [`UsbFsRx`] — 2-FF input synchronizer, 4× digital phase recovery (DPLL),
//!   `SYNC` detector, NRZI decoder, bit-unstuffer with stuff-error detection,
//!   and `EOP` framing.
//! - [`usb_crc5`] and [`usb_crc16_byte`] — synthesizable `#[kernel]` functions
//!   for USB token CRC-5 and data packet CRC-16.
//!
//! # Schematic symbol (`UsbFsTx` / `UsbFsRx`)
#![doc = badascii_doc::badascii_formal!("
         +--+UsbFsTx+----+      
 Opt<b8> |               | bool 
+------->| tx_data dp_out+----->
         |               | bool 
         |         dm_out+----->
         |               | bool 
         |             oe+----->
         |               | bool 
         |       tx_ready+----->
         |               | bool 
         |           busy+----->
         +---------------+      
")]
use rhdl::prelude::*;

use crate::core::dff;

/// Compute the 5-bit USB token CRC-5 over an 11-bit `{endp[3:0], addr[6:0]}` value.
///
/// Uses reflected polynomial `0x14` (normal `0x05`), init `0x1F`, final XOR `0x1F`.
#[kernel]
pub fn usb_crc5(data: b11) -> b5 {
    let mut crc = b5(0x1F);
    let mut d = data;
    for _i in 0..11 {
        let bit = (d & b11(1)) != 0;
        let lsb = (crc & b5(1)) != 0;
        let shifted = crc >> 1;
        crc = if lsb ^ bit {
            shifted ^ b5(0x14)
        } else {
            shifted
        };
        d = d >> 1;
    }
    crc ^ b5(0x1F)
}

/// Fold one byte (`b8`, LSB-first) into a running USB CRC-16 accumulator.
///
/// Initialize accumulator to `b16(0xFFFF)`; invert (`^ b16(0xFFFF)`) to obtain
/// the transmitted 16-bit CRC (low byte first on the wire).
#[kernel]
pub fn usb_crc16_byte(crc_in: b16, byte: b8) -> b16 {
    let mut crc = crc_in;
    let mut b = byte;
    for _i in 0..8 {
        let bit = (b & b8(1)) != 0;
        let lsb = (crc & b16(1)) != 0;
        let shifted = crc >> 1;
        crc = if lsb ^ bit {
            shifted ^ b16(0xA001)
        } else {
            shifted
        };
        b = b >> 1;
    }
    crc
}

// ---------------------------------------------------------------------------
// USB 1.1 Full-Speed Transmitter (48 MHz = 4x 12 Mbps)
// ---------------------------------------------------------------------------

/// Input to [`UsbFsTx`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct TxIn {
    /// Next packet byte to transmit (PID, payload, CRC). Supplying `None`
    /// after the last byte terminates the packet with EOP.
    pub tx_data: Option<b8>,
}

/// Output from [`UsbFsTx`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct TxOut {
    /// `D+` output level.
    pub dp_out: bool,
    /// `D-` output level.
    pub dm_out: bool,
    /// Output enable for `D+`/`D-` drivers (`true` while transmitting).
    pub oe: bool,
    /// `true` on the cycle `tx_data` is consumed into the transmitter.
    pub tx_ready: bool,
    /// `true` while a packet (SYNC + data + EOP) is in flight.
    pub busy: bool,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
#[doc(hidden)]
pub enum FsTxState {
    #[default]
    Idle,
    Sync,
    Data,
    Eop0,
    Eop1,
    EopJ,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy)]
#[doc(hidden)]
pub struct FsTxRegs {
    pub state: FsTxState,
    pub phase: b2,
    pub shift: b8,
    pub bit_idx: b4,
    pub ones_cnt: b3,
    pub nrzi_j: bool,
    pub dp_out: bool,
    pub dm_out: bool,
    pub oe: bool,
    pub next_byte: b8,
    pub has_next: bool,
}

impl Default for FsTxRegs {
    fn default() -> Self {
        Self {
            state: FsTxState::Idle,
            phase: b2(0),
            shift: b8(0),
            bit_idx: b4(0),
            ones_cnt: b3(0),
            nrzi_j: true,
            dp_out: true,
            dm_out: false,
            oe: false,
            next_byte: b8(0),
            has_next: false,
        }
    }
}

/// Synchronous USB 1.1 Full-Speed transmitter (48 MHz clock).
#[derive(Clone, Debug, Synchronous, SynchronousDQ)]
pub struct UsbFsTx {
    regs: dff::DFF<FsTxRegs>,
}

impl Default for UsbFsTx {
    fn default() -> Self {
        Self {
            regs: dff::DFF::new(FsTxRegs::default()),
        }
    }
}

impl SynchronousIO for UsbFsTx {
    type I = TxIn;
    type O = TxOut;
    type Kernel = usb_fs_tx_kernel;
}

#[kernel]
#[doc(hidden)]
pub fn usb_fs_tx_kernel(cr: ClockReset, i: TxIn, q: UsbFsTxQ) -> (TxOut, UsbFsTxD) {
    let mut r = q.regs;
    let mut tx_ready = false;

    match q.regs.state {
        FsTxState::Idle => {
            r.oe = false;
            r.dp_out = true;
            r.dm_out = false;
            r.nrzi_j = true;
            r.ones_cnt = b3(0);
            r.has_next = false;
            if let Some(first_byte) = i.tx_data {
                tx_ready = true;
                r.next_byte = first_byte;
                r.has_next = true;
                // First bit of SYNC (0x80 LSB-first) is 0 -> toggles J to K
                r.nrzi_j = false;
                r.dp_out = false;
                r.dm_out = true;
                r.oe = true;
                r.shift = b8(0x40); // remaining 7 bits of 0x80
                r.bit_idx = b4(1);
                r.phase = b2(0);
                r.state = FsTxState::Sync;
            }
        }
        FsTxState::Sync => {
            if q.regs.phase == b2(3) {
                r.phase = b2(0);
                if q.regs.bit_idx < b4(8) {
                    let bit = (q.regs.shift & b8(1)) != 0;
                    let next_j = if bit { q.regs.nrzi_j } else { !q.regs.nrzi_j };
                    r.nrzi_j = next_j;
                    r.dp_out = next_j;
                    r.dm_out = !next_j;
                    r.ones_cnt = if bit { q.regs.ones_cnt + 1 } else { b3(0) };
                    r.shift = q.regs.shift >> 1;
                    r.bit_idx = q.regs.bit_idx + 1;
                } else {
                    // Finished SYNC; transmit bit 0 of buffered first_byte
                    let byte = q.regs.next_byte;
                    let bit = (byte & b8(1)) != 0;
                    let next_j = if bit { q.regs.nrzi_j } else { !q.regs.nrzi_j };
                    r.nrzi_j = next_j;
                    r.dp_out = next_j;
                    r.dm_out = !next_j;
                    r.ones_cnt = if bit { q.regs.ones_cnt + 1 } else { b3(0) };
                    r.shift = byte >> 1;
                    r.bit_idx = b4(1);
                    r.has_next = false;
                    r.state = FsTxState::Data;
                }
            } else {
                r.phase = q.regs.phase + 1;
            }
        }
        FsTxState::Data => {
            // Prefetch next byte whenever buffer is empty
            let mut buffered = q.regs.has_next;
            let mut buf_byte = q.regs.next_byte;
            if !buffered {
                if let Some(byte) = i.tx_data {
                    tx_ready = true;
                    buffered = true;
                    buf_byte = byte;
                    r.has_next = true;
                    r.next_byte = byte;
                }
            }

            if q.regs.phase == b2(3) {
                r.phase = b2(0);
                if q.regs.ones_cnt == b3(6) {
                    // Insert stuffed 0 bit (toggle NRZI, reset ones_cnt)
                    let next_j = !q.regs.nrzi_j;
                    r.nrzi_j = next_j;
                    r.dp_out = next_j;
                    r.dm_out = !next_j;
                    r.ones_cnt = b3(0);
                } else if q.regs.bit_idx < b4(8) {
                    let bit = (q.regs.shift & b8(1)) != 0;
                    let next_j = if bit { q.regs.nrzi_j } else { !q.regs.nrzi_j };
                    r.nrzi_j = next_j;
                    r.dp_out = next_j;
                    r.dm_out = !next_j;
                    r.ones_cnt = if bit { q.regs.ones_cnt + 1 } else { b3(0) };
                    r.shift = q.regs.shift >> 1;
                    r.bit_idx = q.regs.bit_idx + 1;
                } else if buffered {
                    let bit = (buf_byte & b8(1)) != 0;
                    let next_j = if bit { q.regs.nrzi_j } else { !q.regs.nrzi_j };
                    r.nrzi_j = next_j;
                    r.dp_out = next_j;
                    r.dm_out = !next_j;
                    r.ones_cnt = if bit { q.regs.ones_cnt + 1 } else { b3(0) };
                    r.shift = buf_byte >> 1;
                    r.bit_idx = b4(1);
                    r.has_next = false;
                } else {
                    // End of packet: drive SE0 for 2 bit-times
                    r.dp_out = false;
                    r.dm_out = false;
                    r.state = FsTxState::Eop0;
                }
            } else {
                r.phase = q.regs.phase + 1;
            }
        }
        FsTxState::Eop0 => {
            if q.regs.phase == b2(3) {
                r.phase = b2(0);
                r.dp_out = false;
                r.dm_out = false;
                r.state = FsTxState::Eop1;
            } else {
                r.phase = q.regs.phase + 1;
            }
        }
        FsTxState::Eop1 => {
            if q.regs.phase == b2(3) {
                r.phase = b2(0);
                // Return to J for 1 bit-time before tri-stating
                r.dp_out = true;
                r.dm_out = false;
                r.state = FsTxState::EopJ;
            } else {
                r.phase = q.regs.phase + 1;
            }
        }
        FsTxState::EopJ => {
            if q.regs.phase == b2(3) {
                r.phase = b2(0);
                r.oe = false;
                r.dp_out = true;
                r.dm_out = false;
                r.nrzi_j = true;
                r.state = FsTxState::Idle;
            } else {
                r.phase = q.regs.phase + 1;
            }
        }
    }

    if cr.reset.any() {
        r = FsTxRegs::default();
        tx_ready = false;
    }

    let mut d = UsbFsTxD::dont_care();
    d.regs = r;
    let o = TxOut {
        dp_out: q.regs.dp_out,
        dm_out: q.regs.dm_out,
        oe: q.regs.oe,
        tx_ready,
        busy: q.regs.state != FsTxState::Idle,
    };
    (o, d)
}

// ---------------------------------------------------------------------------
// USB 1.1 Full-Speed Receiver (48 MHz = 4x 12 Mbps)
// ---------------------------------------------------------------------------

/// Input to [`UsbFsRx`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct RxIn {
    /// `D+` input level.
    pub dp_in: bool,
    /// `D-` input level.
    pub dm_in: bool,
}

/// Output from [`UsbFsRx`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct RxOut {
    /// Pulses `Some(byte)` for one clock cycle for each decoded packet byte.
    pub rx_data: Option<b8>,
    /// `true` while actively receiving packet data (after SYNC, before EOP).
    pub rx_active: bool,
    /// Pulses `true` for one clock cycle when EOP (`SE0`) terminates a packet.
    pub eop: bool,
    /// Pulses `true` if a bit-stuffing violation is detected.
    pub bit_stuff_err: bool,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
#[doc(hidden)]
pub enum FsRxState {
    #[default]
    Idle,
    Sync,
    Data,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy)]
#[doc(hidden)]
pub struct FsRxRegs {
    pub dp_s1: bool,
    pub dp_s2: bool,
    pub dm_s1: bool,
    pub dm_s2: bool,
    pub prev_dp: bool,
    pub prev_dm: bool,
    pub phase: b2,
    pub state: FsRxState,
    pub sync_cnt: b4,
    pub last_nrzi_j: bool,
    pub ones_cnt: b3,
    pub bit_idx: b3,
    pub shift: b8,
    pub rx_data: Option<b8>,
    pub eop: bool,
    pub bit_stuff_err: bool,
}

impl Default for FsRxRegs {
    fn default() -> Self {
        Self {
            dp_s1: true,
            dp_s2: true,
            dm_s1: false,
            dm_s2: false,
            prev_dp: true,
            prev_dm: false,
            phase: b2(0),
            state: FsRxState::Idle,
            sync_cnt: b4(0),
            last_nrzi_j: true,
            ones_cnt: b3(0),
            bit_idx: b3(0),
            shift: b8(0),
            rx_data: None,
            eop: false,
            bit_stuff_err: false,
        }
    }
}

/// Synchronous USB 1.1 Full-Speed receiver (48 MHz clock).
#[derive(Clone, Debug, Synchronous, SynchronousDQ)]
pub struct UsbFsRx {
    regs: dff::DFF<FsRxRegs>,
}

impl Default for UsbFsRx {
    fn default() -> Self {
        Self {
            regs: dff::DFF::new(FsRxRegs::default()),
        }
    }
}

impl SynchronousIO for UsbFsRx {
    type I = RxIn;
    type O = RxOut;
    type Kernel = usb_fs_rx_kernel;
}

#[kernel]
#[doc(hidden)]
pub fn usb_fs_rx_kernel(cr: ClockReset, i: RxIn, q: UsbFsRxQ) -> (RxOut, UsbFsRxD) {
    let mut r = q.regs;
    r.rx_data = None;
    r.eop = false;
    r.bit_stuff_err = false;

    // 2-FF input synchronizer
    r.dp_s1 = i.dp_in;
    r.dp_s2 = q.regs.dp_s1;
    r.dm_s1 = i.dm_in;
    r.dm_s2 = q.regs.dm_s1;

    let dp = q.regs.dp_s2;
    let dm = q.regs.dm_s2;
    r.prev_dp = dp;
    r.prev_dm = dm;

    let edge = (dp != q.regs.prev_dp) || (dm != q.regs.prev_dm);
    if edge {
        r.phase = b2(0);
    } else {
        r.phase = q.regs.phase + 1;
    }

    let sample = !edge && (q.regs.phase == b2(1));
    if sample {
        let se0 = !dp && !dm;
        let is_j = dp && !dm;
        let is_k = !dp && dm;

        match q.regs.state {
            FsRxState::Idle => {
                if is_k {
                    r.state = FsRxState::Sync;
                    r.sync_cnt = b4(1);
                    r.last_nrzi_j = false;
                }
            }
            FsRxState::Sync => {
                if se0 || (dp && dm) {
                    r.state = FsRxState::Idle;
                } else {
                    let bit = is_j == q.regs.last_nrzi_j;
                    r.last_nrzi_j = is_j;
                    if !bit {
                        r.sync_cnt = q.regs.sync_cnt + 1;
                    } else if q.regs.sync_cnt >= b4(3) {
                        r.state = FsRxState::Data;
                        r.bit_idx = b3(0);
                        r.shift = b8(0);
                        r.ones_cnt = b3(1);
                    } else {
                        r.state = FsRxState::Idle;
                    }
                }
            }
            FsRxState::Data => {
                if se0 {
                    r.state = FsRxState::Idle;
                    r.eop = true;
                } else if dp && dm {
                    r.state = FsRxState::Idle;
                } else {
                    let bit = is_j == q.regs.last_nrzi_j;
                    r.last_nrzi_j = is_j;
                    if q.regs.ones_cnt == b3(6) {
                        if bit {
                            r.bit_stuff_err = true;
                            r.state = FsRxState::Idle;
                        } else {
                            // Discard stuffed 0 bit
                            r.ones_cnt = b3(0);
                        }
                    } else {
                        r.ones_cnt = if bit { q.regs.ones_cnt + 1 } else { b3(0) };
                        let msb_in = if bit { b8(0x80) } else { b8(0) };
                        let next_shift = (q.regs.shift >> 1) | msb_in;
                        if q.regs.bit_idx == b3(7) {
                            r.rx_data = Some(next_shift);
                            r.bit_idx = b3(0);
                            r.shift = b8(0);
                        } else {
                            r.shift = next_shift;
                            r.bit_idx = q.regs.bit_idx + 1;
                        }
                    }
                }
            }
        }
    }

    if cr.reset.any() {
        r = FsRxRegs::default();
    }

    let mut d = UsbFsRxD::dont_care();
    d.regs = r;
    let o = RxOut {
        rx_data: q.regs.rx_data,
        rx_active: q.regs.state == FsRxState::Data,
        eop: q.regs.eop,
        bit_stuff_err: q.regs.bit_stuff_err,
    };
    (o, d)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    #[test]
    fn test_usb_crc5_and_crc16() {
        // USB 1.1 spec token CRC-5 (LSB-first wire order):
        // 0x000 -> 0x02; 0x53A (addr=0x3A, endp=0x0A) -> 0x07 (bit-reversed 0x1C)
        assert_eq!(usb_crc5(b11(0x000)), b5(0x02));
        assert_eq!(usb_crc5(b11(0x53A)), b5(0x07));

        // Verify USB 1.1 CRC-5 constant residue (0x06 in reflected form) over data + crc5
        for token in [0x000u128, 0x53A, 0x123, 0x7FF] {
            let crc5 = usb_crc5(b11(token)).raw();
            let mut rem: u8 = 0x1F;
            let frame = token | (crc5 << 11);
            for i in 0..16 {
                let bit = ((frame >> i) & 1) as u8;
                let lsb = rem & 1;
                rem >>= 1;
                if (lsb ^ bit) != 0 {
                    rem ^= 0x14;
                }
            }
            assert_eq!(rem, 0x06, "CRC-5 residue failed for token {token:#x}");
        }

        // Standard GET_DESCRIPTOR(DEVICE) setup packet CRC-16 = 0x94DD (on wire: 0xDD, 0x94)
        let mut crc = b16(0xFFFF);
        for &byte in &[0x80u8, 0x06, 0x00, 0x01, 0x00, 0x00, 0x40, 0x00] {
            crc = usb_crc16_byte(crc, b8(byte as u128));
        }
        let final_crc = crc ^ b16(0xFFFF);
        assert_eq!(final_crc, b16(0x94DD));

        // Verify USB 1.1 CRC-16 constant residue (0xB001 in reflected form) when feeding CRC low/high bytes
        let crc_lo = b8(final_crc.raw() & 0xFF);
        let crc_hi = b8((final_crc.raw() >> 8) & 0xFF);
        let rem = usb_crc16_byte(usb_crc16_byte(crc, crc_lo), crc_hi);
        assert_eq!(rem, b16(0xB001));
    }

    /// Loopback circuit connecting `UsbFsTx` differential outputs to `UsbFsRx`.
    #[derive(Clone, Debug, Synchronous, SynchronousDQ, Default)]
    #[rhdl(dq_no_prefix)]
    struct UsbFsLoopback {
        tx: UsbFsTx,
        rx: UsbFsRx,
    }

    #[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
    struct LoopOut {
        tx_ready: bool,
        tx_busy: bool,
        rx_data: Option<b8>,
        eop: bool,
        bit_stuff_err: bool,
    }

    impl SynchronousIO for UsbFsLoopback {
        type I = Option<b8>;
        type O = LoopOut;
        type Kernel = usb_fs_loopback_kernel;
    }

    #[kernel]
    fn usb_fs_loopback_kernel(_cr: ClockReset, i: Option<b8>, q: Q) -> (LoopOut, D) {
        let mut d = D::dont_care();
        d.tx = TxIn { tx_data: i };
        let dp = if q.tx.oe { q.tx.dp_out } else { true };
        let dm = if q.tx.oe { q.tx.dm_out } else { false };
        d.rx = RxIn {
            dp_in: dp,
            dm_in: dm,
        };
        let o = LoopOut {
            tx_ready: q.tx.tx_ready,
            tx_busy: q.tx.busy,
            rx_data: q.rx.rx_data,
            eop: q.rx.eop,
            bit_stuff_err: q.rx.bit_stuff_err,
        };
        (o, d)
    }

    #[test]
    fn test_usb_fs_loopback_bit_stuffing_and_verilog() -> miette::Result<()> {
        let uut = UsbFsLoopback::default();
        let mut state = uut.init();
        // DATA0 PID (0xC3) + payload with 0xFF (triggers bit stuffing!) + 0x00 + CRC16
        let payload: &[u8] = &[0xC3, 0xFF, 0xFF, 0x00, 0xA5, 0x5A];
        let mut tx_queue: VecDeque<u8> = payload.iter().copied().collect();
        let mut received = Vec::new();
        let mut eop_count = 0usize;
        let mut recorded_inputs = Vec::new();

        for cycle in 0..320 {
            let reset = cycle < 2;
            let cr_low = ClockReset {
                clock: clock(false),
                reset: rhdl::prelude::reset(reset),
            };
            let cr_high = ClockReset {
                clock: clock(true),
                reset: rhdl::prelude::reset(reset),
            };

            let inp = if !reset {
                tx_queue.front().map(|&b| b8(b as u128))
            } else {
                None
            };
            recorded_inputs.push(inp);

            let comb_out = uut.sim(cr_low, inp, &mut state);
            if !reset && comb_out.tx_ready {
                tx_queue.pop_front();
            }
            let out = uut.sim(cr_high, inp, &mut state);
            assert!(!out.bit_stuff_err, "unexpected bit stuff error");
            if let Some(b) = out.rx_data {
                received.push(b.raw() as u8);
            }
            if out.eop {
                eop_count += 1;
            }
        }

        assert!(tx_queue.is_empty(), "not all TX bytes were consumed");
        assert_eq!(received, payload);
        assert_eq!(eop_count, 1);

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
