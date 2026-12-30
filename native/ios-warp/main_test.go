package main

import (
	"context"
	"net"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"
)

func TestRejectsMissingAuthenticationAndBadConnect(t *testing.T) {
	called := false
	dial := func(context.Context, string, string) (net.Conn, error) { called = true; panic("unexpected dial") }
	tunnel := &tunnel{tr: &http.Transport{}, conns: make(map[net.Conn]struct{})}
	h := newHandler(tunnel, dial, "Basic test")
	req := httptest.NewRequest("GET", "http://example.com/", nil)
	w := httptest.NewRecorder()
	h.ServeHTTP(w, req)
	if w.Code != 407 || called {
		t.Fatalf("auth rejection=%d dial=%v", w.Code, called)
	}
	req = httptest.NewRequest("CONNECT", "example.com:23", nil)
	req.Header.Set("Proxy-Authorization", "Basic test")
	w = httptest.NewRecorder()
	h.ServeHTTP(w, req)
	if w.Code != 400 || called {
		t.Fatalf("destination validation=%d dial=%v", w.Code, called)
	}
}
func TestRejectsNonPrivateCredentialFile(t *testing.T) {
	path := filepath.Join(t.TempDir(), "config.json")
	if err := os.WriteFile(path, []byte(`{"id":"test","private_key":"test","access_token":"test","endpoint_pub_key":"test"}`), 0644); err != nil {
		t.Fatal(err)
	}
	if _, err := readConfig(path); err == nil {
		t.Fatal("accepted world-readable credentials")
	}
	if err := os.Chmod(path, 0600); err != nil {
		t.Fatal(err)
	}
	if _, err := readConfig(path); err != nil {
		t.Fatal(err)
	}
}
func TestProxyAuthenticationStripped(t *testing.T) {
	seen := make(chan string, 1)
	s := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		seen <- r.Header.Get("Proxy-Authorization")
		w.WriteHeader(204)
	}))
	defer s.Close()
	dial := func(ctx context.Context, network, addr string) (net.Conn, error) {
		return (&net.Dialer{}).DialContext(ctx, network, s.Listener.Addr().String())
	}
	tunnel := &tunnel{tr: &http.Transport{Proxy: nil, DialContext: dial}, conns: make(map[net.Conn]struct{})}
	defer tunnel.tr.CloseIdleConnections()
	h := newHandler(tunnel, dial, "Basic test")
	req := httptest.NewRequest("GET", "http://example.com/", nil)
	req.Header.Set("Proxy-Authorization", "Basic test")
	w := httptest.NewRecorder()
	h.ServeHTTP(w, req)
	if w.Code != 204 {
		t.Fatalf("forward failed: %d", w.Code)
	}
	if v := <-seen; v != "" {
		t.Fatal("proxy authentication leaked")
	}
}
