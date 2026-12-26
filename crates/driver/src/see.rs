//! Reads what a window contains, the way a screen reader does.
//!
//! It asks for **one element at a time**. Asking for a whole window or a whole
//! list at once is two to three times faster, but some apps then never finish
//! answering and stay frozen, even after we have given up. Paint does this.

use std::collections::VecDeque;
use std::fmt;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, ExpandCollapseState_Collapsed, IUIAutomation, IUIAutomation2,
    IUIAutomationCacheRequest, IUIAutomationElement, IUIAutomationTreeWalker, TreeScope_Element,
    UIA_BoundingRectanglePropertyId, UIA_ButtonControlTypeId, UIA_CONTROLTYPE_ID,
    UIA_CheckBoxControlTypeId, UIA_ClassNamePropertyId, UIA_ControlTypePropertyId,
    UIA_ExpandCollapseExpandCollapseStatePropertyId, UIA_HasKeyboardFocusPropertyId,
    UIA_HyperlinkControlTypeId, UIA_ImageControlTypeId, UIA_IsEnabledPropertyId,
    UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId, UIA_NamePropertyId,
    UIA_ProgressBarControlTypeId, UIA_RadioButtonControlTypeId, UIA_ScrollBarControlTypeId,
    UIA_SeparatorControlTypeId, UIA_SliderControlTypeId, UIA_SplitButtonControlTypeId,
    UIA_TextControlTypeId, UIA_ThumbControlTypeId, UIA_TitleBarControlTypeId,
    UIA_TreeItemControlTypeId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    IsWindow, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_NULL,
};

pub use crate::answer::CannotLook;
use crate::protocol::{Scene, Thing};
use crate::sheet::{cells_in_view, is_sheet, sheet_with_the_keyboard};

/// An app that can't answer an empty message this quickly is in trouble.
pub const HEALTHY_WITHIN: Duration = Duration::from_millis(250);

/// When to stop looking. Some windows have no end.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub time: Duration,
    pub elements: usize,
    /// So that one endless list can't use up everything.
    pub children: usize,
    pub depth: usize,
    /// Also look inside things that rarely hold anything new, or that take longer
    /// to read than everything else, such as the toolbars of Office apps.
    pub thorough: bool,
}

impl Limits {
    /// For when a quick look didn't find it.
    pub fn thorough() -> Self {
        Self {
            time: Duration::from_secs(1),
            elements: 1000,
            thorough: true,
            ..Self::default()
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            time: Duration::from_millis(250),
            elements: 250,
            children: 50,
            depth: 40,
            thorough: false,
        }
    }
}

/// One thing in a window.
#[derive(Clone)]
pub struct Element {
    /// What it is inside of, as a place in [`View::elements`]. The outermost
    /// one has none.
    pub parent: Option<usize>,
    pub kind: UIA_CONTROLTYPE_ID,
    pub name: String,
    /// In real screen pixels.
    pub area: RECT,
    pub enabled: bool,
    pub focused: bool,
    /// A password box. Never read or fill in one of these.
    pub secret: bool,
}

/// Leaves out the name, so that a log can't show what's on the screen.
impl fmt::Debug for Element {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Element")
            .field("kind", &self.kind.0)
            .field("name", &"hidden")
            .finish_non_exhaustive()
    }
}

pub struct View {
    pub elements: Vec<Element>,
    /// The same things, for acting on them.
    pub(crate) handles: Vec<IUIAutomationElement>,
    pub(crate) window: HWND,
    /// Which cells of a sheet in Excel are in view, such as "$A$1:$T$25". They
    /// aren't among the elements, and can be chosen by their address.
    pub cells: Option<String>,
    pub(crate) limits: Limits,
    /// Whether a thorough look would look inside more things.
    pub closed: bool,
    /// False when a limit was reached, so there may be more.
    pub complete: bool,
    pub took: Duration,
}

impl View {
    /// The place of the outermost one.
    pub(crate) fn top(&self) -> usize {
        let top = self.elements.iter().position(|e| e.parent.is_none());
        top.unwrap_or_default()
    }

    /// What Zipsay gets to know about it.
    pub fn scene(&self) -> Scene {
        let things = self.elements.iter().map(|element| {
            let RECT {
                left,
                top,
                right,
                bottom,
            } = element.area;
            Thing {
                parent: element.parent.map(|parent| parent as u32),
                kind: element.kind.0,
                name: element.name.clone(),
                area: [left, top, right, bottom],
                enabled: element.enabled,
                focused: element.focused,
                secret: element.secret,
            }
        });
        Scene {
            things: things.collect(),
            cells: self.cells.clone(),
            closed: self.closed,
            complete: self.complete,
        }
    }

