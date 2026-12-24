//! Decides when a person has taken over.

use std::collections::VecDeque;

use crate::event::{Event, Held, Key, Kind, Millis, Point, Source};

/// Limits that decide what counts. The defaults are first guesses and will be
/// tuned with recordings from real computers.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    /// How far the pointer must end up from where it was. Scale it for the screen.
    pub move_distance: u32,
    /// How quickly it has to cover that distance.
    pub move_window: Millis,
    /// How many separate movements that must take.
    pub move_events: usize,
    /// How long a lone Ctrl, Shift, Alt or Windows key may hold things up
    /// before we pause properly and say so.
    pub modifier_limit: Millis,
    /// How long an announced event may take to arrive without its tag.
    pub expect_window: Millis,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            move_distance: 24,
            move_window: 300,
            move_events: 3,
            modifier_limit: 3_000,
            expect_window: 250,
        }
    }
}

/// Which rule noticed the person. Safe to log: it never says which key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    Key,
    Button,
    Wheel,
    Movement,
    ModifierHeld,
}

/// What Zipsay may do right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The keys that started the task aren't all released yet. Send nothing.
    WaitingForRelease,
    /// Go ahead.
    Clear,
    /// A modifier is down, so our letters could turn into shortcuts. Send nothing.
    Hold,
    /// A person took over. Send nothing until they choose to continue.
    TakenOver(Rule),
}

/// Watches input while a task runs.
///
/// Once it reports [`State::TakenOver`] it stays that way. Continuing means
/// making a new detector, so nothing can resume by accident.
#[derive(Debug)]
pub struct Detector {
    settings: Settings,
    starting: Vec<Held>,
    modifiers: Vec<(Key, Millis)>,
    pointer: Point,
    device_moves: Track,
    injected_moves: Track,
    expected: VecDeque<(Millis, Kind)>,
    recognised: usize,
    taken_over: Option<Rule>,
}

impl Detector {
    /// `starting` lists the keys and buttons whose press began the task, as seen
    /// in events. Never fill it by asking Windows which keys are down.
    pub fn new(settings: Settings, pointer: Point, starting: Vec<Held>) -> Self {
        Self {
            settings,
            starting,
            modifiers: Vec::new(),
            pointer,
            device_moves: Track::default(),
            injected_moves: Track::default(),
            expected: VecDeque::new(),
            recognised: 0,
            taken_over: None,
        }
    }

    /// Announces an event just before we send it.
    ///
    /// Some mouse and touchpad drivers pass our input on without its tag. An
    /// announcement excuses one identical event. Where the tag survives, that is
    /// our own event, so nothing is left over to hide a person's.
    pub fn expect(&mut self, now: Millis, kind: Kind) {
        self.forget_old_announcements(now);
        self.expected.push_back((now, kind));
    }

    /// Call this when announced events weren't sent after all, so that they
    /// can't excuse anything else.
    pub fn forget_announcements(&mut self) {
        self.expected.clear();
    }

    /// How many announced events have come past so far. If this stays behind,
    /// we aren't seeing all input, and wouldn't notice a person either.
    pub fn recognised(&self) -> usize {
        self.recognised
    }

    fn forget_old_announcements(&mut self, now: Millis) {
        let window = self.settings.expect_window;
        self.expected
            .retain(|&(at, _)| now.saturating_sub(at) <= window);
    }

    fn is_ours(&mut self, event: Event) -> bool {
        // A real device never sends our input, however similar it looks.
        if event.source == Source::Device {
            return false;
        }
        self.forget_old_announcements(event.at);
        let announced = self.expected.iter().position(|&(_, k)| k == event.kind);
        if let Some(index) = announced {
            self.expected.remove(index);
            self.recognised += 1;
        }
        event.source == Source::Ours || announced.is_some()
    }

