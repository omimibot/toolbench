use std::{
    cell::Cell,
    io,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::*,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};
struct Window {
    info: BITMAPINFO,
    pixels: Vec<u8>,
    scale: Cell<f64>,
    opacity: Cell<i64>,
}
impl Window {
    unsafe fn alpha(&self, h: HWND) {
        // SAFETY: The caller supplies the live layered window on its UI thread.
        unsafe {
            SetLayeredWindowAttributes(h, 0, (self.opacity.get() * 255 / 100) as u8, LWA_ALPHA);
        }
    }
    unsafe fn resize(&self, h: HWND) {
        let size = |v: i32| ((v as f64 * self.scale.get()) as i32).max(1);
        // SAFETY: The caller owns this window and the size comes from its bitmap.
        unsafe {
            SetWindowPos(
                h,
                HWND_TOPMOST,
                0,
                0,
                size(self.info.bmiHeader.biWidth),
                size(-self.info.bmiHeader.biHeight),
                SWP_NOMOVE | SWP_NOACTIVATE,
            );
        }
    }
}
// The message loop owns the state for the entire HWND lifetime. Use shared
// references and Cell because SetWindowPos can synchronously re-enter proc.
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Windows supplies the message arguments, including the suggested RECT.
    // User data is null or points to the live state in show. Painting borrows
    // its matching bitmap buffer between BeginPaint and EndPaint.
    unsafe {
        let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Window;
        let Some(state) = ptr.as_ref() else {
            return DefWindowProcW(h, msg, w, l);
        };
        match msg {
            WM_NCHITTEST => return HTCAPTION as _,
            WM_NCLBUTTONDBLCLK | WM_NCRBUTTONUP | WM_RBUTTONUP | WM_LBUTTONDBLCLK | WM_CLOSE => {
                DestroyWindow(h);
            }
            WM_DESTROY => PostQuitMessage(0),
            WM_KEYDOWN => match w {
                27 => {
                    DestroyWindow(h);
                }
                0xbb | 0x6b | 0xbd | 0x6d => {
                    state.opacity.set(
                        (state.opacity.get() + if matches!(w, 0xbb | 0x6b) { 5 } else { -5 })
                            .clamp(20, 100),
                    );
                    state.alpha(h)
                }
                _ => {}
            },
            WM_MOUSEWHEEL => {
                let factor = if (w >> 16) as i16 > 0 { 1.2 } else { 1. / 1.2 };
                state
                    .scale
                    .set((state.scale.get() * factor).clamp(0.025, 8.));
                state.resize(h)
            }
            WM_DPICHANGED if l != 0 => {
                let r = *(l as *const RECT);
                state
                    .scale
                    .set((r.right - r.left) as f64 / state.info.bmiHeader.biWidth as f64);
                SetWindowPos(
                    h,
                    HWND_TOPMOST,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOACTIVATE,
                );
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let mut r = RECT::default();
                let dc = BeginPaint(h, &mut ps);
                GetClientRect(h, &mut r);
                SetStretchBltMode(dc, HALFTONE);
                SetBrushOrgEx(dc, 0, 0, null_mut());
                StretchDIBits(
                    dc,
                    0,
                    0,
                    r.right,
                    r.bottom,
                    0,
                    0,
                    state.info.bmiHeader.biWidth,
                    -state.info.bmiHeader.biHeight,
                    state.pixels.as_ptr().cast(),
                    &state.info,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
                EndPaint(h, &ps);
            }
            _ => return DefWindowProcW(h, msg, w, l),
        }
        0
    }
}
pub fn show(data: &[u8], opacity: i64, title: &str) -> io::Result<()> {
    let m = crate::convert::decode(data, &Default::default()).map_err(io::Error::other)?;
    let (w, h) = (m.width() as i32, m.height() as i32);
    let state = Window {
        pixels: super::dib(&m),
        info: BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: 40,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        },
        scale: Cell::new(1f64.min(1000. / w as f64).min(800. / h as f64)),
        opacity: Cell::new(opacity),
    };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let name = wide("ToolbenchPin");
    let caption = wide(title);
    // SAFETY: The optional user32 export uses the declared system ABI. The
    // UTF-16 strings and window state outlive message dispatch on this thread.
    unsafe {
        let dpi = GetProcAddress(
            GetModuleHandleW(wide("user32.dll").as_ptr()),
            c"SetProcessDpiAwarenessContext".as_ptr().cast(),
        );
        if dpi.is_none_or(|p| {
            let set_context = std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                unsafe extern "system" fn(DPI_AWARENESS_CONTEXT) -> i32,
            >(p);
            set_context(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) == 0
        }) {
            SetProcessDPIAware();
        }
        let inst = GetModuleHandleW(null());
        let class = WNDCLASSW {
            style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(proc),
            hInstance: inst,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(io::Error::last_os_error());
        }
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST,
            name.as_ptr(),
            caption.as_ptr(),
            WS_POPUP,
            80,
            80,
            w,
            h,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        let result = if hwnd.is_null() {
            Err(io::Error::last_os_error())
        } else {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, &state as *const Window as isize);
            state.alpha(hwnd);
            state.resize(hwnd);
            ShowWindow(hwnd, SW_SHOW);
            let mut msg = MSG::default();
            loop {
                match GetMessageW(&mut msg, null_mut(), 0, 0) {
                    -1 => {
                        let e = io::Error::last_os_error();
                        DestroyWindow(hwnd);
                        break Err(e);
                    }
                    0 => break Ok(()),
                    _ => {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        };
        UnregisterClassW(name.as_ptr(), inst);
        result
    }
}
