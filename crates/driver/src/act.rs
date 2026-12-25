//! Acts on things in a window without using the mouse or keyboard, and then
//! looks whether it worked. "It was sent" is never the same as "done".

use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Accessibility::{
    ExpandCollapseState_Collapsed, ExpandCollapseState_LeafNode, IUIAutomationElement,
    IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern, IUIAutomationScrollPattern,
    IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern, IUIAutomationValuePattern,
    ScrollAmount, ScrollAmount_LargeDecrement, ScrollAmount_LargeIncrement, ScrollAmount_NoAmount,
    UIA_CONTROLTYPE_ID, UIA_ComboBoxControlTypeId, UIA_DocumentControlTypeId,
    UIA_E_ELEMENTNOTAVAILABLE, UIA_E_ELEMENTNOTENABLED, UIA_E_TIMEOUT, UIA_EditControlTypeId,
    UIA_ExpandCollapsePatternId, UIA_InvokePatternId, UIA_PATTERN_ID, UIA_ScrollPatternId,
    UIA_SelectionItemPatternId, UIA_TogglePatternId, UIA_ValuePatternId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumThreadWindows, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible,
};
use windows::core::{BOOL, BSTR, Error, Interface};

use crate::see::{CannotLook, Eyes, From, Limits, View, describe, is_healthy};

/// How long we wait for a result to show.
const PATIENCE: Duration = Duration::from_secs(1);
const LOOK_AGAIN: Duration = Duration::from_millis(15);

/// What we saw afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Proof {
    /// Exactly what we wanted: the box holds the text, or the tick has changed.
    Seen,
    /// Something changed after it, but we can't tell whether that was us.
    SomethingChanged,
    /// Nothing changed, so we aren't sure that it did anything.
    Nothing,
}

/// Nothing was done, except perhaps after `NotAnswering` or `Stopped`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CannotAct {
    /// It isn't there any more.
    Gone,
    /// It is now something else than what we saw, so look again first.
    Changed,
    /// It is greyed out or read-only, or a dialog is in the way.
    Disabled,
    /// We never touch password boxes.
    Secret,
    /// It can't do this. The mouse or keyboard may still work.
    Unsupported,
    /// It is already scrolled all the way.
    AtTheEnd,
    NotAnswering,
    Stopped,
    Refused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Towards {
    Up,
    Down,
}

impl std::convert::From<CannotLook> for CannotAct {
    fn from(error: CannotLook) -> Self {
        match error {
            CannotLook::Gone => Self::Gone,
            CannotLook::NotAnswering => Self::NotAnswering,
            CannotLook::Stopped => Self::Stopped,
            CannotLook::Refused => Self::Refused,
        }
    }
}

fn why(error: &Error) -> CannotAct {
    match error.code().0 as u32 {
        UIA_E_ELEMENTNOTAVAILABLE => CannotAct::Gone,
        UIA_E_ELEMENTNOTENABLED => CannotAct::Disabled,
        UIA_E_TIMEOUT => CannotAct::NotAnswering,
        _ => CannotAct::Refused,
    }
}

/// An action that opens a dialog may not return until the dialog is closed.
/// Then we stop waiting, and look for the result as usual.
fn unless_busy(result: windows::core::Result<()>) -> Result<(), CannotAct> {
    match result {
        Err(error) if error.code().0 as u32 != UIA_E_TIMEOUT => Err(why(&error)),
        _ => Ok(()),
    }
}

fn ability<T: Interface>(element: &IUIAutomationElement, id: UIA_PATTERN_ID) -> Option<T> {
    // SAFETY: a plain call. An element without this ability gives an error.
    unsafe { element.GetCurrentPatternAs(id) }.ok()
}

/// Asks until the answer is yes, we run out of patience, or we're stopped.
fn wait_for(
    stopped: &impl Fn() -> bool,
    mut seen: impl FnMut() -> bool,
) -> Result<bool, CannotAct> {
    let started = Instant::now();
    loop {
        if seen() {
            return Ok(true);
        }
        if stopped() {
            return Err(CannotAct::Stopped);
        }
        if started.elapsed() >= PATIENCE {
            return Ok(false);
        }
        sleep(LOOK_AGAIN);
    }
}

fn proof(seen: bool) -> Proof {
    if seen { Proof::Seen } else { Proof::Nothing }
}

unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
    // SAFETY: `list` is the Vec that `windows_beside` passed in.
    unsafe {
        if IsWindowVisible(window).as_bool() {
            (*(list.0 as *mut Vec<usize>)).push(window.0 as usize);
        }
    }
    true.into()
}

