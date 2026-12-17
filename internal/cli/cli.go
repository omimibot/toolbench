package cli

import (
	"context"
	"flag"
	"fmt"
	"io"
	"os"
	"os/exec"
	"os/signal"
	"path/filepath"
	"runtime"
	"syscall"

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
	version := f.Bool("version", false, "show version")
	if e := f.Parse(args); e == flag.ErrHelp {
		return 0
	} else if e != nil || f.NArg() != 0 {
		return 2
	}
	if *version {
		fmt.Fprintln(out, "toolbench 0.1.0")
		return 0
	}
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	e := server.Serve(ctx, *addr, func(url string) {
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
