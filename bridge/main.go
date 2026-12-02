package main

import (
	"context"
	"crypto/sha256"
	"crypto/tls"
	"crypto/x509"
	"encoding/hex"
	"encoding/json"
	"encoding/pem"
	"errors"
	"flag"
	"fmt"
	"io"
	"log"
	"net"
	"net/http"
	"net/url"
	"os"
	"os/signal"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"sync"
	"syscall"
	"time"

	"github.com/skip2/go-qrcode"
)

type bridge struct {
	cfg            configuration
	lifetime       context.Context
	mu             sync.Mutex
	jobs           map[string]*job
	activeAccounts map[string]bool
	activeProjects map[string]bool
	logins         map[string]*loginAttempt
	registered     map[string]named
	auditMu        sync.Mutex
	pairMu         sync.Mutex
	queue          *taskQueue
}

func main() {
	if err := command(os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}

func command(args []string) error {
	if len(args) >= 1 && args[0] == "init-local" {
		return initLocal(args[1:])
	}
	if len(args) == 1 && args[0] == "version" {
		fmt.Println(version)
		return nil
	}
	if len(args) == 0 {
		return errors.New("usage: dualagent-bridge serve|login|logout|device-add|device-list|device-revoke -config bridge.json")
	}
	flags := flag.NewFlagSet(args[0], flag.ContinueOnError)
	path := flags.String("config", "bridge.json", "local configuration file")
	accountID := flags.String("account", "", "Codex account ID")
	browser := flags.Bool("browser", false, "use the local browser callback rather than device authorization")
	label := flags.String("label", "", "device label")
	origin := flags.String("origin", "", "HTTPS origin used by the paired device")
	qr := flags.String("qr", "", "create a private QR PNG at this path")
	canAuthorize := flags.Bool("allow-account-login", false, "allow this device to initiate official Codex device login")
	deviceID := flags.String("device", "", "device ID to revoke")
	if err := flags.Parse(args[1:]); err != nil {
		return err
	}
	if flags.NArg() != 0 {
		return errors.New("unexpected positional arguments")
	}
	c, err := loadConfig(*path)
	if err != nil {
		return err
	}
	for _, name := range []string{"jobs", "devices", "pairings", "account-records", "worktrees", "queue"} {
		dir := filepath.Join(c.State, name)
		if err := os.MkdirAll(dir, 0700); err != nil {
			return err
		}
		if err := checkPrivate(dir); err != nil {
			return err
		}
	}
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	s := &bridge{cfg: c, lifetime: ctx}
	switch args[0] {
	case "serve":
		return s.serve()
	case "login", "logout":
		if err := s.loadRegisteredAccounts(); err != nil {
			return err
		}
		account, ok := s.findAccount(*accountID)
		if !ok {
			return errors.New("unknown account ID")
		}
		home, err := c.home(*accountID)
		if err != nil {
			return err
		}
		params := []string{"-c", "cli_auth_credentials_store=\"keyring\"", "-c", "forced_login_method=\"chatgpt\"", args[0]}
		if args[0] == "login" && !*browser {
			params = append(params, "--device-auth")
		}
		cmd := codexCommand(ctx, c.Codex, home, home, params...)
		if account.Engine == "muse" {
			params = []string{"--workspace", home}
			if args[0] == "logout" {
				params = []string{"logout"}
			}
			cmd = museCommand(ctx, c.Muse, home, home, params...)
		}
		cmd.Stdin, cmd.Stdout, cmd.Stderr = os.Stdin, os.Stdout, os.Stderr
		if err := cmd.Run(); err != nil {
			s.audit("account-"+args[0]+"-failed", *accountID)
			return err
		}
		s.audit("account-"+args[0], *accountID)
		return nil
	case "device-add":
		if strings.TrimSpace(*label) == "" || len(*label) > 120 {
			return errors.New("provide a device label of 1–120 bytes")
		}
		u, err := url.Parse(*origin)
		if err != nil || u.Scheme != "https" || u.Hostname() == "" || u.User != nil ||
			(u.Path != "" && u.Path != "/") || u.RawQuery != "" || u.Fragment != "" {
			return errors.New("provide an HTTPS origin without a path, credentials or query")
		}
		token, err := newSecret()
		if err != nil {
			return err
		}
		id := digest(token)
		fingerprint, err := certificateFingerprint(s.cfg.Cert)
		if err != nil {
			return fmt.Errorf("read Bridge certificate for pairing: %w", err)
		}
		pair := url.URL{Scheme: "dualagent", Host: "bridge", RawQuery: url.Values{"url": {u.String()}, "fp": {fingerprint}}.Encode(), Fragment: token}
		pairPath := s.pairingPath(id)
		if err := writePrivate(pairPath, device{Label: *label, At: time.Now().UTC(), CanAuthorize: *canAuthorize, ExpiresAt: time.Now().UTC().Add(deviceTokenTTL)}); err != nil {
			return err
		}
		if *qr != "" {
			if err := saveQR(*qr, pair.String()); err != nil {
				_ = os.Remove(pairPath)
				return err
			}
		}
		s.audit("pairing-created", id)
		fmt.Println(pair.String())
		return nil
	case "device-list":
		entries, err := os.ReadDir(filepath.Join(c.State, "devices"))
		if err != nil {
			return err
		}
		for _, entry := range entries {
			id := strings.TrimSuffix(entry.Name(), ".json")
			var item device
			if validDeviceID(id) && readJSON(s.devicePath(id), &item) == nil {
				fmt.Printf("%s  %q  %s\n", id, item.Label, item.At.Format(time.RFC3339))
			}
		}
		return nil
	case "device-revoke":
		if !validDeviceID(*deviceID) {
			return errors.New("invalid device ID")
		}
		if err := os.Remove(s.devicePath(*deviceID)); err != nil {
			return err
		}
		s.audit("device-revoke", *deviceID)
		return nil
	default:
		return errors.New("unknown command")
	}
}

func validDeviceID(id string) bool {
	return len(id) == 64 && strings.Trim(id, "0123456789abcdef") == ""
}

// certificateFingerprint returns the SHA-256 fingerprint of the leaf
// certificate's DER encoding. Pairing strings carry this value out of band so
// a client can pin exactly the Bridge certificate it was paired with.
func certificateFingerprint(path string) (string, error) {
	raw, err := os.ReadFile(path)
	if err != nil {
		return "", err
	}
	block, _ := pem.Decode(raw)
	if block == nil || block.Type != "CERTIFICATE" {
		return "", errors.New("certificate file does not contain a PEM certificate")
	}
	cert, err := x509.ParseCertificate(block.Bytes)
	if err != nil {
		return "", err
	}
	sum := sha256.Sum256(cert.Raw)
	return hex.EncodeToString(sum[:]), nil
}

func (s *bridge) devicePath(id string) string {
	return filepath.Join(s.cfg.State, "devices", id+".json")
}

func (s *bridge) pairingPath(id string) string {
	return filepath.Join(s.cfg.State, "pairings", id+".json")
}

func saveQR(path, uri string) error {
	png, err := qrcode.Encode(uri, qrcode.Medium, 480)
	if err != nil {
		return err
	}
	f, err := os.OpenFile(path, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
	if err != nil {
		return err
	}
	_, err = f.Write(png)
	closeErr := f.Close()
	if err == nil {
		err = closeErr
	}
	if err != nil {
		_ = os.Remove(path)
	}
	return err
}

func (s *bridge) audit(action, id string) {
	s.auditMu.Lock()
	defer s.auditMu.Unlock()
	f, err := os.OpenFile(filepath.Join(s.cfg.State, "audit.ndjson"), os.O_CREATE|os.O_WRONLY|os.O_APPEND, 0600)
	if err == nil {
		defer f.Close()
		_ = json.NewEncoder(f).Encode(map[string]string{"action": action, "id": id, "time": time.Now().UTC().Format(time.RFC3339Nano)})
	}
}

func (s *bridge) serve() error {
	if s.cfg.Cert == "" || s.cfg.Key == "" {
		return errors.New("a TLS certificate and private key are required")
	}
	s.jobs = make(map[string]*job)
	s.activeAccounts = make(map[string]bool)
	s.activeProjects = make(map[string]bool)
	s.logins = make(map[string]*loginAttempt)
	if err := s.loadRegisteredAccounts(); err != nil {
		return err
	}
	entries, err := os.ReadDir(filepath.Join(s.cfg.State, "jobs"))
	if err != nil {
		return err
	}
	for _, entry := range entries {
		id := strings.TrimSuffix(entry.Name(), ".json")
		if entry.IsDir() || !strings.HasSuffix(entry.Name(), ".json") || !identifier.MatchString(id) {
			continue
		}
		var meta record
		if err := readJSON(filepath.Join(s.cfg.State, "jobs", entry.Name()), &meta); err != nil || meta.ID != id {
			return errors.New("could not load saved Bridge task metadata")
		}
		if meta.State == "running" {
			meta.State = "interrupted"
			if err := s.persist(meta); err != nil {
				return err
			}
		}
		s.jobs[id] = &job{record: meta}
	}
	if err := s.openQueue(); err != nil {
		return err
	}
	mux := http.NewServeMux()
	mux.HandleFunc("GET /v1/info", s.info)
	mux.HandleFunc("GET /v1/accounts/{id}", s.account)
	mux.HandleFunc("POST /v1/accounts", s.addAccount)
	mux.HandleFunc("POST /v1/accounts/{id}/login", s.startCodexLogin)
	mux.HandleFunc("GET /v1/accounts/{id}/login", s.getCodexLogin)
	mux.HandleFunc("GET /v1/jobs", s.listJobs)
	mux.HandleFunc("POST /v1/jobs", s.startJob)
	mux.HandleFunc("GET /v1/jobs/{id}", s.getJob)
	mux.HandleFunc("POST /v1/jobs/{id}/cancel", s.cancelJob)
	s.registerProtocolRoutes(mux)
	secured := http.NewServeMux()
	secured.HandleFunc("POST /v1/pair", s.exchangePairing)
	secured.Handle("/", s.authenticate(mux))
	server := &http.Server{
		Addr: s.cfg.Bind, Handler: secured, ReadHeaderTimeout: 5 * time.Second,
		ReadTimeout: 10 * time.Second, WriteTimeout: 30 * time.Second, IdleTimeout: time.Minute,
		MaxHeaderBytes: 8 << 10, TLSConfig: &tls.Config{MinVersion: tls.VersionTLS12},
		ErrorLog: log.New(io.Discard, "", 0),
	}
	go func() {
		<-s.lifetime.Done()
		ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		_ = server.Shutdown(ctx)
	}()
	certificate, err := tls.LoadX509KeyPair(s.cfg.Cert, s.cfg.Key)
	if err != nil {
		return err
	}
	server.TLSConfig.Certificates = []tls.Certificate{certificate}
	listener, err := net.Listen("tcp", s.cfg.Bind)
	if err != nil {
		return err
	}
	go s.runQueue()
	fmt.Println("DualAgent Bridge HTTPS", s.cfg.Bind)
	err = server.ServeTLS(listener, "", "")
	if errors.Is(err, http.ErrServerClosed) {
		return nil
	}
	return err
}

func (s *bridge) authenticate(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		w.Header().Set("X-Content-Type-Options", "nosniff")
		var item device
		id, ok := bearerID(r)
		if !ok || readJSON(s.devicePath(id), &item) != nil || item.expired(time.Now().UTC()) {
			failResponse(w, http.StatusUnauthorized, "device authorization required")
			return
		}
		next.ServeHTTP(w, r)
	})
}

