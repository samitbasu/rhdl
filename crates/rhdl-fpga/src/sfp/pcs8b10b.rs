//! IEEE 802.3 Clause 36 `8b/10b` Encoder and Decoder
//!
//! Implements the DC-balanced `8b/10b` line code (5b/6b + 3b/4b) used by 1G SFP
//! modules (both 1000BASE-X optical and 1000BASE-T SGMII RJ-45 transceivers).
//!
//! Symbol bit ordering matches IEEE 802.3 Table 36-1 (`abcdei fghj`):
//! - `symbol[9:4]` = `abcdei` (6-bit sub-block, `a` in MSB bit 9)
//! - `symbol[3:0]` = `fghj` (4-bit sub-block, `j` in LSB bit 0)
//!
//! For example, `K28.5` is `0b001111_1010` (`0x0FA`) for RD− and
//! `0b110000_0101` (`0x305`) for RD+.
use rhdl::prelude::*;

/// Result of `8b/10b` encoding.
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct Encode8b10b {
    /// 10-bit encoded symbol (`abcdei_fghj`, `a` = bit 9 .. `j` = bit 0).
    pub symbol: b10,
    /// Updated running disparity (`false` = RD−, `true` = RD+).
    pub rd_out: bool,
}

/// Result of `8b/10b` decoding.
#[derive(PartialEq, Debug, Digital, Clone, Copy, Default)]
pub struct Decode8b10b {
    /// Decoded 8-bit byte (D-code or K-code).
    pub data: b8,
    /// `true` if the decoded symbol is a K-character (control code).
    pub is_k: bool,
    /// Updated running disparity (`false` = RD−, `true` = RD+).
    pub rd_out: bool,
    /// `true` if the 10-bit symbol is not a valid `8b/10b` code point.
    pub code_err: bool,
    /// `true` if the symbol violated the expected running disparity.
    pub disp_err: bool,
}

/// Pure IEEE 802.3 Clause 36 `8b/10b` encoder.
#[kernel]
pub fn encode_8b10b(data: b8, is_k: bool, rd_in: bool) -> Encode8b10b {
    let x: b5 = (data & b8(0x1F)).resize();
    let y: b3 = ((data >> 5) & b8(0x07)).resize();

    // 5b/6b sub-block (RD- column in abcdei order, flip_rd, complement_when_rd_plus)
    let (c6_rdn, flip6, comp6) = if is_k && x == b5(28) {
        (b6(0b001111), true, true)
    } else if x == b5(0) {
        (b6(0b100111), true, true)
    } else if x == b5(1) {
        (b6(0b011101), true, true)
    } else if x == b5(2) {
        (b6(0b101101), true, true)
    } else if x == b5(3) {
        (b6(0b110001), false, false)
    } else if x == b5(4) {
        (b6(0b110101), true, true)
    } else if x == b5(5) {
        (b6(0b101001), false, false)
    } else if x == b5(6) {
        (b6(0b011001), false, false)
    } else if x == b5(7) {
        (b6(0b111000), false, true)
    } else if x == b5(8) {
        (b6(0b111001), true, true)
    } else if x == b5(9) {
        (b6(0b100101), false, false)
    } else if x == b5(10) {
        (b6(0b010101), false, false)
    } else if x == b5(11) {
        (b6(0b110100), false, false)
    } else if x == b5(12) {
        (b6(0b001101), false, false)
    } else if x == b5(13) {
        (b6(0b101100), false, false)
    } else if x == b5(14) {
        (b6(0b011100), false, false)
    } else if x == b5(15) {
        (b6(0b010111), true, true)
    } else if x == b5(16) {
        (b6(0b011011), true, true)
    } else if x == b5(17) {
        (b6(0b100011), false, false)
    } else if x == b5(18) {
        (b6(0b010011), false, false)
    } else if x == b5(19) {
        (b6(0b110010), false, false)
    } else if x == b5(20) {
        (b6(0b001011), false, false)
    } else if x == b5(21) {
        (b6(0b101010), false, false)
    } else if x == b5(22) {
        (b6(0b011010), false, false)
    } else if x == b5(23) {
        (b6(0b111010), true, true)
    } else if x == b5(24) {
        (b6(0b110011), true, true)
    } else if x == b5(25) {
        (b6(0b100110), false, false)
    } else if x == b5(26) {
        (b6(0b010110), false, false)
    } else if x == b5(27) {
        (b6(0b110110), true, true)
    } else if x == b5(28) {
        (b6(0b001110), false, false)
    } else if x == b5(29) {
        (b6(0b101110), true, true)
    } else if x == b5(30) {
        (b6(0b011110), true, true)
    } else {
        (b6(0b101011), true, true)
    };

    let code6 = if rd_in && comp6 { !c6_rdn } else { c6_rdn };
    let rd6 = if flip6 { !rd_in } else { rd_in };

    // 3b/4b sub-block (fghj order)
    let use_a7 = is_k
        || (!rd6 && (x == b5(17) || x == b5(18) || x == b5(20)))
        || (rd6 && (x == b5(11) || x == b5(13) || x == b5(14)));
    let k28 = is_k && x == b5(28);

    let (code4, flip4) = if y == b3(0) {
        (if rd6 { b4(0b0100) } else { b4(0b1011) }, true)
    } else if y == b3(1) {
        (if k28 && !rd6 { b4(0b0110) } else { b4(0b1001) }, false)
    } else if y == b3(2) {
        (if k28 && !rd6 { b4(0b1010) } else { b4(0b0101) }, false)
    } else if y == b3(3) {
        (if rd6 { b4(0b0011) } else { b4(0b1100) }, false)
    } else if y == b3(4) {
        (if rd6 { b4(0b0010) } else { b4(0b1101) }, true)
    } else if y == b3(5) {
        (if k28 && !rd6 { b4(0b0101) } else { b4(0b1010) }, false)
    } else if y == b3(6) {
        (if k28 && !rd6 { b4(0b1001) } else { b4(0b0110) }, false)
    } else if use_a7 {
        (if rd6 { b4(0b1000) } else { b4(0b0111) }, true)
    } else {
        (if rd6 { b4(0b0001) } else { b4(0b1110) }, true)
    };

    let rd_out = if flip4 { !rd6 } else { rd6 };
    let c6_ext: b10 = code6.resize();
    let c4_ext: b10 = code4.resize();
    let symbol = (c6_ext << 4) | c4_ext;
    Encode8b10b { symbol, rd_out }
}

