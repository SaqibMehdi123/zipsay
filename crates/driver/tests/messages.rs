use zipsay_driver::batch::{BadBatch, Batch, Button, Input};
use zipsay_driver::protocol::{Control, Outcome, Reply, Request};

const A: u16 = 0x41;
const CTRL: u16 = 0x11;

fn why(inputs: Vec<Input>) -> Option<BadBatch> {
    Batch::new(inputs).err()
}

#[test]
fn a_batch_can_never_leave_a_key_down() {
    assert_eq!(why(vec![Input::KeyDown(A)]), Some(BadBatch::LeavesKeyDown));
    let half_a_shortcut = vec![Input::KeyDown(CTRL), Input::KeyDown(A), Input::KeyUp(A)];
    assert_eq!(why(half_a_shortcut), Some(BadBatch::LeavesKeyDown));
}

#[test]
fn a_batch_can_only_release_what_it_pressed() {
    assert_eq!(why(vec![Input::KeyUp(A)]), Some(BadBatch::Unmatched));
    let twice = vec![Input::KeyDown(A), Input::KeyDown(A), Input::KeyUp(A)];
    assert_eq!(why(twice), Some(BadBatch::Unmatched));
}

#[test]
fn a_click_must_say_where() {
    let click = Input::Click(Button::Left);
    let there = Input::MoveTo { x: 5, y: 5 };
    let nudge = Input::MoveBy { dx: 1, dy: 0 };
    assert_eq!(why(vec![click]), Some(BadBatch::ClicksAnywhere));
    assert_eq!(why(vec![click, there]), Some(BadBatch::ClicksAnywhere));
    assert_eq!(
        why(vec![there, nudge, click]),
        Some(BadBatch::ClicksAnywhere)
    );
    assert_eq!(why(vec![there, click, click]), None);
}

#[test]
fn a_batch_knows_what_to_let_go_of() {
    let batch = Batch::new(vec![
        Input::KeyDown(A),
        Input::KeyUp(A),
        Input::MoveTo { x: 5, y: 5 },
        Input::Click(Button::Right),
        Input::Click(Button::Right),
    ]);
    let pressed = batch.ok().unwrap().pressed();
    assert_eq!(pressed.keys, [A]);
    assert_eq!(pressed.buttons, [Button::Right]);
}

#[test]
fn letters_are_only_text() {
    let letters = |units: &[u16]| why(units.iter().copied().map(Input::Letter).collect());
    let (first, second) = (0xD83D, 0xDE00);
    assert_eq!(letters(&[0x61, first, second, 0x20]), None);
    for wrong in [
        &[0x0A][..],
        &[0x09],
        &[0x1B],
        &[0x2028],
        &[first],
        &[second],
        &[second, first],
        &[first, first, second],
        &[first, 0x61, second],
    ] {
        assert_eq!(letters(wrong), Some(BadBatch::NotText), "{wrong:x?}");
    }
    let between = [Input::Letter(first), Input::Wheel(1), Input::Letter(second)];
    assert_eq!(why(between.into()), Some(BadBatch::NotText));
    let shortcut = [
        Input::KeyDown(CTRL),
        Input::Letter(0x61),
        Input::KeyUp(CTRL),
    ];
    assert_eq!(why(shortcut.into()), Some(BadBatch::NotText));
}

#[test]
fn a_batch_is_never_empty_or_huge() {
    assert_eq!(why(vec![]), Some(BadBatch::Empty));
    assert_eq!(why(vec![Input::Wheel(1); Batch::MAX]), None);
    assert_eq!(
        why(vec![Input::Wheel(1); Batch::MAX + 1]),
        Some(BadBatch::TooLong)
    );
}

#[test]
fn messages_arrive_as_they_were_sent() {
    let inputs = vec![
        Input::KeyDown(CTRL),
        Input::KeyDown(A),
        Input::KeyUp(A),
        Input::KeyUp(CTRL),
        Input::MoveBy { dx: -5, dy: 1920 },
        Input::Wheel(-120),
        Input::SideWheel(120),
        Input::MoveTo { x: -1920, y: 7 },
        Input::Click(Button::Left),
        Input::Click(Button::Right),
        Input::Letter(0xD83D),
        Input::Letter(0xDE00),
    ];
    let request = Request {
        id: 70_000,
        batch: Batch::new(inputs).ok().unwrap(),
    };
    let mut bytes = Vec::new();
    request.write_to(&mut bytes).unwrap();
    assert!(Request::read_from(&mut bytes.as_slice()).unwrap() == request);

    let finished = |outcome| Reply::Finished {
        id: 70_000,
        outcome,
    };
    for reply in [
        Reply::Ready,
        Reply::Stopped,
        finished(Outcome::Sent),
        finished(Outcome::NotAllowed),
        finished(Outcome::Refused),
    ] {
        let mut bytes = Vec::new();
        reply.write_to(&mut bytes).unwrap();
        assert_eq!(Reply::read_from(&mut bytes.as_slice()).unwrap(), reply);
    }
    for control in [Control::Renew, Control::Stop] {
        let mut bytes = Vec::new();
        control.write_to(&mut bytes).unwrap();
        assert_eq!(Control::read_from(&mut bytes.as_slice()).unwrap(), control);
    }
}

#[test]
fn the_driver_refuses_an_unsafe_batch_even_if_it_is_sent_one() {
    // Request 1, one input: key down for "A", with no release.
    let bytes = [1, 0, 0, 0, 1, 1, 0x41, 0, 0, 0, 0, 0, 0, 0];
    assert!(Request::read_from(&mut bytes.as_slice()).is_err());
}

#[test]
fn garbage_and_cut_off_messages_are_errors() {
    assert!(Control::read_from(&mut [9].as_slice()).is_err());
    assert!(Reply::read_from(&mut [9, 0, 0, 0, 0].as_slice()).is_err());
    let mut bytes = Vec::new();
    let batch = Batch::new(vec![Input::Wheel(1)]).ok().unwrap();
    Request { id: 1, batch }.write_to(&mut bytes).unwrap();
    for length in 0..bytes.len() {
        assert!(Request::read_from(&mut &bytes[..length]).is_err());
    }
}
