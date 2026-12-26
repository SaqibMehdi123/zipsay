use std::fmt::Debug;

use zipsay_driver::answer::{CannotAct, CannotLook, Proof, Towards};
use zipsay_driver::batch::{BadBatch, Batch, Button, Input};
use zipsay_driver::protocol::{
    Acted, Action, Control, LONGEST_NAME, LONGEST_TEXT, MOST_THINGS, Outcome, Permit, Reply,
    Request, Scene, Task, Thing,
};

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

fn bytes_of(request: &Request) -> Vec<u8> {
    let mut bytes = Vec::new();
    request.write_to(&mut bytes).unwrap();
    bytes
}

fn written(reply: &Reply) -> Vec<u8> {
    let mut bytes = Vec::new();
    reply.write_to(&mut bytes).unwrap();
    bytes
}

fn tasks() -> Vec<Task> {
    let text = || "سلام, 日本語 😀\n".to_owned();
    let actions = [
        Action::Press,
        Action::Fill(text()),
        Action::Type(String::new()),
        Action::Scroll(Towards::Up),
        Action::Click(Button::Left),
        Action::Click(Button::Right),
        Action::Wheel(Towards::Down),
    ];
    let mut tasks: Vec<_> = actions
        .into_iter()
        .map(|action| Task::Act {
            look: 7,
            which: 300,
            action,
        })
        .collect();
    tasks.extend([true, false].map(|thorough| Task::Look {
        window: u64::MAX - 1,
        thorough,
    }));
    tasks.extend([None, Some(text())].map(|text| Task::Cell {
        window: 5,
        address: "B2".into(),
        text,
    }));
    tasks
}

fn a_scene() -> Scene {
    let window = Thing {
        parent: None,
        kind: 50032,
        name: "Überschrift 😀".into(),
        area: [-1920, 0, 10, 700],
        enabled: true,
        focused: false,
        secret: false,
    };
    let secret = Thing {
        parent: Some(0),
        name: String::new(),
        enabled: false,
        focused: true,
        secret: true,
        ..window.clone()
    };
    Scene {
        things: vec![window, secret],
        cells: Some("$A$1:$T$25".into()),
        closed: true,
        complete: false,
    }
}

fn answers() -> Vec<Reply> {
    let id = 70_000;
    let mut replies: Vec<_> = Outcome::ALL
        .iter()
        .map(|&outcome| Reply::Finished { id, outcome })
        .collect();
    let scenes = [a_scene(), Scene::default()];
    replies.extend(scenes.map(|scene| Reply::Looked {
        id,
        result: Ok(scene),
    }));
    replies.extend(CannotLook::ALL.iter().map(|&error| Reply::Looked {
        id,
        result: Err(error),
    }));
    for &proof in Proof::ALL {
        replies.extend([None, Some(a_scene())].map(|now| Reply::Acted {
            id,
            result: Ok(Acted { proof, now }),
        }));
    }
    replies.extend(CannotAct::ALL.iter().map(|&error| Reply::Acted {
        id,
        result: Err(error),
    }));
    replies
}

/// Otherwise a word would arrive as another one.
#[test]
fn every_word_is_in_its_place() {
    fn check<T: Copy + Debug>(all: &[T], number: impl Fn(T) -> u8, last: T) {
        for (place, word) in all.iter().enumerate() {
            assert_eq!(number(*word) as usize, place, "{word:?}");
        }
        assert_eq!(all.len(), number(last) as usize + 1);
    }
    check(CannotLook::ALL, |word| word as u8, CannotLook::Refused);
    check(CannotAct::ALL, |word| word as u8, CannotAct::KeyHeldDown);
    check(Proof::ALL, |word| word as u8, Proof::Nothing);
    check(Towards::ALL, |word| word as u8, Towards::Down);
    check(Outcome::ALL, |word| word as u8, Outcome::Refused);
}

