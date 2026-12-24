//! Input that is sent in one go and never leaves anything held down.

/// One thing to send.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Input {
    KeyDown(u16),
    KeyUp(u16),
    /// Moves the pointer from where it is now.
    MoveBy {
        dx: i32,
        dy: i32,
    },
    /// 120 is one notch. Positive scrolls up.
    Wheel(i32),
    /// 120 is one notch. Positive scrolls right.
    SideWheel(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadBatch {
    Empty,
    TooLong,
    /// A key would still be down at the end.
    LeavesKeyDown,
    /// A key is released that this batch never pressed, or pressed twice.
    Unmatched,
}

/// A checked group of inputs. Every key it presses is also released.
#[derive(Clone, PartialEq, Eq)]
pub struct Batch(Vec<Input>);

impl Batch {
    /// Small enough that a stop never waits long for a batch to finish.
    pub const MAX: usize = 64;

    pub fn new(inputs: Vec<Input>) -> Result<Self, BadBatch> {
        if inputs.is_empty() {
            return Err(BadBatch::Empty);
        }
        if inputs.len() > Self::MAX {
            return Err(BadBatch::TooLong);
        }
        let mut down = Vec::new();
        for input in &inputs {
            match *input {
                Input::KeyDown(key) if down.contains(&key) => return Err(BadBatch::Unmatched),
                Input::KeyDown(key) => down.push(key),
                Input::KeyUp(key) => match down.iter().position(|held| *held == key) {
                    Some(index) => {
                        down.remove(index);
                    }
                    None => return Err(BadBatch::Unmatched),
                },
                _ => {}
            }
        }
        if down.is_empty() {
            Ok(Self(inputs))
        } else {
            Err(BadBatch::LeavesKeyDown)
        }
    }

    pub fn inputs(&self) -> &[Input] {
        &self.0
    }

    /// Every key this batch presses.
    pub fn keys(&self) -> impl Iterator<Item = u16> + '_ {
        self.0.iter().filter_map(|input| match input {
            Input::KeyDown(key) => Some(*key),
            _ => None,
        })
    }
}
