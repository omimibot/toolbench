package memory

import (
	"context"
	"os"
	"path/filepath"
	"runtime"
	"sync"
	"testing"
	"time"
)

type fakeOps struct {
	mu          sync.Mutex
	total       uint64
	avail       uint64
	rss         uint64
	tempDir     string
	trimGain    uint64
	dropGain    uint64
	trimCalls   int
	dropCalls   int
	lastDryRun  bool
	lastDropLvl int
}

func (f *fakeOps) TempDir() string  { return f.tempDir }
func (f *fakeOps) TrimSelf() string { return "" }

func (f *fakeOps) Snapshot(topN int) Snapshot {
	f.mu.Lock()
	defer f.mu.Unlock()
	used := uint64(0)
	if f.total >= f.avail {
		used = f.total - f.avail
	}
	pct := 0.0
	if f.total > 0 {
		pct = round1(100 * float64(used) / float64(f.total))
	}
	return Snapshot{
		Timestamp:       time.Now(),
		OS:              runtime.GOOS,
		TotalBytes:      f.total,
		AvailableBytes:  f.avail,
		UsedBytes:       used,
		UsedPercent:     pct,
		ProcessRSSBytes: f.rss,
		TopProcesses: topProcessesByRSS([]Process{
			{PID: 100, Name: "worker", RSS: 200 << 20},
			{PID: 101, Name: "editor", RSS: 400 << 20},
		}, f.total, topN),
		Capabilities: Caps{CanTrimProcesses: true, CanDropCaches: true, CanCleanTemp: true, TempDir: f.tempDir},
	}
}

func (f *fakeOps) TrimProcesses(exclude []string, dryRun bool) (int, int, string) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.trimCalls++
	f.lastDryRun = dryRun
	if !dryRun && f.avail+f.trimGain <= f.total {
		f.avail += f.trimGain
	}
	return 3, len(exclude), ""
}

func (f *fakeOps) DropCaches(level int, dryRun bool) (bool, string) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.dropCalls++
	f.lastDryRun = dryRun
	f.lastDropLvl = level
	if dryRun {
		return false, "dry run preview"
	}
	if f.avail+f.dropGain <= f.total {
		f.avail += f.dropGain
	}
	return true, ""
}

func TestValidatePolicy(t *testing.T) {
	p, err := ValidatePolicy(DefaultPolicy())
	if err != nil || p.ThresholdPercent != 80 || p.Mode != "threshold" {
		t.Fatalf("default policy invalid: %+v %v", p, err)
	}
	p.ExcludeProcesses = []string{"  Code.exe ", "code.exe", "", "chrome.exe"}
	p, err = ValidatePolicy(p)
	if err != nil || len(p.ExcludeProcesses) != 2 {
		t.Fatalf("expected deduplicated excludes, got %+v %v", p.ExcludeProcesses, err)
	}

	invalid := []Policy{
		{Mode: "bad", ThresholdPercent: 80, IntervalMinutes: 10, PollSeconds: 10, CooldownSeconds: 30, DropCachesLevel: 1, TempMinAgeMinutes: 60},
		{Mode: "threshold", ThresholdPercent: 20, IntervalMinutes: 10, PollSeconds: 10, CooldownSeconds: 30, DropCachesLevel: 1, TempMinAgeMinutes: 60},
		{Mode: "threshold", ThresholdPercent: 99, IntervalMinutes: 10, PollSeconds: 10, CooldownSeconds: 30, DropCachesLevel: 1, TempMinAgeMinutes: 60},
		{Mode: "interval", ThresholdPercent: 80, IntervalMinutes: 0, PollSeconds: 10, CooldownSeconds: 30, DropCachesLevel: 1, TempMinAgeMinutes: 60},
		{Mode: "both", ThresholdPercent: 80, IntervalMinutes: 10, PollSeconds: 2, CooldownSeconds: 30, DropCachesLevel: 1, TempMinAgeMinutes: 60},
		{Mode: "both", ThresholdPercent: 80, IntervalMinutes: 10, PollSeconds: 10, CooldownSeconds: 5, DropCachesLevel: 1, TempMinAgeMinutes: 60},
		{Mode: "both", ThresholdPercent: 80, IntervalMinutes: 10, PollSeconds: 10, CooldownSeconds: 30, DropCachesLevel: 4, TempMinAgeMinutes: 60},
		{Mode: "both", ThresholdPercent: 80, IntervalMinutes: 10, PollSeconds: 10, CooldownSeconds: 30, DropCachesLevel: 1, TempMinAgeMinutes: 2},
	}
	for i, bad := range invalid {
		if _, err := ValidatePolicy(bad); err == nil {
			t.Errorf("case %d: expected error for %+v", i, bad)
		}
	}
}

