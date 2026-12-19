package memory

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"runtime/debug"
	"sort"
	"strings"
	"sync"
	"time"
)

const (
	maxSamples = 60
	maxHistory = 50
)

// Snapshot captures a point-in-time view of host and process memory.
type Snapshot struct {
	Timestamp          time.Time `json:"timestamp"`
	OS                 string    `json:"os"`
	TotalBytes         uint64    `json:"total_bytes"`
	AvailableBytes     uint64    `json:"available_bytes"`
	UsedBytes          uint64    `json:"used_bytes"`
	UsedPercent        float64   `json:"used_percent"`
	FreeBytes          uint64    `json:"free_bytes"`
	CachedBytes        uint64    `json:"cached_bytes"`
	BuffersBytes       uint64    `json:"buffers_bytes"`
	ReclaimableBytes   uint64    `json:"reclaimable_bytes"`
	SwapTotalBytes     uint64    `json:"swap_total_bytes"`
	SwapUsedBytes      uint64    `json:"swap_used_bytes"`
	PSISomeAvg10       float64   `json:"psi_some_avg10,omitempty"`
	PSIFullAvg10       float64   `json:"psi_full_avg10,omitempty"`
	ProcessRSSBytes    uint64    `json:"process_rss_bytes"`
	ProcessHeapBytes   uint64    `json:"process_heap_bytes"`
	ProcessHeapInuse   uint64    `json:"process_heap_inuse"`
	ProcessSysBytes    uint64    `json:"process_sys_bytes"`
	TopProcesses       []Process `json:"top_processes"`
	Capabilities       Caps      `json:"capabilities"`
	HostMetricsUnknown bool      `json:"host_metrics_unknown,omitempty"`
}

// Process describes a top memory-consuming OS process.
type Process struct {
	PID     int     `json:"pid"`
	Name    string  `json:"name"`
	RSS     uint64  `json:"rss_bytes"`
	Percent float64 `json:"percent"`
}

// Caps describes platform-specific memory cleanup capabilities.
type Caps struct {
	CanTrimProcesses bool   `json:"can_trim_processes"`
	CanDropCaches    bool   `json:"can_drop_caches"`
	CanCleanTemp     bool   `json:"can_clean_temp"`
	TempDir          string `json:"temp_dir"`
	PrivilegeNote    string `json:"privilege_note,omitempty"`
}

// Policy configures manual defaults and automatic background memory cleanup.
type Policy struct {
	Enabled           bool     `json:"enabled"`
	Mode              string   `json:"mode"` // "threshold", "interval", or "both"
	ThresholdPercent  float64  `json:"threshold_percent"`
	IntervalMinutes   int      `json:"interval_minutes"`
	PollSeconds       int      `json:"poll_seconds"`
	CooldownSeconds   int      `json:"cooldown_seconds"`
	TrimProcesses     bool     `json:"trim_processes"`
	DropCaches        bool     `json:"drop_caches"`
	DropCachesLevel   int      `json:"drop_caches_level"` // 1=pagecache, 2=dentries/inodes, 3=all
	CleanTemp         bool     `json:"clean_temp"`
	TempMinAgeMinutes int      `json:"temp_min_age_minutes"`
	ExcludeProcesses  []string `json:"exclude_processes"`
}

// CleanRequest overrides options for a single manual or dry-run cleanup.
type CleanRequest struct {
	DryRun            bool     `json:"dry_run"`
	TrimProcesses     *bool    `json:"trim_processes,omitempty"`
	DropCaches        *bool    `json:"drop_caches,omitempty"`
	DropCachesLevel   *int     `json:"drop_caches_level,omitempty"`
	CleanTemp         *bool    `json:"clean_temp,omitempty"`
	TempMinAgeMinutes *int     `json:"temp_min_age_minutes,omitempty"`
	ExcludeProcesses  []string `json:"exclude_processes,omitempty"`
}

