// HGhub iOS embedded transport adapter. Uses the pinned MIT usque modules.
// No subprocesses, OS routes, system VPN, or network activity on initialization.
package main

/*
#include <stdint.h>
*/
import "C"

import (
	"context"
	"crypto/rand"
	"crypto/subtle"
	"crypto/x509"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"log"
	"net"
	"net/http"
	"net/http/httputil"
	"net/netip"
	"os"
	"path/filepath"
	"sync"
	"time"
	"unsafe"

	"github.com/Diniboy1123/usque/api"
	"github.com/Diniboy1123/usque/config"
	"github.com/Diniboy1123/usque/internal"
	"golang.zx2c4.com/wireguard/tun"
	"golang.zx2c4.com/wireguard/tun/netstack"
)

type tunnel struct {
	cancel context.CancelFunc
	dev    tun.Device
	server *http.Server
	tr     *http.Transport
	done   chan struct{}
	mu     sync.Mutex
	closed bool
	conns  map[net.Conn]struct{}
}

var lock sync.Mutex
var current *tunnel

func init() {
	// The embedded Go runtime is isolated from the Rust HTTP client.
	// Bound upstream registration requests and suppress upstream diagnostics.
	http.DefaultClient.Timeout = 18 * time.Second
	log.SetOutput(io.Discard)
}

func readConfig(path string) (config.Config, error) {
	var cfg config.Config
	info, err := os.Lstat(path)
	if err != nil {
		return cfg, err
	}
	if !info.Mode().IsRegular() || info.Size() > 65536 || info.Mode().Perm()&0077 != 0 {
		return cfg, errors.New("invalid credentials file")
	}
	b, err := os.ReadFile(path)
	if err != nil {
		return cfg, err
	}
	if err = json.Unmarshal(b, &cfg); err != nil {
		return cfg, err
	}
	if cfg.PrivateKey == "" || cfg.AccessToken == "" || cfg.EndpointPubKey == "" || cfg.ID == "" {
		return cfg, errors.New("incomplete credentials")
	}
	return cfg, nil
}

//export hghub_warp_registered
func hghub_warp_registered(path *C.char) C.int {
	lock.Lock()
	defer lock.Unlock()
	if _, err := readConfig(C.GoString(path)); err != nil {
		return 0
	}
	return 1
}

//export hghub_warp_register
func hghub_warp_register(path *C.char, accept C.int) C.int {
	lock.Lock()
	defer lock.Unlock()
	if accept != 1 {
		return 1
	}
	p := C.GoString(path)
	if _, err := readConfig(p); err == nil {
		return 0
	}
	if _, err := os.Lstat(p); !os.IsNotExist(err) {
		return 2
	}
	// Only run on explicit consent. Never overwrite an existing credential file.
	priv, pub, err := internal.GenerateEcKeyPair()
	if err != nil {
		return 3
	}
	a, err := api.Register("iPhone", internal.DefaultLocale, "", true)
	if err != nil || a == nil || a.ID == "" || a.Token == "" {
		return 4
	}
	b, err := api.EnrollKey(a.ID, a.Token, pub, "HGhub iOS")
	if err != nil || b == nil || len(b.Config.Peers) == 0 {
		return 5
	}
	peer := b.Config.Peers[0]
	v4, _, err := net.SplitHostPort(peer.Endpoint.V4)
	if err != nil || net.ParseIP(v4) == nil {
		return 6
	}
	v6, _, err := net.SplitHostPort(peer.Endpoint.V6)
	if err != nil || net.ParseIP(v6) == nil {
		return 6
	}
	cfg := config.Config{PrivateKey: base64.StdEncoding.EncodeToString(priv), EndpointV4: v4, EndpointV6: v6, EndpointH2V4: config.DefaultEndpointH2V4, EndpointH2V6: config.DefaultEndpointH2V6, EndpointPubKey: peer.PublicKey, ID: a.ID, AccessToken: a.Token, IPv4: b.Config.Interface.Addresses.V4, IPv6: b.Config.Interface.Addresses.V6}
	if cfg.EndpointPubKey == "" || cfg.IPv4 == "" || cfg.IPv6 == "" {
		return 6
	}
	raw, err := json.Marshal(cfg)
	if err != nil {
		return 7
	}
	tmp, err := os.CreateTemp(filepath.Dir(p), ".warp-*")
	if err != nil {
		return 7
	}
	name := tmp.Name()
	defer os.Remove(name)
	_, err = tmp.Write(raw)
	if err != nil {
		tmp.Close()
		return 7
	}
	if err = tmp.Sync(); err != nil {
		tmp.Close()
		return 7
	}
	if err = tmp.Close(); err != nil {
		return 7
	}
	// Atomic no-overwrite publication in the same private directory.
	if err = os.Link(name, p); err != nil {
		return 7
	}
	return 0
}

