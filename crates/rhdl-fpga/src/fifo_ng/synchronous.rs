//! A simple synchronous FIFO.
//!
//! This FIFO is designed to be as simple as possible
//! and thus be robust.  It is a two-port FIFO, with separate read and write
//! ports.  The FIFO is parameterized by the number of bits in each element.
//! The depth of the FIFO is 2^N elements.  
//!
//! Here is the schematic symbol for the FIFO.  It uses a ready/valid interface
//! on both the input and output sides.
#![doc = badascii_doc::badascii_formal!("
      +------+SyncFIFO+-----------+     
  ?T  |                           | ?T  
+---->| data                 data +---->
      |                           |     
<-----+ ready               ready |<---+
      |                           |     
      +---------------------------+     
")]
//! You can think of the ready signal as `!full`.  Similarly, the `ready` signal
//! is basically equivalent to `next`, as the FIFO will advance if `data` is `Some` and
//! `ready` is `true`.
//!
//!# Example
//!
//!
use crate::core::ram;
use crate::stream::StreamIO;
use rhdl::prelude::*;

use super::read_logic;
use super::write_logic;
use crate::core::counter::Counter;

#[derive(Clone, Default, Synchronous, SynchronousDQ)]
#[rhdl(dq_no_prefix)]
pub struct SyncFIFO<T: Digital, const N: usize>
where
    rhdl::bits::W<N>: BitWidth,
{
    write_logic: write_logic::FIFOWriteCore<T, N>,
    read_logic: read_logic::FIFOReadCore<T, N>,
    ram: ram::option_sync::OptionSyncBRAM<T, N>,
    write_counter: Counter<N>,
    read_counter: Counter<N>,
}

impl<T: Digital, const N: usize> SynchronousIO for SyncFIFO<T, N>
where
    rhdl::bits::W<N>: BitWidth,
{
    type I = StreamIO<T, T>;
    type O = StreamIO<T, T>;
    type Kernel = fifo_kernel<T, N>;
}

#[kernel]
pub fn fifo_kernel<T: Digital, const N: usize>(
    _cr: ClockReset,
    i: StreamIO<T, T>,
    q: Q<T, N>,
) -> (StreamIO<T, T>, D<T, N>)
where
    rhdl::bits::W<N>: BitWidth,
{
    let mut d = D::<T, N>::dont_care();
    d.read_counter = q.read_logic.did_read;
    d.write_counter = q.write_logic.did_write;
    d.write_logic.data = i.data;
    d.write_logic.read_address = q.read_counter;
    d.read_logic.write_address = q.write_counter;
    d.read_logic.ready = i.ready;
    d.read_logic.data = q.ram;
    d.ram.write = q.write_logic.data;
    d.ram.read_addr = q.read_logic.ram_read_address;
    let o = StreamIO::<T, T> {
        data: q.read_logic.data_out,
        ready: q.write_logic.ready,
    };
    (o, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::stream_io;
    use rhdl::core::sim::ResetOrData;

    #[test]
    #[ignore = "the netlist builder rejects circuits that contain PhantomData"]
    fn test_hdl_generation_fifo() -> miette::Result<()> {
        let uut = SyncFIFO::<Bits<8>, 3>::default();
        let desc = uut.descriptor(ScopedName::top())?;
        let hdl = desc.hdl()?;
        let verilog = hdl.modules.pretty();
        expect_test::expect_file!["testing/sync_fifo.expect"].assert_eq(&verilog);
        Ok(())
    }

    #[test]
    #[ignore = "the netlist builder rejects circuits that contain PhantomData"]
    fn test_no_combinatorial_paths() -> miette::Result<()> {
        let uut = SyncFIFO::<Bits<8>, 3>::default();
        drc::no_combinatorial_paths(&uut)?;
        Ok(())
    }

    #[test]
    #[ignore = "the netlist builder rejects circuits that contain PhantomData"]
    fn test_data_arrives_complete_and_in_order() -> miette::Result<()> {
        const COUNT: u128 = 10_000;
        type UC = SyncFIFO<Bits<16>, 3>;
        let uut = UC::default();
        let mut to_send = (0..COUNT).map(b16).peekable();
        let mut received = vec![];
        let mut need_reset = true;
        let mut saw_full = false;
        let trace = uut
            .run_fn(
                |output| {
                    if std::mem::take(&mut need_reset) {
                        return Some(ResetOrData::Reset);
                    }
                    saw_full |= !output.ready.raw;
                    let data = (output.ready.raw && rand::random::<u8>() > 50)
                        .then(|| to_send.next())
                        .flatten();
                    let ready = rand::random::<u8>() > 100;
                    if ready {
                        received.extend(output.data);
                    }
                    (received.len() < COUNT as usize)
                        .then(|| ResetOrData::Data(stream_io::<b16, b16>(data, ready)))
                },
                100,
            )?
            .take_while(|t| t.time < 100 * 10 * COUNT as u64);
        trace.for_each(drop);
        assert!(saw_full, "the test never filled the FIFO");
        assert_eq!(received, (0..COUNT).map(b16).collect::<Vec<_>>());
        Ok(())
    }

    #[test]
    #[ignore = "the netlist builder rejects circuits that contain PhantomData"]
    fn test_verilog_matches_simulation() -> miette::Result<()> {
        let uut = SyncFIFO::<Bits<8>, 3>::default();
        // Overfill the FIFO, then drain it.
        let fill = (0..12).map(|x| stream_io::<b8, b8>(Some(b8(x)), false));
        let drain = (0..12).map(|_| stream_io::<b8, b8>(None, true));
        let input = fill.chain(drain).with_reset(1).clock_pos_edge(100);
        let test_bench = uut.run(input)?.collect::<SynchronousTestBench<_, _>>();
        let options = TestBenchOptions::default().skip(2);
        test_bench.rtl(&uut, &options)?.run_iverilog()?;
        test_bench.ntl(&uut, &options)?.run_iverilog()?;
        Ok(())
    }
}