// CleanResult records the outcome of one memory cleanup run.
type CleanResult struct {
	ID                int       `json:"id"`
	Timestamp         time.Time `json:"timestamp"`
	Trigger           string    `json:"trigger"` // "manual", "dry_run", "threshold", "interval", "cli"
	DryRun            bool      `json:"dry_run"`
	DurationMS        int64     `json:"duration_ms"`
	BeforeUsedPercent float64   `json:"before_used_percent"`
	AfterUsedPercent  float64   `json:"after_used_percent"`
	BeforeAvailable   uint64    `json:"before_available_bytes"`
	AfterAvailable    uint64    `json:"after_available_bytes"`
	ReclaimedBytes    uint64    `json:"reclaimed_bytes"`
	ProcessRSSDelta   int64     `json:"process_rss_delta_bytes"`
	ProcessesTrimmed  int       `json:"processes_trimmed"`
	ProcessesSkipped  int       `json:"processes_skipped"`
	TempFilesRemoved  int       `json:"temp_files_removed"`
	TempFreedBytes    uint64    `json:"temp_freed_bytes"`
	CachesDropped     bool      `json:"caches_dropped"`
	Actions           []string  `json:"actions"`
	Notes             []string  `json:"notes,omitempty"`
}

// Sample stores one point in the live memory pressure timeline.
type Sample struct {
	Timestamp      time.Time `json:"timestamp"`
	UsedPercent    float64   `json:"used_percent"`
	AvailableBytes uint64    `json:"available_bytes"`
	ProcessRSS     uint64    `json:"process_rss_bytes"`
}

// Stats summarizes cumulative cleanup activity and scheduler state.
type Stats struct {
	Running              bool       `json:"running"`
	TotalRuns            int        `json:"total_runs"`
	AutoRuns             int        `json:"auto_runs"`
	TotalReclaimedBytes  uint64     `json:"total_reclaimed_bytes"`
	TotalTempFreedBytes  uint64     `json:"total_temp_freed_bytes"`
	LastRunAt            *time.Time `json:"last_run_at,omitempty"`
	LastAutoRunAt        *time.Time `json:"last_auto_run_at,omitempty"`
	CooldownRemainingSec int        `json:"cooldown_remaining_sec"`
}

// Status is the combined payload returned by GET /api/memory/status.
type Status struct {
	Snapshot Snapshot      `json:"snapshot"`
	Policy   Policy        `json:"policy"`
	Stats    Stats         `json:"stats"`
	Samples  []Sample      `json:"samples"`
	History  []CleanResult `json:"history"`
}

// Ops abstracts platform operations so tests can run deterministically.
type Ops interface {
	Snapshot(topN int) Snapshot
	TrimSelf() string
	TrimProcesses(exclude []string, dryRun bool) (trimmed, skipped int, note string)
	DropCaches(level int, dryRun bool) (dropped bool, note string)
	TempDir() string
}

// DefaultPolicy returns safe, OS-appropriate defaults for automatic cleanup.
func DefaultPolicy() Policy {
	return Policy{
		Enabled:           false,
		Mode:              "threshold",
		ThresholdPercent:  80,
		IntervalMinutes:   30,
		PollSeconds:       15,
		CooldownSeconds:   120,
		TrimProcesses:     runtime.GOOS == "windows",
		DropCaches:        false,
		DropCachesLevel:   1,
		CleanTemp:         false,
		TempMinAgeMinutes: 60,
		ExcludeProcesses:  defaultExcludedProcesses(),
	}
}

func defaultExcludedProcesses() []string {
	if runtime.GOOS == "windows" {
		return []string{"System", "Registry", "smss.exe", "csrss.exe", "wininit.exe", "services.exe", "lsass.exe", "dwm.exe", "explorer.exe", "toolbench.exe"}
	}
	return []string{"systemd", "init", "toolbench"}
}

// ValidatePolicy normalizes and validates policy bounds.
func ValidatePolicy(p Policy) (Policy, error) {
	if p.Mode == "" {
		p.Mode = "threshold"
	}
	switch p.Mode {
	case "threshold", "interval", "both":
	default:
		return p, fmt.Errorf("invalid mode %q: expected threshold, interval, or both", p.Mode)
	}
	if p.ThresholdPercent < 50 || p.ThresholdPercent > 95 {
		return p, errors.New("threshold_percent must be between 50 and 95")
	}
	if p.IntervalMinutes < 1 || p.IntervalMinutes > 1440 {
		return p, errors.New("interval_minutes must be between 1 and 1440")
	}
	if p.PollSeconds < 5 || p.PollSeconds > 300 {
		return p, errors.New("poll_seconds must be between 5 and 300")
	}
	if p.CooldownSeconds < 15 || p.CooldownSeconds > 3600 {
		return p, errors.New("cooldown_seconds must be between 15 and 3600")
	}
	if p.DropCachesLevel == 0 {
		p.DropCachesLevel = 1
	}
	if p.DropCachesLevel < 1 || p.DropCachesLevel > 3 {
		return p, errors.New("drop_caches_level must be 1, 2, or 3")
	}
	if p.TempMinAgeMinutes == 0 {
		p.TempMinAgeMinutes = 60
	}
	if p.TempMinAgeMinutes < 5 || p.TempMinAgeMinutes > 43200 {
		return p, errors.New("temp_min_age_minutes must be between 5 and 43200")
	}
	seen := map[string]bool{}
	cleanExcl := make([]string, 0, len(p.ExcludeProcesses))
	for _, raw := range p.ExcludeProcesses {
		name := strings.TrimSpace(raw)
		if name == "" {
			continue
		}
		key := strings.ToLower(name)
		if !seen[key] {
			seen[key] = true
			cleanExcl = append(cleanExcl, name)
		}
	}
	p.ExcludeProcesses = cleanExcl
	return p, nil
}

