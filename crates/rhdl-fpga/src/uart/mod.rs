//! Universal Asynchronous Receiver-Transmitter (UART) 8N1 cores
//!
//! Provides a synchronous [`tx::UartTx`] transmitter and [`rx::UartRx`] receiver
//! with configurable baud-rate clock divider.
pub mod rx;
pub mod tx;

pub use rx::UartRx;
pub use tx::UartTx;

#[cfg(test)]
mod tests {
    use rhdl::prelude::*;

    use super::*;

    /// Loopback circuit connecting `UartTx.tx` directly to `UartRx.rx`.
    #[derive(Clone, Debug, Synchronous, SynchronousDQ)]
    #[rhdl(dq_no_prefix)]
    struct UartLoopback {
        tx: UartTx,
        rx: UartRx,
    }

    #[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
    struct LoopOut {
        tx_ready: bool,
        rx_data: Option<b8>,
        framing_error: bool,
    }

    impl SynchronousIO for UartLoopback {
        type I = Option<b8>;
        type O = LoopOut;
        type Kernel = loopback_kernel;
    }

    #[kernel]
    fn loopback_kernel(_cr: ClockReset, i: Option<b8>, q: Q) -> (LoopOut, D) {
        let mut d = D::dont_care();
        d.tx = tx::I { data: i };
        d.rx = rx::I { rx: q.tx.tx };
        let o = LoopOut {
            tx_ready: q.tx.ready,
            rx_data: q.rx.data,
            framing_error: q.rx.framing_error,
        };
        (o, d)
    }

    #[test]
    fn test_uart_loopback_and_verilog() -> miette::Result<()> {
        let clocks_per_bit: u16 = 8;
        let uut = UartLoopback {
            tx: UartTx::new(clocks_per_bit),
            rx: UartRx::new(clocks_per_bit),
        };
        let payload: &[u8] = &[0x00, 0x55, 0xAA, 0xFF, 0x42, b'R', b'H', b'D', b'L'];
        // Send each byte spaced by 12 bit periods (enough for 10-bit frame + margin)
        let stride = (clocks_per_bit as usize) * 12;
        let total_cycles = stride * payload.len() + (clocks_per_bit as usize) * 4;
        let mut inputs = vec![None; total_cycles];
        for (idx, &byte) in payload.iter().enumerate() {
            inputs[idx * stride + 2] = Some(bits(byte as u128));
        }
        let stream = inputs.with_reset(2).clock_pos_edge(100);
        let mut received = Vec::new();
        for sample in uut.run(stream.clone()).synchronous_sample() {
            assert!(!sample.output.framing_error, "unexpected framing error");
            if let Some(b) = sample.output.rx_data {
                received.push(b.raw() as u8);
            }
        }
        assert_eq!(received, payload);

        // Verify RTL and NTL Verilog via iverilog on a shorter 2-byte transfer
        let short_payload: &[u8] = &[0xA5, 0x3C];
        let short_cycles = stride * short_payload.len() + (clocks_per_bit as usize) * 2;
        let mut short_inputs = vec![None; short_cycles];
        for (idx, &byte) in short_payload.iter().enumerate() {
            short_inputs[idx * stride + 2] = Some(bits(byte as u128));
        }
        let short_stream = short_inputs.with_reset(2).clock_pos_edge(100);
        let tb = uut
            .run(short_stream)
            .collect::<SynchronousTestBench<_, _>>();
        let tm = tb.rtl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        let tm = tb.ntl(&uut, &TestBenchOptions::default().skip(2))?;
        tm.run_iverilog()?;
        Ok(())
    }

    #[test]
    fn test_uart_rx_framing_error() -> miette::Result<()> {
        let clocks_per_bit: u16 = 4;
        let uut = UartRx::new(clocks_per_bit);
        // Idle high, then 10 bit periods all low (start + 8 zero bits + bad low stop bit), then idle high
        let mut inputs = vec![rx::I { rx: true }; 4];
        inputs.extend(std::iter::repeat_n(
            rx::I { rx: false },
            (clocks_per_bit as usize) * 11,
        ));
        inputs.extend(std::iter::repeat_n(rx::I { rx: true }, 8));
        let stream = inputs.with_reset(2).clock_pos_edge(100);
        let samples: Vec<rx::O> = uut
            .run(stream)
            .synchronous_sample()
            .map(|x| x.output)
            .collect();
        assert!(samples.iter().any(|o| o.framing_error));
        assert!(samples.iter().all(|o| o.data.is_none()));
        Ok(())
    }
}