func bearerID(r *http.Request) (string, bool) {
	token, present := strings.CutPrefix(r.Header.Get("Authorization"), "Bearer ")
	if !present || len(token) != 43 || !identifier.MatchString(token) {
		return "", false
	}
	return digest(token), true
}

func (s *bridge) exchangePairing(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	id, ok := bearerID(r)
	var pending device
	s.pairMu.Lock()
	defer s.pairMu.Unlock()
	path := s.pairingPath(id)
	if !ok || readJSON(path, &pending) != nil || time.Since(pending.At) > 5*time.Minute || time.Since(pending.At) < 0 {
		failResponse(w, 401, "pairing code expired, invalid or already used")
		return
	}
	token, err := newSecret()
	if err != nil {
		failResponse(w, 500, "could not authorize device")
		return
	}
	deviceID := digest(token)
	pending.At = time.Now().UTC()
	pending.ExpiresAt = pending.At.Add(deviceTokenTTL)
	if err := writePrivate(s.devicePath(deviceID), pending); err != nil {
		failResponse(w, 500, "could not authorize device")
		return
	}
	if err := os.Remove(path); err != nil {
		_ = os.Remove(s.devicePath(deviceID))
		failResponse(w, 500, "could not finalize device authorization")
		return
	}
	s.audit("device-add", deviceID)
	respond(w, 200, map[string]any{"token": token, "info": s.infoPayload()})
}

