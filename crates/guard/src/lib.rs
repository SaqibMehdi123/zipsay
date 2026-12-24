//! Notices when a person takes over, so Zipsay can get out of the way.
//!
//! This is plain logic with no Windows calls, which means every rule can be
//! tested by replaying events.
//!
//! Two ideas matter most:
//!
//! - **Watch events, never key state.** Some keyboards report a key as held
//!   forever, so asking "is any key down?" gives wrong answers.
//! - **Our own input carries a tag.** Anything without it counts as a person,
//!   including on-screen keyboards and remote control tools.
//!
//! This is not protection against malware, which could copy the tag. The stop
//! key works separately and doesn't depend on anything here.

mod event;
mod takeover;

pub use event::{Button, Event, Held, Key, Kind, Millis, Point, Source, Tag};
pub use takeover::{Detector, Rule, Settings, State};