// ValidateCleanRequest checks optional overrides on a manual/dry-run clean request.
func ValidateCleanRequest(req CleanRequest) error {
	if req.DropCachesLevel != nil && (*req.DropCachesLevel < 1 || *req.DropCachesLevel > 3) {
		return errors.New("drop_caches_level must be 1, 2, or 3")
	}
	if req.TempMinAgeMinutes != nil && (*req.TempMinAgeMinutes < 5 || *req.TempMinAgeMinutes > 43200) {
		return errors.New("temp_min_age_minutes must be between 5 and 43200")
	}
	return nil
}

// DefaultConfigPath returns the per-user policy path under os.UserConfigDir.
func DefaultConfigPath() string {
	dir, err := os.UserConfigDir()
	if err != nil || dir == "" {
		return ""
	}
	return filepath.Join(dir, "toolbench", "memory-policy.json")
}

// Option customizes a Manager instance.
type Option func(*Manager)

// WithConfigPath overrides policy persistence path; empty disables disk persistence.
func WithConfigPath(path string) Option {
	return func(m *Manager) { m.configPath = path }
}

// WithOps replaces OS operations (primarily for unit tests).
func WithOps(ops Ops) Option {
	return func(m *Manager) { m.ops = ops }
}

// WithSettleDelay sets the brief pause between cleanup and after-snapshot measurement.
func WithSettleDelay(d time.Duration) Option {
	return func(m *Manager) { m.settleDelay = d }
}

// WithPolicy sets an initial policy (applied after loading any persisted policy).
func WithPolicy(fn func(*Policy)) Option {
	return func(m *Manager) { m.initHook = fn }
}

// Manager coordinates memory telemetry, manual cleanup, and automatic background cleanup.
type Manager struct {
	ops         Ops
	configPath  string
	settleDelay time.Duration
	initHook    func(*Policy)
	now         func() time.Time

	policyMu sync.Mutex // serialize persistence and publication
	cleanMu  sync.Mutex // serializes cleanup executions

	mu              sync.Mutex
	policy          Policy
	running         bool
	nextID          int
	totalRuns       int
	autoRuns        int
	totalReclaimed  uint64
	totalTempFreed  uint64
	lastRunAt       time.Time
	lastAutoRunAt   time.Time
	lastIntervalRun time.Time
	samples         []Sample
	history         []CleanResult
	wake            chan struct{}
}

// NewManager creates a memory manager, loading any saved policy from disk.
func NewManager(opts ...Option) *Manager {
	m := &Manager{
		ops:         nativeOps{},
		configPath:  DefaultConfigPath(),
		settleDelay: 120 * time.Millisecond,
		now:         time.Now,
		policy:      DefaultPolicy(),
		wake:        make(chan struct{}, 1),
	}
	for _, opt := range opts {
		opt(m)
	}
	m.loadPolicy()
	if m.initHook != nil {
		p := m.policy
		m.initHook(&p)
		if valid, err := ValidatePolicy(p); err == nil {
			m.policy = valid
		}
	}
	return m
}

func (m *Manager) loadPolicy() {
	if m.configPath == "" {
		return
	}
	b, err := os.ReadFile(m.configPath)
	if err != nil {
		return
	}
	p := DefaultPolicy()
	if err := json.Unmarshal(b, &p); err != nil {
		return
	}
	if valid, err := ValidatePolicy(p); err == nil {
		m.policy = valid
	}
}

