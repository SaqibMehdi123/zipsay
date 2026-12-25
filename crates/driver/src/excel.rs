//! Asks Excel questions, without ever waiting for it forever.
//!
//! Excel's objects are made for callers on a thread that handles one thing at a
//! time. From any other thread, a question that arrives just when Excel finishes
//! with a text now and then never gets an answer. So all questions are asked
//! from a small thread here, which also takes back one that takes too long.

use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::Duration;

use windows::Win32::Media::Audio::{CoRegisterMessageFilter, IMessageFilter, IMessageFilter_Impl};
use windows::Win32::Media::HTASK;
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize, INTERFACEINFO, PENDINGMSG_CANCELCALL,
    PENDINGMSG_WAITDEFPROCESS, SERVERCALL_ISHANDLED,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, KillTimer, MSG, PM_REMOVE, PeekMessageW, SetTimer,
};
use windows::core::implement;

use crate::act::CannotAct;

/// Most questions take one or two milliseconds.
const ONE_ANSWER: u32 = 500;
/// For everything that is asked in one go.
const ALL_ANSWERS: Duration = Duration::from_secs(2);
const TICK: Duration = Duration::from_millis(10);

#[implement(IMessageFilter)]
struct Patience;

impl IMessageFilter_Impl for Patience_Impl {
    fn HandleInComingCall(&self, _: u32, _: HTASK, _: u32, _: *const INTERFACEINFO) -> u32 {
        SERVERCALL_ISHANDLED.0 as u32
    }

    fn RetryRejectedCall(&self, _: HTASK, _: u32, _: u32) -> u32 {
        // Don't. Whoever asked knows whether to ask again.
        u32::MAX
    }

    /// Windows only asks this when a message arrives, which our timer takes care of.
    fn MessagePending(&self, _: HTASK, waited: u32, _: u32) -> u32 {
        let answer = if waited > ONE_ANSWER {
            PENDINGMSG_CANCELCALL
        } else {
            PENDINGMSG_WAITDEFPROCESS
        };
        answer.0 as u32
    }
}

type Job<Known> = Box<dyn FnOnce(&mut Known) + Send>;

/// The thread that asks. It keeps what it knows, and ends when this is dropped.
pub(crate) struct Worker<Known> {
    jobs: Sender<Job<Known>>,
}

impl<Known: Default + 'static> Worker<Known> {
    pub(crate) fn start() -> Self {
        let (jobs, list) = channel::<Job<Known>>();
        thread::spawn(move || {
            // SAFETY: plain calls, and everything is undone on the same thread
            // after `known` and its objects are gone.
            unsafe {
                if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
                    return;
                }
                let patience: IMessageFilter = Patience.into();
                let _ = CoRegisterMessageFilter(&patience, None);
                let timer = SetTimer(None, 0, 50, None);
                {
                    let mut known = Known::default();
                    loop {
                        match list.recv_timeout(TICK) {
                            Ok(job) => job(&mut known),
                            Err(RecvTimeoutError::Timeout) => {}
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                        // Others may be waiting until every window here has
                        // taken their message.
                        let mut message = MSG::default();
                        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                            DispatchMessageW(&message);
                        }
                    }
                }
                let _ = KillTimer(None, timer);
                let _ = CoRegisterMessageFilter(None, None);
                CoUninitialize();
            }
        });
        Self { jobs }
    }

    pub(crate) fn ask<T: Send + 'static>(
        &self,
        question: impl FnOnce(&mut Known) -> Result<T, CannotAct> + Send + 'static,
    ) -> Result<T, CannotAct> {
        let (tell, hear) = channel();
        let job: Job<Known> = Box::new(move |known| {
            // Nobody may be listening any more.
            let _ = tell.send(question(known));
        });
        self.jobs.send(job).map_err(|_| CannotAct::NotAnswering)?;
        hear.recv_timeout(ALL_ANSWERS)
            .unwrap_or(Err(CannotAct::NotAnswering))
    }
}
