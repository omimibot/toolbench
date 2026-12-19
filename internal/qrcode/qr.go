// Package qrcode encodes byte-mode Model 2 symbols at error correction level M.
package qrcode

import (
	"bytes"
	"errors"
	"fmt"
	"image"
	"image/png"
	"strings"
)

var ErrCapacity = errors.New("QR payload exceeds version 10-M capacity (213 bytes)")
var specs = []struct {
	data, blocks, ecc int
	centers           []int
}{
	{}, {16, 1, 10, nil}, {28, 1, 16, []int{6, 18}}, {44, 1, 26, []int{6, 22}},
	{64, 2, 18, []int{6, 26}}, {86, 2, 24, []int{6, 30}}, {108, 4, 16, []int{6, 34}},
	{124, 4, 18, []int{6, 22, 38}}, {154, 4, 22, []int{6, 24, 42}}, {182, 5, 22, []int{6, 26, 46}}, {216, 5, 26, []int{6, 28, 50}},
}

func mul(a, b byte) byte {
	var p byte
	for b != 0 {
		if b&1 != 0 {
			p ^= a
		}
		high := a & 128
		a <<= 1
		if high != 0 {
			a ^= 0x1d
		}
		b >>= 1
	}
	return p
}

func parity(data []byte, n int) []byte {
	g := []byte{1}
	root := byte(1)
	for i := 0; i < n; i++ {
		g = append(g, 0)
		for j := len(g) - 1; j > 0; j-- {
			g[j] ^= mul(g[j-1], root)
		}
		root = mul(root, 2)
	}
	r := make([]byte, n)
	for _, b := range data {
		f := r[0] ^ b
		copy(r, r[1:])
		r[n-1] = 0
		for j := range r {
			r[j] ^= mul(f, g[j+1])
		}
	}
	return r
}

func words(v int, p []byte) []byte {
	s := specs[v]
	d := make([]byte, s.data)
	pos := 0
	put := func(x, n int) {
		for i := n - 1; i >= 0; i-- {
			d[pos/8] |= byte(x>>i&1) << (7 - pos%8)
			pos++
		}
	}
	put(4, 4)
	if v < 10 {
		put(len(p), 8)
	} else {
		put(len(p), 16)
	}
	for _, b := range p {
		put(int(b), 8)
	}
	for i, pad := (pos+4)/8, byte(236); i < len(d); i++ {
		d[i] = pad
		pad ^= 236 ^ 17
	}
	// Short blocks precede long ones. Interleave data and parity separately.
	blocks := make([][]byte, s.blocks)
	ecc := make([][]byte, s.blocks)
	for i := range blocks {
		n := len(d) / (s.blocks - i)
		blocks[i], d = d[:n], d[n:]
		ecc[i] = parity(blocks[i], s.ecc)
	}
	var out []byte
	for _, group := range [][][]byte{blocks, ecc} {
		for j := 0; j < len(group[len(group)-1]); j++ {
			for _, b := range group {
				if j < len(b) {
					out = append(out, b[j])
				}
			}
		}
	}
	return out
}

func bch(x, n, poly int) int {
	r := x << n
	for i := 5; i >= 0; i-- {
		if r&(1<<(n+i)) != 0 {
			r ^= poly << i
		}
	}
	return x<<n | r
}

type Code struct {
	Version int
	modules []bool
}

func Encode(p []byte) (*Code, error) {
	for v, s := range specs {
		if v > 0 && len(p) <= s.data-2-v/10 {
			data := words(v, p)
			best := int(^uint(0) >> 1)
			c := &Code{Version: v}
			for m := 0; m < 8; m++ {
				a := matrix(v, m, data)
				if score := penalty(a, 17+4*v); score < best {
					best = score
					c.modules = a
				}
			}
			return c, nil
		}
	}
	return nil, ErrCapacity
}

func abs(x int) int {
	if x < 0 {
		return -x
	}
	return x
}