func respond(w http.ResponseWriter, status int, value any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(value)
}

func failResponse(w http.ResponseWriter, status int, message string) {
	respond(w, status, map[string]string{"error": message})
}

func (s *bridge) info(w http.ResponseWriter, r *http.Request) {
	respond(w, 200, s.infoPayload())
}

func (s *bridge) infoPayload() map[string]any {
	projects := append([]named{}, s.cfg.Projects...)
	for i := range projects {
		projects[i].Path = ""
	}
	return map[string]any{
		"version": version, "accounts": s.allAccounts(), "projects": projects,
	}
}

func (s *bridge) account(w http.ResponseWriter, req *http.Request) {
	id := req.PathValue("id")
	configured, ok := s.findAccount(id)
	if !ok {
		failResponse(w, 404, "unknown account")
		return
	}
	if configured.Engine == "muse" {
		respond(w, 200, map[string]any{"engine": "muse", "account": nil, "status": "unsupported"})
		return
	}
	s.mu.Lock()
	if s.activeAccounts[id] {
		s.mu.Unlock()
		failResponse(w, 409, "this account is currently in use")
		return
	}
	s.activeAccounts[id] = true
	s.mu.Unlock()
	defer func() {
		s.mu.Lock()
		delete(s.activeAccounts, id)
		s.mu.Unlock()
	}()
	home, err := s.cfg.home(id)
	if err != nil {
		failResponse(w, 500, "invalid account home")
		return
	}
	ctx, stop := context.WithTimeout(req.Context(), 20*time.Second)
	defer stop()
	r, err := launch(ctx, s.cfg.Codex, home, home, nil)
	if err != nil {
		failResponse(w, 502, err.Error())
		return
	}
	defer r.close()
	result, err := readAccount(ctx, r)
	if err != nil {
		failResponse(w, 502, err.Error())
		return
	}
	if result.Account == nil {
		respond(w, 200, map[string]any{"account": nil})
		return
	}
	var limits json.RawMessage
	var models struct {
		Data []struct {
			Model                     string `json:"model"`
			DisplayName               string `json:"displayName"`
			SupportedReasoningEfforts []struct {
				ReasoningEffort string `json:"reasoningEffort"`
			} `json:"supportedReasoningEfforts"`
		} `json:"data"`
	}
	limitsErr := r.call(ctx, "account/rateLimits/read", nil, &limits)
	modelsErr := r.call(ctx, "model/list", map[string]int{"limit": 100}, &models)
	payload := map[string]any{"account": result.Account, "checkedAt": time.Now().UTC()}
	if limitsErr == nil {
		payload["limits"] = limits
	} else {
		payload["limitsError"] = limitsErr.Error()
	}
	if modelsErr == nil {
		payload["models"] = models.Data
	} else {
		payload["modelsError"] = modelsErr.Error()
	}
	respond(w, 200, payload)
}