    /// Whether something else is there now. If one of them was cut off, only the
    /// part that both have counts. Both must have begun in the same place.
    pub fn differs_from(&self, other: &View) -> bool {
        let both_whole = self.complete && other.complete;
        if both_whole && self.elements.len() != other.elements.len() {
            return true;
        }
        if let (Some(before), Some(now)) = (&self.cells, &other.cells)
            && before != now
        {
            return true;
        }
        let looks = |e: &Element| (e.kind, e.name.clone(), e.enabled);
        let mut pairs = self.elements.iter().zip(&other.elements);
        pairs.any(|(one, two)| looks(one) != looks(two))
    }
}

impl fmt::Debug for View {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("View")
            .field("elements", &self.elements)
            .field("cells", &self.cells)
            .field("complete", &self.complete)
            .field("took", &self.took)
            .finish_non_exhaustive()
    }
}

/// Keep one of these, because starting it takes a while.
pub struct Eyes {
    pub(crate) automation: IUIAutomation,
    pub(crate) walker: IUIAutomationTreeWalker,
    pub(crate) wanted: IUIAutomationCacheRequest,
}

impl Eyes {
    pub fn open() -> windows::core::Result<Self> {
        // SAFETY: plain calls. Starting COM twice on a thread does no harm.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let automation: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            // One stuck answer can't hold us up for long.
            let patience = HEALTHY_WITHIN.as_millis() as u32;
            automation.SetConnectionTimeout(patience)?;
            automation.SetTransactionTimeout(patience)?;

            let automation: IUIAutomation = automation.into();
            let wanted = automation.CreateCacheRequest()?;
            wanted.SetTreeScope(TreeScope_Element)?;
            for property in [
                UIA_ControlTypePropertyId,
                UIA_NamePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_IsEnabledPropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_IsPasswordPropertyId,
                UIA_HasKeyboardFocusPropertyId,
                UIA_ClassNamePropertyId,
                UIA_ExpandCollapseExpandCollapseStatePropertyId,
            ] {
                wanted.AddProperty(property)?;
            }
            Ok(Self {
                walker: automation.ControlViewWalker()?,
                automation,
                wanted,
            })
        }
    }

    /// Reads a window until it is finished or reaches a limit. Things that are
    /// scrolled out of sight are left out. `stopped` is asked before every step.
    pub fn look(
        &self,
        window: HWND,
        from: From,
        limits: &Limits,
        stopped: impl Fn() -> bool,
    ) -> Result<View, CannotLook> {
        let started = Instant::now();
        is_healthy(window)?;
        let mut look = Look::new(self, window, limits, stopped);
        // SAFETY: plain calls on objects that Windows gave us. A window that is
        // gone only leads to an error.
        let top = unsafe {
            self.automation
                .ElementFromHandleBuildCache(window, &self.wanted)
        };
        let top = top.map_err(|_| CannotLook::Refused)?;
        let focus = match from {
            From::Top => None,
            From::Focus => look.way_up_from_focus(&top)?,
        };
        match focus {
            None => {
                look.add(&top, None);
                look.inside(top, 0, None)?;
            }
            Some(way_up) => look.outwards(way_up)?,
        }
        is_healthy(window)?;
        look.view.took = started.elapsed();
        Ok(look.view)
    }

    /// Reads only the beginning of what is inside one thing.
    pub(crate) fn glimpse(
        &self,
        window: HWND,
        inside: &IUIAutomationElement,
        stopped: impl Fn() -> bool,
    ) -> Result<View, CannotLook> {
        let limits = Limits {
            time: Duration::from_millis(150),
            elements: 60,
            ..Limits::default()
        };
        is_healthy(window)?;
        let mut look = Look::new(self, window, &limits, stopped);
        look.add(inside, None);
        look.inside(inside.clone(), 0, None)?;
        Ok(look.view)
    }
}

/// Where to begin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    /// From the window down.
    Top,
    /// Where the person is, and then outwards. If the focus is in another
    /// window, this begins at the top.
    Focus,
}

struct Look<'a, S> {
    eyes: &'a Eyes,
    limits: &'a Limits,
    stopped: S,
    started: Instant,
    view: View,
}