/// The visible windows that the same part of the app has open, in a fixed order.
fn windows_beside(window: HWND) -> Vec<usize> {
    let mut list: Vec<usize> = Vec::new();
    // SAFETY: the callback matches, and the list outlives the call.
    unsafe {
        let thread = GetWindowThreadProcessId(window, None);
        let _ = EnumThreadWindows(thread, Some(collect), LPARAM(&raw mut list as isize));
    }
    list.sort_unstable();
    list
}

/// Only real text boxes. A cell in Excel takes the text and even gives it back
/// when asked, but never puts it in the sheet.
fn keeps_its_word(kind: UIA_CONTROLTYPE_ID) -> bool {
    [
        UIA_ComboBoxControlTypeId,
        UIA_DocumentControlTypeId,
        UIA_EditControlTypeId,
    ]
    .contains(&kind)
}

/// Apps disagree about how a line ends.
fn plain_lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

impl Eyes {
    /// Makes sure that it's still the thing we saw.
    fn still_the_same(
        &self,
        view: &View,
        which: usize,
        stopped: &impl Fn() -> bool,
    ) -> Result<IUIAutomationElement, CannotAct> {
        if stopped() {
            return Err(CannotAct::Stopped);
        }
        is_healthy(view.window)?;
        // SAFETY: only asks about a window.
        if !unsafe { IsWindowEnabled(view.window) }.as_bool() {
            return Err(CannotAct::Disabled);
        }
        let (Some(old), Some(handle)) = (view.elements.get(which), view.handles.get(which)) else {
            return Err(CannotAct::Gone);
        };
        // SAFETY: a plain call on objects that Windows gave us.
        let fresh = unsafe { handle.BuildUpdatedCache(&self.wanted) }.map_err(|e| why(&e))?;
        let new = describe(&fresh, None);
        if new.secret || old.secret {
            Err(CannotAct::Secret)
        } else if new.kind != old.kind || new.name != old.name {
            Err(CannotAct::Changed)
        } else if !new.enabled {
            Err(CannotAct::Disabled)
        } else {
            Ok(fresh)
        }
    }

    /// Presses a button, ticks a box, chooses an item or opens a menu.
    /// `view` must have begun at the top.
    pub fn press(
        &self,
        view: &View,
        which: usize,
        stopped: impl Fn() -> bool,
    ) -> Result<Proof, CannotAct> {
        let it = self.still_the_same(view, which, &stopped)?;
        // SAFETY: plain calls on objects that Windows gave us.
        unsafe {
            if let Some(tick) = ability::<IUIAutomationTogglePattern>(&it, UIA_TogglePatternId) {
                let before = tick.CurrentToggleState().map_err(|e| why(&e))?;
                unless_busy(tick.Toggle())?;
                let changed = || tick.CurrentToggleState().is_ok_and(|now| now != before);
                return wait_for(&stopped, changed).map(proof);
            }
            let item: Option<IUIAutomationSelectionItemPattern> =
                ability(&it, UIA_SelectionItemPatternId);
            if let Some(item) = item {
                unless_busy(item.Select())?;
                let chosen = || item.CurrentIsSelected().is_ok_and(|yes| yes.as_bool());
                return wait_for(&stopped, chosen).map(proof);
            }
            if let Some(button) = ability::<IUIAutomationInvokePattern>(&it, UIA_InvokePatternId) {
                let in_front = GetForegroundWindow();
                let windows = windows_beside(view.window);
                unless_busy(button.Invoke())?;
                return self.look_for_change(view, which, &stopped, || {
                    // A dialog switches off the window behind it.
                    if !IsWindowEnabled(view.window).as_bool() {
                        return true;
                    }
                    // Many menus are small windows that never come to the front.
                    if windows_beside(view.window) != windows {
                        return true;
                    }
                    // Pressing it can bring its own window to the front. That
                    // doesn't show that the press did anything.
                    let now = GetForegroundWindow();
                    now != in_front && now != view.window && !now.is_invalid()
                });
            }
            let menu: Option<IUIAutomationExpandCollapsePattern> =
                ability(&it, UIA_ExpandCollapsePatternId);
            if let Some(menu) = menu {
                let before = menu.CurrentExpandCollapseState().map_err(|e| why(&e))?;
                if before == ExpandCollapseState_LeafNode {
                    return Err(CannotAct::Unsupported);
                }
                unless_busy(if before == ExpandCollapseState_Collapsed {
                    menu.Expand()
                } else {
                    menu.Collapse()
                })?;
                let changed = || {
                    let now = menu.CurrentExpandCollapseState();
                    now.is_ok_and(|now| now != before)
                };
                return wait_for(&stopped, changed).map(proof);
            }
        }
        Err(CannotAct::Unsupported)
    }

