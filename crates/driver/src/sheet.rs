//! Finds, chooses and fills cells in Excel.
//!
//! Finding and reading goes through the objects that Excel offers to other
//! programs. They know every cell, also the ones out of view, and answer in a
//! few milliseconds. But a text that is put in a cell that way can't be undone,
//! empties the person's whole undo list and skips the rules for what a cell may
//! hold. So a text is typed with the keyboard, as a person would do it.

use std::ffi::c_void;
use std::time::Instant;

use windows::Win32::Foundation::{
    HWND, POINT, RPC_E_CALL_CANCELED, RPC_E_CALL_REJECTED, RPC_E_DISCONNECTED,
    RPC_E_SERVERCALL_RETRYLATER,
};
use windows::Win32::System::Com::{DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPPARAMS, IDispatch};
use windows::Win32::System::Variant::{VARIANT, VT_BSTR};
use windows::Win32::UI::Accessibility::{AccessibleObjectFromWindow, IUIAutomationElement};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, OBJID_NATIVEOM};
use windows::core::{Error, GUID, Interface, PCWSTR, w};

use crate::act::{CannotAct, Proof, SOON, unless_busy, wait_for};
use crate::address::Address;
use crate::batch::Batch;
use crate::excel::Worker;
use crate::see::{Eyes, is_healthy};
use crate::text::{for_a_cell, groups};
use crate::typing::{
    Keyboard, LONGEST, Place, SETTLED, cell_editor, compare, has_the_keyboard,
    is_back_in_the_sheet, is_enabled,
};

/// What Excel calls its sheet in the description that screen readers use.
const SHEET: &str = "ExcelGrid";

/// The names of Excel's objects are English everywhere.
const ENGLISH: u32 = 0x409;
/// What Excel says while someone is typing in a cell.
const EXCEL_IS_BUSY: u32 = 0x800A_C472;

/// The part of an Excel window that shows the sheet.
///
/// We never look inside it. It has hundreds of cells, and each can be found by
/// its address. Asking for them one by one while Excel takes in a text has also
/// left that part of Excel stuck.
pub(crate) fn is_sheet(it: &IUIAutomationElement) -> bool {
    // SAFETY: reads what was already fetched.
    let class = unsafe { it.CachedClassName() }.unwrap_or_default();
    String::from_utf16_lossy(&class) == SHEET
}

/// Which cells are in view, such as "$A$1:$T$25".
pub(crate) fn cells_in_view(window: HWND) -> Option<String> {
    let window = window.0 as usize;
    let cells = Worker::<()>::start().ask(move |()| {
        let excel = Thing::of_window(HWND(window as *mut _))?;
        let cells = excel.thing(w!("VisibleRange"), None)?;
        cells.text(w!("Address"))
    });
    cells.ok()
}

/// The sheet, if someone works in it.
pub(crate) fn sheet_with_the_keyboard(window: HWND) -> Option<HWND> {
    let has_it = is_back_in_the_sheet(window) || cell_editor(window).is_some();
    has_it.then(|| sheet_window(window))?
}

fn sheet_window(window: HWND) -> Option<HWND> {
    // SAFETY: only looks for windows.
    unsafe {
        let desk = FindWindowExW(Some(window), None, w!("XLDESK"), None).ok()?;
        FindWindowExW(Some(desk), None, w!("EXCEL7"), None).ok()
    }
}

fn why(error: &Error) -> CannotAct {
    let code = error.code();
    if [RPC_E_CALL_REJECTED, RPC_E_SERVERCALL_RETRYLATER].contains(&code)
        || code.0 as u32 == EXCEL_IS_BUSY
    {
        CannotAct::Disabled
    } else if code == RPC_E_DISCONNECTED {
        CannotAct::Gone
    } else if code == RPC_E_CALL_CANCELED {
        CannotAct::NotAnswering
    } else {
        CannotAct::Refused
    }
}

/// One of Excel's objects.
struct Thing(IDispatch);

impl Thing {
    /// Excel's own object for a window with a sheet.
    fn of_window(window: HWND) -> Result<Self, CannotAct> {
        let sheet = sheet_window(window).ok_or(CannotAct::Unsupported)?;
        // Excel can't answer while it is busy, and then we'd have to wait.
        is_healthy(window)?;
        let mut found: *mut c_void = std::ptr::null_mut();
        // SAFETY: on success, `found` is an object of the kind we asked for, and
        // it is ours.
        unsafe {
            let which = OBJID_NATIVEOM.0 as u32;
            AccessibleObjectFromWindow(sheet, which, &IDispatch::IID, &mut found)
                .map_err(|_| CannotAct::Unsupported)?;
            if found.is_null() {
                return Err(CannotAct::Unsupported);
            }
            Ok(Self(IDispatch::from_raw(found)))
        }
    }

