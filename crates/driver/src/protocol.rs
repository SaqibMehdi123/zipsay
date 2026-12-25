//! What Zipsay and its driver say to each other over private pipes.
//!
//! There are two ways in. Batches use one pipe, while permission and stop use
//! another, so a stop never queues behind work.

use std::io::{self, Read, Write};
use std::time::Duration;

use crate::batch::{Batch, Button, Input};

/// How long the driver may act after each permission.
pub const LEASE: Duration = Duration::from_millis(250);
/// How often Zipsay renews that permission.
pub const RENEW_EVERY: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// You may act for another [`LEASE`].
    Renew,
    /// Stop for good. This driver never acts again.
    Stop,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Request {
    pub id: u32,
    pub batch: Batch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Windows accepted the input. Whether it worked still has to be checked.
    Sent,
    /// The driver had no permission, so it did nothing.
    NotAllowed,
    /// Windows refused some or all of it.
    Refused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// It has started, and listens for permission and stops.
    Ready,
    Finished {
        id: u32,
        outcome: Outcome,
    },
    /// Nothing is running, nothing is held, and nothing more will be sent.
    Stopped,
}

fn bad(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

fn read<const N: usize>(from: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    from.read_exact(&mut bytes)?;
    Ok(bytes)
}

impl Control {
    pub fn write_to(self, to: &mut impl Write) -> io::Result<()> {
        to.write_all(&[match self {
            Self::Renew => 1,
            Self::Stop => 2,
        }])?;
        to.flush()
    }

    pub fn read_from(from: &mut impl Read) -> io::Result<Self> {
        match read::<1>(from)? {
            [1] => Ok(Self::Renew),
            [2] => Ok(Self::Stop),
            _ => Err(bad("unknown control message")),
        }
    }
}

impl Request {
    pub fn write_to(&self, to: &mut impl Write) -> io::Result<()> {
        let inputs = self.batch.inputs();
        let mut bytes = Vec::with_capacity(5 + inputs.len() * 9);
        bytes.extend(self.id.to_le_bytes());
        bytes.push(inputs.len() as u8);
        for input in inputs {
            let (kind, a, b) = match *input {
                Input::KeyDown(key) => (1, i32::from(key), 0),
                Input::KeyUp(key) => (2, i32::from(key), 0),
                Input::MoveBy { dx, dy } => (3, dx, dy),
                Input::Wheel(amount) => (4, amount, 0),
                Input::SideWheel(amount) => (5, amount, 0),
                Input::MoveTo { x, y } => (6, x, y),
                Input::Click(Button::Left) => (7, 0, 0),
                Input::Click(Button::Right) => (8, 0, 0),
                Input::Letter(unit) => (9, i32::from(unit), 0),
            };
            bytes.push(kind);
            bytes.extend(a.to_le_bytes());
            bytes.extend(b.to_le_bytes());
        }
        to.write_all(&bytes)?;
        to.flush()
    }

    /// Reads and checks a request. The driver trusts nothing it is sent.
    pub fn read_from(from: &mut impl Read) -> io::Result<Self> {
        let id = u32::from_le_bytes(read(from)?);
        let [count] = read(from)?;
        let mut inputs = Vec::new();
        for _ in 0..count {
            let [kind] = read(from)?;
            let a = i32::from_le_bytes(read(from)?);
            let b = i32::from_le_bytes(read(from)?);
            let key = || u16::try_from(a).map_err(|_| bad("bad key"));
            inputs.push(match kind {
                1 => Input::KeyDown(key()?),
                2 => Input::KeyUp(key()?),
                3 => Input::MoveBy { dx: a, dy: b },
                4 => Input::Wheel(a),
                5 => Input::SideWheel(a),
                6 => Input::MoveTo { x: a, y: b },
                7 => Input::Click(Button::Left),
                8 => Input::Click(Button::Right),
                9 => Input::Letter(key()?),
                _ => return Err(bad("unknown input")),
            });
        }
        let batch = Batch::new(inputs).map_err(|_| bad("unsafe batch"))?;
        Ok(Self { id, batch })
    }
}

impl Reply {
    pub fn write_to(self, to: &mut impl Write) -> io::Result<()> {
        let (kind, id) = match self {
            Self::Stopped => (0, 0),
            Self::Ready => (4, 0),
            Self::Finished { id, outcome } => match outcome {
                Outcome::Sent => (1, id),
                Outcome::NotAllowed => (2, id),
                Outcome::Refused => (3, id),
            },
        };
        let mut bytes = [kind, 0, 0, 0, 0];
        bytes[1..].copy_from_slice(&id.to_le_bytes());
        to.write_all(&bytes)?;
        to.flush()
    }

    pub fn read_from(from: &mut impl Read) -> io::Result<Self> {
        let [kind] = read(from)?;
        let id = u32::from_le_bytes(read(from)?);
        let outcome = match kind {
            0 => return Ok(Self::Stopped),
            1 => Outcome::Sent,
            2 => Outcome::NotAllowed,
            3 => Outcome::Refused,
            4 => return Ok(Self::Ready),
            _ => return Err(bad("unknown reply")),
        };
        Ok(Self::Finished { id, outcome })
    }
}
