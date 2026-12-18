//go:build !windows

package lanshare

import "io/fs"

func reparse(fs.FileInfo) bool { return false }
