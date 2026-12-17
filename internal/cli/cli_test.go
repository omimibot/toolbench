package cli

import (
	"bytes"
	"testing"
)

func TestFlags(t *testing.T) {
	for arg, status := range map[string]int{"--version": 0, "--help": 0, "--bad": 2, "--addr=0.0.0.0:0": 1} {
		var b bytes.Buffer
		if Run([]string{arg}, &b, &b) != status || b.Len() == 0 {
			t.Fatal(arg)
		}
	}
}
