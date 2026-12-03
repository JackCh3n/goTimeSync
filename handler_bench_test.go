package main

import (
	"net/http"
	"net/http/httptest"
	"testing"
	"time"
)

type discardResponseWriter struct {
	header http.Header
}

var benchmarkNTPResponse []byte

func newDiscardResponseWriter() *discardResponseWriter {
	return &discardResponseWriter{header: make(http.Header)}
}

func (w *discardResponseWriter) Header() http.Header { return w.header }
func (w *discardResponseWriter) Write(p []byte) (int, error) {
	return len(p), nil
}
func (w *discardResponseWriter) WriteHeader(int) {}

func BenchmarkTimeHandler(b *testing.B) {
	srv := newTimeHTTPServer(effectiveConfig{}, ":0", false)
	req := httptest.NewRequest(http.MethodGet, "/time", nil)
	w := newDiscardResponseWriter()
	b.ReportAllocs()
	b.ResetTimer()
	for i := 0; i < b.N; i++ {
		srv.Handler.ServeHTTP(w, req)
	}
}

func BenchmarkBuildNTPResponse(b *testing.B) {
	benchmarkBuildNTPResponse(b, false)
}

func BenchmarkBuildNTPResponseInto(b *testing.B) {
	benchmarkBuildNTPResponse(b, true)
}

func benchmarkBuildNTPResponse(b *testing.B, into bool) {
	req := make([]byte, 48)
	req[0] = 0x1B
	req[2] = 6
	recv := time.Now()
	xmit := recv.Add(time.Microsecond)
	resp := make([]byte, 48)
	b.ReportAllocs()
	b.ResetTimer()
	for i := 0; i < b.N; i++ {
		if into {
			benchmarkNTPResponse = buildNTPResponseInto(resp, req, recv, xmit)
		} else {
			benchmarkNTPResponse = buildNTPResponse(req, recv, xmit)
		}
	}
}
