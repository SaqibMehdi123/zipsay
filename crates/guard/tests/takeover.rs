//! Each test replays something that went wrong in a real app of this kind, or
//! something a person must always be able to do.

use zipsay_guard::{
    Button, Detector, Event, Held, Key, Kind, Point, Rule, Settings, Source, State, Tag,
};

const A: Key = Key(0x41);
const ENTER: Key = Key(0x0D);
const CTRL: Key = Key(0xA2);
const HANGUL: Key = Key(0x15);
const PLAY_PAUSE: Key = Key(0xB3);
const START: Point = Point { x: 500, y: 500 };

fn detector() -> Detector {
    Detector::new(Settings::default(), START, vec![])
}

fn event(at: u64, source: Source, kind: Kind) -> Event {
    Event {
        at,
        source,
        kind,
        on_our_window: false,
    }
}

fn at(x: i32, y: i32) -> Kind {
    Kind::Move(Point { x, y })
}

/// Small, repeatable random numbers, so a failure can be run again.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % sides
    }
}

// A person must always be able to take over.

#[test]
fn a_key_press_takes_over() {
    let state = detector().observe(event(0, Source::Device, Kind::KeyDown(A)));
    assert_eq!(state, State::TakenOver(Rule::Key));
}

#[test]
fn a_click_or_a_scroll_takes_over() {
    let click = Kind::ButtonDown(Button::Left);
    assert_eq!(
        detector().observe(event(0, Source::Device, click)),
        State::TakenOver(Rule::Button)
    );
    assert_eq!(
        detector().observe(event(0, Source::Device, Kind::Wheel(120))),
        State::TakenOver(Rule::Wheel)
    );
}

#[test]
fn on_screen_keyboards_and_remote_tools_count_as_a_person() {
    for kind in [
        Kind::KeyDown(A),
        Kind::ButtonDown(Button::Left),
        Kind::Wheel(120),
    ] {
        let state = detector().observe(event(0, Source::Injected, kind));
        assert!(matches!(state, State::TakenOver(_)), "{kind:?} was missed");
    }
}

#[test]
fn a_remote_person_is_noticed_while_we_are_typing() {
    let mut d = detector();
    for t in 0..100 {
        d.observe(event(t, Source::Ours, Kind::KeyDown(A)));
    }
    let state = d.observe(event(100, Source::Injected, Kind::KeyDown(A)));
    assert_eq!(state, State::TakenOver(Rule::Key));
}

#[test]
fn a_real_mouse_movement_takes_over() {
    let mut d = detector();
    d.observe(event(0, Source::Device, at(510, 500)));
    d.observe(event(10, Source::Device, at(520, 500)));
    let state = d.observe(event(20, Source::Device, at(530, 500)));
    assert_eq!(state, State::TakenOver(Rule::Movement));
}

#[test]
fn a_real_movement_is_noticed_while_we_move_the_pointer() {
    let mut d = detector();
    let mut state = State::Clear;
    for step in 1..=4u8 {
        let t = u64::from(step) * 20;
        let ours = i32::from(step) * 100;
        d.observe(event(t, Source::Ours, at(ours, 100)));
        state = d.observe(event(t + 5, Source::Device, at(ours + 10, 100)));
    }
    assert_eq!(state, State::TakenOver(Rule::Movement));
}

#[test]
fn it_works_on_a_screen_left_of_the_main_one() {
    let mut d = Detector::new(Settings::default(), Point { x: -1900, y: -40 }, vec![]);
    d.observe(event(0, Source::Device, at(-1910, -40)));
    d.observe(event(10, Source::Device, at(-1920, -40)));
    let state = d.observe(event(20, Source::Device, at(-1930, -40)));
    assert_eq!(state, State::TakenOver(Rule::Movement));
}

// It must not mistake itself, or a noisy device, for a person.

#[test]
fn nothing_we_send_ever_counts() {
    let mut d = detector();
    let mut dice = Dice(0x5EED);
    for t in 0..100_000 {
        let kind = match dice.roll(6) {
            0 => Kind::KeyDown(Key(dice.roll(256) as u32)),
            1 => Kind::KeyUp(Key(dice.roll(256) as u32)),
            2 => Kind::ButtonDown(Button::Left),
            3 => Kind::ButtonUp(Button::Left),
            4 => Kind::Wheel(120),
            _ => at(dice.roll(4000) as i32 - 2000, dice.roll(2000) as i32 - 1000),
        };
        assert_eq!(d.observe(event(t, Source::Ours, kind)), State::Clear);
    }
}

