//go:build !windows && !linux && !darwin

package main

import "fmt"

func setsockoptInt(fd uintptr, level, option, value int) error {
	return fmt.Errorf("当前平台不支持 socket 缓冲区调优")
}
