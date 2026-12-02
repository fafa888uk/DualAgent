package main

import (
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/x509"
	"crypto/x509/pkix"
	"encoding/json"
	"encoding/pem"
	"errors"
	"fmt"
	"math/big"
	"net"
	"os"
	"path/filepath"
	"time"
)

// init-local creates a ready-to-run local Bridge setup in a directory:
// a self-signed TLS certificate (loopback SANs only), a private state
// directory and a bridge.json bound to 127.0.0.1 on a free port.
// The certificate is NOT installed into any OS trust store; the user must
// confirm trust on the pairing device through the system UI. LAN binding is
// never enabled implicitly by this command.
func initLocal(args []string) error {
	dir := ""
	lanIP := ""
	for i := 0; i < len(args); i++ {
		if args[i] == "-dir" && i+1 < len(args) {
			dir = args[i+1]
			i++
		}
		if args[i] == "-lan-ip" && i+1 < len(args) {
			lanIP = args[i+1]
			i++
		}
	}
	if dir == "" {
		return errors.New("usage: dualagent-bridge init-local -dir <directory>")
	}
	abs, err := filepath.Abs(dir)
	if err != nil {
		return err
	}
	state := filepath.Join(abs, "state")
	for _, d := range []string{abs, state} {
		if err := os.MkdirAll(d, 0700); err != nil {
			return err
		}
	}
	configPath := filepath.Join(abs, "bridge.json")
	if _, err := os.Stat(configPath); err == nil {
		return errors.New("bridge.json already exists in that directory; refusing to overwrite")
	}
	bindHost := "127.0.0.1"
	if lanIP != "" {
		ip := net.ParseIP(lanIP)
		if ip == nil || (!ip.IsPrivate() && !ip.IsLoopback()) {
			return errors.New("-lan-ip must be a private or loopback IP address")
		}
		bindHost = lanIP
	}
	port, err := freeLoopbackPort()
	if err != nil {
		return err
	}
	certPath := filepath.Join(abs, "cert.pem")
	keyPath := filepath.Join(abs, "key.pem")
	extraIPs := []net.IP{}
	if lanIP != "" {
		extraIPs = append(extraIPs, net.ParseIP(lanIP))
	}
	if err := writeSelfSigned(certPath, keyPath, extraIPs); err != nil {
		return err
	}
	cfg := map[string]any{
		"bind":          fmt.Sprintf("%s:%d", bindHost, port),
		"certificate":   certPath,
		"privateKey":    keyPath,
		"state":         state,
		"codex":         "codex",
		"muse":          "muse",
		"maxMinutes":    30,
		"parallelLimit": 4,
		"accounts": []map[string]any{
			{"id": "main", "name": "Codex 主账号"},
			{"id": "muse-main", "name": "Muse 开发账号", "engine": "muse"},
		},
		"projects": []map[string]any{},
	}
	raw, err := json.MarshalIndent(cfg, "", "  ")
	if err != nil {
		return err
	}
	if err := os.WriteFile(configPath, raw, 0600); err != nil {
		return err
	}
	// Validate the generated configuration through the normal loader.
	if _, err := loadConfig(configPath); err != nil {
		return fmt.Errorf("generated configuration did not validate: %w", err)
	}
	fmt.Printf("{\"config\":%q,\"bind\":\"%s:%d\",\"state\":%q}\n", configPath, bindHost, port, state)
	return nil
}

func freeLoopbackPort() (int, error) {
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		return 0, err
	}
	defer listener.Close()
	return listener.Addr().(*net.TCPAddr).Port, nil
}

func writeSelfSigned(certPath, keyPath string, extraIPs []net.IP) error {
	key, err := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	if err != nil {
		return err
	}
	serial, err := rand.Int(rand.Reader, new(big.Int).Lsh(big.NewInt(1), 128))
	if err != nil {
		return err
	}
	template := x509.Certificate{
		SerialNumber: serial,
		Subject:      pkix.Name{CommonName: "DualAgent Bridge (local)"},
		NotBefore:    time.Now().Add(-time.Hour),
		NotAfter:     time.Now().Add(365 * 24 * time.Hour),
		KeyUsage:     x509.KeyUsageDigitalSignature | x509.KeyUsageKeyEncipherment,
		ExtKeyUsage:  []x509.ExtKeyUsage{x509.ExtKeyUsageServerAuth},
		DNSNames:     []string{"localhost"},
		IPAddresses:  append([]net.IP{net.ParseIP("127.0.0.1"), net.ParseIP("::1")}, extraIPs...),
	}
	der, err := x509.CreateCertificate(rand.Reader, &template, &template, &key.PublicKey, key)
	if err != nil {
		return err
	}
	certPEM := pem.EncodeToMemory(&pem.Block{Type: "CERTIFICATE", Bytes: der})
	if err := os.WriteFile(certPath, certPEM, 0600); err != nil {
		return err
	}
	keyDER, err := x509.MarshalECPrivateKey(key)
	if err != nil {
		return err
	}
	keyPEM := pem.EncodeToMemory(&pem.Block{Type: "EC PRIVATE KEY", Bytes: keyDER})
	return os.WriteFile(keyPath, keyPEM, 0600)
}
