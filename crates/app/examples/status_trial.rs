//! Do the status line and the frame stay out of the way?
//!
//! `cargo run -p zipsay --example status_trial` checks that they never take the
//! focus, that clicks go through the frame, and that Stop always answers. Add
//! `show` to look at them yourself.

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    trial::run()
}

#[cfg(not(windows))]
fn main() {
    println!("This trial only runs on Windows.");
}

#[cfg(windows)]
#[path = "../tests/support/fake.rs"]
mod fake;

#[cfg(windows)]
mod trial {
    use std::process::ExitCode;
    use std::sync::mpsc::channel;
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, IsWindowVisible, WindowFromPoint,
    };
    use windows::core::{HSTRING, w};
    use zipsay::ui::frame::Frame;
    use zipsay::ui::status::{Pressed, Result, Status, View};

    use super::fake::{area_of, click, click_at, front, other_app};

    const MOMENT: Duration = Duration::from_millis(150);

    fn visible(window: HWND) -> bool {
        // SAFETY: only asks about a window.
        unsafe { IsWindowVisible(window) }.as_bool()
    }

    fn button(status: &Status, name: &str) -> HWND {
        let name = HSTRING::from(name);
        // SAFETY: only looks for a window. The text outlives the call.
        let found = unsafe { FindWindowExW(Some(status.window()), None, w!("BUTTON"), &name) };
        found.expect("the button is there")
    }

    fn window_at(x: i32, y: i32) -> HWND {
        // SAFETY: only asks which window is there.
        unsafe { WindowFromPoint(POINT { x, y }) }
    }

    pub fn run() -> ExitCode {
        let (pressed_in, pressed) = channel();
        let status = Status::new(pressed_in).expect("the status line opens");
        let frame = Frame::new().expect("the frame opens");
        let other = other_app();
        sleep(MOMENT);

        if std::env::args().nth(1).as_deref() == Some("show") {
            frame.show(area_of(other));
            for view in [
                View::Working("Opening Downloads".into()),
                View::Paused("You moved the mouse".into()),
                View::Ended(Result::Done, "Downloads is open".into()),
                View::Ended(Result::NotSure, "the file may not have been saved".into()),
            ] {
                println!("{view:?}");
                status.set(view);
                sleep(Duration::from_secs(4));
            }
            return ExitCode::SUCCESS;
        }

        let mut wrong = 0;
        let mut check = |what: &str, right: bool| {
            println!("{} {what}", if right { "ok   " } else { "WRONG" });
            wrong += usize::from(!right);
        };
        let area = area_of(other);
        click_at((area.left + area.right) / 2, area.top + 15);
        check("another app is in front", front() == other);
        check("the status line starts hidden", !visible(status.window()));

        status.set(View::Working("Opening Downloads".into()));
        sleep(MOMENT);
        let (stop, go_on) = (button(&status, "Stop"), button(&status, "Continue"));
        check("it appears", visible(status.window()));
        check("it leaves the focus alone", front() == other);
        check("Stop is there", visible(stop));
        check("Continue is not", !visible(go_on));

        let place = area_of(stop);
        click(stop);
        check(
            "Stop answers",
            pressed.recv_timeout(MOMENT) == Ok(Pressed::Stop),
        );
        check("clicking it leaves the focus alone", front() == other);

        status.set(View::Paused("You moved the mouse".into()));
        sleep(MOMENT);
        check("Stop hasn't moved", area_of(stop) == place);
        click(go_on);
        check(
            "Continue answers",
            pressed.recv_timeout(MOMENT) == Ok(Pressed::Continue),
        );

        status.set(View::Ended(Result::Done, "Downloads is open".into()));
        sleep(MOMENT);
        check(
            "nothing to press at the end",
            !visible(stop) && !visible(go_on),
        );
        status.set(View::Hidden);
        sleep(MOMENT);
        check("it hides", !visible(status.window()));

        let inner = RECT {
            left: area.left + 30,
            top: area.top + 50,
            right: area.right - 30,
            bottom: area.bottom - 20,
        };
        let started = Instant::now();
        for _ in 0..100 {
            frame.show(inner);
        }
        let each = started.elapsed() / 100;
        println!("      moving the frame takes {each:.1?}");
        check("the frame is quick", each < Duration::from_millis(10));
        check("the frame appears", visible(frame.window()));
        check("it leaves the focus alone", front() == other);
        let edge = (inner.left - 2, inner.top + 10);
        check(
            "clicks go through its edge",
            window_at(edge.0, edge.1) == other,
        );
        let middle = ((inner.left + inner.right) / 2, inner.top + 10);
        check(
            "and through its middle",
            window_at(middle.0, middle.1) == other,
        );
        let outside = area_of(frame.window());
        check(
            "it sits just outside",
            outside.left == inner.left - 4 && outside.bottom == inner.bottom + 4,
        );
        frame.show(RECT::default());
        check("an empty place hides it", !visible(frame.window()));

        println!("{}", if wrong == 0 { "PASSED" } else { "FAILED" });
        if wrong == 0 {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }
}