func (t *tunnel) add(c net.Conn) bool {
	t.mu.Lock()
	defer t.mu.Unlock()
	if t.closed {
		return false
	}
	t.conns[c] = struct{}{}
	return true
}
func (t *tunnel) remove(c net.Conn) { t.mu.Lock(); delete(t.conns, c); t.mu.Unlock() }
func (t *tunnel) close() {
	t.cancel()
	t.mu.Lock()
	t.closed = true
	for c := range t.conns {
		_ = c.Close()
	}
	t.mu.Unlock()
	_ = t.server.Close()
	t.tr.CloseIdleConnections()
	_ = t.dev.Close()
	select {
	case <-t.done:
	case <-time.After(4 * time.Second):
	}
}

func authorized(r *http.Request, expected string) bool {
	return subtle.ConstantTimeCompare([]byte(r.Header.Get("Proxy-Authorization")), []byte(expected)) == 1
}

// Match the pinned usque desktop HTTP proxy: resolve inside the tunnel
// with its explicit resolver and dial the first returned address, rather
// than using netstack.DialContext's independent implicit resolver/order.
func desktopResolvedDial(lookup func(context.Context, string, string) ([]net.IP, error), dial func(context.Context, string, string) (net.Conn, error)) func(context.Context, string, string) (net.Conn, error) {
	return func(ctx context.Context, network, address string) (net.Conn, error) {
		host, port, err := net.SplitHostPort(address)
		if err != nil {
			return nil, errors.New("invalid destination")
		}
		ips, err := lookup(ctx, "ip", host)
		if err != nil || len(ips) == 0 {
			return nil, errors.New("tunnel DNS resolution failed")
		}
		// A selected private/local address must not be sent over a public proxy.
		addr, ok := netip.AddrFromSlice(ips[0])
		if !ok {
			return nil, errors.New("invalid resolved destination")
		}
		addr = addr.Unmap()
		if !addr.IsGlobalUnicast() || addr.IsPrivate() || addr.IsLoopback() || addr.IsLinkLocalUnicast() {
			return nil, errors.New("non-public resolved destination")
		}
		return dial(ctx, network, net.JoinHostPort(ips[0].String(), port))
	}
}

func newHandler(t *tunnel, dial func(context.Context, string, string) (net.Conn, error), expected string) http.Handler {
	forward := &httputil.ReverseProxy{
		Rewrite: func(p *httputil.ProxyRequest) {
			// Never forward proxy authentication or incoming client-identifying headers.
			p.Out.Header.Del("Proxy-Authorization")
			p.Out.Header.Del("Proxy-Connection")
			p.Out.Header.Del("Forwarded")
			p.Out.Header.Del("X-Forwarded-For")
		},
		Transport: t.tr,
		ErrorHandler: func(w http.ResponseWriter, _ *http.Request, _ error) {
			http.Error(w, "Tunnel request failed", http.StatusBadGateway)
		},
	}
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if !authorized(r, expected) {
			w.Header().Set("Proxy-Authenticate", `Basic realm="HGhub"`)
			http.Error(w, "Proxy authentication required", 407)
			return
		}
		if r.Method != http.MethodConnect {
			if r.URL.Scheme != "http" || r.URL.Host == "" || r.URL.User != nil {
				http.Error(w, "Invalid proxy request", 400)
				return
			}
			forward.ServeHTTP(w, r)
			return
		}
		host, port, err := net.SplitHostPort(r.Host)
		if err != nil || host == "" || port != "443" {
			http.Error(w, "Invalid HTTPS destination", 400)
			return
		}
		ctx, cancel := context.WithTimeout(r.Context(), 15*time.Second)
		defer cancel()
		dst, err := dial(ctx, "tcp", r.Host)
		if err != nil {
			http.Error(w, "Tunnel unavailable", 502)
			return
		}
		defer dst.Close()
		if !t.add(dst) {
			return
		}
		defer t.remove(dst)
		hj, ok := w.(http.Hijacker)
		if !ok {
			http.Error(w, "Unavailable", 500)
			return
		}
		c, rw, err := hj.Hijack()
		if err != nil {
			return
		}
		defer c.Close()
		if !t.add(c) {
			return
		}
		defer t.remove(c)
		if _, err = rw.WriteString("HTTP/1.1 200 Connection Established\r\n\r\n"); err != nil {
			return
		}
		if err = rw.Flush(); err != nil {
			return
		}
		done := make(chan struct{})
		go func() { _, _ = io.Copy(dst, rw.Reader); _ = dst.Close(); _ = c.Close(); close(done) }()
		_, _ = io.Copy(c, dst)
		_ = c.Close()
		_ = dst.Close()
		<-done
	})
}

