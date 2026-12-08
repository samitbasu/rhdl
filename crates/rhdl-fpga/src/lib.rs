//! FPGA Support for RHDL
pub mod axi4lite;
pub mod cdc;
pub mod core;
pub mod crc;
#[doc(hidden)]
pub mod doc;
pub mod dsp;
pub mod fifo;
pub mod gray;
pub mod i2c;
pub mod ila;
pub mod lid;
pub mod pipe;
pub mod pwm;
pub mod reset;
pub mod rng;
pub mod sfp;
pub mod spi;
pub mod stream;
/// Tristate IO support
pub mod tristate;
pub mod uart;
pub mod usb;
