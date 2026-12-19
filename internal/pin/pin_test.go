package pin

import (
	"bytes"
	"image"
	"os"
	"os/exec"
	"runtime"
	"testing"
	"time"
)

func TestLayout(t *testing.T) {
	m := image.NewNRGBA(image.Rect(1, 1, 2, 4))
	copy(m.Pix, []byte{1, 2, 3, 255, 255, 0, 0, 128, 0, 0, 0, 0})
	if b := DIB(m); !bytes.Equal(b, []byte{3, 2, 1, 0, 127, 127, 255, 0, 255, 255, 255, 0}) {
		t.Fatal(b)
	}
}

func TestLifecycle(t *testing.T) {
	t.Setenv("DISPLAY", "")
	t.Setenv("WAYLAND_DISPLAY", "")
	s := Capabilities()
	if s.Message == "" || s.Native != (runtime.GOOS == "windows") {
		t.Fatal(s)
	}
	m := image.NewNRGBA(image.Rect(0, 0, 1, 1))
	if Window("image.png", 50, "") == nil || Launch(m, 19, "") == nil {
		t.Fatal("invalid arguments accepted")
	}
	for _, success := range []bool{false, true} {
		var file string
		e := stage(m, func(path string) *exec.Cmd {
			file = path
			info, err := os.Stat(path)
			if err != nil || runtime.GOOS != "windows" && info.Mode().Perm() != 0600 {
				t.Fatal(err)
			}
			if success {
				return exec.Command(os.Args[0], "-test.run=^$")
			}
			return exec.Command(path + ".missing")
		})
		if (e == nil) != success {
			t.Fatal(e)
		}
		deadline := time.Now().Add(5 * time.Second)
		for {
			_, err := os.Stat(file)
			if os.IsNotExist(err) {
				break
			}
			if time.Now().After(deadline) {
				t.Fatal("pin leaked")
			}
			time.Sleep(20 * time.Millisecond)
		}
	}
}
func TestNilDIB(t *testing.T) {
	if DIB(nil) != nil {
		t.Fatal("nil image")
	}
}
