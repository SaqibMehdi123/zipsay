//! What Zipsay and its driver say to each other over private pipes.
//!
//! There are two ways in. Batches use one pipe, while permission and stop use
//! another, so a stop never queues behind work.

use std::fmt;
use std::io::{self, Read, Write};
use std::time::Duration;

use crate::answer::{CannotAct, CannotLook, Proof, Towards};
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

/// The longest text that may be sent, in bytes.
pub const LONGEST_TEXT: usize = 1 << 20;
/// Apps can give a thing a whole book as its name. The rest is cut off.
pub const LONGEST_NAME: usize = 4096;
/// More things than this are never sent.
pub const MOST_THINGS: usize = 5000;

#[derive(Clone, PartialEq, Eq)]
pub struct Request {
    /// A number of its own. A look is remembered by it.
    pub id: u32,
    pub task: Task,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Task {
    /// Send exactly this.
    Send(Batch),
    Look {
        window: u64,
        /// Take longer, and look inside everything.
        thorough: bool,
    },
    /// Do something with a thing that was seen in one of the last few looks. The
    /// driver first makes sure that it's still the same thing.
    Act {
        /// The request that saw it.
        look: u32,
        /// Its place in [`Scene::things`].
        which: u32,
        action: Action,
    },
    /// Choose a cell in Excel, or type a text into it.
    Cell {
        window: u64,
        address: String,
        text: Option<String>,
    },
}

#[derive(Clone, PartialEq, Eq)]
pub enum Action {
    Press,
    /// Replace everything in a text box.
    Fill(String),
    /// The same, but with the keyboard.
    Type(String),
    Scroll(Towards),
    /// With the mouse.
    Click(Button),
    /// With the mouse.
    Wheel(Towards),
}

/// The answer to [`Reply::MaySend`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Permit {
    pub id: u32,
    pub yes: bool,
}

/// One thing in a window.
#[derive(Clone, PartialEq, Eq)]
pub struct Thing {
    /// What it is inside of, as a place in [`Scene::things`].
    pub parent: Option<u32>,
    /// What it is, such as 50000 for a button, in Windows' own numbers.
    pub kind: i32,
    pub name: String,
    /// Left, top, right and bottom, in real screen pixels.
    pub area: [i32; 4],
    pub enabled: bool,
    pub focused: bool,
    /// A password box.
    pub secret: bool,
}

/// Leaves out the name, so that a log can't show what's on the screen.
impl fmt::Debug for Thing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Thing")
            .field("kind", &self.kind)
            .field("name", &"hidden")
            .finish_non_exhaustive()
    }
}

