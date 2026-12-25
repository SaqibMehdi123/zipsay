//! Makes text from a page or an app safe to show in a question.

use std::fmt::Write;

/// More spaces than this in a row could push something out of sight.
const MOST_SPACES: usize = 3;

/// Shows everything a person couldn't otherwise see: hidden characters,
/// characters that change the reading direction, line breaks and long gaps.
///
/// Without this, a page could make "gpj.exe" look like "exe.jpg", or add a line
/// that looks as if Zipsay had written it.
pub fn reveal(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    let mut shown = String::with_capacity(text.len());
    let mut index = 0;
    while index < characters.len() {
        let character = characters[index];
        if is_space(character) {
            let run = characters[index..].iter().take_while(|c| is_space(**c));
            let count = run.count();
            if count > MOST_SPACES {
                let _ = write!(shown, " [{count} spaces] ");
            } else {
                shown.extend(std::iter::repeat_n(' ', count));
            }
            index += count;
            continue;
        }
        match character {
            '\r' if characters.get(index + 1) == Some(&'\n') => {}
            '\r' | '\n' | '\u{B}' | '\u{C}' | '\u{85}' | '\u{2028}' | '\u{2029}' => {
                shown.push_str(" ↵ ");
            }
            '\u{200C}' | '\u{200D}' if joins_letters(&characters, index) => shown.push(character),
            _ if is_hidden(character) => {
                let _ = write!(shown, "[U+{:04X}]", u32::from(character));
            }
            _ => shown.push(character),
        }
        index += 1;
    }
    shown
}

fn is_space(character: char) -> bool {
    character == '\t' || (character.is_whitespace() && !is_line_break(character))
}

fn is_line_break(character: char) -> bool {
    matches!(character, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Persian, Hindi and many emoji need these two between their characters.
/// Between plain letters they only hide something.
fn joins_letters(characters: &[char], index: usize) -> bool {
    let needs_it = |character: Option<&char>| {
        character.is_some_and(|c| !c.is_ascii() && !is_hidden(*c) && !is_space(*c))
    };
    index > 0 && needs_it(characters.get(index - 1)) && needs_it(characters.get(index + 1))
}

fn is_hidden(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{AD}'
                | '\u{34F}'
                | '\u{61C}'
                | '\u{115F}'..='\u{1160}'
                | '\u{17B4}'..='\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0E}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF0}'..='\u{FFFB}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}
