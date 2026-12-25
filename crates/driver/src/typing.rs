//! Types with the keyboard, for things that can't be filled in directly.
//!
//! Keys go to whatever has the keyboard at that moment, which can change at any
//! time. So a text is typed in small groups, and before each one we make sure
//! that the keyboard still belongs to the right box.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::PtInRect;
use windows::Win32::UI::Accessibility::{
    IUIAutomationElement, IUIAutomationTextPattern, IUIAutomationValuePattern,
    UIA_IsReadOnlyAttributeId, UIA_TextPatternId, UIA_ValuePatternId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, IsWindowEnabled, VK_CONTROL, VK_DELETE, VK_ESCAPE, VK_LWIN, VK_MENU,
    VK_RETURN, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GUITHREADINFO, GetAncestor, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo,
    GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
};

use crate::act::{
    CannotAct, PATIENCE, Proof, SOON, ability, keeps_its_word, plain_lines, unless_busy, wait_for,
    why,
};
use crate::batch::{Batch, Input};
use crate::see::{Eyes, View, describe, is_healthy};
use crate::sheet::Chosen;
use crate::text::{groups, was_typed};

/// A longer text than this isn't read back.
const READABLE: i32 = 1_000_000;

/// When a box holds something else than we typed, and stays like that for this
/// long, the app is done with it.
pub(crate) const SETTLED: Duration = Duration::from_millis(250);
/// Some boxes never stop changing.
pub(crate) const LONGEST: Duration = Duration::from_secs(5);

/// The small box that Excel opens on top of a cell while someone types in it.
const CELL_EDITOR: &str = "EXCEL6";

impl Eyes {
    /// Types a text where the cursor is in a text box. It never presses Enter.
    ///
    /// `send` passes each group on, if that is still allowed.
    pub fn type_text(
        &self,
        view: &View,
        which: usize,
        text: &str,
        stopped: impl Fn() -> bool,
        mut send: impl FnMut(&Batch) -> bool,
    ) -> Result<Proof, CannotAct> {
        let it = self.still_the_same(view, which, &stopped)?;
        if !keeps_its_word(view.elements[which].kind) {
            return Err(CannotAct::Unsupported);
        }
        if is_read_only(&it)? {
            return Err(CannotAct::Disabled);
        }
        let groups = groups(text).map_err(|_| CannotAct::NotText)?;

        has_the_keyboard(view.window)?;
        let target = self.focus_on(&it, &stopped)?;
        // If we can't read it, we'd never know where the text went.
        let before = content(&it).ok_or(CannotAct::Unsupported)?;
        let mut keyboard =
            Keyboard::new(view.window, Place::Box(self, target), &stopped, &mut send);
        keyboard.type_in_a_box(&it, &groups, &before)
    }

    /// Gives it the keyboard. The answer is what really has it, which for some
    /// boxes is a part inside.
    fn focus_on(
        &self,
        it: &IUIAutomationElement,
        stopped: &impl Fn() -> bool,
    ) -> Result<IUIAutomationElement, CannotAct> {
        // SAFETY: plain calls on objects that Windows gave us.
        unsafe {
            if self.focus_inside(it).is_none() {
                unless_busy(it.SetFocus())?;
            }
        }
        let mut focus = None;
        wait_for(stopped, SOON, || {
            focus = self.focus_inside(it);
            focus.is_some()
        })?;
        let focus = focus.ok_or(CannotAct::KeyboardElsewhere)?;
        if describe(&focus, None).secret {
            return Err(CannotAct::Secret);
        }
        Ok(focus)
    }

    /// What has the keyboard, if that is this thing or a part of it.
    fn focus_inside(&self, it: &IUIAutomationElement) -> Option<IUIAutomationElement> {
        // SAFETY: plain calls on objects that Windows gave us.
        unsafe {
            let focus = self.automation.GetFocusedElementBuildCache(&self.wanted);
            let focus = focus.ok()?;
            let mut around = focus.clone();
            // The text part of a list box is right inside it.
            for _ in 0..3 {
                let same = self.automation.CompareElements(&around, it);
                if same.is_ok_and(|same| same.as_bool()) {
                    return Some(focus);
                }
                let next = self
                    .walker
                    .GetParentElementBuildCache(&around, &self.wanted);
                around = next.ok()?;
            }
        }
        None
    }

    fn has_focus(&self, target: &IUIAutomationElement) -> Result<bool, CannotAct> {
        // SAFETY: plain calls on objects that Windows gave us.
        unsafe {
            let focus = self.automation.GetFocusedElementBuildCache(&self.wanted);
            let focus = focus.map_err(|e| why(&e))?;
            if describe(&focus, None).secret {
                return Err(CannotAct::Secret);
            }
            let same = self.automation.CompareElements(&focus, target);
            Ok(same.is_ok_and(|same| same.as_bool()))
        }
    }
}

