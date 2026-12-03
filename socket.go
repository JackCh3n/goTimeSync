package main

import (
	"fmt"
	"net"
	"syscall"
)

// tuneSocket 同时设置 socket 的接收与发送缓冲区。size <= 0 时保留系统默认值。
func tuneSocket(raw syscall.RawConn, size int) error {
	if size <= 0 {
		return nil
	}
	var socketErr error
	if err := raw.Control(func(fd uintptr) {
		if socketErr = setsockoptInt(fd, syscall.SOL_SOCKET, syscall.SO_RCVBUF, size); socketErr != nil {
			return
		}
		socketErr = setsockoptInt(fd, syscall.SOL_SOCKET, syscall.SO_SNDBUF, size)
	}); err != nil {
		return err
	}
	return socketErr
}

func tuneTCPListener(listener net.Listener, size int) error {
	if size <= 0 {
		return nil
	}
	tcpListener, ok := listener.(*net.TCPListener)
	if !ok {
		return fmt.Errorf("监听器不是 TCP listener")
	}
	raw, err := tcpListener.SyscallConn()
	if err != nil {
		return err
	}
	return tuneSocket(raw, size)
}

func tuneUDPConn(conn *net.UDPConn, size int) error {
	if size <= 0 {
		return nil
	}
	raw, err := conn.SyscallConn()
	if err != nil {
		return err
	}
	return tuneSocket(raw, size)
}
