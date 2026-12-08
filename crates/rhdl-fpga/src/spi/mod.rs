//! Serial Peripheral Interface (SPI) controller
//!
//! A synchronous, full-duplex SPI controller parameterized by word width `N`
//! (MSB-first), supporting all four SPI clock modes (`CPOL`/`CPHA` 0–3) and
//! configurable clock division (`half_period`).
//!
//! # Schematic symbol
#![doc = badascii_doc::badascii_formal!("
           +--+SpiController+--+           
 Opt<B<N>> |                   | bool      
+--------->| tx_data      sclk +---------->
 bool      |                   | bool      
+--------->| miso         mosi +---------->
           |                   | bool      
           |              cs_n +---------->
           |                   | Opt<B<N>> 
           |           rx_data +---------->
           |                   | bool      
           |             ready +---------->
           +-------------------+           
")]
use rhdl::prelude::*;

use crate::core::{constant, dff};

/// Configuration for [`SpiController`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpiConfig {
    /// Clock polarity: `false` = SCLK idles low, `true` = SCLK idles high.
    pub cpol: bool,
    /// Clock phase: `false` = sample on leading edge, `true` = sample on trailing edge.
    pub cpha: bool,
    /// Number of system clock cycles per half SCLK period (must be `>= 1`).
    pub half_period: u16,
}

impl SpiConfig {
    /// SPI Mode 0 (`CPOL = 0`, `CPHA = 0`).
    pub const fn mode0(half_period: u16) -> Self {
        Self {
            cpol: false,
            cpha: false,
            half_period,
        }
    }

    /// SPI Mode 1 (`CPOL = 0`, `CPHA = 1`).
    pub const fn mode1(half_period: u16) -> Self {
        Self {
            cpol: false,
            cpha: true,
            half_period,
        }
    }

    /// SPI Mode 2 (`CPOL = 1`, `CPHA = 0`).
    pub const fn mode2(half_period: u16) -> Self {
        Self {
            cpol: true,
            cpha: false,
            half_period,
        }
    }

    /// SPI Mode 3 (`CPOL = 1`, `CPHA = 1`).
    pub const fn mode3(half_period: u16) -> Self {
        Self {
            cpol: true,
            cpha: true,
            half_period,
        }
    }
}

/// Input to [`SpiController`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct I<const N: usize>
where
    rhdl::bits::W<N>: BitWidth,
{
    /// Optional word to transmit; accepted when `ready` is `true`.
    pub tx_data: Option<Bits<N>>,
    /// Master-In Slave-Out serial input line.
    pub miso: bool,
}

