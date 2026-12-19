//go:build !windows

package tools

import "io/fs"

func reparse(fs.FileInfo) bool { return false }
