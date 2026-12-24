//! Modbus RTU messages, from the Modbus organisation's public "MODBUS
//! Application Protocol" and "MODBUS over Serial Line" specifications: a
//! request made into bytes, and an answer checked against its request.
//!
//! The task cannot see the silence on the line that ends an RTU message, so
//! an answer's end is known from its function code and byte count.

/// Bytes of every request in this goal: address, function, two words, CRC.
/// It leaves the terminal in one piece.
pub const REQUEST: usize = 8;
/// The longest answer taken, so that a cycle's check has a bound.
pub const ANSWER: usize = 64;
/// The most registers one read may ask for.
pub const MAX_REGISTERS: u16 = ((ANSWER - 5) / 2) as u16;
/// The most coils or discrete inputs one read may ask for.
pub const MAX_BITS: u16 = ((ANSWER - 5) * 8) as u16;

const WRITE_REGISTER: u8 = 6;
const EXCEPTION: u8 = 0x80;

/// What a read asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Function {
    Coils,
    DiscreteInputs,
    HoldingRegisters,
    InputRegisters,
}

impl Function {
    fn code(self) -> u8 {
        match self {
            Self::Coils => 1,
            Self::DiscreteInputs => 2,
            Self::HoldingRegisters => 3,
            Self::InputRegisters => 4,
        }
    }

    fn is_bits(self) -> bool {
        matches!(self, Self::Coils | Self::DiscreteInputs)
    }

    /// The most values one read of this kind may ask for.
    pub fn max_count(self) -> u16 {
        if self.is_bits() {
            MAX_BITS
        } else {
            MAX_REGISTERS
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Read {
        function: Function,
        register: u16,
        /// 1 to [`Function::max_count`].
        count: u16,
    },
    Write {
        register: u16,
        value: u16,
    },
}

impl Request {
    /// The message that asks the instrument at `address`.
    pub fn encode(self, address: u8) -> [u8; REQUEST] {
        let (function, a, b) = match self {
            Self::Read {
                function,
                register,
                count,
            } => (function.code(), register, count),
            Self::Write { register, value } => (WRITE_REGISTER, register, value),
        };
        let ([a1, a0], [b1, b0]) = (a.to_be_bytes(), b.to_be_bytes());
        let [c0, c1] = crc(&[address, function, a1, a0, b1, b0]).to_le_bytes();
        [address, function, a1, a0, b1, b0, c0, c1]
    }

    /// What `bytes`, all that has come so far, is as an answer to this
    /// request. Bytes after a whole answer are not looked at.
    pub fn answer(self, address: u8, bytes: &[u8]) -> Answer {
        let (code, data) = match self {
            Self::Read {
                function, count, ..
            } if function.is_bits() => (function.code(), usize::from(count).div_ceil(8)),
            Self::Read {
                function, count, ..
            } => (function.code(), usize::from(count) * 2),
            Self::Write { .. } => (WRITE_REGISTER, 0),
        };
        let write = matches!(self, Self::Write { .. });
        let exception = bytes.get(1) == Some(&(code | EXCEPTION));
        // Nothing past the first byte that is wrong can be trusted, its
        // length least of all.
        if bytes.first().is_some_and(|b| *b != address)
            || bytes.get(1).is_some_and(|b| *b != code && !exception)
            || (!write && !exception && bytes.get(2).is_some_and(|b| usize::from(*b) != data))
        {
            return Answer::Malformed;
        }
        let length = match (exception, write) {
            (true, _) => 5,
            (false, true) => REQUEST,
            (false, false) => 5 + data,
        };
        let Some(message) = bytes.get(..length) else {
            return Answer::More;
        };
        let (body, check) = message.split_at(length - 2);
        if crc(body).to_le_bytes() != check {
            return Answer::BadCrc;
        }
        if exception {
            return Answer::Exception(body[2]);
        }
        // A write is answered with the request itself.
        if write && message != self.encode(address) {
            return Answer::Malformed;
        }
        Answer::Good
    }

    /// Value `n` of a good answer to this read: a register, or a bit as 0
    /// or 1. `bytes` must be what [`answer`](Self::answer) called good.
    pub fn value(self, bytes: &[u8], n: usize) -> Option<u16> {
        let Self::Read {
            function, count, ..
        } = self
        else {
            return None;
        };
        if n >= usize::from(count) {
            return None;
        }
        if function.is_bits() {
            let byte = bytes.get(3 + n / 8)?;
            return Some(u16::from(byte >> (n % 8) & 1));
        }
        let at = 3 + 2 * n;
        Some(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]))
    }
}

/// What the bytes so far are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The start of an answer; the rest has not come.
    More,
    /// Whole, checked, and the answer to this request.
    Good,
    /// The instrument refused the request, with its code.
    Exception(u8),
    BadCrc,
    /// Another address, function, or length than the request calls for.
    Malformed,
}

