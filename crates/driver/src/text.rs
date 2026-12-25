//! Turns a text into input that types it, and nothing else.

use crate::batch::{BadBatch, Batch, Input};

/// It has a line break, a tab or another character that does something instead
/// of being text. Enter could send a message, and Tab could move to another box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotText;

/// Small, so that a text can never go far into the wrong place.
const GROUP: usize = 16;

/// Splits it into groups. Between them, somebody has to make sure that the
/// keyboard still belongs to the right box.
pub fn groups(text: &str) -> Result<Vec<Batch>, NotText> {
    let mut groups = Vec::new();
    let mut group = Vec::new();
    for letter in text.chars() {
        // An emoji takes two of these, which have to stay together.
        let units = letter.encode_utf16(&mut [0; 2]).to_vec();
        if group.len() + units.len() > GROUP {
            groups.push(std::mem::take(&mut group));
        }
        group.extend(units.into_iter().map(Input::Letter));
    }
    groups.push(group);
    let checked: Result<_, BadBatch> = groups.into_iter().map(Batch::new).collect();
    checked.map_err(|_| NotText)
}

/// A spreadsheet reads some texts as a formula, and `/` opens Excel's menu. An
/// apostrophe in front makes it a plain text, and isn't part of the cell.
/// Numbers such as -5 stay as they are.
pub fn for_a_cell(text: &str) -> String {
    let special = |first| "=+-@/'＝＋－＠".contains(first);
    if text.starts_with(special) && !is_number(text) {
        format!("'{text}")
    } else {
        text.into()
    }
}

fn is_number(text: &str) -> bool {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let digits = digits.strip_suffix('%').unwrap_or(digits);
    let (whole, part) = digits.split_once('.').unwrap_or((digits, "0"));
    let all_digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    all_digits(whole) && all_digits(part)
}

/// Whether `now` is what `before` becomes when somebody types `text` anywhere in
/// it. A selected part may have been replaced.
pub fn was_typed(before: &str, now: &str, text: &str) -> bool {
    // If it already said this, we can't know whether anything was typed.
    if now == before {
        return false;
    }
    let same = |(one, other): &(u8, u8)| one == other;
    let front = before.bytes().zip(now.bytes()).take_while(same).count();
    let backwards = before.bytes().rev().zip(now.bytes().rev());
    let back = backwards.take_while(same).count();
    now.char_indices().any(|(place, _)| {
        now[place..].strip_prefix(text).is_some_and(|after| {
            place <= front && after.len() <= back && place + after.len() <= before.len()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letters(text: &str) -> Vec<Vec<u16>> {
        let groups = groups(text).expect("it's text");
        let units = |batch: &Batch| {
            let inputs = batch.inputs().iter();
            let unit = inputs.map(|input| match input {
                Input::Letter(unit) => *unit,
                _ => panic!("only letters"),
            });
            unit.collect()
        };
        groups.iter().map(units).collect()
    }

    #[test]
    fn every_letter_is_typed_once_and_in_order() {
        for text in [
            "a",
            "exactly sixteen!",
            "سلام, 日本語, é and a much longer text",
        ] {
            let typed = String::from_utf16(&letters(text).concat());
            assert_eq!(typed.expect("it's whole"), text);
            assert!(letters(text).iter().all(|group| group.len() <= GROUP));
        }
    }

    #[test]
    fn an_emoji_is_never_cut_in_half() {
        for start in 0..20 {
            let text = "x".repeat(start) + "😀👩‍👩‍👧🇵🇰";
            for group in letters(&text) {
                assert!(String::from_utf16(&group).is_ok(), "after {start} letters");
            }
        }
    }

    #[test]
    fn characters_that_do_something_are_refused() {
        for text in [
            "",
            "send\n",
            "a\r\nb",
            "next\tbox",
            "\u{1b}",
            "\u{7f}",
            "\u{8}",
            "\u{85}",
            "\u{2028}",
            "\u{2029}",
        ] {
            assert_eq!(groups(text).err(), Some(NotText), "{text:?}");
        }
    }

    #[test]
    fn a_cell_never_gets_a_formula() {
        for text in [
            "=1+1",
            "+44 20 1234",
            "-x",
            "@name",
            "/menu",
            "'quoted'",
            "-",
            "＝1",
            "-1+cmd()",
            "+-5",
            "-1.",
        ] {
            assert_eq!(for_a_cell(text), format!("'{text}"));
        }
        for text in ["-5", "+3.25", "-50%", "plain", "1/2", "a=b", ""] {
            assert_eq!(for_a_cell(text), text);
        }
    }

    #[test]
    fn typing_is_recognised() {
        for (before, now, text) in [
            ("", "hello", "hello"),
            ("one three", "one two three", "two "),
            ("replace this", "that", "that"),
            ("aaa", "aaaa", "a"),
            ("سلام", "سلام😀", "😀"),
        ] {
            assert!(was_typed(before, now, text), "{before:?} to {now:?}");
        }
        for (before, now, text) in [
            ("hello", "hello", "hello"),
            ("", "the", "teh"),
            ("", "Applesauce", "Apple"),
            ("one", "two hello", "hello"),
            ("", "hel", "hello"),
        ] {
            assert!(!was_typed(before, now, text), "{before:?} to {now:?}");
        }
    }
}