    /// A button can do anything, so all we can do is look for a difference.
    fn look_for_change(
        &self,
        before: &View,
        which: usize,
        stopped: &impl Fn() -> bool,
        mut quick_sign: impl FnMut() -> bool,
    ) -> Result<Proof, CannotAct> {
        let started = Instant::now();
        while started.elapsed() < PATIENCE {
            if stopped() {
                return Err(CannotAct::Stopped);
            }
            let changed = quick_sign()
                || match self.still_the_same(before, which, stopped) {
                    // A dialog may have made it unavailable, or closed it.
                    Err(CannotAct::Gone | CannotAct::Changed | CannotAct::Disabled) => true,
                    Err(error) => return Err(error),
                    Ok(_) => {
                        match self.look(before.window, From::Top, &Limits::default(), stopped) {
                            Ok(now) => now.differs_from(before),
                            Err(CannotLook::Gone) => true,
                            Err(error) => return Err(error.into()),
                        }
                    }
                };
            if changed {
                return Ok(Proof::SomethingChanged);
            }
            sleep(LOOK_AGAIN);
        }
        Ok(Proof::Nothing)
    }

    /// Replaces everything in a text box. It doesn't press Enter.
    pub fn set_text(
        &self,
        view: &View,
        which: usize,
        text: &str,
        stopped: impl Fn() -> bool,
    ) -> Result<Proof, CannotAct> {
        let it = self.still_the_same(view, which, &stopped)?;
        if !keeps_its_word(view.elements[which].kind) {
            return Err(CannotAct::Unsupported);
        }
        let value: IUIAutomationValuePattern =
            ability(&it, UIA_ValuePatternId).ok_or(CannotAct::Unsupported)?;
        // SAFETY: plain calls on objects that Windows gave us.
        unsafe {
            if value.CurrentIsReadOnly().map_err(|e| why(&e))?.as_bool() {
                return Err(CannotAct::Disabled);
            }
            unless_busy(value.SetValue(&BSTR::from(text)))?;
            let wanted = plain_lines(text);
            let holds_it = || {
                let now = value.CurrentValue();
                now.is_ok_and(|now| plain_lines(&String::from_utf16_lossy(&now)) == wanted)
            };
            wait_for(&stopped, holds_it).map(proof)
        }
    }

    /// Scrolls one page, using this thing or the closest one around it that can.
    pub fn scroll(
        &self,
        view: &View,
        which: usize,
        towards: Towards,
        stopped: impl Fn() -> bool,
    ) -> Result<Proof, CannotAct> {
        let mut it = self.still_the_same(view, which, &stopped)?;
        // SAFETY: plain calls on objects that Windows gave us.
        unsafe {
            let area = loop {
                let area = ability::<IUIAutomationScrollPattern>(&it, UIA_ScrollPatternId);
                let can = |area: &IUIAutomationScrollPattern| {
                    area.CurrentVerticallyScrollable()
                        .is_ok_and(|yes| yes.as_bool())
                };
                if let Some(area) = area.filter(can) {
                    break area;
                }
                if stopped() {
                    return Err(CannotAct::Stopped);
                }
                let window = &view.handles[view.top()];
                let at_the_top = self.automation.CompareElements(&it, window);
                if at_the_top.is_ok_and(|yes| yes.as_bool()) {
                    return Err(CannotAct::Unsupported);
                }
                it = self
                    .walker
                    .GetParentElementBuildCache(&it, &self.wanted)
                    .map_err(|_| CannotAct::Unsupported)?;
            };
            let place = || area.CurrentVerticalScrollPercent();
            let before = place().map_err(|e| why(&e))?;
            let (amount, end): (ScrollAmount, f64) = match towards {
                Towards::Up => (ScrollAmount_LargeDecrement, 0.0),
                Towards::Down => (ScrollAmount_LargeIncrement, 100.0),
            };
            if (before - end).abs() < 0.01 {
                return Err(CannotAct::AtTheEnd);
            }
            unless_busy(area.Scroll(ScrollAmount_NoAmount, amount))?;
            let moved = || {
                place().is_ok_and(|now| match towards {
                    Towards::Up => now < before,
                    Towards::Down => now > before,
                })
            };
            wait_for(&stopped, moved).map(proof)
        }
    }
}
