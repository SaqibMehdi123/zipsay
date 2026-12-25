//! Zipsay's safety rules: noticing when a person takes over, and knowing when
//! they really said yes.
//!
//! This is plain logic with no Windows calls, which means every rule can be
//! tested by replaying events.
//!
//! Three ideas matter most:
//!
//! - **Watch events, never key state.** Some keyboards report a key as held
//!   forever, so asking "is any key down?" gives wrong answers.
//! - **Our own input carries a tag.** Anything without it counts as a person,
//!   including on-screen keyboards and remote control tools.
//! - **Some drivers remove the tag.** So we also announce each event before
//!   sending it, and one announcement excuses one identical event.
//!
//! This is not protection against malware, which could copy the tag. The stop
//! key works separately and doesn't depend on anything here.

mod approval;
mod event;
mod takeover;
mod text;

pub use approval::{Approval, Refusal, Weight};
pub use event::{Button, Event, Held, Key, Kind, Millis, Point, Source, Tag};
pub use takeover::{Detector, Rule, Settings, State};
pub use text::reveal;