#[test]
fn a_jittery_mouse_is_ignored() {
    let mut d = detector();
    let mut dice = Dice(0xBEEF);
    for t in 0..100_000 {
        let x = 500 + dice.roll(9) as i32 - 4;
        let y = 500 + dice.roll(9) as i32 - 4;
        assert_eq!(d.observe(event(t, Source::Device, at(x, y))), State::Clear);
    }
}

#[test]
fn slow_drift_from_an_untouched_mouse_is_ignored() {
    let mut d = detector();
    for step in 1..=200 {
        let t = u64::from(step as u32) * 100;
        let state = d.observe(event(t, Source::Device, at(500 + step * 5, 500)));
        assert_eq!(state, State::Clear);
    }
}

#[test]
fn a_jittery_mouse_is_ignored_after_we_move_the_pointer() {
    let mut d = detector();
    d.observe(event(0, Source::Ours, at(1500, 900)));
    for t in 1..200 {
        let x = 1500 + i32::from(t % 2 == 0);
        assert_eq!(
            d.observe(event(t, Source::Device, at(x, 900))),
            State::Clear
        );
    }
}

#[test]
fn one_pointer_jump_by_another_program_is_ignored() {
    let mut d = detector();
    assert_eq!(
        d.observe(event(0, Source::Injected, at(1200, 40))),
        State::Clear
    );
    for t in 1..100 {
        let x = 1200 + i32::from(t % 2 == 0);
        assert_eq!(d.observe(event(t, Source::Device, at(x, 40))), State::Clear);
    }
}

#[test]
fn keys_that_type_nothing_are_ignored() {
    let mut d = detector();
    for (t, key) in [HANGUL, PLAY_PAUSE, HANGUL, PLAY_PAUSE]
        .into_iter()
        .enumerate()
    {
        let state = d.observe(event(t as u64, Source::Device, Kind::KeyDown(key)));
        assert_eq!(state, State::Clear);
    }
}

#[test]
fn clicking_confirm_with_a_shaky_hand_is_ignored() {
    let mut d = detector();
    let click = [
        at(520, 500),
        at(540, 500),
        at(560, 500),
        Kind::ButtonDown(Button::Left),
        Kind::ButtonUp(Button::Left),
    ];
    for (t, kind) in click.into_iter().enumerate() {
        let mut e = event(t as u64, Source::Device, kind);
        e.on_our_window = true;
        assert_eq!(d.observe(e), State::Clear);
    }
}

// Some drivers pass our input on without its tag.

/// Everything we might send, as announced and as it would come back.
const SENT: [Kind; 6] = [
    Kind::Wheel(-120),
    Kind::SideWheel(120),
    Kind::Move(Point { x: 900, y: 80 }),
    Kind::ButtonDown(Button::Left),
    Kind::ButtonUp(Button::Left),
    Kind::KeyDown(A),
];

#[test]
fn our_input_is_recognised_without_its_tag() {
    for kind in SENT {
        let mut d = detector();
        for round in 0..300 {
            d.expect(round * 20, kind);
            let state = d.observe(event(round * 20 + 8, Source::Injected, kind));
            assert_eq!(state, State::Clear, "{kind:?} was mistaken for a person");
        }
    }
}

#[test]
fn one_announcement_excuses_only_one_event() {
    let mut d = detector();
    d.expect(0, Kind::Wheel(-120));
    d.observe(event(5, Source::Injected, Kind::Wheel(-120)));
    let extra = d.observe(event(10, Source::Injected, Kind::Wheel(-120)));
    assert_eq!(extra, State::TakenOver(Rule::Wheel));
}

#[test]
fn a_remote_person_pressing_the_same_key_is_noticed_when_the_tag_works() {
    let mut d = detector();
    d.expect(0, Kind::KeyDown(A));
    d.observe(event(5, Source::Ours, Kind::KeyDown(A)));
    let person = d.observe(event(6, Source::Injected, Kind::KeyDown(A)));
    assert_eq!(person, State::TakenOver(Rule::Key));
}

#[test]
fn an_announcement_never_excuses_something_different() {
    let mut d = detector();
    d.expect(0, Kind::Wheel(-120));
    let state = d.observe(event(5, Source::Injected, Kind::Wheel(120)));
    assert_eq!(state, State::TakenOver(Rule::Wheel));
}