/// Where the text has to go.
pub(crate) enum Place<'a> {
    /// What must have the keyboard.
    Box(&'a Eyes, IUIAutomationElement),
    /// A cell in Excel, and its middle on the screen.
    Cell(&'a Chosen, POINT),
}

/// Passes on what we type, but only while the keyboard is in the right place.
pub(crate) struct Keyboard<'a, Stopped, Send> {
    window: HWND,
    place: Place<'a>,
    /// Whether a part of the text has been sent.
    typing: bool,
    stopped: &'a Stopped,
    send: &'a mut Send,
}

impl<'a, Stopped: Fn() -> bool, Send: FnMut(&Batch) -> bool> Keyboard<'a, Stopped, Send> {
    pub(crate) fn new(
        window: HWND,
        place: Place<'a>,
        stopped: &'a Stopped,
        send: &'a mut Send,
    ) -> Self {
        Self {
            window,
            place,
            typing: false,
            stopped,
            send,
        }
    }

    fn type_in_a_box(
        &mut self,
        it: &IUIAutomationElement,
        groups: &[Batch],
        before: &str,
    ) -> Result<Proof, CannotAct> {
        let mut so_far = String::new();
        let mut last = before.to_owned();
        for (count, group) in groups.iter().enumerate() {
            self.pass_on(group)?;
            so_far += &plain(&letters(group));
            // Letters wait in a queue until the app takes them. Meanwhile the
            // keyboard could still move on, so we can't look for that yet.
            let is_last = count + 1 == groups.len();
            let fits = |now: &str| was_typed(before, now, &so_far);
            let quiet = |now: &str| {
                if fits(now) && now.len() == before.len() + so_far.len() {
                    Duration::ZERO
                } else if fits(now) || !is_last {
                    // A selected part may have been replaced. But "hell" in front
                    // of "one" looks like that too, before the "o" arrives.
                    SETTLED
                } else {
                    PATIENCE
                }
            };
            let now = until_it_is_quiet(self.window, &last, || content(it), quiet, self.stopped)?;
            // If it takes no more, the rest won't arrive either.
            if is_last || now == last {
                return Ok(compare(self.window, before, &now, is_last && fits(&now)));
            }
            last = now;
        }
        Ok(Proof::Nothing)
    }

    pub(crate) fn fill_a_cell(&mut self, groups: &[Batch]) -> Result<(), CannotAct> {
        for group in groups {
            let is_first = !self.typing;
            self.pass_on(group)?;
            if is_first && !wait_for(self.stopped, PATIENCE, || self.is_in_the_cell())? {
                has_the_keyboard(self.window)?;
                if cell_editor(self.window).is_some() {
                    // Nobody was typing before us, so this is only our text.
                    let _ = (self.send)(&press(&[VK_ESCAPE.0]));
                }
                return Err(CannotAct::KeyboardElsewhere);
            }
        }
        self.pass_on(&finish_a_cell())
    }

    fn is_in_the_cell(&self) -> bool {
        let Place::Cell(_, spot) = &self.place else {
            return false;
        };
        // SAFETY: only compares numbers.
        cell_editor(self.window).is_some_and(|editor| unsafe { PtInRect(&editor, *spot) }.as_bool())
    }

    fn pass_on(&mut self, batch: &Batch) -> Result<(), CannotAct> {
        // Together with Ctrl, a letter is a shortcut.
        if !wait_for(self.stopped, PATIENCE, || !is_shortcut_key_down())? {
            return Err(CannotAct::KeyHeldDown);
        }
        has_the_keyboard(self.window)?;
        let right = match &self.place {
            Place::Box(eyes, target) => eyes.has_focus(target)?,
            Place::Cell(..) if self.typing => self.is_in_the_cell(),
            Place::Cell(cell, _) => is_back_in_the_sheet(self.window) && cell.is_still_chosen()?,
        };
        if !right {
            Err(CannotAct::KeyboardElsewhere)
        } else if (self.send)(batch) {
            self.typing = true;
            Ok(())
        } else if self.typing {
            Err(CannotAct::Stopped)
        } else {
            Err(CannotAct::Refused)
        }
    }
}

/// Waits until the text has changed since `last` and then stayed the same for
/// long enough, which `quiet` decides. The answer is the text at that moment.
///
/// It never gives up while the text is still changing, or while the app is too
/// busy to answer. Notepad sometimes needs more than a second for 16 letters, and
/// Excel can take three to redraw a large chart.
fn until_it_is_quiet(
    window: HWND,
    last: &str,
    says: impl Fn() -> Option<String>,
    quiet: impl Fn(&str) -> Duration,
    stopped: &impl Fn() -> bool,
) -> Result<String, CannotAct> {
    let mut latest = last.to_owned();
    let mut since = Instant::now();
    let settled = wait_for(stopped, LONGEST, || {
        if is_healthy(window).is_err() {
            since = Instant::now();
            return false;
        }
        if let Some(now) = says()
            && now != latest
        {
            latest = now;
            since = Instant::now();
        }
        let same_for = since.elapsed();
        same_for >= PATIENCE || latest != last && same_for >= quiet(&latest)
    })?;
    if !settled && latest == last {
        // It was busy all the time, so we don't know what it says now.
        return Err(CannotAct::NotAnswering);
    }
    Ok(latest)
}