    fn ask(&self, name: PCWSTR, about: Option<VARIANT>) -> Result<VARIANT, CannotAct> {
        let mut number = 0;
        let mut about = about;
        let question = DISPPARAMS {
            rgvarg: about.as_mut().map_or(std::ptr::null_mut(), |it| it),
            cArgs: u32::from(about.is_some()),
            ..Default::default()
        };
        let mut answer = VARIANT::default();
        let none = GUID::zeroed();
        // SAFETY: everything we point to lives until the calls are over.
        unsafe {
            self.0
                .GetIDsOfNames(&none, &name, 1, ENGLISH, &mut number)
                .map_err(|e| why(&e))?;
            let kind = DISPATCH_METHOD | DISPATCH_PROPERTYGET;
            self.0
                .Invoke(
                    number,
                    &none,
                    ENGLISH,
                    kind,
                    &question,
                    Some(&mut answer),
                    None,
                    None,
                )
                .map_err(|e| why(&e))?;
        }
        Ok(answer)
    }

    fn thing(&self, name: PCWSTR, about: Option<VARIANT>) -> Result<Self, CannotAct> {
        let answer = self.ask(name, about)?;
        IDispatch::try_from(&answer)
            .map(Self)
            .map_err(|_| CannotAct::Unsupported)
    }

    fn number(&self, name: PCWSTR) -> Result<f64, CannotAct> {
        f64::try_from(&self.ask(name, None)?).map_err(|_| CannotAct::Unsupported)
    }

    fn span(&self, start: PCWSTR, size: PCWSTR) -> Result<(f64, f64), CannotAct> {
        Ok((self.number(start)?, self.number(size)?))
    }

    fn text(&self, name: PCWSTR) -> Result<String, CannotAct> {
        let answer = self.ask(name, None)?;
        // SAFETY: the kind says that there is a text.
        let text = unsafe {
            let inside = &answer.Anonymous.Anonymous;
            (inside.vt == VT_BSTR).then(|| String::from_utf16_lossy(&inside.Anonymous.bstrVal))
        };
        // `Text` has no answer for some cells.
        Ok(text.unwrap_or_default())
    }
}

/// A cell, as the thread that asks Excel knows it.
struct Found {
    window: Thing,
    cell: Thing,
    address: String,
}

impl Found {
    fn go_to(window: HWND, name: &str) -> Result<Self, CannotAct> {
        let address = Address::parse(name)
            .ok_or(CannotAct::NoSuchCell)?
            .to_string();
        if !is_enabled(window) || cell_editor(window).is_some() {
            // Somebody is typing in a cell, and leaving it would finish that.
            return Err(CannotAct::Disabled);
        }
        let excel = Thing::of_window(window)?;
        let none = |error| match error {
            CannotAct::Refused => CannotAct::NoSuchCell,
            other => other,
        };
        let about = Some(VARIANT::from(address.as_str()));
        let sheet = excel.thing(w!("ActiveSheet"), None)?;
        // A sheet with only a chart has no cells.
        let cell = sheet.thing(w!("Range"), about).map_err(none)?;
        for size in [w!("Width"), w!("Height")] {
            // Its row or column is hidden.
            if cell.number(size)? <= 0.0 {
                return Err(CannotAct::NoSuchCell);
            }
        }
        let app = excel.thing(w!("Application"), None)?;
        let there = Some(VARIANT::from(cell.0.clone()));
        app.ask(w!("Goto"), there).map_err(none)?;
        let chosen = Self {
            window: excel,
            cell,
            address,
        };
        // Inside merged cells, Excel chooses the first one instead.
        if chosen.is_still_chosen()? {
            Ok(chosen)
        } else {
            Err(CannotAct::NoSuchCell)
        }
    }

    fn is_still_chosen(&self) -> Result<bool, CannotAct> {
        let now = self.window.thing(w!("ActiveCell"), None)?;
        Ok(now.text(w!("Address"))?.replace('$', "") == self.address)
    }

    /// Where its middle is on the screen. When rows or columns are frozen, only the
    /// part of the sheet that has the cell knows.
    fn middle(&self) -> Result<POINT, CannotAct> {
        let across = self.cell.span(w!("Left"), w!("Width"))?;
        let down = self.cell.span(w!("Top"), w!("Height"))?;
        let middle = |(start, size): (f64, f64)| start + size / 2.0;
        let (x, y) = (middle(across), middle(down));
        let parts = self.window.thing(w!("Panes"), None)?;
        let count = parts.number(w!("Count"))? as i32;
        for part in 1..=count.min(4) {
            let part = parts.thing(w!("Item"), Some(VARIANT::from(part)))?;
            let shows = part.thing(w!("VisibleRange"), None)?;
            let has = |(start, size): (f64, f64), at| start <= at && at <= start + size;
            if has(shows.span(w!("Left"), w!("Width"))?, x)
                && has(shows.span(w!("Top"), w!("Height"))?, y)
            {
                let pixel = |name, at: f64| {
                    let answer = part.ask(name, Some(VARIANT::from(at as i32)))?;
                    i32::try_from(&answer).map_err(|_| CannotAct::Unsupported)
                };
                return Ok(POINT {
                    x: pixel(w!("PointsToScreenPixelsX"), x)?,
                    y: pixel(w!("PointsToScreenPixelsY"), y)?,
                });
            }
        }
        Err(CannotAct::Covered)
    }

