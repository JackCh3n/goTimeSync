//go:build linux || darwin

package main

import "syscall"

func setsockoptInt(fd uintptr, level, option, value int) error {
	return syscall.SetsockoptInt(int(fd), level, option, value)
}