func deviceVisible(owner, deviceID string) bool {
	return owner == "" || owner == deviceID
}

func (s *bridge) listJobs(w http.ResponseWriter, r *http.Request) {
	deviceID, _ := bearerID(r)
	s.mu.Lock()
	items := make([]record, 0, len(s.jobs))
	for _, j := range s.jobs {
		if snap := j.snapshot(); deviceVisible(snap.Owner, deviceID) {
			items = append(items, snap)
		}
	}
	s.mu.Unlock()
	if s.queue != nil {
		for _, item := range s.queuedRecords() {
			if deviceVisible(item.Owner, deviceID) {
				items = append(items, item)
			}
		}
	}
	sort.Slice(items, func(i, j int) bool { return items[i].Time.After(items[j].Time) })
	if len(items) > 100 {
		items = items[:100]
	}
	respond(w, 200, items)
}

func (s *bridge) startJob(w http.ResponseWriter, r *http.Request) {
	decoder := json.NewDecoder(http.MaxBytesReader(w, r.Body, 64<<10))
	decoder.DisallowUnknownFields()
	var in startRequest
	if decoder.Decode(&in) != nil || decoder.Decode(new(any)) != io.EOF {
		failResponse(w, 400, "invalid task request")
		return
	}
	deviceID, _ := bearerID(r)
	in.Owner = deviceID
	if s.queue != nil {
		item, err := s.enqueue(in)
		if err != nil {
			failResponse(w, 409, err.Error())
			return
		}
		respond(w, 202, item)
		return
	}
	j, err := s.launchJob(in)
	if err != nil {
		failResponse(w, 409, err.Error())
		return
	}
	s.audit("task-request", in.ID)
	respond(w, 202, j.snapshot())
}

