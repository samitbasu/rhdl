//! Parameterized hardware CRC generator (CRC-8, CRC-16, CRC-32, and custom)
//!
//! Processes one byte (`b8`) per clock cycle when `data` is `Some(byte)`,
//! supporting both MSB-first (normal) and LSB-first (reflected) CRC algorithms.
//!
//! Convenience constructors are provided for standard polynomials:
//! - [`Crc::crc8`] — CRC-8/SMBus (`0x07`, init `0x00`, xor_out `0x00`, MSB-first)
//! - [`Crc::crc16_ccitt`] — CRC-16/CCITT-FALSE (`0x1021`, init `0xFFFF`, xor_out `0x0000`, MSB-first)
//! - [`Crc::crc32`] — CRC-32/IEEE 802.3 (`0xEDB8_8320`, init `0xFFFF_FFFF`, xor_out `0xFFFF_FFFF`, reflected)
//!
//! # Schematic symbol
#![doc = badascii_doc::badascii_formal!("
         +---+Crc+-------+      
 bool    |               | B<N> 
+------->| clear     crc +----->
 Opt<b8> |               |      
+------->| data          |      
         +---------------+      
")]
use rhdl::prelude::*;

use crate::core::{constant, dff};

/// Input to the [`Crc`] core.
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct I {
    /// When `true`, resets the CRC accumulator to its initial value before
    /// processing `data` (if any) on the same cycle.
    pub clear: bool,
    /// Optional input byte to fold into the CRC on this clock cycle.
    pub data: Option<b8>,
}

/// Configuration for a parameterized [`Crc`] core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrcConfig<const N: usize>
where
    rhdl::bits::W<N>: BitWidth,
{
    /// Generator polynomial (normal for MSB-first, bit-reversed for reflected).
    pub poly: Bits<N>,
    /// Initial register value on reset/clear.
    pub init: Bits<N>,
    /// Final XOR mask applied to the output.
    pub xor_out: Bits<N>,
    /// If `true`, processes bits LSB-first (reflected); otherwise MSB-first.
    pub reflect: bool,
}

/// Synchronous byte-at-a-time CRC core with configurable width `N`.
#[derive(Clone, Debug, Synchronous, SynchronousDQ)]
#[rhdl(dq_no_prefix)]
pub struct Crc<const N: usize>
where
    rhdl::bits::W<N>: BitWidth,
{
    state: dff::DFF<Bits<N>>,
    poly: constant::Constant<Bits<N>>,
    init: constant::Constant<Bits<N>>,
    xor_out: constant::Constant<Bits<N>>,
    msb_mask: constant::Constant<Bits<N>>,
    reflect: constant::Constant<bool>,
}

impl<const N: usize> Crc<N>
where
    rhdl::bits::W<N>: BitWidth,
{
    /// Create a new [`Crc`] core from a [`CrcConfig`].
    pub fn new(config: CrcConfig<N>) -> Self {
        assert!(N >= 1, "CRC width must be at least 1 bit");
        Self {
            state: dff::DFF::new(config.init),
            poly: constant::Constant::new(config.poly),
            init: constant::Constant::new(config.init),
            xor_out: constant::Constant::new(config.xor_out),
            msb_mask: constant::Constant::new(bits(1u128 << (N - 1))),
            reflect: constant::Constant::new(config.reflect),
        }
    }
}

impl Crc<8> {
    /// CRC-8/SMBus (poly `0x07`, init `0x00`, xor_out `0x00`, MSB-first).
    /// Check value for `b"123456789"`: `0xF4`.
    pub fn crc8() -> Self {
        Self::new(CrcConfig {
            poly: bits(0x07),
            init: bits(0x00),
            xor_out: bits(0x00),
            reflect: false,
        })
    }
}

impl Crc<16> {
    /// CRC-16/CCITT-FALSE (poly `0x1021`, init `0xFFFF`, xor_out `0x0000`, MSB-first).
    /// Check value for `b"123456789"`: `0x29B1`.
    pub fn crc16_ccitt() -> Self {
        Self::new(CrcConfig {
            poly: bits(0x1021),
            init: bits(0xFFFF),
            xor_out: bits(0x0000),
            reflect: false,
        })
    }
}

impl Crc<32> {
    /// CRC-32/IEEE 802.3 (reflected poly `0xEDB8_8320`, init `0xFFFF_FFFF`, xor_out `0xFFFF_FFFF`).
    /// Check value for `b"123456789"`: `0xCBF4_3926`.
    pub fn crc32() -> Self {
        Self::new(CrcConfig {
            poly: bits(0xEDB8_8320),
            init: bits(0xFFFF_FFFF),
            xor_out: bits(0xFFFF_FFFF),
            reflect: true,
        })
    }
}

