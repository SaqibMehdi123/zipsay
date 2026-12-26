//! Uses our eyes and hands on any window, one command at a time. For trying
//! things out, and for scripts that check the result in their own way.
//!
//! Each line has a window handle, a command, a kind (such as 50000 for a button,
//! or 0 for any), a name, and for `fill` and `type` a text, all with tabs in between:
//!
//! ```text
//! 132456  look
//! 132456  press   50000   Save
//! 132456  fill    50004   Name    Some text
//! 132456  type    50029   B2      Some text
//! 132456  down    0       Colours
//! 132456  click   50029   B2
//! 132456  wheel down  0   Files
//! ```
//!
//! A cell in Excel is found by its address, even if it's out of view.
//! In a text, `\n` starts a new line. Every answer has how long the look and
//! the action took, and last how long it took to know what the window is like
//! afterwards, all in milliseconds.

#[cfg(not(windows))]
fn main() {
    println!("This only runs on Windows.");
}

#[cfg(windows)]
fn main() {
    use std::io::{BufRead, Write};

    use zipsay_driver::see::Eyes;

    zipsay_driver::use_real_pixels();
    let eyes = Eyes::open().expect("Windows always has UI Automation");
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { return };
        let answer = hands::run(&eyes, &line).unwrap_or_else(|| "bad command".into());
        println!("{answer}");
        let _ = std::io::stdout().flush();
    }
}

#[cfg(windows)]
mod hands {
    use std::fmt::Write;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    use zipsay_driver::act::{Done, Towards};
    use zipsay_driver::batch::{Batch, Button};
    use zipsay_driver::input;
    use zipsay_driver::see::{Eyes, From, Limits, View};

    /// Here a person starts every command, so nothing else has to allow it.
    fn send(batch: &Batch) -> bool {
        input::send(batch, 0x5A49_5053).is_ok()
    }

    fn never() -> bool {
        false
    }

    pub fn run(eyes: &Eyes, line: &str) -> Option<String> {
        let mut parts = line.split('\t');
        let window: usize = parts.next()?.parse().ok()?;
        let window = HWND(window as *mut _);
        let command = parts.next()?;
        let started = Instant::now();
        let quick = Limits::default();
        let mut view = match eyes.look(window, From::Top, &quick, never) {
            Ok(view) => view,
            Err(error) => return Some(format!("can't look: {error:?}")),
        };
        let mut looked = started.elapsed().as_millis();
        if command == "look" {
            return Some(everything(&view, looked));
        }
        let kind: i32 = parts.next()?.parse().ok()?;
        let name = parts.next()?;
        let find = |view: &View| {
            let mut things = view.elements.iter();
            things.position(|e| e.name == name && (kind == 0 || e.kind.0 == kind))
        };
        const CELL: i32 = 50029;
        if kind == CELL {
            let started = Instant::now();
            let result = match command {
                "type" | "fill" => eyes.type_in_cell(window, name, parts.next()?, never, send),
                "press" | "click" => eyes.choose_cell(window, name),
                _ => return None,
            };
            let acted = started.elapsed().as_millis();
            let started = Instant::now();
            let _ = eyes.look(window, From::Top, &quick, never);
            let again = started.elapsed().as_millis();
            return Some(format!("{result:?}\t{looked}\t{acted}\t\t\t{again}"));
        }
        let mut place = find(&view);
        if place.is_none() && (view.closed || !view.complete) {
            let longer = Limits {
                time: Duration::from_secs(1),
                elements: 1000,
                thorough: true,
                ..quick
            };
            if let Ok(more) = eyes.look(window, From::Top, &longer, never) {
                place = find(&more);
                view = more;
            }
            looked = started.elapsed().as_millis();
        }
        let Some(place) = place else {
            let (count, whole) = (view.elements.len(), view.complete);
            return Some(format!("not found\t{looked}\t0\t{count}\t{whole}"));
        };
        // SAFETY: only asks which window is in front.
        let in_front = unsafe { GetForegroundWindow() } == window;
        let started = Instant::now();
        let mut now = None;
        let mut keep = |done: Done| {
            now = done.now;
            done.proof
        };
        let result = match command {
            "press" => eyes.press(&view, place, never).map(&mut keep),
            "fill" => {
                let text = parts.next()?.replace("\\n", "\n");
                eyes.set_text(&view, place, &text, never)
            }
            "type" => eyes.type_text(&view, place, parts.next()?, never, send),
            "down" => eyes.scroll(&view, place, Towards::Down, never),
            "click" => eyes
                .click(&view, place, Button::Left, never, send)
                .map(&mut keep),
            "wheel down" => eyes
                .wheel(&view, place, Towards::Down, never, send)
                .map(&mut keep),
            "wheel up" => eyes
                .wheel(&view, place, Towards::Up, never, send)
                .map(&mut keep),
            "up" => eyes.scroll(&view, place, Towards::Up, never),
            _ => return None,
        };
        let acted = started.elapsed().as_millis();
        // The next step needs to know what the window is like now.
        let started = Instant::now();
        if now.is_none() {
            let _ = eyes.look(window, From::Top, &quick, never);
        }
        let again = started.elapsed().as_millis();
        Some(format!(
            "{result:?}\t{looked}\t{acted}\t{place}\t{in_front}\t{again}"
        ))
    }

    fn everything(view: &View, took: u128) -> String {
        let mut text = format!("{} things in {took} ms", view.elements.len());
        for (place, e) in view.elements.iter().enumerate() {
            let name: String = e.name.chars().take(60).collect();
            let _ = write!(text, "\n  {place} in {:?}: {} {name:?}", e.parent, e.kind.0);
        }
        text + "\n."
    }
}