func matrix(v, m int, data []byte) []bool {
	n := 17 + 4*v
	a := make([]bool, n*n)
	fixed := make([]bool, n*n)
	set := func(x, y int, b bool) {
		if x >= 0 && y >= 0 && x < n && y < n {
			a[y*n+x] = b
			fixed[y*n+x] = true
		}
	}
	for i := 0; i < n; i++ {
		set(i, 6, i%2 == 0)
		set(6, i, i%2 == 0)
	}
	for _, c := range [][2]int{{3, 3}, {3, n - 4}, {n - 4, 3}} {
		for y := -4; y <= 4; y++ {
			for x := -4; x <= 4; x++ {
				d := max(abs(x), abs(y))
				set(c[0]+x, c[1]+y, d != 2 && d != 4)
			}
		}
	}
	for _, x := range specs[v].centers {
		for _, y := range specs[v].centers {
			if x == 6 && (y == 6 || y == n-7) || y == 6 && x == n-7 {
				continue
			}
			for i := -2; i <= 2; i++ {
				for j := -2; j <= 2; j++ {
					set(x+i, y+j, max(abs(i), abs(j)) != 1)
				}
			}
		}
	}
	f := bch(m, 10, 0x537) ^ 0x5412
	for i := 0; i < 15; i++ {
		b := f>>i&1 != 0
		switch {
		case i < 6:
			set(8, i, b)
		case i < 8:
			set(8, i+1, b)
		case i == 8:
			set(7, 8, b)
		default:
			set(14-i, 8, b)
		}
		if i < 8 {
			set(n-1-i, 8, b)
		} else {
			set(8, n-15+i, b)
		}
	}
	set(8, n-8, true)
	if v >= 7 {
		bits := bch(v, 12, 0x1f25)
		for i := 0; i < 18; i++ {
			x, y := n-11+i%3, i/3
			b := bits>>i&1 != 0
			set(x, y, b)
			set(y, x, b)
		}
	}
	k := 0
	up := true
	for right := n - 1; right > 0; right -= 2 {
		if right == 6 {
			right--
		}
		for row := 0; row < n; row++ {
			y := row
			if up {
				y = n - 1 - row
			}
			for x := right; x >= right-1; x-- {
				if fixed[y*n+x] {
					continue
				}
				b := k < len(data)*8 && data[k/8]>>(7-k%8)&1 != 0
				k++
				z := x * y
				mask := [8]int{(x + y) % 2, y % 2, x % 3, (x + y) % 3, (y/2 + x/3) % 2, z%2 + z%3, (z%2 + z%3) % 2, ((x+y)%2 + z%3) % 2}
				a[y*n+x] = b != (mask[m] == 0)
			}
		}
		up = !up
	}
	return a
}

func penalty(a []bool, n int) int {
	score, dark := 0, 0
	for i, b := range a {
		if b {
			dark++
		}
		if i >= n && i%n > 0 && a[i-1] == b && a[i-n] == b && a[i-n-1] == b {
			score += 3
		}
	}
	for i := 0; i < n; i++ {
		for _, step := range []int{1, n} {
			start := i
			if step == 1 {
				start *= n
			}
			run, bits := 0, 0
			prev := false
			for j := 0; j < n; j++ {
				b := a[start+j*step]
				if b != prev {
					run = 0
				}
				prev = b
				run++
				if run == 5 {
					score += 3
				} else if run > 5 {
					score++
				}
				bits = bits << 1 & 2047
				if b {
					bits++
				}
				if j >= 10 && (bits == 0x5d0 || bits == 0x05d) {
					score += 40
				}
			}
		}
	}
	return score + 10*(abs(20*dark-10*len(a))/len(a))
}

func (c *Code) valid() bool {
	if c == nil || c.Version < 1 || c.Version >= len(specs) {
		return false
	}
	n := 17 + c.Version*4
	return len(c.modules) == n*n
}
func (c *Code) SVG() string {
	if !c.valid() {
		return ""
	}
	n := 17 + c.Version*4
	var s strings.Builder
	fmt.Fprintf(&s, `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 %d %d" shape-rendering="crispEdges"><rect width="100%%" height="100%%" fill="white"/><path d="`, n+8, n+8)
	for i, b := range c.modules {
		if b {
			fmt.Fprintf(&s, "M%d %dh1v1h-1z", i%n+4, i/n+4)
		}
	}
	return s.String() + `"/></svg>`
}

func (c *Code) PNG(scale int) ([]byte, error) {
	if !c.valid() {
		return nil, errors.New("invalid QR symbol")
	}
	if scale < 1 || scale > 64 {
		return nil, errors.New("invalid QR scale")
	}
	n := 17 + c.Version*4
	size := (n + 8) * scale
	img := image.NewGray(image.Rect(0, 0, size, size))
	for i := range img.Pix {
		x, y := i%size/scale-4, i/size/scale-4
		if x < 0 || y < 0 || x >= n || y >= n || !c.modules[y*n+x] {
			img.Pix[i] = 255
		}
	}
	var buf bytes.Buffer
	err := png.Encode(&buf, img)
	return buf.Bytes(), err
}
