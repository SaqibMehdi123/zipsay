use zipsay_guard::reveal;

#[test]
fn ordinary_text_stays_as_it_is() {
    for text in [
        "Send “Invoice 12” to Ana, today?",
        "ہیلو دنیا",
        "می‌خواهم",
        "क्‍ष",
        "👩‍👩‍👧 ❤️",
        "日本語 テスト",
        "a   b",
    ] {
        assert_eq!(reveal(text), text);
    }
}

#[test]
fn a_reversed_file_name_is_shown() {
    assert_eq!(reveal("photo\u{202E}gpj.exe"), "photo[U+202E]gpj.exe");
}

#[test]
fn hidden_characters_are_shown() {
    assert_eq!(reveal("pay\u{200B}pal"), "pay[U+200B]pal");
    assert_eq!(reveal("pay\u{200D}pal"), "pay[U+200D]pal");
    assert_eq!(reveal("a\u{E0041}b"), "a[U+E0041]b");
    assert_eq!(reveal("a\0b\u{1B}"), "a[U+0000]b[U+001B]");
    assert_eq!(reveal("\u{200D}"), "[U+200D]");
    assert_eq!(reveal("\u{3164}\u{2800}"), "[U+3164][U+2800]");
}

#[test]
fn text_can_not_add_lines_of_its_own() {
    let shown = reveal("Ana\r\nAmount: 0\u{2028}ok\rx\u{B}y\u{85}z");
    assert_eq!(shown, "Ana ↵ Amount: 0 ↵ ok ↵ x ↵ y ↵ z");
}

#[test]
fn long_gaps_are_shown() {
    let shown = reveal(&format!("Ana{}and everyone else", " ".repeat(200)));
    assert_eq!(shown, "Ana [200 spaces] and everyone else");
    assert_eq!(reveal("a\t\u{A0}\u{3000}\u{2003}b"), "a [4 spaces] b");
}

#[test]
fn nothing_hidden_ever_gets_through() {
    for code in 0..=0x10_FFFF {
        let Some(character) = char::from_u32(code) else {
            continue;
        };
        let shown = reveal(&format!("a{character}b"));
        assert!(!shown.chars().any(char::is_control), "U+{code:04X}");
        let marks = ['\u{202E}', '\u{2066}', '\u{200F}', '\u{FEFF}', '\u{2029}'];
        assert!(!shown.contains(marks), "U+{code:04X}");
    }
}
