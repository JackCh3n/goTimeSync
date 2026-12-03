package main

import (
	"net"
	"testing"
)

func TestTuneTCPListener(t *testing.T) {
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer listener.Close()
	if err := tuneTCPListener(listener, 64*1024); err != nil {
		t.Fatalf("TCP socket 调优失败: %v", err)
	}
}

func TestTuneUDPConn(t *testing.T) {
	addr, err := net.ResolveUDPAddr("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	conn, err := net.ListenUDP("udp", addr)
	if err != nil {
		t.Fatal(err)
	}
	defer conn.Close()
	if err := tuneUDPConn(conn, 64*1024); err != nil {
		t.Fatalf("UDP socket 调优失败: %v", err)
	}
}
