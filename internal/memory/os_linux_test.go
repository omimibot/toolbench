//go:build linux

package memory

import "testing"

func TestParseMemInfoAndPSI(t *testing.T) {
	raw := `MemTotal:       16384000 kB
MemFree:         2048000 kB
MemAvailable:    8192000 kB
Buffers:          512000 kB
Cached:          4096000 kB
SReclaimable:    1024000 kB
SwapTotal:       2097152 kB
SwapFree:        1048576 kB
`
	var snap Snapshot
	parseMemInfo(raw, &snap)
	if snap.TotalBytes != 16384000*1024 || snap.AvailableBytes != 8192000*1024 || snap.UsedPercent != 50.0 {
		t.Fatalf("unexpected meminfo parse: %+v", snap)
	}
	if snap.SwapUsedBytes != 1048576*1024 || snap.ReclaimableBytes != 1024000*1024 {
		t.Fatalf("unexpected swap/reclaimable: %+v", snap)
	}

	some, full := parsePSI("some avg10=1.25 avg60=0.50 avg300=0.10 total=123\nfull avg10=0.40 avg60=0.10 avg300=0.00 total=45\n")
	if some != 1.25 || full != 0.40 {
		t.Fatalf("unexpected PSI: some=%v full=%v", some, full)
	}
}
