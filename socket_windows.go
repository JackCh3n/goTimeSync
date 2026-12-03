//go:build windows

package main

import "syscall"

func setsockoptInt(fd uintptr, level, option, value int) error {
	return syscall.SetsockoptInt(syscall.Handle(fd), level, option, value)
}
