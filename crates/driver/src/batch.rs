//! Input that is sent in one go and never leaves anything held down.

/// As the person knows them. Windows can swap the two for left-handed people.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
}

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
    /// Puts the pointer on this spot, in real screen pixels.
    MoveTo {
        x: i32,
        y: i32,
    },
    /// Presses the button and lets go of it again.
    Click(Button),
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
    /// It clicks without saying where.
    ClicksAnywhere,
}

/// What a batch presses, for letting go of it after a sudden stop.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Pressed {
    pub keys: Vec<u16>,
    pub buttons: Vec<Button>,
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
        let mut aimed = false;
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
                Input::MoveTo { .. } => aimed = true,
                Input::MoveBy { .. } => aimed = false,
                Input::Click(_) if !aimed => return Err(BadBatch::ClicksAnywhere),
                Input::Click(_) | Input::Wheel(_) | Input::SideWheel(_) => {}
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

    pub fn pressed(&self) -> Pressed {
        let mut pressed = Pressed::default();
        for input in &self.0 {
            match *input {
                Input::KeyDown(key) => pressed.keys.push(key),
                Input::Click(button) if !pressed.buttons.contains(&button) => {
                    pressed.buttons.push(button);
                }
                _ => {}
            }
        }
        pressed
    }
}