func TestPolicyPersistence(t *testing.T) {
	cfg := filepath.Join(t.TempDir(), "sub", "policy.json")
	m := NewManager(WithConfigPath(cfg), WithSettleDelay(0))
	p := DefaultPolicy()
	p.Enabled = true
	p.Mode = "both"
	p.ThresholdPercent = 75
	p.IntervalMinutes = 15
	p.CleanTemp = true
	if _, err := m.UpdatePolicy(p); err != nil {
		t.Fatal(err)
	}

	m2 := NewManager(WithConfigPath(cfg), WithSettleDelay(0))
	got := m2.Policy()
	if !got.Enabled || got.Mode != "both" || got.ThresholdPercent != 75 || got.IntervalMinutes != 15 || !got.CleanTemp {
		t.Fatalf("persisted policy mismatch: %+v", got)
	}
}

func TestCleanAndTempSafety(t *testing.T) {
	tmp := t.TempDir()
	oldFile := filepath.Join(tmp, "stale.tmp")
	newFile := filepath.Join(tmp, "fresh.tmp")
	subDir := filepath.Join(tmp, "nested")
	if err := os.WriteFile(oldFile, make([]byte, 4096), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(newFile, make([]byte, 2048), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(subDir, 0o700); err != nil {
		t.Fatal(err)
	}
	oldTime := time.Now().Add(-3 * time.Hour)
	if err := os.Chtimes(oldFile, oldTime, oldTime); err != nil {
		t.Fatal(err)
	}
	if runtime.GOOS != "windows" {
		link := filepath.Join(tmp, "link.tmp")
		if err := os.Symlink(oldFile, link); err == nil {
			_ = os.Chtimes(link, oldTime, oldTime)
		}
	}

	ops := &fakeOps{
		total:    16 << 30,
		avail:    2 << 30, // 87.5% used
		rss:      20 << 20,
		tempDir:  tmp,
		trimGain: 512 << 20,
		dropGain: 1 << 30,
	}
	m := NewManager(WithConfigPath(""), WithOps(ops), WithSettleDelay(0))
	tTrue := true
	lvl := 2
	age := 60

	// Dry-run must NOT delete stale.tmp or mutate stats.
	dry := m.Clean(context.Background(), "manual", CleanRequest{
		DryRun:            true,
		TrimProcesses:     &tTrue,
		DropCaches:        &tTrue,
		DropCachesLevel:   &lvl,
		CleanTemp:         &tTrue,
		TempMinAgeMinutes: &age,
	})
	if !dry.DryRun || dry.Trigger != "dry_run" || dry.TempFilesRemoved != 1 || dry.TempFreedBytes != 4096 {
		t.Fatalf("unexpected dry run: %+v", dry)
	}
	if _, err := os.Stat(oldFile); err != nil {
		t.Fatal("dry run deleted stale file")
	}

	// Real clean deletes stale.tmp, keeps fresh.tmp and subDir, and records reclaimed bytes.
	realRes := m.Clean(context.Background(), "manual", CleanRequest{
		TrimProcesses:     &tTrue,
		DropCaches:        &tTrue,
		DropCachesLevel:   &lvl,
		CleanTemp:         &tTrue,
		TempMinAgeMinutes: &age,
	})
	if realRes.DryRun || realRes.ReclaimedBytes != (512<<20)+(1<<30) || !realRes.CachesDropped || realRes.TempFilesRemoved != 1 || realRes.ProcessesTrimmed != 3 {
		t.Fatalf("unexpected real clean: %+v", realRes)
	}
	if _, err := os.Stat(oldFile); !os.IsNotExist(err) {
		t.Fatal("stale file was not removed")
	}
	if _, err := os.Stat(newFile); err != nil {
		t.Fatal("fresh file should remain")
	}
	if _, err := os.Stat(subDir); err != nil {
		t.Fatal("subdirectory should remain")
	}

	st := m.Status()
	if st.Stats.TotalRuns != 1 || st.Stats.TotalReclaimedBytes != realRes.ReclaimedBytes || len(st.History) != 2 {
		t.Fatalf("unexpected status: %+v", st.Stats)
	}
}

func TestAutoCleanThresholdAndCooldown(t *testing.T) {
	ops := &fakeOps{
		total:    10 << 30,
		avail:    1 << 30, // 90% used
		trimGain: 256 << 20,
	}
	now := time.Now()
	var clockMu sync.Mutex
	m := NewManager(WithConfigPath(""), WithOps(ops), WithSettleDelay(0))
	m.now = func() time.Time {
		clockMu.Lock()
		defer clockMu.Unlock()
		return now
	}
	p := DefaultPolicy()
	p.Enabled = true
	p.Mode = "threshold"
	p.ThresholdPercent = 85
	p.CooldownSeconds = 120
	p.TrimProcesses = true
	if _, err := m.UpdatePolicy(p); err != nil {
		t.Fatal(err)
	}

	ctx := context.Background()
	m.sampleAndEvaluate(ctx)
	if m.Status().Stats.AutoRuns != 1 {
		t.Fatalf("expected 1 auto run, got %d", m.Status().Stats.AutoRuns)
	}

	// Immediate second evaluation must respect cooldown even though RAM is still >= 85%.
	m.sampleAndEvaluate(ctx)
	if m.Status().Stats.AutoRuns != 1 {
		t.Fatalf("cooldown violated: got %d auto runs", m.Status().Stats.AutoRuns)
	}

	// Advance clock past cooldown -> should trigger a second auto run.
	clockMu.Lock()
	now = now.Add(125 * time.Second)
	clockMu.Unlock()
	m.sampleAndEvaluate(ctx)
	if m.Status().Stats.AutoRuns != 2 {
		t.Fatalf("expected 2nd auto run after cooldown, got %d", m.Status().Stats.AutoRuns)
	}
}

func TestStartAndStop(t *testing.T) {
	ops := &fakeOps{total: 8 << 30, avail: 4 << 30}
	m := NewManager(WithConfigPath(""), WithOps(ops), WithSettleDelay(0))
	ctx, cancel := context.WithCancel(context.Background())
	m.Start(ctx)
	time.Sleep(30 * time.Millisecond)
	if !m.Status().Stats.Running {
		t.Fatal("expected manager running")
	}
	cancel()
	deadline := time.Now().Add(time.Second)
	for time.Now().Before(deadline) {
		if !m.Status().Stats.Running {
			return
		}
		time.Sleep(10 * time.Millisecond)
	}
	t.Fatal("manager did not stop after cancel")
}

func TestNativeSnapshot(t *testing.T) {
	m := NewManager(WithConfigPath(""), WithSettleDelay(0))
	st := m.Status()
	if st.Snapshot.OS == "" || st.Snapshot.ProcessHeapBytes == 0 {
		t.Fatalf("expected basic snapshot fields, got %+v", st.Snapshot)
	}
	if runtime.GOOS == "linux" || runtime.GOOS == "windows" {
		if st.Snapshot.TotalBytes == 0 {
			t.Fatalf("expected non-zero host memory on %s", runtime.GOOS)
		}
	}
}

func TestPolicyOwnership(t *testing.T) {
	path := filepath.Join(t.TempDir(), "policy")
	if err := os.WriteFile(path+".tmp", []byte("existing"), 0600); err != nil {
		t.Fatal(err)
	}
	m := NewManager(WithConfigPath(path))
	p := m.Policy()
	p.ExcludeProcesses = []string{"keep"}
	got, err := m.UpdatePolicy(p)
	if err != nil {
		t.Fatal(err)
	}
	got.ExcludeProcesses[0] = "changed"
	if m.Policy().ExcludeProcesses[0] != "keep" {
		t.Fatal("policy aliased")
	}
	if b, _ := os.ReadFile(path + ".tmp"); string(b) != "existing" {
		t.Fatal("overwrote unrelated file")
	}
}
