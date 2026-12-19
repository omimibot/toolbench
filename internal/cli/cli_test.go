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

func TestDiagnosticsAndInventory(t *testing.T) {
	for flag, want := range map[string][]string{"--doctor": {"OS ", "Arch ", "Go go", "Config directory", "yt-dlp", "ffmpeg", "reproof", "python3", "tkinter", "Memory telemetry"}, "--list-tools": {"Home", "System", "Links", "Studio", "Analyze", "Vault", "Share", "csv-explore", "favicon", "palette", "http-client", "regex-test", "json-schema"}} {
		var out, err bytes.Buffer
		if Run([]string{flag}, &out, &err) != 0 {
			t.Fatal(err.String())
		}
		for _, s := range want {
			if !strings.Contains(out.String(), s) {
				t.Errorf("missing %s", s)
			}
		}
		if flag == "--doctor" {
			_, raw, _ := strings.Cut(out.String(), "Memory telemetry\n")
			if !json.Valid([]byte(raw)) {
				t.Fatal(raw)
			}
		}
	}
}
