package cli

import (
	"bytes"
	"encoding/json"
	"strings"
	"testing"
)

func TestFlags(t *testing.T) {
	for arg, status := range map[string]int{
		"--version":           0,
		"--help":              0,
		"--bad":               2,
		"--mem-threshold=10":  2,
		"--mem-interval=9999": 2,
		"--addr=0.0.0.0:0":    1,
	} {
		var b bytes.Buffer
		if Run([]string{arg}, &b, &b) != status || b.Len() == 0 {
			t.Fatal(arg, b.String())
		}
	}
}

func TestCleanNowCLI(t *testing.T) {
	var out, stderr bytes.Buffer
	if code := Run([]string{"--clean-now", "--dry-run"}, &out, &stderr); code != 0 {
		t.Fatalf("expected exit 0, got %d: %s", code, stderr.String())
	}
	var payload map[string]any
	if err := json.Unmarshal(out.Bytes(), &payload); err != nil {
		t.Fatalf("expected valid JSON output: %v (%s)", err, out.String())
	}
	if payload["dry_run"] != true {
		t.Fatalf("expected dry_run=true, got %+v", payload)
	}
}

func TestPinBeforeStartup(t *testing.T) {
	for _, path := range []string{"", "ordinary.png"} {
		var out, err bytes.Buffer
		if Run([]string{"--pin-window", path, "--version"}, &out, &err) != 1 || out.Len() > 0 || !strings.Contains(err.String(), "pin") {
			t.Fatal(out.String(), err.String())
		}
	}
}