func (s *bridge) findJob(id string) *job {
	s.mu.Lock()
	defer s.mu.Unlock()
	return s.jobs[id]
}

func (s *bridge) getJob(w http.ResponseWriter, r *http.Request) {
	j := s.findJob(r.PathValue("id"))
	if j == nil && s.queue != nil {
		if item, ok := s.queuedRecord(r.PathValue("id")); ok {
			deviceID, _ := bearerID(r)
			if !deviceVisible(item.Owner, deviceID) {
				failResponse(w, 404, "unknown task")
				return
			}
			respond(w, 200, map[string]any{"job": item, "events": []event{}, "cursor": 0})
			return
		}
		j = s.findJob(r.PathValue("id"))
	}
	deviceID, _ := bearerID(r)
	if j == nil || !deviceVisible(j.snapshot().Owner, deviceID) {
		failResponse(w, 404, "unknown task")
		return
	}
	after, err := strconv.Atoi(r.URL.Query().Get("after"))
	if err != nil || after < 0 {
		after = 0
	}
	j.mu.Lock()
	events := make([]event, 0, len(j.entries))
	for _, item := range j.entries {
		if item.Sequence > after {
			events = append(events, item)
		}
	}
	meta, cursor := j.record, j.next
	j.mu.Unlock()
	respond(w, 200, map[string]any{"job": meta, "events": events, "cursor": cursor})
}

func (s *bridge) cancelJob(w http.ResponseWriter, r *http.Request) {
	j := s.findJob(r.PathValue("id"))
	if j == nil && s.queue != nil {
		if queued, qok := s.queuedRecord(r.PathValue("id")); qok {
			deviceID, _ := bearerID(r)
			if !deviceVisible(queued.Owner, deviceID) {
				failResponse(w, 404, "unknown task")
				return
			}
		}
		if item, ok, err := s.cancelQueued(r.PathValue("id")); ok {
			if err != nil {
				failResponse(w, 500, "could not save queued task cancellation")
				return
			}
			respond(w, 202, item)
			return
		}
		j = s.findJob(r.PathValue("id"))
	}
	deviceID, _ := bearerID(r)
	if j == nil || !deviceVisible(j.snapshot().Owner, deviceID) {
		failResponse(w, 404, "unknown task")
		return
	}
	j.mu.Lock()
	if j.State == "running" && !j.cancelling {
		j.cancelling = true
		close(j.interrupt)
		s.audit("task-cancel-request", j.ID)
	}
	meta := j.record
	j.mu.Unlock()
	respond(w, 202, meta)
}
