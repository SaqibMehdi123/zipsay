//! Acts on things in a window without using the mouse or keyboard, and then
//! looks whether it worked. "It was sent" is never the same as "done".

use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, POINT};
use windows::Win32::UI::Accessibility::{
    ExpandCollapseState_Collapsed, ExpandCollapseState_LeafNode, IUIAutomationElement,
    IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern, IUIAutomationScrollPattern,
    IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern, IUIAutomationValuePattern,
    ScrollAmount, ScrollAmount_LargeDecrement, ScrollAmount_LargeIncrement, ScrollAmount_NoAmount,
    UIA_CONTROLTYPE_ID, UIA_ComboBoxControlTypeId, UIA_DocumentControlTypeId,
    UIA_E_ELEMENTNOTAVAILABLE, UIA_E_ELEMENTNOTENABLED, UIA_E_TIMEOUT, UIA_EditControlTypeId,
    UIA_ExpandCollapsePatternId, UIA_InvokePatternId, UIA_PATTERN_ID, UIA_ScrollPatternId,
    UIA_ScrollPatternNoScroll, UIA_SelectionItemPatternId, UIA_TogglePatternId, UIA_ValuePatternId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumThreadWindows, GA_ROOT, GetAncestor, GetForegroundWindow, GetWindowThreadProcessId,
    IsWindowVisible, WindowFromPoint,
};
use windows::core::{BOOL, BSTR, Error, Interface};

use crate::batch::{Batch, Button, Input};
use crate::see::{CannotLook, Element, Eyes, From, Limits, View, describe, is_healthy};

/// How long we wait for a result to show.
pub(crate) const PATIENCE: Duration = Duration::from_secs(1);
/// Long enough for a scroll that works, which takes 10 to 60 ms.
pub(crate) const SOON: Duration = Duration::from_millis(250);
const LOOK_AGAIN: Duration = Duration::from_millis(15);

/// How an action went.
#[derive(Debug)]
pub struct Done {
    pub proof: Proof,
    /// The window as it is now, if finding out took a whole new look at it. The
    /// next action can begin with this one.
    pub now: Option<View>,
}

impl std::convert::From<Proof> for Done {
    fn from(proof: Proof) -> Self {
        Self { proof, now: None }
    }
}

/// What we saw afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Proof {
    /// Exactly what we wanted: the box holds the text, or the tick has changed.
    Seen,
    /// It arrived, but the app made something else of it. Excel turns "1/2" into
    /// a date, and many apps correct spelling.
    Altered,
    /// Something changed after it, but we can't tell whether that was us.
    SomethingChanged,
    /// Nothing changed, so we aren't sure that it did anything.
    Nothing,
}

/// Nothing was done, except perhaps after `NotAnswering` or `Stopped`. When
/// typing, a part of the text may already be there after any of these.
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
    /// Something else is on top of it, so a click would land there.
    Covered,
    /// It is already scrolled all the way.
    AtTheEnd,
    NotAnswering,
    Stopped,
    Refused,
    /// The text has a line break or another character that does something.
    NotText,
    /// It isn't the address of a single cell in this sheet.
    NoSuchCell,
    /// What we'd type would end up in another place.
    KeyboardElsewhere,
    /// Somebody holds down Ctrl, Shift, Alt or the Windows key.
    KeyHeldDown,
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

pub(crate) fn why(error: &Error) -> CannotAct {
    match error.code().0 as u32 {
        UIA_E_ELEMENTNOTAVAILABLE => CannotAct::Gone,
        UIA_E_ELEMENTNOTENABLED => CannotAct::Disabled,
        UIA_E_TIMEOUT => CannotAct::NotAnswering,
        _ => CannotAct::Refused,
    }
}

/// An action that opens a dialog may not return until the dialog is closed.
/// Then we stop waiting, and look for the result as usual. False means that the
/// app hasn't said that it's done, so it may still do it later.
pub(crate) fn unless_busy(result: windows::core::Result<()>) -> Result<bool, CannotAct> {
    match result {
        Ok(()) => Ok(true),
        Err(error) if error.code().0 as u32 == UIA_E_TIMEOUT => Ok(false),
        Err(error) => Err(why(&error)),
    }
}

pub(crate) fn ability<T: Interface>(
    element: &IUIAutomationElement,
    id: UIA_PATTERN_ID,
) -> Option<T> {
    // SAFETY: a plain call. An element without this ability gives an error.
    unsafe { element.GetCurrentPatternAs(id) }.ok()
}

