//! Checks the limits on a real driver. The only key it sends is F24.
#![cfg(windows)]

#[path = "support/freeze.rs"]
mod freeze;

use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread::sleep;
use std::time::{Duration, Instant};

use zipsay::session::{RunError, Session};
use zipsay::supervisor::{StopKey, Supervisor};
use zipsay_driver::batch::{Batch, Input};
use zipsay_driver::protocol::{LEASE, Outcome};

const F24: u16 = 0x87;

/// Built by `cargo test --workspace`, but not by testing this package alone.
fn start() -> Session {
    let this = std::env::current_exe().expect("this program has a path");
    // Cargo doesn't promise how deep a test program sits inside its folder.
    let driver = this
        .ancestors()
        .skip(1)
        .map(|folder| folder.join("zipsay-driver.exe"))
        .find(|path| path.is_file())
        .expect("run `cargo build --workspace` first");
    Session::start(&driver, 1).expect("the driver didn't start")
}

fn press_f24() -> Batch {
    Batch::new(vec![Input::KeyDown(F24), Input::KeyUp(F24)]).expect("it is balanced")
}

fn wait_for_permission(session: &Session) {
    let started = Instant::now();
    while session.run(press_f24()) != Ok(Outcome::Sent) {
        assert!(started.elapsed() < LEASE, "it never got permission");
    }
}

#[test]
fn a_new_driver_may_not_do_anything() {
    assert_eq!(start().run(press_f24()), Ok(Outcome::NotAllowed));
}

#[test]
fn a_stopped_driver_stays_stopped() {
    let session = start();
    session.renew().expect("it is running");
    let report = session.stop().expect("nobody else stopped it");
    assert!(report.answered && report.gone);
    assert!(session.stop().is_none());
    assert!(session.renew().is_err());
    assert_eq!(session.run(press_f24()), Err(RunError::Stopped));
}

#[test]
fn a_hung_driver_never_blocks_the_stop_key_thread() {
    let session = start();
    // An answer shows that it has finished starting.
    assert_eq!(session.run(press_f24()), Ok(Outcome::NotAllowed));
    assert!(freeze::freeze(session.process_id()) > 0);
    let started = Instant::now();
    // Far more than the pipe can hold.
    let refused = (0..100_000).any(|_| session.renew().is_err());
    assert!(refused, "a full pipe should count as a failure");
    assert!(started.elapsed() < Duration::from_secs(5));
    let report = session.stop().expect("nobody else stopped it");
    assert!(!report.answered && report.gone);
}

#[test]
fn the_stop_key_keeps_working_for_the_next_driver() {
    let supervisor = Supervisor::start(StopKey::default()).expect("the key is free");
    assert!(Supervisor::start(StopKey::default()).is_err());
    for _ in 0..3 {
        let session = Arc::new(start());
        let (ended_in, ended) = channel();
        supervisor.guard(Arc::clone(&session), ended_in);
        wait_for_permission(&session);
        // Not by the stop key, so the supervisor has nothing to report.
        session.stop().expect("nobody else stopped it");
        let told = ended.recv_timeout(Duration::from_secs(1));
        assert!(matches!(told, Err(RecvTimeoutError::Disconnected)));
    }
    let last = Arc::new(start());
    supervisor.guard(Arc::clone(&last), channel().0);
    drop(supervisor);
    assert!(last.stop().is_none(), "closing should stop the driver");
    Supervisor::start(StopKey::default()).expect("the key is free again");
}

#[test]
fn permission_runs_out() {
    let session = start();
    session.renew().expect("it is running");
    wait_for_permission(&session);
    sleep(LEASE + Duration::from_millis(50));
    assert_eq!(session.run(press_f24()), Ok(Outcome::NotAllowed));
}