/// Pure IEEE 802.3 Clause 36 `8b/10b` decoder.
#[kernel]
pub fn decode_8b10b(symbol: b10, rd_in: bool) -> Decode8b10b {
    let c6: b6 = ((symbol >> 4) & b10(0x3F)).resize();
    let c4: b4 = (symbol & b10(0x0F)).resize();

    // Decode 6b -> (x: b5, valid6: bool, k28: bool, disp6: b2 [0=0, 1=+2, 2=-2], req_rd6: b2 [0=any, 1=RD-, 2=RD+])
    let (x, valid6, k28, disp6, req_rd6) = if c6 == b6(0b001111) {
        (b5(28), true, true, b2(1), b2(1))
    } else if c6 == b6(0b110000) {
        (b5(28), true, true, b2(2), b2(2))
    } else if c6 == b6(0b100111) {
        (b5(0), true, false, b2(1), b2(1))
    } else if c6 == b6(0b011000) {
        (b5(0), true, false, b2(2), b2(2))
    } else if c6 == b6(0b011101) {
        (b5(1), true, false, b2(1), b2(1))
    } else if c6 == b6(0b100010) {
        (b5(1), true, false, b2(2), b2(2))
    } else if c6 == b6(0b101101) {
        (b5(2), true, false, b2(1), b2(1))
    } else if c6 == b6(0b010010) {
        (b5(2), true, false, b2(2), b2(2))
    } else if c6 == b6(0b110001) {
        (b5(3), true, false, b2(0), b2(0))
    } else if c6 == b6(0b110101) {
        (b5(4), true, false, b2(1), b2(1))
    } else if c6 == b6(0b001010) {
        (b5(4), true, false, b2(2), b2(2))
    } else if c6 == b6(0b101001) {
        (b5(5), true, false, b2(0), b2(0))
    } else if c6 == b6(0b011001) {
        (b5(6), true, false, b2(0), b2(0))
    } else if c6 == b6(0b111000) {
        (b5(7), true, false, b2(0), b2(1))
    } else if c6 == b6(0b000111) {
        (b5(7), true, false, b2(0), b2(2))
    } else if c6 == b6(0b111001) {
        (b5(8), true, false, b2(1), b2(1))
    } else if c6 == b6(0b000110) {
        (b5(8), true, false, b2(2), b2(2))
    } else if c6 == b6(0b100101) {
        (b5(9), true, false, b2(0), b2(0))
    } else if c6 == b6(0b010101) {
        (b5(10), true, false, b2(0), b2(0))
    } else if c6 == b6(0b110100) {
        (b5(11), true, false, b2(0), b2(0))
    } else if c6 == b6(0b001101) {
        (b5(12), true, false, b2(0), b2(0))
    } else if c6 == b6(0b101100) {
        (b5(13), true, false, b2(0), b2(0))
    } else if c6 == b6(0b011100) {
        (b5(14), true, false, b2(0), b2(0))
    } else if c6 == b6(0b010111) {
        (b5(15), true, false, b2(1), b2(1))
    } else if c6 == b6(0b101000) {
        (b5(15), true, false, b2(2), b2(2))
    } else if c6 == b6(0b011011) {
        (b5(16), true, false, b2(1), b2(1))
    } else if c6 == b6(0b100100) {
        (b5(16), true, false, b2(2), b2(2))
    } else if c6 == b6(0b100011) {
        (b5(17), true, false, b2(0), b2(0))
    } else if c6 == b6(0b010011) {
        (b5(18), true, false, b2(0), b2(0))
    } else if c6 == b6(0b110010) {
        (b5(19), true, false, b2(0), b2(0))
    } else if c6 == b6(0b001011) {
        (b5(20), true, false, b2(0), b2(0))
    } else if c6 == b6(0b101010) {
        (b5(21), true, false, b2(0), b2(0))
    } else if c6 == b6(0b011010) {
        (b5(22), true, false, b2(0), b2(0))
    } else if c6 == b6(0b111010) {
        (b5(23), true, false, b2(1), b2(1))
    } else if c6 == b6(0b000101) {
        (b5(23), true, false, b2(2), b2(2))
    } else if c6 == b6(0b110011) {
        (b5(24), true, false, b2(1), b2(1))
    } else if c6 == b6(0b001100) {
        (b5(24), true, false, b2(2), b2(2))
    } else if c6 == b6(0b100110) {
        (b5(25), true, false, b2(0), b2(0))
    } else if c6 == b6(0b010110) {
        (b5(26), true, false, b2(0), b2(0))
    } else if c6 == b6(0b110110) {
        (b5(27), true, false, b2(1), b2(1))
    } else if c6 == b6(0b001001) {
        (b5(27), true, false, b2(2), b2(2))
    } else if c6 == b6(0b001110) {
        (b5(28), true, false, b2(0), b2(0))
    } else if c6 == b6(0b101110) {
        (b5(29), true, false, b2(1), b2(1))
    } else if c6 == b6(0b010001) {
        (b5(29), true, false, b2(2), b2(2))
    } else if c6 == b6(0b011110) {
        (b5(30), true, false, b2(1), b2(1))
    } else if c6 == b6(0b100001) {
        (b5(30), true, false, b2(2), b2(2))
    } else if c6 == b6(0b101011) {
        (b5(31), true, false, b2(1), b2(1))
    } else if c6 == b6(0b010100) {
        (b5(31), true, false, b2(2), b2(2))
    } else {
        (b5(0), false, false, b2(0), b2(0))
    };

    let disp_err6 = (req_rd6 == b2(1) && rd_in) || (req_rd6 == b2(2) && !rd_in);
    let rd6 = if disp6 == b2(1) {
        true
    } else if disp6 == b2(2) {
        false
    } else {
        rd_in
    };

    // Decode 4b -> (y: b3, valid4: bool, is_a7: bool, disp4: b2, req_rd4: b2)
    let k28_neg = k28 && (c6 == b6(0b110000)); // K28 with RD6 = RD-
    let (y, valid4, is_a7, disp4, req_rd4) = if c4 == b4(0b1011) {
        (b3(0), true, false, b2(1), b2(1))
    } else if c4 == b4(0b0100) {
        (b3(0), true, false, b2(2), b2(2))
    } else if c4 == b4(0b1001) {
        if k28_neg {
            (b3(6), true, false, b2(0), b2(0))
        } else {
            (b3(1), true, false, b2(0), b2(0))
        }
    } else if c4 == b4(0b0110) {
        if k28_neg {
            (b3(1), true, false, b2(0), b2(0))
        } else {
            (b3(6), true, false, b2(0), b2(0))
        }
    } else if c4 == b4(0b0101) {
        if k28_neg {
            (b3(5), true, false, b2(0), b2(0))
        } else {
            (b3(2), true, false, b2(0), b2(0))
        }
    } else if c4 == b4(0b1010) {
        if k28_neg {
            (b3(2), true, false, b2(0), b2(0))
        } else {
            (b3(5), true, false, b2(0), b2(0))
        }
    } else if c4 == b4(0b1100) {
        (b3(3), true, false, b2(0), b2(1))
    } else if c4 == b4(0b0011) {
        (b3(3), true, false, b2(0), b2(2))
    } else if c4 == b4(0b1101) {
        (b3(4), true, false, b2(1), b2(1))
    } else if c4 == b4(0b0010) {
        (b3(4), true, false, b2(2), b2(2))
    } else if c4 == b4(0b1110) {
        (b3(7), true, false, b2(1), b2(1))
    } else if c4 == b4(0b0001) {
        (b3(7), true, false, b2(2), b2(2))
    } else if c4 == b4(0b0111) {
        (b3(7), true, true, b2(1), b2(1))
    } else if c4 == b4(0b1000) {
        (b3(7), true, true, b2(2), b2(2))
    } else {
        (b3(0), false, false, b2(0), b2(0))
    };

    let disp_err4 = (req_rd4 == b2(1) && rd6) || (req_rd4 == b2(2) && !rd6);
    let rd_out = if disp4 == b2(1) {
        true
    } else if disp4 == b2(2) {
        false
    } else {
        rd6
    };

    // K-code detection: K28.0..K28.7, or K23.7/K27.7/K29.7/K30.7 (which use A7)
    let k_x7 = is_a7 && (x == b5(23) || x == b5(27) || x == b5(29) || x == b5(30));
    let is_k = k28 || k_x7;

    let x_ext: b8 = x.resize();
    let y_ext: b8 = y.resize();
    let data = (y_ext << 5) | x_ext;

    Decode8b10b {
        data,
        is_k,
        rd_out,
        code_err: !valid6 || !valid4,
        disp_err: disp_err6 || disp_err4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_8b10b_exhaustive_all_d_and_k_codes() {
        // 1) Exhaustively test all 256 D-codes x 2 running disparities (512 cases)
        for byte in 0..=255u128 {
            for rd in [false, true] {
                let enc = encode_8b10b(b8(byte), false, rd);
                let ones = enc.symbol.raw().count_ones();
                assert!(
                    ones == 4 || ones == 5 || ones == 6,
                    "D({byte:#04x}) rd={rd} bad DC balance: ones={ones}, sym={:#012b}",
                    enc.symbol.raw()
                );
                // Verify running disparity transition matches actual symbol disparity
                let expected_rd = match ones {
                    6 => true,
                    4 => false,
                    _ => rd,
                };
                assert_eq!(
                    enc.rd_out, expected_rd,
                    "D({byte:#04x}) rd={rd} rd_out mismatch"
                );
                let dec = decode_8b10b(enc.symbol, rd);
                assert!(!dec.code_err, "D({byte:#04x}) rd={rd} code_err");
                assert!(!dec.disp_err, "D({byte:#04x}) rd={rd} disp_err");
                assert!(!dec.is_k, "D({byte:#04x}) rd={rd} decoded as K");
                assert_eq!(dec.data, b8(byte), "D({byte:#04x}) rd={rd} data mismatch");
                assert_eq!(dec.rd_out, enc.rd_out);
            }
        }

        // 2) Exhaustively test all 12 standard IEEE 802.3 K-codes x 2 disparities (24 cases)
        let k_codes: &[u128] = &[
            0x1C, 0x3C, 0x5C, 0x7C, 0x9C, 0xBC, 0xDC, 0xFC, // K28.0..K28.7
            0xF7, 0xFB, 0xFD, 0xFE, // K23.7, K27.7, K29.7, K30.7
        ];
        for &k in k_codes {
            for rd in [false, true] {
                let enc = encode_8b10b(b8(k), true, rd);
                let ones = enc.symbol.raw().count_ones();
                assert!(ones == 4 || ones == 5 || ones == 6);
                let dec = decode_8b10b(enc.symbol, rd);
                assert!(!dec.code_err, "K({k:#04x}) rd={rd} code_err");
                assert!(!dec.disp_err, "K({k:#04x}) rd={rd} disp_err");
                assert!(dec.is_k, "K({k:#04x}) rd={rd} decoded as D");
                assert_eq!(dec.data, b8(k));
                assert_eq!(dec.rd_out, enc.rd_out);
            }
        }

        // 3) Verify K28.5 comma exact bit patterns per IEEE 802.3 Table 36-2
        assert_eq!(encode_8b10b(b8(0xBC), true, false).symbol, b10(0b001111_1010));
        assert_eq!(encode_8b10b(b8(0xBC), true, true).symbol, b10(0b110000_0101));
    }
}
