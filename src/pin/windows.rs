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
// Keep each directory open without delete sharing until the leaf is locked.
// Opening the reparse point itself prevents traversal through junctions.
pub(super) fn open(path: &std::path::Path) -> io::Result<std::fs::File> {
    use same_file::Handle;
    use std::{
        fs::File,
        os::windows::{
            fs::{MetadataExt, OpenOptionsExt},
            io::AsRawHandle,
        },
    };
    use windows_sys::Win32::Storage::FileSystem::*;
    let invalid = || io::Error::other("pin path changed or contains a reparse point");
    let dir = path.parent().ok_or_else(invalid)?;
    let mut guards = Vec::new();
    for parent in dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let guard = File::options()
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(parent)?;
        let m = guard.metadata()?;
        if !m.is_dir()
            || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || (parent == dir && !crate::platform::owned(parent, &m))
        {
            return Err(invalid());
        }
        guards.push(guard);
    }
    let before = path.symlink_metadata()?;
    let file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let now = file.metadata()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns the live handle and info is writable for this call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.nNumberOfLinks != 1
        || !now.is_file()
        || !crate::platform::owned(path, &now)
        || before.len() != now.len()
        || before.modified()? != now.modified()?
        || Handle::from_file(file.try_clone()?)? != Handle::from_path(path)?
    {
        return Err(invalid());
    }
    Ok(file)
}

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
pub fn show(data: &[u8], opacity: i64, title: &str, zoom: i64) -> io::Result<()> {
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
        scale: Cell::new(1f64.min(1000. / w as f64).min(800. / h as f64) * zoom as f64 / 100.),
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

#[test]
fn staged_identity() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("image.png");
    std::fs::write(&path, b"pin")?;
    drop(open(&path)?);
    std::fs::hard_link(&path, dir.path().join("link"))?;
    assert!(open(&path).is_err());
    Ok(())
}
