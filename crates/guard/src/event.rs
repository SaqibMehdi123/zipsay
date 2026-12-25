//! What the detector is told about each input event.

use std::fmt;

/// Milliseconds on a clock that never goes backwards.
pub type Millis = u64;

/// A Windows virtual key code, or a letter that was sent without a key.
///
/// Its `Debug` output hides the code, so a log can never reveal what was typed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Key(pub u32);

impl Key {
    /// A program can send a letter itself instead of a key. Each one counts as a
    /// different key, so that ours can't be confused with somebody else's.
    pub fn letter(unit: u16) -> Self {
        Self(0x1_0000 | u32::from(unit))
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(hidden)")
    }
}

impl Key {
    /// Ctrl, Shift, Alt or the Windows key.
    pub(crate) fn is_modifier(self) -> bool {
        matches!(self.0, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
    }

    /// Keys that type nothing: input method, lock, volume, media and F13 to F24.
    /// Some keyboards report these as pressed when nobody touched them.
    pub(crate) fn is_silent(self) -> bool {
        matches!(
            self.0,
            0x14..=0x1A | 0x1C..=0x1F | 0x7C..=0x87 | 0x90 | 0x91 | 0xAD..=0xB3 | 0xE5
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
    Other(u16),
}

/// A key or button that was down when the task began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    Key(Key),
    Button(Button),
}

/// A pointer position. Screens left of or above the main one are negative.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

/// The random number we attach to our own input. New for every launch.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tag(pub usize);

/// Where an event came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Sent by Zipsay.
    Ours,
    /// Sent by another program, such as an on-screen keyboard or remote control.
    Injected,
    /// A real mouse, keyboard or touchpad.
    Device,
}

impl Source {
    /// Works out the source from what the Windows input hook reports.
    ///
    /// Our input is always injected, so a tag on a device event is a coincidence.
    pub fn from_hook(injected: bool, extra_info: usize, tag: Tag) -> Self {
        match (injected, extra_info == tag.0) {
            (true, true) => Self::Ours,
            (true, false) => Self::Injected,
            (false, _) => Self::Device,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    KeyDown(Key),
    KeyUp(Key),
    ButtonDown(Button),
    ButtonUp(Button),
    /// How far it turned. 120 is one notch.
    Wheel(i32),
    SideWheel(i32),
    Move(Point),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    pub at: Millis,
    pub source: Source,
    pub kind: Kind,
    /// True when one of Zipsay's own windows receives the event.
    pub on_our_window: bool,
}