impl<'a, S: Fn() -> bool> Look<'a, S> {
    fn new(eyes: &'a Eyes, window: HWND, limits: &'a Limits, stopped: S) -> Self {
        Self {
            eyes,
            limits,
            stopped,
            started: Instant::now(),
            view: View {
                elements: Vec::new(),
                handles: Vec::new(),
                window,
                cells: None,
                limits: *limits,
                closed: false,
                complete: true,
                took: Duration::ZERO,
            },
        }
    }

    /// True when there is no room or time for more.
    fn is_over(&mut self) -> Result<bool, CannotLook> {
        if (self.stopped)() {
            return Err(CannotLook::Stopped);
        }
        let over = self.view.elements.len() >= self.limits.elements
            || self.started.elapsed() >= self.limits.time;
        if over {
            self.view.complete = false;
        }
        Ok(over)
    }

    fn add(&mut self, element: &IUIAutomationElement, parent: Option<usize>) -> usize {
        self.view.elements.push(describe(element, parent));
        self.view.handles.push(element.clone());
        self.view.elements.len() - 1
    }

    /// Runs one question. `None` means that there is no such element.
    fn ask(
        &self,
        question: impl FnOnce(
            &IUIAutomationTreeWalker,
            &IUIAutomationCacheRequest,
        ) -> windows::core::Result<IUIAutomationElement>,
    ) -> Result<Option<IUIAutomationElement>, CannotLook> {
        let asked = Instant::now();
        match question(&self.eyes.walker, &self.eyes.wanted) {
            Ok(element) => Ok(Some(element)),
            // "There is none" is an error too, but it comes at once.
            Err(_) if asked.elapsed() >= HEALTHY_WITHIN => Err(CannotLook::NotAnswering),
            Err(_) => Ok(None),
        }
    }

    fn are_same(&self, one: &IUIAutomationElement, other: &IUIAutomationElement) -> bool {
        // SAFETY: a plain call on objects that Windows gave us.
        let same = unsafe { self.eyes.automation.CompareElements(one, other) };
        same.is_ok_and(|same| same.as_bool())
    }

    /// The focused element and everything around it, up to the window.
    fn way_up_from_focus(
        &mut self,
        top: &IUIAutomationElement,
    ) -> Result<Option<Vec<IUIAutomationElement>>, CannotLook> {
        let automation = &self.eyes.automation;
        // SAFETY: a plain call on an object that Windows gave us.
        let mut next = self.ask(|_, wanted| unsafe {
            match sheet_with_the_keyboard(self.view.window) {
                Some(sheet) => automation.ElementFromHandleBuildCache(sheet, wanted),
                None => automation.GetFocusedElementBuildCache(wanted),
            }
        })?;
        let mut way_up = Vec::new();
        while let Some(element) = next {
            if self.are_same(&element, top) {
                way_up.push(element);
                return Ok(Some(way_up));
            }
            if way_up.len() >= self.limits.depth || self.is_over()? {
                break;
            }
            // SAFETY: as above.
            next = self.ask(|walker, wanted| unsafe {
                walker.GetParentElementBuildCache(&element, wanted)
            })?;
            way_up.push(element);
        }
        // It belongs to another window.
        Ok(None)
    }

    /// Reads the innermost element, then the rest of what surrounds it, and so on.
    fn outwards(&mut self, way_up: Vec<IUIAutomationElement>) -> Result<(), CannotLook> {
        let mut done: Option<(IUIAutomationElement, usize)> = None;
        for element in way_up {
            let index = self.add(&element, None);
            if let Some((_, inner)) = &done {
                self.view.elements[*inner].parent = Some(index);
            }
            let inner = done.as_ref().map(|(element, _)| element);
            self.inside(element.clone(), index, inner)?;
            done = Some((element, index));
        }
        Ok(())
    }