#[test]
fn a_very_long_name_is_cut_between_letters() {
    let mut scene = a_scene();
    // Three bytes each, so the limit falls inside one.
    scene.things[1].name = "日".repeat(LONGEST_NAME);
    let reply = Reply::Looked {
        id: 1,
        result: Ok(scene),
    };
    let bytes = written(&reply);
    let Reply::Looked { result, .. } = Reply::read_from(&mut bytes.as_slice()).unwrap() else {
        panic!("it was a look");
    };
    let name = &result.unwrap().things[1].name;
    assert_eq!(*name, "日".repeat(LONGEST_NAME / 3));
}

#[test]
fn too_much_is_refused_before_making_room_for_it() {
    let mut fill = vec![3];
    fill.extend([0; 8]);
    fill.push(2);
    let mut one_too_many = fill.clone();
    one_too_many.extend((LONGEST_TEXT as u32 + 1).to_le_bytes());
    assert!(Request::read_from(&mut one_too_many.as_slice()).is_err());
    fill.extend([1, 0, 0, 0, 0xFF]);
    assert!(
        Request::read_from(&mut fill.as_slice()).is_err(),
        "not text"
    );

    let mut looked = vec![4, 1, 0, 1, 0];
    looked.extend((MOST_THINGS as u32 + 1).to_le_bytes());
    assert!(Reply::read_from(&mut looked.as_slice()).is_err());
}

#[test]
fn a_thing_is_never_inside_of_something_that_was_not_sent() {
    let mut scene = a_scene();
    scene.things[1].parent = Some(2);
    let reply = Reply::Looked {
        id: 1,
        result: Ok(scene),
    };
    assert!(Reply::read_from(&mut written(&reply).as_slice()).is_err());
}

#[test]
fn what_is_on_the_screen_stays_out_of_the_logs() {
    assert!(!format!("{:?}", a_scene()).contains("Überschrift"));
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
    let batch = Batch::new(inputs).ok().unwrap();
    let tasks = [Task::Send(batch.clone())].into_iter().chain(tasks());
    for task in tasks {
        let request = Request { id: 70_000, task };
        let bytes = bytes_of(&request);
        assert!(Request::read_from(&mut bytes.as_slice()).unwrap() == request);
    }

    let may_send = Reply::MaySend { id: 70_000, batch };
    for reply in [Reply::Ready, Reply::Stopped, may_send]
        .into_iter()
        .chain(answers())
    {
        let bytes = written(&reply);
        assert!(Reply::read_from(&mut bytes.as_slice()).unwrap() == reply);
    }
    for yes in [true, false] {
        let permit = Permit { id: 70_000, yes };
        let mut bytes = Vec::new();
        permit.write_to(&mut bytes).unwrap();
        assert_eq!(Permit::read_from(&mut bytes.as_slice()).unwrap(), permit);
        // One can't be taken for the other.
        assert!(Request::read_from(&mut bytes.as_slice()).is_err());
    }
    for control in [Control::Renew, Control::Stop] {
        let mut bytes = Vec::new();
        control.write_to(&mut bytes).unwrap();
        assert_eq!(Control::read_from(&mut bytes.as_slice()).unwrap(), control);
    }
}

#[test]
fn the_driver_refuses_an_unsafe_batch_even_if_it_is_sent_one() {
    // One input: key down for "A", with no release. Then the number of the request.
    let bytes = [1, 1, 1, 0x41, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0];
    assert!(Request::read_from(&mut bytes.as_slice()).is_err());
}

#[test]
fn garbage_and_cut_off_messages_are_errors() {
    assert!(Control::read_from(&mut [9].as_slice()).is_err());
    assert!(Reply::read_from(&mut [9, 0, 0, 0, 0].as_slice()).is_err());
    let batch = Batch::new(vec![Input::Wheel(1)]).ok().unwrap();
    for task in tasks().into_iter().chain([Task::Send(batch)]) {
        let bytes = bytes_of(&Request { id: 1, task });
        for length in 0..bytes.len() {
            assert!(Request::read_from(&mut &bytes[..length]).is_err());
        }
    }
    for reply in answers() {
        let bytes = written(&reply);
        for length in 0..bytes.len() {
            assert!(Reply::read_from(&mut &bytes[..length]).is_err());
        }
    }
}
