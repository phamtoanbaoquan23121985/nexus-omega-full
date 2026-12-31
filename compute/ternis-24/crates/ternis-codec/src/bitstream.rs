//! Continuous bitstream reader/writer (MSB first)
//! Follows TERNIS-24 Packing Spec v0.1 section 3.1

use ternis_spec::{Result, TernisError};

pub struct BitWriter {
    buf: Vec<u8>,
    bit_pos: usize, // next bit to write (0 = MSB of current byte)
}

impl BitWriter {
    pub fn new() -> Self {
        Self {
            buf: Vec::new(),
            bit_pos: 0,
        }
    }

    /// Write `nbits` (1..=32) from the low bits of `value`, MSB first
    pub fn write_bits(&mut self, value: u32, nbits: u8) {
        debug_assert!(nbits <= 32);
        for i in (0..nbits).rev() {
            let bit = ((value >> i) & 1) as u8;
            if self.bit_pos == 0 {
                self.buf.push(0);
            }
            let byte_idx = self.buf.len() - 1;
            let shift = 7 - self.bit_pos;
            self.buf[byte_idx] |= bit << shift;
            self.bit_pos = (self.bit_pos + 1) % 8;
        }
    }

    pub fn finish(self) -> Vec<u8> {
        // Unused bits in the last byte are already zero
        self.buf
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.finish()
    }
}

impl Default for BitWriter {
    fn default() -> Self {
        Self::new()
    }
}

pub struct BitReader<'a> {
    data: &'a [u8],
    bit_pos: usize, // absolute bit position from start
}

impl<'a> BitReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, bit_pos: 0 }
    }

    /// Read `nbits` (1..=32), MSB first
    pub fn read_bits(&mut self, nbits: u8) -> Result<u32> {
        let mut value = 0u32;
        for _ in 0..nbits {
            let byte_idx = self.bit_pos / 8;
            if byte_idx >= self.data.len() {
                return Err(TernisError::Bitstream("unexpected end of bitstream".into()));
            }
            let bit_in_byte = 7 - (self.bit_pos % 8);
            let bit = (self.data[byte_idx] >> bit_in_byte) & 1;
            value = (value << 1) | bit as u32;
            self.bit_pos += 1;
        }
        Ok(value)
    }

    pub fn bits_consumed(&self) -> usize {
        self.bit_pos
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_read_5bits() {
        let mut w = BitWriter::new();
        w.write_bits(0b00000, 5); // 0
        w.write_bits(0b00001, 5); // 1
        w.write_bits(0b00010, 5); // 2
        w.write_bits(0b00011, 5); // 3
        let bytes = w.finish();

        let mut r = BitReader::new(&bytes);
        assert_eq!(r.read_bits(5).unwrap(), 0);
        assert_eq!(r.read_bits(5).unwrap(), 1);
        assert_eq!(r.read_bits(5).unwrap(), 2);
        assert_eq!(r.read_bits(5).unwrap(), 3);
    }
}
