use zipsay_guard::{Approval, Refusal, Weight};

const PERSON: bool = true;
const PROGRAM: bool = false;
const READ: bool = true;

#[test]
fn a_person_can_say_yes() {
    let mut yes = Approval::new(Weight::Normal, 100);
    assert_eq!(yes.press(800, PERSON, READ), Ok(()));
    assert_eq!(yes.release(850, PERSON), Ok(true));
}

#[test]
fn a_program_can_not() {
    let mut yes = Approval::new(Weight::Normal, 0);
    assert_eq!(yes.press(900, PROGRAM, READ), Err(Refusal::NotAPerson));
    assert_eq!(yes.release(950, PROGRAM), Ok(false));
    assert_eq!(yes.release(960, PERSON), Ok(false));
    // Nor finish what a person began.
    assert_eq!(yes.press(1_000, PERSON, READ), Ok(()));
    assert_eq!(yes.release(1_050, PROGRAM), Err(Refusal::NotAPerson));
    assert_eq!(yes.release(1_060, PERSON), Ok(false));
}

#[test]
fn typing_that_was_already_under_way_does_not_count() {
    let mut yes = Approval::new(Weight::Normal, 0);
    assert_eq!(yes.press(699, PERSON, READ), Err(Refusal::TooSoon));
    // Letting go later doesn't rescue it.
    assert_eq!(yes.release(2_000, PERSON), Ok(false));
    assert_eq!(yes.press(700, PERSON, READ), Ok(()));
}

#[test]
fn long_text_has_to_be_read_first() {
    let mut yes = Approval::new(Weight::Normal, 0);
    assert_eq!(yes.press(900, PERSON, !READ), Err(Refusal::Unread));
    assert_eq!(yes.release(950, PERSON), Ok(false));
}

#[test]
fn serious_things_need_a_long_press() {
    let mut yes = Approval::new(Weight::Serious, 0);
    yes.press(1_000, PERSON, READ).unwrap();
    assert_eq!(yes.release(1_999, PERSON), Err(Refusal::TooShort));
    // Two short presses don't add up to a long one.
    assert_eq!(yes.release(3_000, PERSON), Ok(false));
    yes.press(4_000, PERSON, READ).unwrap();
    assert_eq!(yes.progress(4_500), 0.5);
    assert_eq!(yes.release(5_000, PERSON), Ok(true));
}

#[test]
fn moving_away_takes_it_back() {
    let mut yes = Approval::new(Weight::Normal, 0);
    yes.press(1_000, PERSON, READ).unwrap();
    yes.cancel();
    assert_eq!(yes.progress(1_001), 0.0);
    assert_eq!(yes.release(1_100, PERSON), Ok(false));
}

#[test]
fn time_runs_out_only_when_nobody_is_there() {
    let mut yes = Approval::new(Weight::Normal, 0);
    assert!(!yes.has_run_out(Approval::PATIENCE - 1));
    yes.person_is_here(1_000);
    assert!(!yes.has_run_out(Approval::PATIENCE));
    assert!(yes.has_run_out(Approval::PATIENCE + 1_000));
    // A program can't keep the question open.
    let _ = yes.press(200_000, PROGRAM, READ);
    assert!(yes.has_run_out(Approval::PATIENCE + 1_000));
}