/// What a window looks like to us.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scene {
    pub things: Vec<Thing>,
    /// Which cells of a sheet in Excel are in view, such as "$A$1:$T$25".
    pub cells: Option<String>,
    /// A thorough look would look inside more things.
    pub closed: bool,
    /// False when there may be more.
    pub complete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Acted {
    pub proof: Proof,
    /// The window as it is now, if finding out took a new look. The next action
    /// can use it, with the number of this request.
    pub now: Option<Scene>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Outcome {
    /// Windows accepted the input. Whether it worked still has to be checked.
    Sent,
    /// The driver had no permission, so it did nothing.
    NotAllowed,
    /// Windows refused some or all of it.
    Refused,
}

impl Outcome {
    /// In order, for sending them as a number.
    pub const ALL: &[Self] = &[Self::Sent, Self::NotAllowed, Self::Refused];
}

#[derive(Clone, PartialEq, Eq)]
pub enum Reply {
    /// It has started, and listens for permission and stops.
    Ready,
    Finished {
        id: u32,
        outcome: Outcome,
    },
    /// It wants to send this as a part of its task, and waits for a [`Permit`].
    /// Afterwards it says how that went with [`Reply::Finished`].
    MaySend {
        id: u32,
        batch: Batch,
    },
    Looked {
        id: u32,
        result: Result<Scene, CannotLook>,
    },
    Acted {
        id: u32,
        result: Result<Acted, CannotAct>,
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

/// Reads one of a few words that were sent as a number.
fn word<T: Copy>(from: &mut impl Read, all: &[T]) -> io::Result<T> {
    let [place] = read(from)?;
    let word = all.get(usize::from(place)).copied();
    word.ok_or_else(|| bad("unknown word"))
}

fn yes_or_no(from: &mut impl Read) -> io::Result<bool> {
    word(from, &[false, true])
}

fn number(from: &mut impl Read) -> io::Result<u32> {
    read(from).map(u32::from_le_bytes)
}

fn signed(from: &mut impl Read) -> io::Result<i32> {
    read(from).map(i32::from_le_bytes)
}

fn put_text(bytes: &mut Vec<u8>, text: &str) {
    bytes.extend((text.len() as u32).to_le_bytes());
    bytes.extend(text.as_bytes());
}

/// Checks the length before making room for it.
fn text(from: &mut impl Read, longest: usize) -> io::Result<String> {
    let length = number(from)? as usize;
    if length > longest {
        return Err(bad("too long a text"));
    }
    let mut bytes = vec![0; length];
    from.read_exact(&mut bytes)?;
    String::from_utf8(bytes).map_err(|_| bad("broken text"))
}

/// The beginning of a text, without cutting a letter in half.
fn beginning(text: &str, longest: usize) -> &str {
    let mut end = text.len().min(longest);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn put_batch(bytes: &mut Vec<u8>, batch: &Batch) {
    let inputs = batch.inputs();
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
}

fn batch(from: &mut impl Read) -> io::Result<Batch> {
    let [count] = read(from)?;
    let mut inputs = Vec::new();
    for _ in 0..count {
        let [kind] = read(from)?;
        let (a, b) = (signed(from)?, signed(from)?);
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
    Batch::new(inputs).map_err(|_| bad("unsafe batch"))
}

fn put_scene(bytes: &mut Vec<u8>, scene: &Scene) {
    let things = &scene.things[..scene.things.len().min(MOST_THINGS)];
    bytes.push(scene.closed.into());
    bytes.push((scene.complete && things.len() == scene.things.len()).into());
    bytes.push(scene.cells.is_some().into());
    if let Some(cells) = &scene.cells {
        put_text(bytes, beginning(cells, LONGEST_NAME));
    }
    bytes.extend((things.len() as u32).to_le_bytes());
    for thing in things {
        bytes.extend(thing.parent.unwrap_or(u32::MAX).to_le_bytes());
        bytes.extend(thing.kind.to_le_bytes());
        for side in thing.area {
            bytes.extend(side.to_le_bytes());
        }
        bytes.extend([thing.enabled, thing.focused, thing.secret].map(u8::from));
        put_text(bytes, beginning(&thing.name, LONGEST_NAME));
    }
}

fn scene(from: &mut impl Read) -> io::Result<Scene> {
    let (closed, complete) = (yes_or_no(from)?, yes_or_no(from)?);
    let has_cells = yes_or_no(from)?;
    let cells = has_cells.then(|| text(from, LONGEST_NAME)).transpose()?;
    let count = number(from)?;
    if count as usize > MOST_THINGS {
        return Err(bad("too many things"));
    }
    let mut things = Vec::new();
    for _ in 0..count {
        let parent = Some(number(from)?).filter(|parent| *parent != u32::MAX);
        if parent.is_some_and(|parent| parent >= count) {
            return Err(bad("inside of nothing"));
        }
        things.push(Thing {
            parent,
            kind: signed(from)?,
            area: [signed(from)?, signed(from)?, signed(from)?, signed(from)?],
            enabled: yes_or_no(from)?,
            focused: yes_or_no(from)?,
            secret: yes_or_no(from)?,
            name: text(from, LONGEST_NAME)?,
        });
    }
    Ok(Scene {
        things,
        cells,
        closed,
        complete,
    })
}

fn send(to: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    to.write_all(bytes)?;
    to.flush()
}

impl Permit {
    pub fn write_to(self, to: &mut impl Write) -> io::Result<()> {
        let mut bytes = vec![PERMIT, self.yes.into()];
        bytes.extend(self.id.to_le_bytes());
        send(to, &bytes)
    }

    pub fn read_from(from: &mut impl Read) -> io::Result<Self> {
        if read(from)? != [PERMIT] {
            return Err(bad("not a permit"));
        }
        let yes = yes_or_no(from)?;
        let id = number(from)?;
        Ok(Self { id, yes })
    }
}

/// Not the number of any task, so that one is never taken for the other.
const PERMIT: u8 = 100;

impl Request {
    pub fn write_to(&self, to: &mut impl Write) -> io::Result<()> {
        let mut bytes = Vec::new();
        match &self.task {
            Task::Send(batch) => {
                bytes.push(1);
                put_batch(&mut bytes, batch);
            }
            Task::Look { window, thorough } => {
                bytes.push(2);
                bytes.extend(window.to_le_bytes());
                bytes.push((*thorough).into());
            }
            Task::Act {
                look,
                which,
                action,
            } => {
                bytes.push(3);
                bytes.extend(look.to_le_bytes());
                bytes.extend(which.to_le_bytes());
                match action {
                    Action::Press => bytes.push(1),
                    Action::Fill(text) => {
                        bytes.push(2);
                        put_text(&mut bytes, text);
                    }
                    Action::Type(text) => {
                        bytes.push(3);
                        put_text(&mut bytes, text);
                    }
                    Action::Scroll(towards) => bytes.extend([4, *towards as u8]),
                    Action::Click(Button::Left) => bytes.push(5),
                    Action::Click(Button::Right) => bytes.push(6),
                    Action::Wheel(towards) => bytes.extend([7, *towards as u8]),
                }
            }
            Task::Cell {
                window,
                address,
                text,
            } => {
                bytes.push(4);
                bytes.extend(window.to_le_bytes());
                put_text(&mut bytes, address);
                bytes.push(text.is_some().into());
                if let Some(text) = text {
                    put_text(&mut bytes, text);
                }
            }
        }
        bytes.extend(self.id.to_le_bytes());
        send(to, &bytes)
    }

    /// Reads and checks a request. The driver trusts nothing it is sent.
    pub fn read_from(from: &mut impl Read) -> io::Result<Self> {
        let [kind] = read(from)?;
        let task = match kind {
            1 => Task::Send(batch(from)?),
            2 => Task::Look {
                window: read(from).map(u64::from_le_bytes)?,
                thorough: yes_or_no(from)?,
            },
            3 => Task::Act {
                look: number(from)?,
                which: number(from)?,
                action: match read(from)? {
                    [1] => Action::Press,
                    [2] => Action::Fill(text(from, LONGEST_TEXT)?),
                    [3] => Action::Type(text(from, LONGEST_TEXT)?),
                    [4] => Action::Scroll(word(from, Towards::ALL)?),
                    [5] => Action::Click(Button::Left),
                    [6] => Action::Click(Button::Right),
                    [7] => Action::Wheel(word(from, Towards::ALL)?),
                    _ => return Err(bad("unknown action")),
                },
            },
            4 => Task::Cell {
                window: read(from).map(u64::from_le_bytes)?,
                address: text(from, LONGEST_NAME)?,
                text: if yes_or_no(from)? {
                    Some(text(from, LONGEST_TEXT)?)
                } else {
                    None
                },
            },
            _ => return Err(bad("unknown task")),
        };
        let id = number(from)?;
        Ok(Self { id, task })
    }
}

impl Reply {
    pub fn write_to(&self, to: &mut impl Write) -> io::Result<()> {
        let mut bytes = Vec::new();
        match self {
            Self::Stopped => bytes.push(0),
            Self::Ready => bytes.push(1),
            Self::Finished { id, outcome } => {
                bytes.extend([2, *outcome as u8]);
                bytes.extend(id.to_le_bytes());
            }
            Self::MaySend { id, batch } => {
                bytes.push(3);
                put_batch(&mut bytes, batch);
                bytes.extend(id.to_le_bytes());
            }
            Self::Looked { id, result } => {
                bytes.push(4);
                match result {
                    Ok(scene) => {
                        bytes.push(1);
                        put_scene(&mut bytes, scene);
                    }
                    Err(error) => bytes.extend([0, *error as u8]),
                }
                bytes.extend(id.to_le_bytes());
            }
            Self::Acted { id, result } => {
                bytes.push(5);
                match result {
                    Ok(Acted { proof, now }) => {
                        bytes.extend([1, *proof as u8, now.is_some().into()]);
                        if let Some(now) = now {
                            put_scene(&mut bytes, now);
                        }
                    }
                    Err(error) => bytes.extend([0, *error as u8]),
                }
                bytes.extend(id.to_le_bytes());
            }
        }
        send(to, &bytes)
    }

    pub fn read_from(from: &mut impl Read) -> io::Result<Self> {
        Ok(match read(from)? {
            [0] => Self::Stopped,
            [1] => Self::Ready,
            [2] => {
                let outcome = word(from, Outcome::ALL)?;
                let id = number(from)?;
                Self::Finished { id, outcome }
            }
            [3] => {
                let batch = batch(from)?;
                let id = number(from)?;
                Self::MaySend { id, batch }
            }
            [4] => {
                let result = if yes_or_no(from)? {
                    Ok(scene(from)?)
                } else {
                    Err(word(from, CannotLook::ALL)?)
                };
                let id = number(from)?;
                Self::Looked { id, result }
            }
            [5] => {
                let result = if yes_or_no(from)? {
                    let proof = word(from, Proof::ALL)?;
                    let has_scene = yes_or_no(from)?;
                    let now = has_scene.then(|| scene(from)).transpose()?;
                    Ok(Acted { proof, now })
                } else {
                    Err(word(from, CannotAct::ALL)?)
                };
                let id = number(from)?;
                Self::Acted { id, result }
            }
            _ => return Err(bad("unknown reply")),
        })
    }
}
