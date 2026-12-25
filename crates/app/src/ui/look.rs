//! Fonts, colours and sizes that follow the person's Windows settings.

use std::ffi::c_void;

use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    COLOR_WINDOW, COLOR_WINDOWTEXT, CreateFontIndirectW, CreateSolidBrush, DeleteObject,
    GetSysColor, HBRUSH, HDC, HFONT, HGDIOBJ, SetBkColor, SetTextColor,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::Controls::SetWindowTheme;
use windows::Win32::UI::HiDpi::SystemParametersInfoForDpi;
use windows::Win32::UI::WindowsAndMessaging::{
    NONCLIENTMETRICSW, SPI_GETHIGHCONTRAST, SPI_GETNONCLIENTMETRICS,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{BOOL, w};

pub struct Look {
    pub dpi: u32,
    pub font: HFONT,
    pub heading: HFONT,
    pub back: HBRUSH,
    back_color: COLORREF,
    pub text_color: COLORREF,
    dark: bool,
}

impl Look {
    pub fn new(dpi: u32) -> Self {
        let mut metrics = NONCLIENTMETRICSW {
            cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
            ..Default::default()
        };
        // SAFETY: `metrics` has the size it says. If the call fails, the zeroed
        // font asks for the default one.
        let _ = unsafe {
            SystemParametersInfoForDpi(
                SPI_GETNONCLIENTMETRICS.0,
                metrics.cbSize,
                Some((&raw mut metrics).cast()),
                0,
                dpi,
            )
        };
        let normal = metrics.lfMessageFont;
        let mut large = normal;
        large.lfHeight = large.lfHeight * 5 / 4;
        large.lfWeight = 600;

        let dark = is_dark();
        let (back_color, text_color) = if dark {
            (COLORREF(0x0020_2020), COLORREF(0x00FF_FFFF))
        } else {
            // SAFETY: neither call has any conditions.
            unsafe {
                (
                    COLORREF(GetSysColor(COLOR_WINDOW)),
                    COLORREF(GetSysColor(COLOR_WINDOWTEXT)),
                )
            }
        };
        // SAFETY: both fonts are fully set up. All three are deleted on drop.
        unsafe {
            Self {
                dpi,
                font: CreateFontIndirectW(&normal),
                heading: CreateFontIndirectW(&large),
                back: CreateSolidBrush(back_color),
                back_color,
                text_color,
                dark,
            }
        }
    }

    /// Turns a size for a normal screen into one for this screen.
    pub fn scale(&self, size: i32) -> i32 {
        (size * self.dpi as i32 + 48) / 96
    }

    pub fn dress_window(&self, window: HWND) {
        let dark = BOOL::from(self.dark);
        // SAFETY: passes a BOOL and its size, as this setting requires. It only
        // changes the title bar, so a failure doesn't matter.
        let _ = unsafe {
            DwmSetWindowAttribute(
                window,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const dark).cast::<c_void>(),
                size_of::<BOOL>() as u32,
            )
        };
    }

    pub fn dress_control(&self, control: HWND) {
        let theme = if self.dark {
            w!("DarkMode_Explorer")
        } else {
            w!("Explorer")
        };
        // SAFETY: both names are valid text. Unknown names change nothing.
        let _ = unsafe { SetWindowTheme(control, theme, None) };
    }

    /// Answers a control that asks which colours to use.
    pub fn color(&self, canvas: HDC) -> HBRUSH {
        // SAFETY: Windows passed the canvas for exactly this.
        unsafe {
            SetTextColor(canvas, self.text_color);
            SetBkColor(canvas, self.back_color);
        }
        self.back
    }
}

impl Drop for Look {
    fn drop(&mut self) {
        // SAFETY: we created these, and the windows that used them are gone or
        // have been given new ones.
        unsafe {
            let _ = DeleteObject(HGDIOBJ(self.font.0));
            let _ = DeleteObject(HGDIOBJ(self.heading.0));
            let _ = DeleteObject(HGDIOBJ(self.back.0));
        }
    }
}

fn is_dark() -> bool {
    let mut contrast = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: `contrast` has the size it says.
    let asked = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            Some((&raw mut contrast).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    // People who chose their own colours must get exactly those.
    if asked.is_ok() && contrast.dwFlags.contains(HCF_HIGHCONTRASTON) {
        return false;
    }
    let mut light: u32 = 1;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: asks for a 4-byte number, and `light` has room for it.
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&mut size),
        )
    };
    found.is_ok() && light == 0
}