/// Asks until the answer is yes, we run out of patience, or we're stopped.
pub(crate) fn wait_for(
    stopped: &impl Fn() -> bool,
    patience: Duration,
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
        if started.elapsed() >= patience {
            return Ok(false);
        }
        sleep(LOOK_AGAIN);
    }
}

fn point_and(
    spot: POINT,
    action: Input,
    send: impl FnOnce(&Batch) -> bool,
) -> Result<(), CannotAct> {
    let (x, y) = (spot.x, spot.y);
    let batch = Batch::new(vec![Input::MoveTo { x, y }, action]);
    let batch = batch.map_err(|_| CannotAct::Refused)?;
    if send(&batch) {
        Ok(())
    } else {
        Err(CannotAct::Refused)
    }
}

/// Waits for the result of something we asked for. We only say that nothing
/// happened if the app was done with it, and then told us that nothing changed.
/// Otherwise it may still happen, and doing it again could do it twice.
fn result_of(
    done: bool,
    stopped: &impl Fn() -> bool,
    mut check: impl FnMut() -> windows::core::Result<bool>,
) -> Result<Proof, CannotAct> {
    let mut last = Ok(false);
    let seen = wait_for(stopped, PATIENCE, || {
        last = check();
        matches!(last, Ok(true))
    })?;
    match last {
        _ if seen => Ok(Proof::Seen),
        // Choosing something can also close the list it's in.
        Err(error) if why(&error) == CannotAct::Gone => Ok(Proof::SomethingChanged),
        Ok(_) if done => Ok(Proof::Nothing),
        _ => Err(CannotAct::NotAnswering),
    }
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

/// Looks for signs outside the window's own content: a dialog, a menu, or
/// another window coming to the front.
fn window_signs(window: HWND) -> impl FnMut() -> Option<Proof> {
    // SAFETY: only asks about windows.
    let in_front = unsafe { GetForegroundWindow() };
    let beside = windows_beside(window);
    move || {
        // SAFETY: as above.
        let (enabled, now) = unsafe { (IsWindowEnabled(window), GetForegroundWindow()) };
        // A dialog switches off the window behind it.
        let dialog = !enabled.as_bool();
        // Many menus are small windows that never come to the front.
        let menu = windows_beside(window) != beside;
        // Pressing something can bring its own window to the front. That
        // doesn't show that the press did anything.
        let other = now != in_front && now != window && !now.is_invalid();
        (dialog || menu || other).then_some(Proof::SomethingChanged)
    }
}

/// Whether two things have the same kind, name and place on the screen.
fn looks_the_same(one: &Element, other: &Element) -> bool {
    one.kind == other.kind && one.name == other.name && one.area == other.area
}

/// Whether it is ticked, chosen and open, as far as it can be.
fn condition(it: &IUIAutomationElement) -> [Option<i32>; 3] {
    let tick: Option<IUIAutomationTogglePattern> = ability(it, UIA_TogglePatternId);
    let item: Option<IUIAutomationSelectionItemPattern> = ability(it, UIA_SelectionItemPatternId);
    let menu: Option<IUIAutomationExpandCollapsePattern> = ability(it, UIA_ExpandCollapsePatternId);
    // SAFETY: plain calls on objects that Windows gave us.
    unsafe {
        [
            tick.and_then(|tick| tick.CurrentToggleState().ok())
                .map(|state| state.0),
            item.and_then(|item| item.CurrentIsSelected().ok())
                .map(|state| state.0),
            menu.and_then(|menu| menu.CurrentExpandCollapseState().ok())
                .map(|state| state.0),
        ]
    }
}

/// Only real text boxes. A cell in Excel takes the text and even gives it back
/// when asked, but never puts it in the sheet.
pub(crate) fn keeps_its_word(kind: UIA_CONTROLTYPE_ID) -> bool {
    [
        UIA_ComboBoxControlTypeId,
        UIA_DocumentControlTypeId,
        UIA_EditControlTypeId,
    ]
    .contains(&kind)
}

/// Apps disagree about how a line ends.
pub(crate) fn plain_lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

impl Eyes {
    /// Makes sure that it's still the thing we saw.
    pub(crate) fn still_the_same(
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
    ) -> Result<Done, CannotAct> {
        let it = self.still_the_same(view, which, &stopped)?;
        // SAFETY: plain calls on objects that Windows gave us.
        unsafe {
            if let Some(tick) = ability::<IUIAutomationTogglePattern>(&it, UIA_TogglePatternId) {
                let before = tick.CurrentToggleState().map_err(|e| why(&e))?;
                let done = unless_busy(tick.Toggle())?;
                let changed = || tick.CurrentToggleState().map(|now| now != before);
                return result_of(done, &stopped, changed).map(Done::from);
            }
            let item: Option<IUIAutomationSelectionItemPattern> =
                ability(&it, UIA_SelectionItemPatternId);
            if let Some(item) = item {
                let done = unless_busy(item.Select())?;
                let chosen = || item.CurrentIsSelected().map(|yes| yes.as_bool());
                return result_of(done, &stopped, chosen).map(Done::from);
            }
            if let Some(button) = ability::<IUIAutomationInvokePattern>(&it, UIA_InvokePatternId) {
                let signs = window_signs(view.window);
                let done = unless_busy(button.Invoke())?;
                return self.look_for_change(view, which, done, &stopped, signs);
            }
            let menu: Option<IUIAutomationExpandCollapsePattern> =
                ability(&it, UIA_ExpandCollapsePatternId);
            if let Some(menu) = menu {
                let before = menu.CurrentExpandCollapseState().map_err(|e| why(&e))?;
                if before == ExpandCollapseState_LeafNode {
                    return Err(CannotAct::Unsupported);
                }
                let done = unless_busy(if before == ExpandCollapseState_Collapsed {
                    menu.Expand()
                } else {
                    menu.Collapse()
                })?;
                let changed = || menu.CurrentExpandCollapseState().map(|now| now != before);
                return result_of(done, &stopped, changed).map(Done::from);
            }
        }
        Err(CannotAct::Unsupported)
    }

    /// A button can do anything, so all we can do is look for a difference.
    fn look_for_change(
        &self,
        before: &View,
        which: usize,
        done: bool,
        stopped: &impl Fn() -> bool,
        mut quick_sign: impl FnMut() -> Option<Proof>,
    ) -> Result<Done, CannotAct> {
        let started = Instant::now();
        let mut is_sure = false;
        while started.elapsed() < PATIENCE {
            let mut seen = None;
            is_sure = done;
            if stopped() {
                return Err(CannotAct::Stopped);
            }
            if let Some(proof) = quick_sign() {
                return Ok(proof.into());
            }
            let changed = match self.still_the_same(before, which, stopped) {
                // A dialog may have made it unavailable, or closed it.
                Err(CannotAct::Gone | CannotAct::Changed | CannotAct::Disabled) => true,
                Err(error @ (CannotAct::Stopped | CannotAct::NotAnswering)) => return Err(error),
                // We have acted already, so any other problem only means that we
                // must look again. Excel often has one right after scrolling.
                _ => match self.look(before.window, From::Top, &before.limits, stopped) {
                    Ok(now) => {
                        let differs = now.differs_from(before);
                        seen = Some(now);
                        differs
                    }
                    Err(CannotLook::Gone) => true,
                    Err(CannotLook::Refused) => {
                        is_sure = false;
                        false
                    }
                    Err(error) => return Err(error.into()),
                },
            };
            if changed {
                return Ok(Done {
                    proof: Proof::SomethingChanged,
                    now: seen,
                });
            }
            sleep(LOOK_AGAIN);
        }
        if is_sure {
            Ok(Proof::Nothing.into())
        } else {
            Err(CannotAct::NotAnswering)
        }
    }

    /// Finds a spot on it that nothing else covers.
    fn aim(&self, view: &View, it: &IUIAutomationElement) -> Result<POINT, CannotAct> {
        let mut spot = POINT::default();
        // SAFETY: plain calls on objects that Windows gave us, and `spot` is
        // valid for writing.
        unsafe {
            let known = it.GetClickablePoint(&mut spot);
            if !known.is_ok_and(|yes| yes.as_bool()) {
                let area = it.CachedBoundingRectangle().map_err(|e| why(&e))?;
                if area.right <= area.left || area.bottom <= area.top {
                    return Err(CannotAct::Unsupported);
                }
                spot.x = area.left + (area.right - area.left) / 2;
                spot.y = area.top + (area.bottom - area.top) / 2;
            }
            let owner = GetAncestor(WindowFromPoint(spot), GA_ROOT);
            if owner != GetAncestor(view.window, GA_ROOT) {
                return Err(CannotAct::Covered);
            }
        }
        let wanted = describe(it, None);
        let is_it = |there: &IUIAutomationElement| {
            // SAFETY: a plain call on objects that Windows gave us.
            let same = unsafe { self.automation.CompareElements(there, it) };
            // Excel often makes new objects for the same cells.
            same.is_ok_and(|same| same.as_bool()) || looks_the_same(&describe(there, None), &wanted)
        };
        match self.at(spot, is_it) {
            Some(_) => Ok(spot),
            None => Err(CannotAct::Covered),
        }
    }

    /// What is at this spot, or the closest thing around it that fits. The spot
    /// itself may belong to a part of it, such as the text on a button.
    pub(crate) fn at(
        &self,
        spot: POINT,
        fits: impl Fn(&IUIAutomationElement) -> bool,
    ) -> Option<IUIAutomationElement> {
        // SAFETY: plain calls on objects that Windows gave us.
        unsafe {
            let there = self
                .automation
                .ElementFromPointBuildCache(spot, &self.wanted);
            let mut there = there.ok()?;
            for _ in 0..Limits::default().depth {
                if fits(&there) {
                    return Some(there);
                }
                let around = self.walker.GetParentElementBuildCache(&there, &self.wanted);
                there = around.ok()?;
            }
        }
        None
    }

    /// Clicks on it with the mouse. `send` passes the click on, if that is still
    /// allowed. `view` must have begun at the top.
    pub fn click(
        &self,
        view: &View,
        which: usize,
        button: Button,
        stopped: impl Fn() -> bool,
        send: impl FnOnce(&Batch) -> bool,
    ) -> Result<Done, CannotAct> {
        let it = self.still_the_same(view, which, &stopped)?;
        let before = condition(&it);
        let mut signs = window_signs(view.window);
        let spot = self.aim(view, &it)?;
        point_and(spot, Input::Click(button), send)?;
        self.look_for_change(view, which, true, &stopped, || {
            if condition(&it) != before {
                Some(Proof::Seen)
            } else {
                signs()
            }
        })
    }

    /// Turns the mouse wheel on it, for things that [`Eyes::scroll`] can't move.
    pub fn wheel(
        &self,
        view: &View,
        which: usize,
        towards: Towards,
        stopped: impl Fn() -> bool,
        send: impl FnOnce(&Batch) -> bool,
    ) -> Result<Done, CannotAct> {
        let it = self.still_the_same(view, which, &stopped)?;
        let spot = self.aim(view, &it)?;
        let notches = match towards {
            Towards::Up => 3,
            Towards::Down => -3,
        };
        // The whole window may take too long to read as far as this.
        let before = self.glimpse(view.window, &it, &stopped)?;
        // That is only the beginning of a long list, so also look under the pointer.
        let under = |spot| self.at(spot, |_| true).map(|there| describe(&there, None));
        let under_before = under(spot);
        point_and(spot, Input::Wheel(notches * 120), send)?;
        let old = &view.elements[which];
        self.look_for_change(view, which, true, &stopped, || {
            if let (Some(before), Some(now)) = (&under_before, under(spot))
                && !looks_the_same(before, &now)
            {
                return Some(Proof::SomethingChanged);
            }
            // Excel makes a new grid when it scrolls, so find it again.
            let now = self.at(spot, |there| {
                let there = describe(there, None);
                there.kind == old.kind && there.name == old.name
            })?;
            let now = self.glimpse(view.window, &now, &stopped).ok()?;
            now.differs_from(&before).then_some(Proof::SomethingChanged)
        })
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
            let done = unless_busy(value.SetValue(&BSTR::from(text)))?;
            let wanted = plain_lines(text);
            let holds_it = || {
                let now = value.CurrentValue()?;
                Ok(plain_lines(&String::from_utf16_lossy(&now)) == wanted)
            };
            result_of(done, &stopped, holds_it)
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
            let mut done = unless_busy(area.Scroll(ScrollAmount_NoAmount, amount))?;
            let moved = || {
                place().map(|now| match towards {
                    Towards::Up => now < before,
                    Towards::Down => now > before,
                })
            };
            if wait_for(&stopped, SOON, || matches!(moved(), Ok(true)))? {
                return Ok(Proof::Seen);
            }
            // Notepad sometimes ignores the first request. Now we ask for an exact
            // place, so that a first request that was only slow isn't added to it.
            if let Ok(shown) = area.CurrentVerticalViewSize() {
                let there = a_page_on(before, shown, towards);
                done &= unless_busy(area.SetScrollPercent(UIA_ScrollPatternNoScroll, there))?;
            }
            result_of(done, &stopped, moved)
        }
    }
}

/// Where one page further is, in percent. `shown` is how much of the whole is
/// visible, also in percent. A little of the old page stays in view.
fn a_page_on(before: f64, shown: f64, towards: Towards) -> f64 {
    let page = if shown > 0.0 && shown < 100.0 {
        90.0 * shown / (100.0 - shown)
    } else {
        100.0
    };
    match towards {
        Towards::Up => (before - page).max(0.0),
        Towards::Down => (before + page).min(100.0),
    }
}
