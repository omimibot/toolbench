package bitmap

import "testing"

func TestFont(t *testing.T) {
	if Valid("\n") || Valid("é") {
		t.Fatal("non-printable input")
	}
	for c := ' '; c <= '~'; c++ {
		s := string(c)
		marked := false
		for y := 0; y < 7; y++ {
			for x := 0; x < 6; x++ {
				if Pixel(s, x, y) {
					marked = true
				}
			}
		}
		if !Valid(s) || marked != (c != ' ') {
			t.Fatal(s)
		}
	}
}
func TestInvalidPixel(t *testing.T) {
	if Pixel("", 0, 0) || Pixel("a", -1, 0) || Pixel("a", 0, -1) || Pixel("é", 0, 0) {
		t.Fatal("invalid coordinate")
	}
}
