package cli

import (
	"context"
	"encoding/json"
	"flag"
	"fmt"
	"io"
	"os"
	"os/exec"
	"os/signal"
	"path/filepath"
	"runtime"
	"syscall"
	"time"

	"github.com/omimibot/toolbench/internal/memory"
	"github.com/omimibot/toolbench/internal/pin"
	"github.com/omimibot/toolbench/internal/server"
)

func launch(url string, app bool) error {
	if app {
		names := []string{"google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "microsoft-edge", "chrome", "msedge"}
		if runtime.GOOS == "windows" {
			for _, k := range []string{"ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"} {
				if dir := os.Getenv(k); dir != "" {
					for _, path := range []string{"Google/Chrome/Application/chrome.exe", "Microsoft/Edge/Application/msedge.exe", "Chromium/Application/chrome.exe"} {
						names = append(names, filepath.Join(dir, path))
					}
				}
			}
		}
		for _, name := range names {
			if start(name, "--app="+url) == nil {
				return nil
			}
		}
	}
	switch runtime.GOOS {
	case "windows":
		return start("rundll32", "url.dll,FileProtocolHandler", url)
	case "darwin":
		return start("open", url)
	}
	return start("xdg-open", url)
}

func start(name string, args ...string) error {
	c := exec.Command(name, args...)
	if e := c.Start(); e != nil {
		return e
	}
	go c.Wait()
	return nil
}

func Run(args []string, out, stderr io.Writer) int {
	f := flag.NewFlagSet("toolbench", flag.ContinueOnError)
	f.SetOutput(stderr)
	addr := f.String("addr", "127.0.0.1:0", "loopback address")
	browser := f.Bool("open", false, "open default browser")
	app := f.Bool("app", false, "launch standalone browser window")
	no := f.Bool("no-open", false, "disable launch")
	autoClean := f.Bool("autoclean", false, "enable background automatic memory cleanup")
	memThreshold := f.Float64("mem-threshold", 0, "auto-clean RAM threshold percent (50-95)")
	memInterval := f.Int("mem-interval", 0, "auto-clean periodic interval in minutes (1-1440)")
	cleanNow := f.Bool("clean-now", false, "run one memory cleanup pass and exit")
	dryRun := f.Bool("dry-run", false, "preview --clean-now without changing memory or removing files")
	path := f.String("pin-window", "", "controlled pin image")
	opacity := f.Int("pin-opacity", 100, "pin opacity (20–100)")
	title := f.String("pin-title", "Toolbench", "pin window title")
	doctor := f.Bool("doctor", false, "show environment and memory diagnostics")
	list := f.Bool("list-tools", false, "list workspaces and tool IDs")
	version := f.Bool("version", false, "show version")
	if e := f.Parse(args); e == flag.ErrHelp {
		return 0
	} else if e != nil || f.NArg() != 0 {
		return 2
	}
	if *doctor {
		diagnostics(out)
		return 0
	}
	if *list {
		spaces, e := server.Workspaces()
		if e != nil {
			fmt.Fprintln(stderr, e)
			return 1
		}
		for _, s := range spaces {
			fmt.Fprintf(out, "%s (%s)\n", s.Label, s.ID)
			for _, t := range s.Tools {
				fmt.Fprintln(out, "  "+t.ID)
			}
		}
		return 0
	}
	pinMode := false
	f.Visit(func(option *flag.Flag) {
		if option.Name == "pin-window" {
			pinMode = true
		}
	})
	if pinMode {
		if err := pin.Window(*path, *opacity, *title); err != nil {
			fmt.Fprintln(stderr, err)
			return 1
		}
		return 0
	}
	if *version {
		fmt.Fprintln(out, "toolbench 0.1.0")
		return 0
	}
	if *memThreshold != 0 && (*memThreshold < 50 || *memThreshold > 95) {
		fmt.Fprintln(stderr, "invalid --mem-threshold: must be between 50 and 95")
		return 2
	}
	if *memInterval != 0 && (*memInterval < 1 || *memInterval > 1440) {
		fmt.Fprintln(stderr, "invalid --mem-interval: must be between 1 and 1440")
		return 2
	}

	mgr := memory.NewManager(memory.WithPolicy(func(p *memory.Policy) {
		if *autoClean {
			p.Enabled = true
		}
		if *memThreshold != 0 {
			p.ThresholdPercent = *memThreshold
		}
		if *memInterval != 0 {
			p.IntervalMinutes = *memInterval
			if *memThreshold != 0 {
				p.Mode = "both"
			} else if *autoClean {
				p.Mode = "interval"
			}
		}
	}))

	if *cleanNow {
		res := mgr.Clean(context.Background(), "cli", memory.CleanRequest{DryRun: *dryRun})
		enc := json.NewEncoder(out)
		enc.SetIndent("", "  ")
		_ = enc.Encode(res)
		return 0
	}

	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	e := server.ServeWithMemory(ctx, *addr, mgr, func(url string) {
		fmt.Fprintln(out, url)
		if !*no && (*app || *browser) {
			if err := launch(url, *app); err != nil {
				fmt.Fprintln(stderr, err)
			}
		}
	})
	if e != nil {
		fmt.Fprintln(stderr, e)
		return 1
	}
	return 0
}

func diagnostics(out io.Writer) {
	fmt.Fprintf(out, "OS %s · Arch %s · Go %s\n", runtime.GOOS, runtime.GOARCH, runtime.Version())
	path := memory.DefaultConfigPath()
	status := "unavailable"
	if path != "" {
		path = filepath.Dir(path)
		if info, e := os.Stat(path); e == nil && info.IsDir() {
			status = "present"
		} else if os.IsNotExist(e) {
			status = "not created"
		}
	}
	fmt.Fprintln(out, "Config directory", path, status)
	for _, name := range []string{"yt-dlp", "ffmpeg", "reproof", "python3"} {
		path, e := exec.LookPath(name)
		if e != nil {
			path = "unavailable"
		}
		fmt.Fprintln(out, name, path)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	tk := "unavailable"
	if exec.CommandContext(ctx, "python3", "-I", "-c", "import tkinter").Run() == nil {
		tk = "available"
	}
	fmt.Fprintln(out, "tkinter", tk)
	fmt.Fprintln(out, "Memory telemetry")
	json.NewEncoder(out).Encode(memory.NewManager(memory.WithConfigPath("")).Status().Snapshot)
}
