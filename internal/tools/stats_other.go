//go:build !windows && !linux

package tools

func stats(string) (uint64, []M) { return 0, nil }
