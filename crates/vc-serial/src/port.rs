//! A port: the terminal's handshake with the Modbus master on top.

use vc_device::BusTime;

use crate::{CHUNK, Handshake, Master};

/// What the cyclic task steps, twice a cycle with valid process data:
/// [`receive`](Self::receive) after the inputs are read, and
/// [`send`](Self::send) before the outputs are written, with the control
/// word and the data of [`handshake`](Self::handshake).
#[derive(Clone, Debug)]
pub struct Port {
    handshake: Handshake,
    /// The instruments: their values in, their outputs, their status.
    pub master: Master,
}

impl Port {
    pub fn new(master: Master) -> Self {
        Self {
            handshake: Handshake::new(),
            master,
        }
    }

    /// After a lost bus.
    pub fn reset(&mut self) {
        self.handshake.reset();
        self.master.reset();
    }

    pub fn receive(&mut self, now: BusTime, status: u16, input: &[u8; CHUNK]) {
        let bytes = self.handshake.step(now, status, input);
        self.master.receive(now, bytes, self.handshake.can_send());
    }

    pub fn send(&mut self, now: BusTime) {
        if self.handshake.can_send()
            && let Some(request) = self.master.request(now)
        {
            // Not refused: it can send, and a request is 13 bytes at
            // most. If it were, the request would time out.
            let _ = self.handshake.send(now, &request);
        }
    }

    /// For the outputs to write, and the port's own counters.
    pub fn handshake(&self) -> &Handshake {
        &self.handshake
    }
}