    fn may_change(&self) -> Result<bool, CannotAct> {
        let answer = self.cell.ask(w!("AllowEdit"), None)?;
        Ok(bool::try_from(&answer).unwrap_or(false))
    }

    /// What was put in the cell, and what it shows. "50%" is really 0.5.
    fn holds(&self) -> Result<[String; 2], CannotAct> {
        Ok([self.cell.text(w!("Formula"))?, self.cell.text(w!("Text"))?])
    }
}

/// A cell that Excel has chosen.
pub(crate) struct Chosen(Worker<Option<Found>>);

impl Chosen {
    fn go_to(window: HWND, name: &str) -> Result<Self, CannotAct> {
        let it = Self(Worker::start());
        let (window, name) = (window.0 as usize, name.to_owned());
        it.0.ask(move |found| {
            *found = Some(Found::go_to(HWND(window as *mut _), &name)?);
            Ok(())
        })?;
        Ok(it)
    }

    fn ask<T: Send + 'static>(
        &self,
        question: impl FnOnce(&Found) -> Result<T, CannotAct> + Send + 'static,
    ) -> Result<T, CannotAct> {
        self.0
            .ask(move |found| question(found.as_ref().ok_or(CannotAct::Gone)?))
    }

    pub(crate) fn is_still_chosen(&self) -> Result<bool, CannotAct> {
        self.ask(Found::is_still_chosen)
    }
}

impl Eyes {
    /// Chooses any cell of the open sheet by its address, such as "B12".
    pub fn choose_cell(&self, window: HWND, name: &str) -> Result<Proof, CannotAct> {
        Chosen::go_to(window, name).map(|_| Proof::Seen)
    }

    /// Types a text into a cell, which replaces what it holds, and presses Enter.
    ///
    /// `send` passes each group on, if that is still allowed.
    pub fn type_in_cell(
        &self,
        window: HWND,
        name: &str,
        text: &str,
        stopped: impl Fn() -> bool,
        mut send: impl FnMut(&Batch) -> bool,
    ) -> Result<Proof, CannotAct> {
        let groups = groups(&for_a_cell(text)).map_err(|_| CannotAct::NotText)?;
        if stopped() {
            return Err(CannotAct::Stopped);
        }
        has_the_keyboard(window)?;
        let chosen = Chosen::go_to(window, name)?;
        let (before, spot) = chosen.ask(|cell| {
            if !cell.may_change()? {
                return Err(CannotAct::Disabled);
            }
            Ok((cell.holds()?, cell.middle()?))
        })?;
        self.focus_on_the_sheet(window, &stopped)?;
        Keyboard::new(window, Place::Cell(&chosen, spot), &stopped, &mut send)
            .fill_a_cell(&groups)?;

        // Excel shows a text that it's about to complain about for a moment. But
        // once it has gone on to the next cell, it has accepted the text.
        let mut now = None;
        let mut since = Instant::now();
        wait_for(&stopped, LONGEST, || {
            if !is_enabled(window) {
                return true;
            }
            let says = if is_back_in_the_sheet(window) {
                let answer = chosen.ask(|cell| Ok((cell.is_still_chosen()?, cell.holds()?)));
                answer.map(|(same, holds)| {
                    now = Some(holds);
                    same
                })
            } else {
                Err(CannotAct::Disabled)
            };
            match says {
                Ok(same) => !same || since.elapsed() >= SETTLED,
                Err(_) => {
                    since = Instant::now();
                    false
                }
            }
        })?;
        if !is_enabled(window) {
            return Ok(Proof::SomethingChanged);
        }
        let now = now.ok_or(CannotAct::NotAnswering)?;
        let fits = now.iter().any(|now| now == text);
        Ok(compare(window, &before[0], &now[0], fits))
    }

    /// Someone may have been in the search box or in another part of the window.
    fn focus_on_the_sheet(
        &self,
        window: HWND,
        stopped: &impl Fn() -> bool,
    ) -> Result<(), CannotAct> {
        if is_back_in_the_sheet(window) {
            return Ok(());
        }
        let sheet = sheet_window(window).ok_or(CannotAct::Gone)?;
        // SAFETY: plain calls on objects that Windows gave us.
        unsafe {
            let sheet = self.automation.ElementFromHandle(sheet);
            unless_busy(sheet.and_then(|sheet| sheet.SetFocus()))?;
        }
        if wait_for(stopped, SOON, || is_back_in_the_sheet(window))? {
            Ok(())
        } else {
            Err(CannotAct::KeyboardElsewhere)
        }
    }
}
