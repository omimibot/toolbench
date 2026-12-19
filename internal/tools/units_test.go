package tools

import (
	"math"
	"strings"
	"testing"
)

func TestUnitCategories(t *testing.T) {
	if len(UnitNames()) != 10 {
		t.Fatal("categories")
	}
	for _, q := range []UnitRequest{{"temperature", "C", "F", 0}, {"length", "in", "cm", 1}, {"mass", "kg", "g", 1}, {"speed", "m/s", "km/h", 1}, {"volume", "L", "mL", 1}, {"time", "h", "s", 1}, {"area", "ha", "m²", 1}, {"angle", "turn", "deg", 1}, {"pressure", "bar", "Pa", 1}, {"energy", "Wh", "J", 1}} {
		expected := map[string]float64{"F": 32, "cm": 2.54, "g": 1000, "km/h": 3.6, "mL": 1000, "s": 3600, "m²": 10000, "deg": 360, "Pa": 100000, "J": 3600}
		r, e := Units(q)
		if e != nil || math.Abs(r["result"].(float64)-expected[q.To]) > 1e-8 || len(r["values"].(map[string]float64)) != len(UnitNames()[q.Category]) {
			t.Fatal(q, r, e)
		}
	}
	if _, e := Units(UnitRequest{"time", "h", "kg", 1}); e == nil {
		t.Fatal("mismatched unit")
	}
}
func TestSafeExpressions(t *testing.T) {
	for s, v := range map[string]float64{"-2^2 + 2^3^2": 508, "2^-3": .125, "sin(pi/2)+cos(0)+tan(0)": 2, "ln(e)+log10(100)+sqrt(9)": 6, "max(1,abs(-2),min(4,3))": 3, "floor(1.9)+round(.5)+ceil(2.1)": 5, "(1e2-4)%10*2/3": 4} {
		r, e := Math(MathRequest{Mode: "expr", Input: s})
		if e != nil || math.Abs(r["result"].(float64)-v) > 1e-9 {
			t.Fatal(s, r, e)
		}
	}
	for _, s := range []string{"", "1/0", "1%0", "log10(0)", "sqrt(-1)", "2^9999", "foo(1)", "max(,1)", "2 pi", "2+", "(2", "1);exec()", "1\x00", strings.Repeat("-", 70) + "1", strings.Repeat("1^", 100) + "1"} {
		if _, e := Math(MathRequest{Mode: "expr", Input: s}); e == nil {
			t.Fatal(s)
		}
	}
}
func TestFinanceAndPercentage(t *testing.T) {
	r, _ := Math(MathRequest{Mode: "percent", X: 20, Y: 80})
	if r["percent_of"] != 16.0 || r["change_percent"] != 300.0 || r["ratio_percent"] != 25.0 {
		t.Fatal(r)
	}
	r, _ = Math(MathRequest{Mode: "percent", X: 0, Y: 0})
	if r["ratio_percent"] != nil || r["change_percent"] != nil {
		t.Fatal(r)
	}
	r, _ = Math(MathRequest{Mode: "loan", Principal: 10000, Rate: 5, Months: 36})
	if math.Abs(r["monthly_payment"].(float64)-299.708971) > .0001 {
		t.Fatal(r)
	}
	r, _ = Math(MathRequest{Mode: "loan", Principal: 1200, Months: 12})
	if r["monthly_payment"] != 100.0 || r["total_interest"] != 0.0 {
		t.Fatal(r)
	}
	if _, e := Math(MathRequest{Mode: "loan", Months: -1}); e == nil {
		t.Fatal("invalid loan")
	}
}