//export hghub_warp_start
func hghub_warp_start(path *C.char, h2 C.int, port *C.uint16_t, token *C.char, tokenLen C.int) C.int {
	lock.Lock()
	defer lock.Unlock()
	if port == nil || token == nil || tokenLen < 65 {
		return 1
	}
	if current != nil {
		return 2
	}
	cfg, err := readConfig(C.GoString(path))
	if err != nil {
		return 3
	}
	config.AppConfig = cfg // only this isolated library accesses upstream global config
	key, err := cfg.GetEcPrivateKey()
	if err != nil {
		return 4
	}
	peer, err := cfg.GetEcEndpointPublicKey()
	if err != nil {
		return 4
	}
	cert, err := internal.GenerateCert(key, &key.PublicKey)
	if err != nil {
		return 4
	}
	tls, err := api.PrepareTlsConfig(key, peer, cert, internal.ConnectSNI, false)
	if err != nil {
		return 4
	}
	prior := tls.VerifyPeerCertificate
	tls.VerifyPeerCertificate = func(raw [][]byte, chains [][]*x509.Certificate) error {
		if len(raw) == 0 || prior == nil {
			return errors.New("Missing pinned peer certificate")
		}
		return prior(raw, chains)
	}
	useH2 := h2 == 1
	endpoint, err := config.SelectEndpointFromConfig(useH2, false, 443)
	if err != nil {
		return 5
	}
	v4, err := netip.ParseAddr(cfg.IPv4)
	if err != nil {
		return 5
	}
	v6, err := netip.ParseAddr(cfg.IPv6)
	if err != nil {
		return 5
	}
	dns := []netip.Addr{netip.MustParseAddr("9.9.9.9"), netip.MustParseAddr("149.112.112.112"), netip.MustParseAddr("2620:fe::fe"), netip.MustParseAddr("2620:fe::9")}
	dev, network, err := netstack.CreateNetTUN([]netip.Addr{v4, v6}, dns, 1280)
	if err != nil {
		return 6
	}
	listener, err := net.Listen("tcp4", "127.0.0.1:0")
	if err != nil {
		dev.Close()
		return 7
	}
	buf := make([]byte, 32)
	if _, err = rand.Read(buf); err != nil {
		listener.Close()
		dev.Close()
		return 7
	}
	secret := hex.EncodeToString(buf)
	expected := "Basic " + base64.StdEncoding.EncodeToString([]byte("hghub:"+secret))
	ctx, cancel := context.WithCancel(context.Background())
	t := &tunnel{cancel: cancel, dev: dev, done: make(chan struct{}), conns: make(map[net.Conn]struct{})}
	resolver := internal.GetProxyResolver(false, false, network, dns, 2*time.Second)
	dial := desktopResolvedDial(resolver.LookupIP, network.DialContext)
	t.tr = &http.Transport{Proxy: nil, DialContext: dial, ResponseHeaderTimeout: 20 * time.Second, IdleConnTimeout: 45 * time.Second, MaxIdleConns: 12}
	t.server = &http.Server{Handler: newHandler(t, dial, expected), ReadHeaderTimeout: 5 * time.Second, MaxHeaderBytes: 32768, BaseContext: func(net.Listener) context.Context { return ctx }}
	current = t
	go func() {
		defer close(t.done)
		api.MaintainTunnel(ctx, api.MaintainTunnelConfig{TLSConfig: tls, KeepalivePeriod: 30 * time.Second, Endpoint: endpoint, Device: api.NewNetstackAdapter(dev), MTU: 1280, ReconnectDelay: time.Second, AlwaysReconnect: true, UseHTTP2: useH2})
	}()
	go func() { _ = t.server.Serve(listener) }()
	*port = C.uint16_t(listener.Addr().(*net.TCPAddr).Port)
	out := unsafe.Slice((*byte)(unsafe.Pointer(token)), int(tokenLen))
	copy(out, secret)
	out[64] = 0
	return 0
}

//export hghub_warp_running
func hghub_warp_running() C.int {
	lock.Lock()
	defer lock.Unlock()
	if current == nil {
		return 0
	}
	select {
	case <-current.done:
		return 0
	default:
		return 1
	}
}

//export hghub_warp_stop
func hghub_warp_stop() {
	lock.Lock()
	defer lock.Unlock()
	if current != nil {
		current.close()
		current = nil
	}
}

func main() {}