    /// Reads everything inside an element, level by level, except for `known`.
    fn inside(
        &mut self,
        outer: IUIAutomationElement,
        index: usize,
        known: Option<&IUIAutomationElement>,
    ) -> Result<(), CannotLook> {
        let mut waiting = VecDeque::from([(outer, index, 0)]);
        while let Some((parent, index, depth)) = waiting.pop_front() {
            if is_sheet(&parent) {
                self.view.cells = cells_in_view(self.view.window);
                continue;
            }
            if !self.limits.thorough && is_office_toolbar(&parent) {
                self.view.closed = true;
                continue;
            }
            if depth >= self.limits.depth {
                self.view.complete = false;
                continue;
            }
            let mut previous: Option<IUIAutomationElement> = None;
            for count in 0.. {
                if self.is_over()? {
                    return Ok(());
                }
                if count >= self.limits.children {
                    self.view.complete = false;
                    break;
                }
                // SAFETY: plain calls on objects that Windows gave us. Each one
                // asks for a single element.
                let next = self.ask(|walker, wanted| unsafe {
                    match &previous {
                        None => walker.GetFirstChildElementBuildCache(&parent, wanted),
                        Some(previous) => walker.GetNextSiblingElementBuildCache(previous, wanted),
                    }
                })?;
                let Some(next) = next else { break };
                let is_known = depth == 0 && known.is_some_and(|known| self.are_same(known, &next));
                if !is_known && is_in_sight(&next) {
                    let place = self.add(&next, Some(index));
                    let element = &self.view.elements[place];
                    if !can_hold_things(element.kind) {
                        // It says everything itself.
                    } else if !self.limits.thorough && only_repeats(&next, element) {
                        self.view.closed = true;
                    } else {
                        waiting.push_back((next.clone(), place, depth + 1));
                    }
                }
                previous = Some(next);
            }
        }
        Ok(())
    }
}

fn is_office_toolbar(it: &IUIAutomationElement) -> bool {
    class(it) == "MsoCommandBar"
}

/// What kind of thing the app itself calls it. This doesn't depend on the language.
pub(crate) fn class(it: &IUIAutomationElement) -> String {
    // SAFETY: reads what was already fetched.
    let class = unsafe { it.CachedClassName() }.unwrap_or_default();
    String::from_utf16_lossy(&class)
}

/// Whether what's inside most likely only repeats what it already says. Looking
/// costs as much as reading another element.
fn only_repeats(it: &IUIAutomationElement, element: &Element) -> bool {
    let kind = element.kind;
    if kind == UIA_TreeItemControlTypeId {
        // SAFETY: reads what was already fetched.
        let state =
            unsafe { it.GetCachedPropertyValue(UIA_ExpandCollapseExpandCollapseStatePropertyId) };
        let state = state.and_then(|state| i32::try_from(&state));
        return state == Ok(ExpandCollapseState_Collapsed.0);
    }
    let is_named = !element.name.is_empty();
    is_named && [UIA_HyperlinkControlTypeId, UIA_SplitButtonControlTypeId].contains(&kind)
}

/// These say everything themselves.
fn can_hold_things(kind: UIA_CONTROLTYPE_ID) -> bool {
    ![
        UIA_ButtonControlTypeId,
        UIA_CheckBoxControlTypeId,
        UIA_ImageControlTypeId,
        UIA_ProgressBarControlTypeId,
        UIA_RadioButtonControlTypeId,
        UIA_ScrollBarControlTypeId,
        UIA_SeparatorControlTypeId,
        UIA_SliderControlTypeId,
        UIA_TextControlTypeId,
        UIA_ThumbControlTypeId,
        UIA_TitleBarControlTypeId,
    ]
    .contains(&kind)
}

/// Whether the app still answers.
pub fn is_healthy(window: HWND) -> Result<(), CannotLook> {
    // SAFETY: an empty message, with no answer to store.
    unsafe {
        if !IsWindow(Some(window)).as_bool() {
            return Err(CannotLook::Gone);
        }
        let answered = SendMessageTimeoutW(
            window,
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            HEALTHY_WITHIN.as_millis() as u32,
            None,
        );
        if answered.0 == 0 {
            Err(CannotLook::NotAnswering)
        } else {
            Ok(())
        }
    }
}

fn is_in_sight(element: &IUIAutomationElement) -> bool {
    // SAFETY: reads what was already fetched.
    !unsafe { element.CachedIsOffscreen() }.is_ok_and(|away| away.as_bool())
}

pub(crate) fn describe(element: &IUIAutomationElement, parent: Option<usize>) -> Element {
    // SAFETY: reads what was already fetched, so nothing here can wait.
    unsafe {
        let secret = element.CachedIsPassword().is_ok_and(|yes| yes.as_bool());
        let name = element.CachedName().unwrap_or_default();
        Element {
            parent,
            kind: element.CachedControlType().unwrap_or_default(),
            name: String::from_utf16_lossy(&name),
            area: element.CachedBoundingRectangle().unwrap_or_default(),
            enabled: element.CachedIsEnabled().is_ok_and(|yes| yes.as_bool()),
            focused: element
                .CachedHasKeyboardFocus()
                .is_ok_and(|yes| yes.as_bool()),
            secret,
        }
    }
}