func (m *Manager) savePolicy(p Policy) error {
	if m.configPath == "" {
		return nil
	}
	if err := os.MkdirAll(filepath.Dir(m.configPath), 0o755); err != nil {
		return err
	}
	b, err := json.MarshalIndent(p, "", "  ")
	if err != nil {
		return err
	}
	tmp, err := os.CreateTemp(filepath.Dir(m.configPath), ".policy-*")
	if err != nil {
		return err
	}
	defer os.Remove(tmp.Name())
	_, err = tmp.Write(b)
	if closeErr := tmp.Close(); err == nil {
		err = closeErr
	}
	if err != nil {
		return err
	}
	return os.Rename(tmp.Name(), m.configPath)
}

func (m *Manager) notifyWake() {
	select {
	case m.wake <- struct{}{}:
	default:
	}
}

// Policy returns a copy of the active cleanup policy.
func (m *Manager) Policy() Policy {
	m.mu.Lock()
	defer m.mu.Unlock()
	p := m.policy
	p.ExcludeProcesses = append([]string(nil), p.ExcludeProcesses...)
	return p
}

// UpdatePolicy validates, applies, and persists a new policy.
func (m *Manager) UpdatePolicy(p Policy) (Policy, error) {
	valid, err := ValidatePolicy(p)
	if err != nil {
		return Policy{}, err
	}
	m.policyMu.Lock()
	defer m.policyMu.Unlock()
	if err := m.savePolicy(valid); err != nil {
		return Policy{}, err
	}
	m.mu.Lock()
	wasEnabled := m.policy.Enabled
	m.policy = valid
	if !wasEnabled && valid.Enabled {
		m.lastIntervalRun = m.now()
	}
	m.mu.Unlock()
	m.notifyWake()
	valid.ExcludeProcesses = append([]string(nil), valid.ExcludeProcesses...)
	return valid, nil
}

// Start runs the background automatic memory monitor until ctx is canceled.
func (m *Manager) Start(ctx context.Context) {
	m.mu.Lock()
	if m.running {
		m.mu.Unlock()
		return
	}
	m.running = true
	if m.lastIntervalRun.IsZero() {
		m.lastIntervalRun = m.now()
	}
	m.mu.Unlock()

	go func() {
		defer func() {
			m.mu.Lock()
			m.running = false
			m.mu.Unlock()
		}()
		// Record an initial sample immediately.
		m.sampleAndEvaluate(ctx)
		for {
			poll := time.Duration(m.Policy().PollSeconds) * time.Second
			if poll < time.Second {
				poll = 5 * time.Second
			}
			timer := time.NewTimer(poll)
			select {
			case <-ctx.Done():
				timer.Stop()
				return
			case <-m.wake:
				timer.Stop()
				m.sampleAndEvaluate(ctx)
			case <-timer.C:
				m.sampleAndEvaluate(ctx)
			}
		}
	}()
}

func (m *Manager) sampleAndEvaluate(ctx context.Context) {
	snap := m.ops.Snapshot(15)
	m.recordSample(snap)

	p := m.Policy()
	if !p.Enabled {
		return
	}
	now := m.now()
	m.mu.Lock()
	cooldown := time.Duration(p.CooldownSeconds) * time.Second
	inCooldown := !m.lastAutoRunAt.IsZero() && now.Sub(m.lastAutoRunAt) < cooldown
	lastInt := m.lastIntervalRun
	m.mu.Unlock()

	if inCooldown {
		return
	}

	var trigger string
	wantThreshold := p.Mode == "threshold" || p.Mode == "both"
	wantInterval := p.Mode == "interval" || p.Mode == "both"

	if wantThreshold && snap.TotalBytes > 0 && snap.UsedPercent >= p.ThresholdPercent {
		trigger = "threshold"
	} else if wantInterval && now.Sub(lastInt) >= time.Duration(p.IntervalMinutes)*time.Minute {
		trigger = "interval"
	}
	if trigger == "" {
		return
	}

	m.mu.Lock()
	m.lastAutoRunAt = now
	if trigger == "interval" {
		m.lastIntervalRun = now
	}
	m.mu.Unlock()

	m.Clean(ctx, trigger, CleanRequest{})
}

