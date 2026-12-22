//go:build !darwin || !cgo

package main

import "os"

func createExclusive(r *os.Root, tmp, raw string) error { return r.Link(tmp, raw) }
