//! USB interface and debugging cores
//!
//! - [`ftdi245`] — FTDI FT232H / FT2232H Synchronous 245 FIFO interface
//! - [`fs`] — USB 1.1 Full-Speed (12 Mbps) PHY & packet SIE (NRZI, bit-stuffing, CRC-5/16)
//! - [`ulpi`] — ULPI 1.1 (USB 2.0 High-Speed external PHY) 8-bit 60 MHz link controller
pub mod fs;
pub mod ftdi245;
pub mod ulpi;
