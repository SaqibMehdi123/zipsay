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
    /// Types one piece of a text, whatever keyboard the person has. Most letters
    /// are one piece, and an emoji is two.
    Letter(u16),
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
    /// A letter that isn't text, such as a line break or half an emoji, or one
    /// that would become a shortcut because a key is down.
    NotText,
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

/// Whether these are all text. Two halves of an emoji must follow each other
/// directly, or the app shows two broken characters.
fn are_text(inputs: &[Input]) -> bool {
    let mut half_open = false;
    for input in inputs {
        let Input::Letter(unit) = *input else {
            if half_open {
                return false;
            }
            continue;
        };
        let does_something = matches!(unit, 0..=0x1F | 0x7F..=0x9F | 0x2028 | 0x2029);
        let second_half = matches!(unit, 0xDC00..=0xDFFF);
        if does_something || second_half != half_open {
            return false;
        }
        half_open = matches!(unit, 0xD800..=0xDBFF);
    }
    !half_open
}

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
        if !are_text(&inputs) {
            return Err(BadBatch::NotText);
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
                Input::Letter(_) if !down.is_empty() => return Err(BadBatch::NotText),
                Input::Letter(_) | Input::Click(_) | Input::Wheel(_) | Input::SideWheel(_) => {}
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
