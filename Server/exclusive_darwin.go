//go:build darwin && cgo

package main

/*
#include <stdio.h>
#include <stdlib.h>
#include <errno.h>
static int mvx(int fd, const char* a, const char* b) {
 return renameatx_np(fd,a,fd,b,RENAME_EXCL) ? errno : 0;
}
*/
import "C"
import (
	"os"
	"path"
	"syscall"
	"unsafe"
)

func createExclusive(r *os.Root, tmp, raw string) error {
	dir, e := r.Open(path.Dir(raw))
	if e != nil {
		return e
	}
	defer dir.Close()
	x, y := C.CString(path.Base(tmp)), C.CString(path.Base(raw))
	defer C.free(unsafe.Pointer(x))
	defer C.free(unsafe.Pointer(y))
	if n := C.mvx(C.int(dir.Fd()), x, y); n != 0 {
		return syscall.Errno(n)
	}
	return nil
}
