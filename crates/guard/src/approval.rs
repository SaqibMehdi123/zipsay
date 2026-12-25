//! Decides when a press on "Yes" really counts.

use crate::event::Millis;

/// How much is at stake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    /// One press is enough.
    Normal,
    /// Hard to undo, so "Yes" has to be held down for a moment.
    Serious,
}

/// Why a press didn't count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The window has only just appeared, so this was probably meant for
    /// something else.
    TooSoon,
    /// A program sent it.
    NotAPerson,
    /// The text hasn't been scrolled to its end yet.
    Unread,
    /// It has to be held down longer.
    TooShort,
}

/// The "Yes" of one question. Make a new one for every question.
#[derive(Debug)]
pub struct Approval {
    weight: Weight,
    shown: Millis,
    last_seen: Millis,
    pressed: Option<Millis>,
}

impl Approval {
    /// Input this soon after the window appears doesn't count.
    pub const SETTLE: Millis = 700;
    pub const HOLD: Millis = 1_000;
    /// No answer for this long means no.
    pub const PATIENCE: Millis = 5 * 60_000;

    pub fn new(weight: Weight, now: Millis) -> Self {
        Self {
            weight,
            shown: now,
            last_seen: now,
            pressed: None,
        }
    }

    /// Whether "Yes" can be used now. A person only needs to wait and read.
    pub fn ready(&self, now: Millis, read_all: bool) -> Result<(), Refusal> {
        if now.saturating_sub(self.shown) < Self::SETTLE {
            Err(Refusal::TooSoon)
        } else if !read_all {
            Err(Refusal::Unread)
        } else {
            Ok(())
        }
    }

    /// "Yes" went down.
    pub fn press(&mut self, now: Millis, person: bool, read_all: bool) -> Result<(), Refusal> {
        self.pressed = None;
        if !person {
            return Err(Refusal::NotAPerson);
        }
        self.last_seen = now;
        self.ready(now, read_all)?;
        self.pressed = Some(now);
        Ok(())
    }

    /// "Yes" was let go. `Ok(true)` is an approval, and the only way to get one.
    /// `Ok(false)` means that no press came first.
    pub fn release(&mut self, now: Millis, person: bool) -> Result<bool, Refusal> {
        let Some(since) = self.pressed.take() else {
            return Ok(false);
        };
        if !person {
            return Err(Refusal::NotAPerson);
        }
        self.last_seen = now;
        match self.weight {
            Weight::Serious if now.saturating_sub(since) < Self::HOLD => Err(Refusal::TooShort),
            _ => Ok(true),
        }
    }

    /// The pointer or the focus moved away, so the press is off.
    pub fn cancel(&mut self) {
        self.pressed = None;
    }

    /// How far along a press is, from 0 to 1.
    pub fn progress(&self, now: Millis) -> f32 {
        match (self.pressed, self.weight) {
            (None, _) => 0.0,
            (Some(_), Weight::Normal) => 1.0,
            (Some(since), Weight::Serious) => {
                (now.saturating_sub(since) as f32 / Self::HOLD as f32).min(1.0)
            }
        }
    }

    /// The person is still reading, so give them more time.
    pub fn person_is_here(&mut self, now: Millis) {
        self.last_seen = now;
    }

    pub fn has_run_out(&self, now: Millis) -> bool {
        now.saturating_sub(self.last_seen) >= Self::PATIENCE
    }
}
