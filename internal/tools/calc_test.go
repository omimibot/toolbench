package tools

import "testing"

func TestCalculators(t *testing.T) {
	for s, n := range map[string]float64{"4.7 GB": 4700000000, "512 MiB": 536870912, "1048576": 1048576} {
		m, e := Calc(CalcRequest{Mode: "bytes", Input: s, Speed: "2 Gbps"})
		if e != nil || m["bytes"] != n || m["transfer"].([]M)[4]["seconds"] != 8*n/2e9 {
			t.Fatal(m, e)
		}
	}
	for op, want := range map[string]string{"and": "2", "or": "6", "xor": "4", "shl": "24", "shr": "1"} {
		m, e := Calc(CalcRequest{Mode: "bitwise", Input: "0b110", Op: op, Other: "0o2"})
		if e != nil || m["unsigned"] != want {
			t.Fatal(m, e)
		}
	}
	m, e := Calc(CalcRequest{Mode: "bitwise", Input: "0xffffffffffffffff"})
	if e != nil || m["signed"] != "-1" || m["popcount"] != 64 {
		t.Fatal(m, e)
	}
	for s, flag := range map[string]string{"NaN": "nan", "-Inf": "inf", "1e-40": "subnormal"} {
		m, e := Calc(CalcRequest{Mode: "float", Input: s})
		if e != nil || m["float32"].(M)[flag] != true {
			t.Fatal(m, e)
		}
	}
	m, e = Calc(CalcRequest{Mode: "float", Input: "-1.5"})
	if e != nil || m["float64"].(M)["hex"] != "0xBFF8000000000000" {
		t.Fatal(m, e)
	}
}
