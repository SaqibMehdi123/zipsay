//! How a look or an action went. Zipsay and its driver both use these words.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CannotLook {
    /// The window has been closed.
    Gone,
    /// The app is stuck. Leave it alone and tell the person.
    NotAnswering,
    /// Zipsay was stopped.
    Stopped,
    /// Windows wouldn't let us.
    Refused,
}

/// What we saw afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Proof {
    /// Exactly what we wanted: the box holds the text, or the tick has changed.
    Seen,
    /// It arrived, but the app made something else of it. Excel turns "1/2" into
    /// a date, and many apps correct spelling.
    Altered,
    /// Something changed after it, but we can't tell whether that was us.
    SomethingChanged,
    /// Nothing changed, so we aren't sure that it did anything.
    Nothing,
}

/// Nothing was done, except perhaps after `NotAnswering` or `Stopped`. When
/// typing, a part of the text may already be there after any of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CannotAct {
    /// It isn't there any more.
    Gone,
    /// It is now something else than what we saw, so look again first.
    Changed,
    /// It is greyed out or read-only, or a dialog is in the way.
    Disabled,
    /// We never touch password boxes.
    Secret,
    /// It can't do this. The mouse or keyboard may still work.
    Unsupported,
    /// Something else is on top of it, so a click would land there.
    Covered,
    /// It is already scrolled all the way.
    AtTheEnd,
    NotAnswering,
    Stopped,
    Refused,
    /// The text has a line break or another character that does something.
    NotText,
    /// It isn't the address of a single cell in this sheet.
    NoSuchCell,
    /// What we'd type would end up in another place.
    KeyboardElsewhere,
    /// Somebody holds down Ctrl, Shift, Alt or the Windows key.
    KeyHeldDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Towards {
    Up,
    Down,
}

impl From<CannotLook> for CannotAct {
    fn from(error: CannotLook) -> Self {
        match error {
            CannotLook::Gone => Self::Gone,
            CannotLook::NotAnswering => Self::NotAnswering,
            CannotLook::Stopped => Self::Stopped,
            CannotLook::Refused => Self::Refused,
        }
    }
}

impl CannotLook {
    /// In order, for sending them as a number.
    pub const ALL: &[Self] = &[Self::Gone, Self::NotAnswering, Self::Stopped, Self::Refused];
}

impl Proof {
    /// In order, for sending them as a number.
    pub const ALL: &[Self] = &[
        Self::Seen,
        Self::Altered,
        Self::SomethingChanged,
        Self::Nothing,
    ];
}

impl CannotAct {
    /// In order, for sending them as a number.
    pub const ALL: &[Self] = &[
        Self::Gone,
        Self::Changed,
        Self::Disabled,
        Self::Secret,
        Self::Unsupported,
        Self::Covered,
        Self::AtTheEnd,
        Self::NotAnswering,
        Self::Stopped,
        Self::Refused,
        Self::NotText,
        Self::NoSuchCell,
        Self::KeyboardElsewhere,
        Self::KeyHeldDown,
    ];
}

impl Towards {
    /// In order, for sending them as a number.
    pub const ALL: &[Self] = &[Self::Up, Self::Down];
}