/// Output from [`SpiController`].
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct O<const N: usize>
where
    rhdl::bits::W<N>: BitWidth,
{
    /// SPI serial clock.
    pub sclk: bool,
    /// Master-Out Slave-In serial output line (MSB-first).
    pub mosi: bool,
    /// Active-low chip select (`true` when idle, `false` during a transfer).
    pub cs_n: bool,
    /// Pulses `Some(word)` for one clock cycle when a transfer completes.
    pub rx_data: Option<Bits<N>>,
    /// `true` when idle and ready to start a new transfer.
    pub ready: bool,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
#[doc(hidden)]
pub struct SpiParams<const N: usize>
where
    rhdl::bits::W<N>: BitWidth,
{
    pub cpol: bool,
    pub cpha: bool,
    pub half_period: b16,
    pub word_bits: b8,
    pub msb_mask: Bits<N>,
}

#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
#[doc(hidden)]
pub enum SpiState {
    #[default]
    Idle,
    Leading,
    Trailing,
    Finish,
}

/// Synchronous full-duplex SPI controller with `N`-bit word width.
#[derive(Clone, Debug, Synchronous, SynchronousDQ)]
#[rhdl(dq_no_prefix)]
pub struct SpiController<const N: usize>
where
    rhdl::bits::W<N>: BitWidth,
{
    params: constant::Constant<SpiParams<N>>,
    state: dff::DFF<SpiState>,
    clk_cnt: dff::DFF<b16>,
    bit_cnt: dff::DFF<b8>,
    tx_shift: dff::DFF<Bits<N>>,
    rx_shift: dff::DFF<Bits<N>>,
    sclk_reg: dff::DFF<bool>,
    mosi_reg: dff::DFF<bool>,
    cs_n_reg: dff::DFF<bool>,
    rx_out: dff::DFF<Option<Bits<N>>>,
}

impl<const N: usize> SpiController<N>
where
    rhdl::bits::W<N>: BitWidth,
{
    /// Create a new [`SpiController`] with the given [`SpiConfig`].
    ///
    /// Panics if `N == 0`, `N > 128`, or `config.half_period == 0`.
    pub fn new(config: SpiConfig) -> Self {
        assert!(N >= 1 && N <= 128, "SPI word width must be 1..=128");
        assert!(config.half_period >= 1, "half_period must be at least 1");
        Self {
            params: constant::Constant::new(SpiParams {
                cpol: config.cpol,
                cpha: config.cpha,
                half_period: b16(config.half_period as u128),
                word_bits: b8(N as u128),
                msb_mask: bits(1u128 << (N - 1)),
            }),
            state: dff::DFF::new(SpiState::Idle),
            clk_cnt: dff::DFF::new(b16(0)),
            bit_cnt: dff::DFF::new(b8(0)),
            tx_shift: dff::DFF::new(bits(0)),
            rx_shift: dff::DFF::new(bits(0)),
            sclk_reg: dff::DFF::new(config.cpol),
            mosi_reg: dff::DFF::new(false),
            cs_n_reg: dff::DFF::new(true),
            rx_out: dff::DFF::new(None),
        }
    }
}

impl<const N: usize> SynchronousIO for SpiController<N>
where
    rhdl::bits::W<N>: BitWidth,
{
    type I = I<N>;
    type O = O<N>;
    type Kernel = spi_kernel<N>;
}

#[kernel]
#[doc(hidden)]
pub fn spi_kernel<const N: usize>(cr: ClockReset, i: I<N>, q: Q<N>) -> (O<N>, D<N>)
where
    rhdl::bits::W<N>: BitWidth,
{
    let mut d = D::<N>::dont_care();
    d.state = q.state;
    d.clk_cnt = q.clk_cnt;
    d.bit_cnt = q.bit_cnt;
    d.tx_shift = q.tx_shift;
    d.rx_shift = q.rx_shift;
    d.sclk_reg = q.sclk_reg;
    d.mosi_reg = q.mosi_reg;
    d.cs_n_reg = q.cs_n_reg;
    d.rx_out = None;

    let cpol = q.params.cpol;
    let cpha = q.params.cpha;
    let half_period = q.params.half_period;
    let word_bits = q.params.word_bits;
    let msb_mask = q.params.msb_mask;

    match q.state {
        SpiState::Idle => {
            d.sclk_reg = cpol;
            d.cs_n_reg = true;
            if let Some(word) = i.tx_data {
                d.rx_shift = bits(0);
                d.bit_cnt = b8(0);
                d.clk_cnt = b16(0);
                d.cs_n_reg = false;
                d.state = SpiState::Leading;
                if !cpha {
                    d.mosi_reg = (word & msb_mask) != 0;
                    d.tx_shift = word << 1;
                } else {
                    d.tx_shift = word;
                }
            }
        }
        SpiState::Leading => {
            if q.clk_cnt >= half_period - 1 {
                d.clk_cnt = b16(0);
                d.sclk_reg = !cpol;
                d.state = SpiState::Trailing;
                if !cpha {
                    let lsb = if i.miso {
                        bits::<N>(1)
                    } else {
                        bits::<N>(0)
                    };
                    d.rx_shift = (q.rx_shift << 1) | lsb;
                } else {
                    d.mosi_reg = (q.tx_shift & msb_mask) != 0;
                    d.tx_shift = q.tx_shift << 1;
                }
            } else {
                d.clk_cnt = q.clk_cnt + 1;
            }
        }
        SpiState::Trailing => {
            if q.clk_cnt >= half_period - 1 {
                d.clk_cnt = b16(0);
                d.sclk_reg = cpol;
                if cpha {
                    let lsb = if i.miso {
                        bits::<N>(1)
                    } else {
                        bits::<N>(0)
                    };
                    d.rx_shift = (q.rx_shift << 1) | lsb;
                }
                if q.bit_cnt >= word_bits - 1 {
                    d.state = SpiState::Finish;
                } else {
                    d.bit_cnt = q.bit_cnt + 1;
                    d.state = SpiState::Leading;
                    if !cpha {
                        d.mosi_reg = (q.tx_shift & msb_mask) != 0;
                        d.tx_shift = q.tx_shift << 1;
                    }
                }
            } else {
                d.clk_cnt = q.clk_cnt + 1;
            }
        }
        SpiState::Finish => {
            if q.clk_cnt >= half_period - 1 {
                d.clk_cnt = b16(0);
                d.cs_n_reg = true;
                d.rx_out = Some(q.rx_shift);
                d.state = SpiState::Idle;
            } else {
                d.clk_cnt = q.clk_cnt + 1;
            }
        }
    }

    if cr.reset.any() {
        d.state = SpiState::Idle;
        d.clk_cnt = b16(0);
        d.bit_cnt = b8(0);
        d.tx_shift = bits(0);
        d.rx_shift = bits(0);
        d.sclk_reg = cpol;
        d.mosi_reg = false;
        d.cs_n_reg = true;
        d.rx_out = None;
    }

    let o = O::<N> {
        sclk: q.sclk_reg,
        mosi: q.mosi_reg,
        cs_n: q.cs_n_reg,
        rx_data: q.rx_out,
        ready: q.state == SpiState::Idle && !cr.reset.any(),
    };
    (o, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Loopback wrapper connecting `mosi` directly to `miso` inside a synchronous circuit.
    #[derive(Clone, Debug, Synchronous, SynchronousDQ)]
    #[rhdl(dq_no_prefix)]
    struct SpiLoopback<const N: usize>
    where
        rhdl::bits::W<N>: BitWidth,
    {
        spi: SpiController<N>,
    }

    impl<const N: usize> SynchronousIO for SpiLoopback<N>
    where
        rhdl::bits::W<N>: BitWidth,
    {
        type I = Option<Bits<N>>;
        type O = O<N>;
        type Kernel = spi_loopback_kernel<N>;
    }

    #[kernel]
    fn spi_loopback_kernel<const N: usize>(
        _cr: ClockReset,
        i: Option<Bits<N>>,
        q: Q<N>,
    ) -> (O<N>, D<N>)
    where
        rhdl::bits::W<N>: BitWidth,
    {
        let mut d = D::<N>::dont_care();
        d.spi = I::<N> {
            tx_data: i,
            miso: q.spi.mosi,
        };
        (q.spi, d)
    }

    #[test]
    fn test_spi_all_four_modes_loopback() -> miette::Result<()> {
        let configs = [
            SpiConfig::mode0(2),
            SpiConfig::mode1(2),
            SpiConfig::mode2(2),
            SpiConfig::mode3(2),
        ];
        let words: &[u128] = &[0x00, 0xA5, 0x5A, 0xFF, 0x81, 0x3C];
        let stride = 45;
        for cfg in configs {
            let uut = SpiLoopback::<8> {
                spi: SpiController::new(cfg),
            };
            let mut inputs = vec![None; stride * words.len() + 10];
            for (idx, &w) in words.iter().enumerate() {
                inputs[idx * stride + 2] = Some(bits(w));
            }
            let stream = inputs.with_reset(2).clock_pos_edge(100);
            let mut received = Vec::new();
            let mut seen_idle_sclk = false;
            for sample in uut.run(stream).synchronous_sample().skip(2) {
                if sample.output.cs_n {
                    assert_eq!(sample.output.sclk, cfg.cpol, "SCLK must idle at CPOL");
                    seen_idle_sclk = true;
                }
                if let Some(rx) = sample.output.rx_data {
                    received.push(rx.raw());
                }
            }
            assert!(seen_idle_sclk);
            assert_eq!(received, words, "failed for config {cfg:?}");
        }
        Ok(())
    }

    #[test]
    fn test_spi_16bit_and_verilog() -> miette::Result<()> {
        let uut = SpiLoopback::<16> {
            spi: SpiController::new(SpiConfig::mode0(2)),
        };
        let mut inputs = vec![None; 160];
        inputs[2] = Some(bits(0xDEAD));
        inputs[80] = Some(bits(0xBEEF));
        let stream = inputs.with_reset(2).clock_pos_edge(100);
        let received: Vec<u128> = uut
            .run(stream.clone())
            .synchronous_sample()
            .filter_map(|s| s.output.rx_data.map(|v| v.raw()))
            .collect();
        assert_eq!(received, vec![0xDEAD, 0xBEEF]);

        let tb = uut.run(stream).collect::<SynchronousTestBench<_, _>>();
        let tm = tb.rtl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        let tm = tb.ntl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        Ok(())
    }
}