    /// Takes in one event and returns what Zipsay may do now.
    pub fn observe(&mut self, event: Event) -> State {
        let moved = self.follow_pointer(event.kind);
        if !self.is_ours(event)
            && let Some(rule) = self.judge(event, moved)
        {
            self.taken_over.get_or_insert(rule);
        }
        self.state(event.at)
    }

    /// What Zipsay may do at this moment. Call it before every action too,
    /// because a held modifier runs out of time without a new event.
    pub fn state(&mut self, now: Millis) -> State {
        let limit = self.settings.modifier_limit;
        let too_long = |since: Millis| now.saturating_sub(since) >= limit;
        if self.modifiers.iter().any(|&(_, since)| too_long(since)) {
            self.taken_over.get_or_insert(Rule::ModifierHeld);
        }
        match self.taken_over {
            Some(rule) => State::TakenOver(rule),
            None if !self.starting.is_empty() => State::WaitingForRelease,
            None if !self.modifiers.is_empty() => State::Hold,
            None => State::Clear,
        }
    }

    /// Keeps track of the pointer, including our own moves, so that a person's
    /// next small movement isn't mistaken for a big one.
    fn follow_pointer(&mut self, kind: Kind) -> (i64, i64) {
        let Kind::Move(to) = kind else { return (0, 0) };
        let from = std::mem::replace(&mut self.pointer, to);
        (
            i64::from(to.x) - i64::from(from.x),
            i64::from(to.y) - i64::from(from.y),
        )
    }

    fn judge(&mut self, event: Event, moved: (i64, i64)) -> Option<Rule> {
        // Releases never count, but they must always be noticed.
        match event.kind {
            Kind::KeyUp(key) => {
                self.starting.retain(|held| *held != Held::Key(key));
                self.modifiers.retain(|(held, _)| *held != key);
                return None;
            }
            Kind::ButtonUp(button) => {
                self.starting.retain(|held| *held != Held::Button(button));
                return None;
            }
            _ => {}
        }
        if event.on_our_window {
            return None;
        }
        match event.kind {
            Kind::KeyDown(key) if self.starting.contains(&Held::Key(key)) => None,
            Kind::KeyDown(key) if key.is_silent() => None,
            Kind::KeyDown(key) if key.is_modifier() => {
                if !self.modifiers.iter().any(|(held, _)| *held == key) {
                    self.modifiers.push((key, event.at));
                }
                None
            }
            Kind::KeyDown(_) => Some(Rule::Key),
            Kind::ButtonDown(_) => Some(Rule::Button),
            Kind::Wheel(_) | Kind::SideWheel(_) => Some(Rule::Wheel),
            Kind::Move(_) => {
                // Kept apart so that one jump made by another program can't add
                // to the shaking of a jittery mouse.
                let track = match event.source {
                    Source::Device => &mut self.device_moves,
                    _ => &mut self.injected_moves,
                };
                track
                    .add(event.at, moved, &self.settings)
                    .then_some(Rule::Movement)
            }
            Kind::KeyUp(_) | Kind::ButtonUp(_) => None,
        }
    }
}

/// Recent movement from one kind of source, with a running total so that very
/// fast mice cost nothing extra.
#[derive(Debug, Default)]
struct Track {
    moves: VecDeque<(Millis, i64, i64)>,
    total: (i64, i64),
}

impl Track {
    /// Adds a movement. True when the pointer has really gone somewhere.
    fn add(&mut self, at: Millis, (dx, dy): (i64, i64), settings: &Settings) -> bool {
        self.moves.push_back((at, dx, dy));
        self.total.0 += dx;
        self.total.1 += dy;
        while let Some(&(then, old_dx, old_dy)) = self.moves.front() {
            if at.saturating_sub(then) <= settings.move_window {
                break;
            }
            self.moves.pop_front();
            self.total.0 -= old_dx;
            self.total.1 -= old_dy;
        }
        let far = i128::from(settings.move_distance).pow(2);
        let gone = i128::from(self.total.0).pow(2) + i128::from(self.total.1).pow(2);
        self.moves.len() >= settings.move_events && gone >= far
    }
}