#[test]
fn an_announcement_never_excuses_a_real_device() {
    let mut d = detector();
    d.expect(0, Kind::KeyDown(A));
    let state = d.observe(event(5, Source::Device, Kind::KeyDown(A)));
    assert_eq!(state, State::TakenOver(Rule::Key));
}

#[test]
fn an_old_announcement_no_longer_counts() {
    let mut d = detector();
    d.expect(0, Kind::KeyDown(A));
    let state = d.observe(event(251, Source::Injected, Kind::KeyDown(A)));
    assert_eq!(state, State::TakenOver(Rule::Key));
}

// Starting a task and holding modifiers.

#[test]
fn the_enter_key_that_started_the_task_is_not_a_takeover() {
    let mut d = Detector::new(Settings::default(), START, vec![Held::Key(ENTER)]);
    assert_eq!(d.state(0), State::WaitingForRelease);
    let repeat = d.observe(event(30, Source::Device, Kind::KeyDown(ENTER)));
    assert_eq!(repeat, State::WaitingForRelease);
    let released = d.observe(event(60, Source::Device, Kind::KeyUp(ENTER)));
    assert_eq!(released, State::Clear);
    let again = d.observe(event(90, Source::Device, Kind::KeyDown(ENTER)));
    assert_eq!(again, State::TakenOver(Rule::Key));
}

#[test]
fn a_lone_modifier_waits_and_then_continues() {
    let mut d = detector();
    assert_eq!(
        d.observe(event(0, Source::Device, Kind::KeyDown(CTRL))),
        State::Hold
    );
    assert_eq!(
        d.observe(event(400, Source::Device, Kind::KeyDown(CTRL))),
        State::Hold
    );
    assert_eq!(
        d.observe(event(500, Source::Device, Kind::KeyUp(CTRL))),
        State::Clear
    );
}

#[test]
fn a_modifier_held_too_long_pauses_instead_of_hanging() {
    let mut d = detector();
    d.observe(event(0, Source::Device, Kind::KeyDown(CTRL)));
    assert_eq!(d.state(2_999), State::Hold);
    assert_eq!(d.state(3_000), State::TakenOver(Rule::ModifierHeld));
}

#[test]
fn our_own_key_release_does_not_free_the_persons_modifier() {
    let mut d = detector();
    d.observe(event(0, Source::Device, Kind::KeyDown(CTRL)));
    assert_eq!(
        d.observe(event(10, Source::Ours, Kind::KeyUp(CTRL))),
        State::Hold
    );
}

#[test]
fn a_takeover_lasts_until_the_person_continues() {
    let mut d = detector();
    d.observe(event(0, Source::Device, Kind::KeyDown(A)));
    d.observe(event(10, Source::Device, Kind::KeyUp(A)));
    assert_eq!(d.state(1_000_000), State::TakenOver(Rule::Key));
}

// Telling sources apart, and keeping secrets out of logs.

#[test]
fn only_tagged_and_injected_input_is_ours() {
    let tag = Tag(77);
    assert_eq!(Source::from_hook(true, 77, tag), Source::Ours);
    assert_eq!(Source::from_hook(true, 0, tag), Source::Injected);
    assert_eq!(Source::from_hook(false, 77, tag), Source::Device);
    assert_eq!(Source::from_hook(false, 0, tag), Source::Device);
}

#[test]
fn debug_output_never_shows_which_key() {
    let shown = format!("{:?}", event(0, Source::Device, Kind::KeyDown(Key(0x41))));
    assert!(shown.contains("hidden"));
    assert!(!shown.contains("65") && !shown.contains("41"));
}

#[test]
fn counts_only_announced_events_that_came_past() {
    let mut d = detector();
    d.expect(0, Kind::KeyDown(A));
    d.expect(0, Kind::KeyUp(A));
    assert_eq!(d.recognised(), 0);
    d.observe(event(1, Source::Ours, Kind::KeyDown(A)));
    assert_eq!(d.recognised(), 1);
    // Too late to be the one we announced.
    d.observe(event(1_000, Source::Ours, Kind::KeyUp(A)));
    assert_eq!(d.recognised(), 1);
}

#[test]
fn a_cancelled_announcement_excuses_nothing() {
    let mut d = detector();
    d.expect(0, Kind::KeyDown(A));
    d.forget_announcements();
    let state = d.observe(event(1, Source::Injected, Kind::KeyDown(A)));
    assert_eq!(state, State::TakenOver(Rule::Key));
}