impl<const N: usize> SynchronousIO for Crc<N>
where
    rhdl::bits::W<N>: BitWidth,
{
    type I = I;
    type O = Bits<N>;
    type Kernel = crc_kernel<N>;
}

#[kernel]
#[doc(hidden)]
pub fn crc_kernel<const N: usize>(cr: ClockReset, i: I, q: Q<N>) -> (Bits<N>, D<N>)
where
    rhdl::bits::W<N>: BitWidth,
{
    let mut crc = if i.clear { q.init } else { q.state };
    if let Some(byte) = i.data {
        let mut b = byte;
        if q.reflect {
            for _idx in 0..8 {
                let data_bit = (b & bits::<8>(0x01)) != 0;
                let lsb = (crc & bits::<N>(1)) != 0;
                let shifted = crc >> 1;
                crc = if lsb ^ data_bit {
                    shifted ^ q.poly
                } else {
                    shifted
                };
                b = b >> 1;
            }
        } else {
            for _idx in 0..8 {
                let data_bit = (b & bits::<8>(0x80)) != 0;
                let msb = (crc & q.msb_mask) != 0;
                let shifted = crc << 1;
                crc = if msb ^ data_bit {
                    shifted ^ q.poly
                } else {
                    shifted
                };
                b = b << 1;
            }
        }
    }
    let mut d = D::<N>::dont_care();
    d.state = if cr.reset.any() { q.init } else { crc };
    let out = q.state ^ q.xor_out;
    (out, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_bytes(bytes: &[u8]) -> Vec<I> {
        let mut inputs: Vec<I> = bytes
            .iter()
            .map(|&b| I {
                clear: false,
                data: Some(bits(b as u128)),
            })
            .collect();
        // Extra idle cycle to observe final registered CRC
        inputs.push(I {
            clear: false,
            data: None,
        });
        inputs
    }

    #[test]
    fn test_crc8_check_value() -> miette::Result<()> {
        let uut = Crc::<8>::crc8();
        let inputs = feed_bytes(b"123456789").with_reset(2).clock_pos_edge(100);
        let last = uut.run(inputs).synchronous_sample().last().unwrap().output;
        assert_eq!(last, bits(0xF4));
        Ok(())
    }

    #[test]
    fn test_crc16_ccitt_check_value() -> miette::Result<()> {
        let uut = Crc::<16>::crc16_ccitt();
        let inputs = feed_bytes(b"123456789").with_reset(2).clock_pos_edge(100);
        let last = uut.run(inputs).synchronous_sample().last().unwrap().output;
        assert_eq!(last, bits(0x29B1));
        Ok(())
    }

    #[test]
    fn test_crc32_check_value_and_clear() -> miette::Result<()> {
        let uut = Crc::<32>::crc32();
        let mut inputs = feed_bytes(b"123456789");
        // Clear and compute again on the same cycle as the first byte
        inputs.push(I {
            clear: true,
            data: Some(bits(b'1' as u128)),
        });
        for &b in b"23456789" {
            inputs.push(I {
                clear: false,
                data: Some(bits(b as u128)),
            });
        }
        inputs.push(I {
            clear: false,
            data: None,
        });
        let stream = inputs.with_reset(2).clock_pos_edge(100);
        let samples: Vec<b32> = uut
            .run(stream)
            .synchronous_sample()
            .map(|x| x.output)
            .collect();
        // After 2 reset + 9 bytes = index 11, first CRC-32 result
        assert_eq!(samples[11], bits(0xCBF4_3926));
        // Final result after clear + re-feed
        assert_eq!(*samples.last().unwrap(), bits(0xCBF4_3926));
        Ok(())
    }

    #[test]
    fn test_crc32_verilog() -> miette::Result<()> {
        let uut = Crc::<32>::crc32();
        let inputs = feed_bytes(b"123456789").with_reset(2).clock_pos_edge(100);
        let tb = uut.run(inputs).collect::<SynchronousTestBench<_, _>>();
        let tm = tb.rtl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        let tm = tb.ntl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        Ok(())
    }

    #[test]
    fn test_crc16_verilog() -> miette::Result<()> {
        let uut = Crc::<16>::crc16_ccitt();
        let inputs = feed_bytes(b"123456789").with_reset(2).clock_pos_edge(100);
        let tb = uut.run(inputs).collect::<SynchronousTestBench<_, _>>();
        let tm = tb.rtl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        let tm = tb.ntl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        Ok(())
    }
}
