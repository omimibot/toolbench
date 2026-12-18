package lanshare

import (
	"io/fs"
	"syscall"
)

func reparse(i fs.FileInfo) bool {
	return i.Sys().(*syscall.Win32FileAttributeData).FileAttributes&syscall.FILE_ATTRIBUTE_REPARSE_POINT != 0
}