func (m *Manager) recordSample(snap Snapshot) {
	s := Sample{
		Timestamp:      snap.Timestamp,
		UsedPercent:    snap.UsedPercent,
		AvailableBytes: snap.AvailableBytes,
		ProcessRSS:     snap.ProcessRSSBytes,
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	m.samples = append(m.samples, s)
	if len(m.samples) > maxSamples {
		m.samples = append([]Sample(nil), m.samples[len(m.samples)-maxSamples:]...)
	}
}

// Status returns a live snapshot together with policy, stats, samples, and history.
func (m *Manager) Status() Status {
	snap := m.ops.Snapshot(15)
	m.recordSample(snap)

	m.mu.Lock()
	defer m.mu.Unlock()

	p := m.policy
	p.ExcludeProcesses = append([]string(nil), p.ExcludeProcesses...)

	var lastRun, lastAuto *time.Time
	if !m.lastRunAt.IsZero() {
		t := m.lastRunAt
		lastRun = &t
	}
	if !m.lastAutoRunAt.IsZero() {
		t := m.lastAutoRunAt
		lastAuto = &t
	}
	cooldownRem := 0
	if !m.lastAutoRunAt.IsZero() {
		rem := time.Duration(p.CooldownSeconds)*time.Second - m.now().Sub(m.lastAutoRunAt)
		if rem > 0 {
			cooldownRem = int(rem.Seconds()) + 1
		}
	}

	samples := make([]Sample, len(m.samples))
	copy(samples, m.samples)
	history := make([]CleanResult, len(m.history))
	copy(history, m.history)

	return Status{
		Snapshot: snap,
		Policy:   p,
		Stats: Stats{
			Running:              m.running,
			TotalRuns:            m.totalRuns,
			AutoRuns:             m.autoRuns,
			TotalReclaimedBytes:  m.totalReclaimed,
			TotalTempFreedBytes:  m.totalTempFreed,
			LastRunAt:            lastRun,
			LastAutoRunAt:        lastAuto,
			CooldownRemainingSec: cooldownRem,
		},
		Samples: samples,
		History: history,
	}
}

// Clean runs a manual, dry-run, or automatic memory cleanup pass.
func (m *Manager) Clean(ctx context.Context, trigger string, req CleanRequest) CleanResult {
	m.cleanMu.Lock()
	defer m.cleanMu.Unlock()

	start := m.now()
	p := m.Policy()
	trimProcs := p.TrimProcesses
	if req.TrimProcesses != nil {
		trimProcs = *req.TrimProcesses
	}
	dropCaches := p.DropCaches
	if req.DropCaches != nil {
		dropCaches = *req.DropCaches
	}
	dropLevel := p.DropCachesLevel
	if req.DropCachesLevel != nil && *req.DropCachesLevel >= 1 && *req.DropCachesLevel <= 3 {
		dropLevel = *req.DropCachesLevel
	}
	cleanTemp := p.CleanTemp
	if req.CleanTemp != nil {
		cleanTemp = *req.CleanTemp
	}
	tempAge := p.TempMinAgeMinutes
	if req.TempMinAgeMinutes != nil && *req.TempMinAgeMinutes >= 5 && *req.TempMinAgeMinutes <= 43200 {
		tempAge = *req.TempMinAgeMinutes
	}
	exclude := p.ExcludeProcesses
	if len(req.ExcludeProcesses) > 0 {
		exclude = req.ExcludeProcesses
	}
	if req.DryRun && trigger == "manual" {
		trigger = "dry_run"
	}

	before := m.ops.Snapshot(15)
	res := CleanResult{
		Timestamp:         start,
		Trigger:           trigger,
		DryRun:            req.DryRun,
		BeforeUsedPercent: before.UsedPercent,
		BeforeAvailable:   before.AvailableBytes,
		Actions:           []string{},
	}

	// 1. Go runtime GC + FreeOSMemory + self working-set trim
	if req.DryRun {
		res.Actions = append(res.Actions, "runtime_gc (preview)")
	} else {
		runtime.GC()
		debug.FreeOSMemory()
		res.Actions = append(res.Actions, "runtime_gc")
		if note := m.ops.TrimSelf(); note != "" {
			res.Notes = append(res.Notes, note)
		}
	}

	// 2. OS process working-set trim (Windows)
	if trimProcs {
		trimmed, skipped, note := m.ops.TrimProcesses(exclude, req.DryRun)
		res.ProcessesTrimmed = trimmed
		res.ProcessesSkipped = skipped
		if trimmed > 0 || req.DryRun {
			label := "trim_processes"
			if req.DryRun {
				label += " (preview)"
			}
			res.Actions = append(res.Actions, label)
		}
		if note != "" {
			res.Notes = append(res.Notes, note)
		}
	}

	// 3. OS kernel pagecache drop (Linux)
	if dropCaches {
		dropped, note := m.ops.DropCaches(dropLevel, req.DryRun)
		res.CachesDropped = dropped
		if dropped {
			res.Actions = append(res.Actions, fmt.Sprintf("drop_caches(%d)", dropLevel))
		} else if req.DryRun {
			res.Actions = append(res.Actions, fmt.Sprintf("drop_caches(%d, preview)", dropLevel))
		}
		if note != "" {
			res.Notes = append(res.Notes, note)
		}
	}

	// 4. Optional stale temp file cleanup (opt-in, safe regular files only)
	if cleanTemp {
		tempDir := m.ops.TempDir()
		removed, freed, note := cleanStaleTempFiles(tempDir, time.Duration(tempAge)*time.Minute, req.DryRun)
		res.TempFilesRemoved = removed
		res.TempFreedBytes = freed
		label := "clean_temp"
		if req.DryRun {
			label += " (preview)"
		}
		res.Actions = append(res.Actions, label)
		if note != "" {
			res.Notes = append(res.Notes, note)
		}
	}

	if !req.DryRun && m.settleDelay > 0 {
		select {
		case <-ctx.Done():
		case <-time.After(m.settleDelay):
		}
	}

	after := m.ops.Snapshot(15)
	res.AfterUsedPercent = after.UsedPercent
	res.AfterAvailable = after.AvailableBytes
	if after.AvailableBytes > before.AvailableBytes {
		res.ReclaimedBytes = after.AvailableBytes - before.AvailableBytes
	}
	res.ProcessRSSDelta = int64(after.ProcessRSSBytes) - int64(before.ProcessRSSBytes)
	res.DurationMS = m.now().Sub(start).Milliseconds()

	m.recordSample(after)

	m.mu.Lock()
	m.nextID++
	res.ID = m.nextID
	if !req.DryRun {
		m.totalRuns++
		if trigger == "threshold" || trigger == "interval" {
			m.autoRuns++
			m.lastAutoRunAt = start
			if trigger == "interval" {
				m.lastIntervalRun = start
			}
		}
		m.totalReclaimed += res.ReclaimedBytes
		m.totalTempFreed += res.TempFreedBytes
		m.lastRunAt = start
	}
	m.history = append([]CleanResult{res}, m.history...)
	if len(m.history) > maxHistory {
		m.history = m.history[:maxHistory]
	}
	m.mu.Unlock()

	return res
}

// cleanStaleTempFiles removes only regular, non-symlink files owned by the current user
// directly inside tempDir that are older than minAge.
func cleanStaleTempFiles(dir string, minAge time.Duration, dryRun bool) (removed int, freed uint64, note string) {
	if dir == "" {
		return 0, 0, "temporary directory unavailable"
	}
	entries, err := os.ReadDir(dir)
	if err != nil {
		return 0, 0, "temp scan skipped: " + err.Error()
	}
	cutoff := time.Now().Add(-minAge)
	skipped := 0
	for _, entry := range entries {
		if entry.IsDir() || entry.Type()&os.ModeSymlink != 0 {
			continue
		}
		full := filepath.Join(dir, entry.Name())
		info, err := os.Lstat(full)
		if err != nil || !info.Mode().IsRegular() || info.ModTime().After(cutoff) {
			continue
		}
		if !sameOwner(info) {
			continue
		}
		if dryRun {
			removed++
			if info.Size() > 0 {
				freed += uint64(info.Size())
			}
			continue
		}
		if err := os.Remove(full); err != nil {
			skipped++
			continue
		}
		removed++
		if info.Size() > 0 {
			freed += uint64(info.Size())
		}
	}
	if skipped > 0 {
		note = fmt.Sprintf("skipped %d busy or protected temp files", skipped)
	}
	return removed, freed, note
}

func fillRuntimeStats(s *Snapshot) {
	var ms runtime.MemStats
	runtime.ReadMemStats(&ms)
	s.ProcessHeapBytes = ms.Alloc
	s.ProcessHeapInuse = ms.HeapInuse
	s.ProcessSysBytes = ms.Sys
}

func topProcessesByRSS(procs []Process, total uint64, limit int) []Process {
	sort.Slice(procs, func(i, j int) bool {
		if procs[i].RSS != procs[j].RSS {
			return procs[i].RSS > procs[j].RSS
		}
		return procs[i].PID < procs[j].PID
	})
	if limit > 0 && len(procs) > limit {
		procs = procs[:limit]
	}
	for i := range procs {
		if total > 0 {
			procs[i].Percent = round1(100 * float64(procs[i].RSS) / float64(total))
		}
	}
	return procs
}

func round1(v float64) float64 {
	return float64(int(v*10+0.5)) / 10
}
