//! Reading and writing one signal in a domain's process data.
//!
//! Values are little-endian, as on the wire. One-bit signals sit at any
//! bit; wider ones start on a byte boundary, which is checked when the
//! backend is built, not here.

use vc_config::RawType;

/// Where a signal sits in the process data, and how wide it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Location {
    pub byte: usize,
    pub bit: u8,
    pub ty: RawType,
}

impl Location {
    /// Bytes from `byte` that the signal touches.
    pub fn bytes(&self) -> usize {
        usize::from(self.ty.bits()).div_ceil(8)
    }

    /// The signal fits in `size` bytes of process data, and a value wider
    /// than one bit starts on a byte boundary.
    pub fn fits(&self, size: usize) -> bool {
        let aligned = self.ty == RawType::Bool || self.bit == 0;
        aligned && self.bit < 8 && self.byte + self.bytes() <= size
    }
}

/// The signal's value as an image slot. 0 if it does not fit in `data`.
pub fn read(data: &[u8], at: Location) -> i32 {
    let Some(bytes) = data.get(at.byte..at.byte + at.bytes()) else {
        return 0;
    };
    let mut le = [0u8; 4];
    le[..bytes.len()].copy_from_slice(bytes);
    match at.ty {
        RawType::Bool => i32::from((le[0] >> (at.bit & 7)) & 1),
        RawType::U8 => i32::from(le[0]),
        RawType::I8 => i32::from(le[0] as i8),
        RawType::U16 => i32::from(u16::from_le_bytes([le[0], le[1]])),
        RawType::I16 => i32::from(i16::from_le_bytes([le[0], le[1]])),
        // The image slot is an i32; a u32 above i32::MAX saturates.
        RawType::U32 => i32::try_from(u32::from_le_bytes(le)).unwrap_or(i32::MAX),
        RawType::I32 => i32::from_le_bytes(le),
    }
}

/// Write an image slot into the signal, clamped to its type. Nothing is
/// written if it does not fit in `data`.
pub fn write(data: &mut [u8], at: Location, value: i32) {
    let (lo, hi) = at.ty.range();
    let value = value.clamp(lo, hi);
    let len = at.bytes();
    let Some(bytes) = data.get_mut(at.byte..at.byte + len) else {
        return;
    };
    if at.ty == RawType::Bool {
        let mask = 1 << (at.bit & 7);
        if value != 0 {
            bytes[0] |= mask;
        } else {
            bytes[0] &= !mask;
        }
    } else {
        // In range for the type, so the low `len` bytes carry it exactly.
        bytes.copy_from_slice(&value.to_le_bytes()[..len]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(byte: usize, bit: u8, ty: RawType) -> Location {
        Location { byte, bit, ty }
    }

    #[test]
    fn bits_are_set_and_cleared_alone() {
        let mut data = [0b1010_0000u8, 0];
        let b = at(0, 2, RawType::Bool);
        assert_eq!(read(&data, b), 0);
        write(&mut data, b, 1);
        assert_eq!(data, [0b1010_0100, 0]);
        assert_eq!(read(&data, b), 1);
        assert_eq!(read(&data, at(0, 7, RawType::Bool)), 1);
        // Any non-zero value is on.
        write(&mut data, at(1, 0, RawType::Bool), 5);
        assert_eq!(data[1], 1);
        write(&mut data, b, 0);
        assert_eq!(data, [0b1010_0000, 1]);
    }

    #[test]
    fn multi_byte_values_are_little_endian() {
        let mut data = [0u8; 8];
        write(&mut data, at(1, 0, RawType::I16), -2);
        assert_eq!(data[1..3], [0xfe, 0xff]);
        assert_eq!(read(&data, at(1, 0, RawType::I16)), -2);
        assert_eq!(read(&data, at(1, 0, RawType::U16)), 0xfffe);

        write(&mut data, at(4, 0, RawType::I32), 0x0102_0304);
        assert_eq!(data[4..], [4, 3, 2, 1]);
        assert_eq!(read(&data, at(4, 0, RawType::I32)), 0x0102_0304);

        write(&mut data, at(0, 0, RawType::I8), -1);
        assert_eq!((data[0], read(&data, at(0, 0, RawType::I8))), (0xff, -1));
        assert_eq!(read(&data, at(0, 0, RawType::U8)), 255);
    }

    #[test]
    fn values_are_clamped_to_the_type() {
        let mut data = [0u8; 4];
        write(&mut data, at(0, 0, RawType::I16), 40_000);
        assert_eq!(read(&data, at(0, 0, RawType::I16)), i32::from(i16::MAX));
        write(&mut data, at(0, 0, RawType::U16), -3);
        assert_eq!(read(&data, at(0, 0, RawType::U16)), 0);
        write(&mut data, at(2, 0, RawType::U8), 300);
        assert_eq!(data[2], 255);
        // A u32 above i32::MAX reads as i32::MAX.
        let data = [0xff; 4];
        assert_eq!(read(&data, at(0, 0, RawType::U32)), i32::MAX);
    }

    #[test]
    fn out_of_range_locations_are_harmless() {
        let mut data = [0xffu8; 2];
        assert_eq!(read(&data, at(1, 0, RawType::I16)), 0);
        write(&mut data, at(1, 0, RawType::I16), 0);
        assert_eq!(data, [0xff, 0xff]);
        assert_eq!(read(&data, at(9, 0, RawType::Bool)), 0);
    }

    #[test]
    fn fit_and_alignment() {
        assert!(at(1, 0, RawType::I16).fits(3));
        assert!(!at(2, 0, RawType::I16).fits(3));
        assert!(!at(0, 4, RawType::U8).fits(3));
        assert!(at(2, 7, RawType::Bool).fits(3));
        assert!(!at(3, 0, RawType::Bool).fits(3));
    }
}