/// The text that a group types.
fn letters(group: &Batch) -> String {
    let units = group.inputs().iter().filter_map(|input| match input {
        Input::Letter(unit) => Some(*unit),
        _ => None,
    });
    String::from_utf16_lossy(&units.collect::<Vec<_>>())
}

/// Without Delete, Excel would add the rest of its suggestion: "Apple" becomes
/// "Applesauce" if there's one above it. If there is none, Delete does nothing.
fn finish_a_cell() -> Batch {
    press(&[VK_DELETE.0, VK_RETURN.0])
}

fn press(keys: &[u16]) -> Batch {
    let inputs = keys
        .iter()
        .flat_map(|key| [Input::KeyDown(*key), Input::KeyUp(*key)]);
    Batch::new(inputs.collect()).expect("every key is released")
}

/// Whether what we type goes to this window, and no dialog is in the way.
pub(crate) fn has_the_keyboard(window: HWND) -> Result<(), CannotAct> {
    // SAFETY: only asks about windows.
    unsafe {
        if GetAncestor(GetForegroundWindow(), GA_ROOT) != GetAncestor(window, GA_ROOT) {
            Err(CannotAct::KeyboardElsewhere)
        } else if !IsWindowEnabled(window).as_bool() {
            Err(CannotAct::Disabled)
        } else {
            Ok(())
        }
    }
}

fn is_shortcut_key_down() -> bool {
    let keys = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN];
    // SAFETY: only reads the state of a key.
    keys.iter()
        .any(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0)
}

/// The small window inside this one that has the keyboard, if it is of this
/// kind. This never bothers the app itself.
fn focused_part(window: HWND, kind: &str) -> Option<HWND> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    let mut class = [0; 16];
    // SAFETY: only asks about windows, and everything is valid for writing.
    unsafe {
        GetGUIThreadInfo(GetWindowThreadProcessId(window, None), &mut info).ok()?;
        let part = info.hwndFocus;
        let length = GetClassNameW(part, &mut class) as usize;
        let is_it = String::from_utf16_lossy(&class[..length]) == kind
            && GetAncestor(part, GA_ROOT) == GetAncestor(window, GA_ROOT)
            && IsWindowVisible(part).as_bool();
        is_it.then_some(part)
    }
}

/// Where Excel's box for typing in a cell is, if it has the keyboard. At first
/// it is still hidden, and in the place of the cell before this one.
pub(crate) fn cell_editor(window: HWND) -> Option<RECT> {
    let editor = focused_part(window, CELL_EDITOR)?;
    let mut area = RECT::default();
    // SAFETY: only asks about a window, and `area` is valid for writing.
    unsafe { GetWindowRect(editor, &mut area) }.ok()?;
    Some(area)
}

/// Whether Excel has finished with what we typed.
pub(crate) fn is_back_in_the_sheet(window: HWND) -> bool {
    focused_part(window, "EXCEL7").is_some() && is_healthy(window).is_ok()
}

/// A dialog switches off the window behind it.
pub(crate) fn is_enabled(window: HWND) -> bool {
    // SAFETY: only asks about a window.
    unsafe { IsWindowEnabled(window) }.as_bool()
}

pub(crate) fn compare(window: HWND, before: &str, now: &str, fits: bool) -> Proof {
    if fits {
        Proof::Seen
    } else if now != before {
        Proof::Altered
    } else if is_enabled(window) {
        Proof::Nothing
    } else {
        // A dialog may tell the person why.
        Proof::SomethingChanged
    }
}

fn is_read_only(it: &IUIAutomationElement) -> Result<bool, CannotAct> {
    // SAFETY: plain calls on objects that Windows gave us.
    unsafe {
        if let Some(value) = ability::<IUIAutomationValuePattern>(it, UIA_ValuePatternId) {
            let fixed = value.CurrentIsReadOnly().map_err(|e| why(&e))?;
            return Ok(fixed.as_bool());
        }
        let text: IUIAutomationTextPattern =
            ability(it, UIA_TextPatternId).ok_or(CannotAct::Unsupported)?;
        let all = text.DocumentRange().map_err(|e| why(&e))?;
        let fixed = all.GetAttributeValue(UIA_IsReadOnlyAttributeId);
        let fixed = fixed.map_err(|e| why(&e))?;
        // It can also be "partly" or "unknown".
        Ok(bool::try_from(&fixed).unwrap_or(false))
    }
}

/// Web pages keep some spaces as a special kind.
fn plain(text: &str) -> String {
    text.replace('\u{a0}', " ")
}

/// What it says now, as [`plain`] text.
fn content(it: &IUIAutomationElement) -> Option<String> {
    // SAFETY: plain calls on objects that Windows gave us.
    let text = unsafe {
        if let Some(value) = ability::<IUIAutomationValuePattern>(it, UIA_ValuePatternId) {
            value.CurrentValue()
        } else {
            let text: IUIAutomationTextPattern = ability(it, UIA_TextPatternId)?;
            text.DocumentRange().and_then(|all| all.GetText(READABLE))
        }
    };
    Some(plain(&plain_lines(&String::from_utf16_lossy(&text.ok()?))))
}
