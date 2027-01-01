//! Modbus RTU messages, from the Modbus organisation's public "MODBUS
//! Application Protocol" and "MODBUS over Serial Line" specifications: a
//! request made into bytes, and an answer checked against its request.
//!
//! The task cannot see the silence on the line that ends an RTU message, so
//! an answer's end is known from its function code and byte count.

/// Bytes of the longest request, a write of two registers. It leaves the
/// terminal in one piece.
pub const REQUEST: usize = 13;
/// Bytes of every other request, and of the answer to any write: address,
/// function, two words, CRC.
const SHORT: usize = 8;
/// The longest answer taken, so that a cycle's check has a bound.
pub const ANSWER: usize = 64;
/// The most registers one read may ask for.
pub const MAX_REGISTERS: u16 = ((ANSWER - 5) / 2) as u16;
/// The most coils or discrete inputs one read may ask for.
pub const MAX_BITS: u16 = ((ANSWER - 5) * 8) as u16;

const WRITE_REGISTER: u8 = 6;
const WRITE_REGISTERS: u8 = 16;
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

/// What a write gives an instrument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    /// One register, with function 6.
    Word(u16),
    /// A register and the one after it, in one request with function 16, so
    /// that an instrument never has half a value.
    Pair([u16; 2]),
}

impl From<u16> for Value {
    fn from(word: u16) -> Self {
        Self::Word(word)
    }
}

/// A request as bytes, which it derefs to.
#[derive(Clone, Copy, Debug)]
pub struct Message {
    bytes: [u8; REQUEST],
    length: usize,
}

impl Message {
    /// `body`, of at most [`REQUEST`] less two bytes, with its CRC.
    fn new(body: &[u8]) -> Self {
        let mut bytes = [0; REQUEST];
        let length = body.len() + 2;
        bytes[..body.len()].copy_from_slice(body);
        bytes[body.len()..length].copy_from_slice(&crc(body).to_le_bytes());
        Self { bytes, length }
    }
}

impl std::ops::Deref for Message {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

impl<const N: usize> PartialEq<[u8; N]> for Message {
    fn eq(&self, other: &[u8; N]) -> bool {
        **self == other[..]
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
    /// `values` to `register` and the one after it.
    WritePair {
        register: u16,
        values: [u16; 2],
    },
}

impl Request {
    pub fn write(register: u16, value: Value) -> Self {
        match value {
            Value::Word(value) => Self::Write { register, value },
            Value::Pair(values) => Self::WritePair { register, values },
        }
    }

    /// The message that asks the instrument at `address`.
    pub fn encode(self, address: u8) -> Message {
        let (function, a, b) = match self {
            Self::Read {
                function,
                register,
                count,
            } => (function.code(), register, count),
            Self::Write { register, value } => (WRITE_REGISTER, register, value),
            Self::WritePair { register, .. } => (WRITE_REGISTERS, register, 2),
        };
        let ([a1, a0], [b1, b0]) = (a.to_be_bytes(), b.to_be_bytes());
        let head = [address, function, a1, a0, b1, b0];
        let Self::WritePair { values, .. } = self else {
            return Message::new(&head);
        };
        let [[v3, v2], [v1, v0]] = values.map(u16::to_be_bytes);
        Message::new(&[address, function, a1, a0, b1, b0, 4, v3, v2, v1, v0])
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
            Self::WritePair { .. } => (WRITE_REGISTERS, 0),
        };
        let write = matches!(self, Self::Write { .. } | Self::WritePair { .. });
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
            (false, true) => SHORT,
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
        // A write is answered with how its request begins: the register, and
        // the value, or how many registers.
        if write && body != &self.encode(address)[..body.len()] {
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
        // The example of Omron's manual H175, section 4-4-3: STOP, unit 1.
        let stop = Request::Write {
            register: 0,
            value: 0x0101,
        };
        assert_eq!(stop.encode(1), [1, 6, 0, 0, 1, 1, 0x49, 0x9a]);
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
    fn two_registers_are_written_in_one_message() {
        // The example of the Modbus organisation's specification, section
        // 6.12: 0x000a and 0x0102 to two registers from 0x0001.
        let request = Request::write(1, Value::Pair([0x000a, 0x0102]));
        let sent = request.encode(1);
        assert_eq!(sent.len(), REQUEST);
        assert_eq!(sent[..11], [1, 0x10, 0, 1, 0, 2, 4, 0x00, 0x0a, 0x01, 0x02]);
        assert_eq!(crc(&sent), 0);

        let good = with_crc(&[1, 0x10, 0, 1, 0, 2]);
        assert_eq!(request.answer(1, &good[..7]), Answer::More);
        assert_eq!(request.answer(1, &good), Answer::Good);
        for wrong in [[1, 0x10, 0, 2, 0, 2], [1, 0x10, 0, 1, 0, 1]] {
            assert_eq!(request.answer(1, &with_crc(&wrong)), Answer::Malformed);
        }
        let refused = with_crc(&[1, 0x90, 3]);
        assert_eq!(request.answer(1, &refused), Answer::Exception(3));
        // A line that hears itself does not make it look taken.
        assert_ne!(request.answer(1, &sent), Answer::Good);
        assert_eq!(request.value(&good, 0), None);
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