/// The CRC-16 of a Modbus message, sent low byte first.
pub fn crc(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0xffff, |crc, byte| {
        (0..8).fold(crc ^ u16::from(*byte), |crc, _| {
            (crc >> 1) ^ if crc & 1 != 0 { 0xa001 } else { 0 }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn read(function: Function, register: u16, count: u16) -> Request {
        Request::Read {
            function,
            register,
            count,
        }
    }

    fn with_crc(body: &[u8]) -> Vec<u8> {
        [body, &crc(body).to_le_bytes()].concat()
    }

    #[test]
    fn the_crc_is_the_published_one() {
        // The usual check value of CRC-16/MODBUS.
        assert_eq!(crc(b"123456789"), 0x4b37);
        assert_eq!(crc(&[]), 0xffff);
    }

    #[test]
    fn requests_as_bytes() {
        let holding = Function::HoldingRegisters;
        assert_eq!(
            read(holding, 0, 10).encode(1),
            [0x01, 0x03, 0x00, 0x00, 0x00, 0x0a, 0xc5, 0xcd]
        );
        assert_eq!(
            read(holding, 0x6b, 3).encode(0x11),
            [0x11, 0x03, 0x00, 0x6b, 0x00, 0x03, 0x76, 0x87]
        );
        // STOP for an E5CC at unit 1: `01 06 00 00 01 01` and its CRC.
        let stop = Request::Write {
            register: 0,
            value: 0x0101,
        };
        assert_eq!(stop.encode(1)[..6], [0x01, 0x06, 0x00, 0x00, 0x01, 0x01]);
        assert_eq!(crc(&stop.encode(1)), 0, "a message with its CRC gives 0");
        for (function, code) in [
            (Function::Coils, 1),
            (Function::DiscreteInputs, 2),
            (Function::InputRegisters, 4),
        ] {
            assert_eq!(read(function, 0, 1).encode(1)[1], code);
        }
    }

    #[test]
    fn a_read_of_registers_is_taken_when_it_is_whole() {
        let request = read(Function::HoldingRegisters, 0x6b, 3);
        let bytes = [
            0x11, 0x03, 0x06, 0xae, 0x41, 0x56, 0x52, 0x43, 0x40, 0x49, 0xad,
        ];
        for n in 0..bytes.len() {
            assert_eq!(request.answer(0x11, &bytes[..n]), Answer::More, "{n}");
        }
        assert_eq!(request.answer(0x11, &bytes), Answer::Good);
        let values: Vec<_> = (0..4).map(|n| request.value(&bytes, n)).collect();
        assert_eq!(values, [Some(0xae41), Some(0x5652), Some(0x4340), None]);
    }

    #[test]
    fn bits_come_lowest_first() {
        let request = read(Function::Coils, 0x13, 10);
        let bytes = with_crc(&[0x11, 0x01, 0x02, 0b0100_1101, 0b0000_0010]);
        assert_eq!(request.answer(0x11, &bytes), Answer::Good);
        let bits: Vec<_> = (0..10).filter_map(|n| request.value(&bytes, n)).collect();
        assert_eq!(bits, [1, 0, 1, 1, 0, 0, 1, 0, 0, 1]);
        assert_eq!(request.value(&bytes, 10), None);
    }

    #[test]
    fn a_write_is_answered_with_itself() {
        let request = Request::Write {
            register: 0x2103,
            value: 800,
        };
        let echo = request.encode(1);
        assert_eq!(request.answer(1, &echo[..7]), Answer::More);
        assert_eq!(request.answer(1, &echo), Answer::Good);
        let other = Request::Write {
            register: 0x2103,
            value: 801,
        };
        assert_eq!(request.answer(1, &other.encode(1)), Answer::Malformed);
        assert_eq!(request.value(&echo, 0), None);
    }

    #[test]
    fn what_is_not_the_answer_is_told_apart() {
        let request = read(Function::HoldingRegisters, 0, 2);
        let good = with_crc(&[1, 3, 4, 0, 10, 0, 20]);
        assert_eq!(request.answer(1, &good), Answer::Good);

        let mut bad = good.clone();
        bad[4] ^= 1;
        assert_eq!(request.answer(1, &bad), Answer::BadCrc);
        // Refused at the first byte that is wrong, without waiting.
        assert_eq!(request.answer(2, &good[..1]), Answer::Malformed);
        assert_eq!(request.answer(1, &[1, 4]), Answer::Malformed);
        assert_eq!(request.answer(1, &[1, 3, 6]), Answer::Malformed);

        let refused = with_crc(&[1, 0x83, 2]);
        assert_eq!(request.answer(1, &refused[..4]), Answer::More);
        assert_eq!(request.answer(1, &refused), Answer::Exception(2));
        let mut bad = refused;
        bad[2] = 3;
        assert_eq!(request.answer(1, &bad), Answer::BadCrc);
    }

    #[test]
    fn the_longest_reads_fit_an_answer() {
        for function in [Function::HoldingRegisters, Function::Coils] {
            let count = function.max_count();
            let data = if function.is_bits() {
                usize::from(count).div_ceil(8)
            } else {
                usize::from(count) * 2
            };
            let body = [&[1, function.code(), data as u8][..], &vec![0; data]].concat();
            let bytes = with_crc(&body);
            assert!(bytes.len() <= ANSWER);
            let request = read(function, 0, count);
            assert_eq!(request.answer(1, &bytes), Answer::Good);
        }
        assert_eq!((MAX_REGISTERS, MAX_BITS), (29, 472));
    }
}
