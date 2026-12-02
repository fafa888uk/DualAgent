package main

import (
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/netip"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"time"
)

var version = "0.2.0-dev"

var identifier = regexp.MustCompile("^[a-zA-Z0-9_-]{1,64}$")

type named struct {
	ID        string `json:"id"`
	Name      string `json:"name"`
	Path      string `json:"path,omitempty"`
	Engine    string `json:"engine,omitempty"`
	Worktrees bool   `json:"worktrees,omitempty"`
}

type configuration struct {
	Bind          string  `json:"bind"`
	Cert          string  `json:"certificate"`
	Key           string  `json:"privateKey"`
	State         string  `json:"state"`
	Codex         string  `json:"codex"`
	Muse          string  `json:"muse"`
	MaxMinutes    int     `json:"maxMinutes"`
	ParallelLimit int     `json:"parallelLimit"`
	Accounts      []named `json:"accounts"`
	Projects      []named `json:"projects"`
}

func loadConfig(path string) (configuration, error) {
	f, err := os.Open(path)
	if err != nil {
		return configuration{}, err
	}
	defer f.Close()
	var c configuration
	reader := json.NewDecoder(io.LimitReader(f, 256<<10))
	reader.DisallowUnknownFields()
	if err := reader.Decode(&c); err != nil {
		return c, errors.New("invalid configuration")
	}
	if err := reader.Decode(new(any)); err != io.EOF {
		return c, errors.New("unexpected configuration data")
	}
	if c.Bind == "" {
		c.Bind = "127.0.0.1:7443"
	}
	bind, err := netip.ParseAddrPort(c.Bind)
	tailnet := netip.MustParsePrefix("100.64.0.0/10")
	if err != nil || bind.Port() == 0 || (!bind.Addr().IsLoopback() && !bind.Addr().IsPrivate() && !tailnet.Contains(bind.Addr())) {
		return c, errors.New("bind must use a loopback, private or tailnet IP with a port")
	}
	if c.Codex == "" {
		c.Codex = "codex"
	}
	if c.Muse == "" {
		c.Muse = "muse"
	}
	if c.MaxMinutes == 0 {
		c.MaxMinutes = 30
	}
	if c.MaxMinutes < 1 || c.MaxMinutes > 120 {
		return c, errors.New("maxMinutes must be 1–120")
	}
	if c.ParallelLimit == 0 {
		c.ParallelLimit = 4
	}
	if c.ParallelLimit < 1 || c.ParallelLimit > 16 {
		return c, errors.New("parallelLimit must be 1–16")
	}
	if !filepath.IsAbs(c.State) {
		return c, errors.New("state must be an absolute private directory")
	}
	if err := os.MkdirAll(c.State, 0700); err != nil {
		return c, err
	}
	c.State, err = filepath.EvalSymlinks(c.State)
	if err != nil {
		return c, err
	}
	if err := checkPrivate(c.State); err != nil {
		return c, err
	}
	for _, values := range [][]named{c.Accounts, c.Projects} {
		ids := make(map[string]bool)
		for _, entry := range values {
			key := strings.ToLower(entry.ID)
			if !identifier.MatchString(entry.ID) || ids[key] || strings.TrimSpace(entry.Name) == "" || len(entry.Name) > 160 {
				return c, errors.New("invalid or duplicate account/project entry")
			}
			ids[key] = true
		}
	}
	for _, account := range c.Accounts {
		if account.Path != "" || account.Worktrees || (account.Engine != "" && account.Engine != "codex" && account.Engine != "muse") {
			return c, errors.New("account paths are assigned by Bridge")
		}
	}
	for i := range c.Projects {
		project := &c.Projects[i]
		if !filepath.IsAbs(project.Path) {
			return c, errors.New("project paths must be absolute")
		}
		project.Path, err = filepath.EvalSymlinks(project.Path)
		if err != nil {
			return c, fmt.Errorf("invalid project %s: %w", project.ID, err)
		}
		info, err := os.Stat(project.Path)
		if err != nil || !info.IsDir() || inside(project.Path, c.State) || inside(c.State, project.Path) {
			return c, errors.New("project must be a directory separate from Bridge state")
		}
		for _, other := range c.Projects[:i] {
			if inside(other.Path, project.Path) || inside(project.Path, other.Path) {
				return c, errors.New("project directories must not overlap")
			}
		}
	}
	return c, nil
}

func inside(parent, child string) bool {
	rel, err := filepath.Rel(parent, child)
	return err == nil && rel != ".." && !strings.HasPrefix(rel, ".."+string(filepath.Separator))
}

func checkPrivate(dir string) error {
	info, err := os.Stat(dir)
	if err != nil {
		return err
	}
	if !info.IsDir() || (filepath.Separator != '\\' && info.Mode().Perm()&0077 != 0) {
		return errors.New("Bridge state directory must be private (0700 on Unix)")
	}
	return nil
}

func (c configuration) home(id string) (string, error) {
	path := filepath.Join(c.State, "accounts", id)
	if err := os.MkdirAll(path, 0700); err != nil {
		return "", err
	}
	if err := checkPrivate(path); err != nil {
		return "", err
	}
	real, err := filepath.EvalSymlinks(path)
	if err != nil || real != path {
		return "", errors.New("account directory cannot be a symlink")
	}
	return path, nil
}

func lookup(records []named, id string) (named, bool) {
	for _, item := range records {
		if item.ID == id {
			return item, true
		}
	}
	return named{}, false
}

func newSecret() (string, error) {
	var raw [32]byte
	if _, err := rand.Read(raw[:]); err != nil {
		return "", err
	}
	return base64.RawURLEncoding.EncodeToString(raw[:]), nil
}

func digest(value string) string {
	sum := sha256.Sum256([]byte(value))
	return hex.EncodeToString(sum[:])
}

func writePrivate(path string, value any) error {
	tmp, err := os.CreateTemp(filepath.Dir(path), ".write-")
	if err != nil {
		return err
	}
	defer os.Remove(tmp.Name())
	err = json.NewEncoder(tmp).Encode(value)
	if err == nil {
		err = tmp.Sync()
	}
	closeErr := tmp.Close()
	if err == nil {
		err = closeErr
	}
	if err != nil {
		return err
	}
	return os.Rename(tmp.Name(), path)
}

type device struct {
	Label        string    `json:"label"`
	At           time.Time `json:"at"`
	CanAuthorize bool      `json:"canAuthorize,omitempty"`
	// ExpiresAt bounds the device token lifetime. Zero means a legacy record
	// written before expiry existed; those fall back to At + deviceTokenTTL.
	ExpiresAt time.Time `json:"expiresAt,omitempty"`
}

// deviceTokenTTL is the default lifetime of a paired device token (30 days).
// Tokens are revocable at any time via device-revoke.
const deviceTokenTTL = 30 * 24 * time.Hour

func (d device) expired(now time.Time) bool {
	exp := d.ExpiresAt
	if exp.IsZero() {
		if d.At.IsZero() {
			return false // no timestamps recorded; cannot prove expiry
		}
		exp = d.At.Add(deviceTokenTTL)
	}
	return now.After(exp)
}

func (d *device) stampExpiry(now time.Time) {
	if d.ExpiresAt.IsZero() {
		d.ExpiresAt = now.Add(deviceTokenTTL)
	}
}

func readJSON(path string, value any) error {
	f, err := os.Open(path)
	if err != nil {
		return err
	}
	defer f.Close()
	return json.NewDecoder(io.LimitReader(f, 256<<10)).Decode(value)
}
