//go:build windows

package pin

import (
	"os/exec"
	"runtime"
	"strconv"
	"syscall"
	"unsafe"

	"github.com/omimibot/toolbench/internal/convert"
)

func Capabilities() Status { return Status{true, "Windows native pin available"} }
func command(exe, path string, opacity int, title string) *exec.Cmd {
	return exec.Command(exe, "--pin-window", path, "--pin-opacity", strconv.Itoa(opacity), "--pin-title", title)
}

var user = syscall.NewLazyDLL("user32.dll")
var gdi = syscall.NewLazyDLL("gdi32.dll")

type rect struct{ left, top, right, bottom int32 }
type paint struct {
	dc              uintptr
	erase           int32
	area            rect
	restore, update int32
	reserved        [32]byte
}
type class struct {
	style                         uint32
	proc                          uintptr
	extra, windowExtra            int32
	instance, icon, cursor, brush uintptr
	menu, name                    *uint16
}
type bitmap struct {
	size                uint32
	width, height       int32
	planes, bits        uint16
	compression, length uint32
	x, y                int32
	used, important     uint32
}

func show(_ string, data []byte, opacity int, title string) error {
	runtime.LockOSThread()
	defer runtime.UnlockOSThread()
	dpi := user.NewProc("SetProcessDpiAwarenessContext")
	var ok uintptr
	if dpi.Find() == nil {
		ok, _, _ = dpi.Call(^uintptr(3))
	}
	if ok == 0 {
		user.NewProc("SetProcessDPIAware").Call()
	}
	m, e := convert.Decode(data, convert.Options{})
	if e != nil {
		return e
	}
	pixels := DIB(m)
	w, h := m.Rect.Dx(), m.Rect.Dy()
	info := bitmap{size: 40, width: int32(w), height: -int32(h), planes: 1, bits: 32}
	scale := min(1.0, 1000/float64(w), 800/float64(h))
	name, _ := syscall.UTF16PtrFromString("ToolbenchPin")
	caption, e := syscall.UTF16PtrFromString(title)
	if e != nil {
		return e
	}
	inst, _, _ := syscall.NewLazyDLL("kernel32.dll").NewProc("GetModuleHandleW").Call(0)
	cursor, _, _ := user.NewProc("LoadCursorW").Call(0, 32512)
	resize := func(hwnd uintptr) {
		// HWND_TOPMOST, SWP_NOMOVE | SWP_NOACTIVATE
		user.NewProc("SetWindowPos").Call(hwnd, ^uintptr(0), 0, 0, max(1, uintptr(float64(w)*scale)), max(1, uintptr(float64(h)*scale)), 0x12)
	}
	alpha := func(hwnd uintptr) {
		user.NewProc("SetLayeredWindowAttributes").Call(hwnd, 0, uintptr(opacity*255/100), 2)
	}
	proc := syscall.NewCallback(func(hwnd, msg, wp, lp uintptr) uintptr {
		switch msg {
		case 0x84:
			return 2 // WM_NCHITTEST: HTCAPTION
		case 0xa3, 0xa5, 0x205, 0x203, 0x10:
			user.NewProc("DestroyWindow").Call(hwnd)
		case 2:
			user.NewProc("PostQuitMessage").Call(0)
		case 0x100:
			switch wp {
			case 27:
				user.NewProc("DestroyWindow").Call(hwnd)
			case 0xbb, 0x6b:
				opacity = min(100, opacity+5)
				alpha(hwnd)
			case 0xbd, 0x6d:
				opacity = max(20, opacity-5)
				alpha(hwnd)
			}
		case 0x20a:
			if int16(wp>>16) > 0 {
				scale = min(8, scale*1.2)
			} else {
				scale = max(.025, scale/1.2)
			}
			resize(hwnd)
		case 0x2e0: // WM_DPICHANGED, adopt suggested physical bounds
			var r rect
			user.NewProc("CopyRect").Call(uintptr(unsafe.Pointer(&r)), lp)
			user.NewProc("SetWindowPos").Call(hwnd, ^uintptr(0), uintptr(r.left), uintptr(r.top), uintptr(r.right-r.left), uintptr(r.bottom-r.top), 0x10)
			scale = float64(r.right-r.left) / float64(w)
		case 15:
			var ps paint
			var r rect
			dc, _, _ := user.NewProc("BeginPaint").Call(hwnd, uintptr(unsafe.Pointer(&ps)))
			user.NewProc("GetClientRect").Call(hwnd, uintptr(unsafe.Pointer(&r)))
			gdi.NewProc("SetStretchBltMode").Call(dc, 4)
			gdi.NewProc("SetBrushOrgEx").Call(dc, 0, 0, 0)
			gdi.NewProc("StretchDIBits").Call(dc, 0, 0, uintptr(r.right), uintptr(r.bottom), 0, 0, uintptr(w), uintptr(h), uintptr(unsafe.Pointer(&pixels[0])), uintptr(unsafe.Pointer(&info)), 0, 0xcc0020)
			user.NewProc("EndPaint").Call(hwnd, uintptr(unsafe.Pointer(&ps)))
		default:
			v, _, _ := user.NewProc("DefWindowProcW").Call(hwnd, msg, wp, lp)
			return v
		}
		return 0
	})
	wc := class{style: 11, proc: proc, instance: inst, cursor: cursor, name: name}
	if a, _, err := user.NewProc("RegisterClassW").Call(uintptr(unsafe.Pointer(&wc))); a == 0 {
		return err
	}
	defer user.NewProc("UnregisterClassW").Call(uintptr(unsafe.Pointer(name)), inst)
	// WS_EX_LAYERED | WS_EX_TOPMOST, WS_POPUP
	hwnd, _, err := user.NewProc("CreateWindowExW").Call(0x80008, uintptr(unsafe.Pointer(name)), uintptr(unsafe.Pointer(caption)), 0x80000000, 80, 80, uintptr(w), uintptr(h), 0, 0, inst, 0)
	if hwnd == 0 {
		return err
	}
	alpha(hwnd)
	resize(hwnd)
	user.NewProc("ShowWindow").Call(hwnd, 5)
	var msg [8]uintptr
	for {
		v, _, err := user.NewProc("GetMessageW").Call(uintptr(unsafe.Pointer(&msg)), 0, 0, 0)
		if int32(v) == -1 {
			return err
		}
		if v == 0 {
			return nil
		}
		user.NewProc("TranslateMessage").Call(uintptr(unsafe.Pointer(&msg)))
		user.NewProc("DispatchMessageW").Call(uintptr(unsafe.Pointer(&msg)))
	}
}
