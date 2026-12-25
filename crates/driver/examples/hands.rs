//! Uses our eyes and hands on any window, one command at a time. For trying
//! things out, and for scripts that check the result in their own way.
//!
//! Each line has a window handle, a command, a kind (such as 50000 for a button,
//! or 0 for any), a name, and for `fill` a text, all with tabs in between:
//!
//! ```text
//! 132456  look
//! 132456  press   50000   Save
//! 132456  fill    50004   Name    Some text
//! 132456  down    0       Colours
//! ```
//!
//! Every answer has how long the look and the action took, in milliseconds.

#[cfg(not(windows))]
fn main() {
    println!("This only runs on Windows.");
}

#[cfg(windows)]
fn main() {
    use std::io::{BufRead, Write};

    use zipsay_driver::see::Eyes;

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
    use zipsay_driver::act::Towards;
    use zipsay_driver::see::{Eyes, From, Limits, View};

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
        let mut place = find(&view);
        if place.is_none() && !view.complete {
            let longer = Limits {
                time: Duration::from_secs(1),
                elements: 1000,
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
        let result = match command {
            "press" => eyes.press(&view, place, never),
            "fill" => eyes.set_text(&view, place, parts.next()?, never),
            "down" => eyes.scroll(&view, place, Towards::Down, never),
            "up" => eyes.scroll(&view, place, Towards::Up, never),
            _ => return None,
        };
        let acted = started.elapsed().as_millis();
        Some(format!(
            "{result:?}\t{looked}\t{acted}\t{place}\t{in_front}"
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
