package main

import (
	"bufio"
	"bytes"
	"context"
	"crypto/sha256"
	"crypto/tls"
	"crypto/x509"
	"encoding/hex"
	"encoding/json"
	"encoding/pem"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

// Use an isolated protocol peer for tests. The production process invokes the
// configured official Codex binary.
func TestMain(m *testing.M) {
	if len(os.Args) > 1 && os.Args[1] == "app-server" {
		os.Exit(protocolPeer())
	}
	if len(os.Args) > 1 && os.Args[1] == "exec" {
		os.Exit(museProtocolPeer())
	}
	os.Exit(m.Run())
}

func museProtocolPeer() int {
	cwd, err := os.Getwd()
	if err != nil || !strings.Contains(cwd, string(filepath.Separator)+"worktrees"+string(filepath.Separator)) ||
		os.Getenv("CODEX_HOME") != "" || os.Getenv("META_API_KEY") != "" ||
		!strings.Contains(os.Getenv("XDG_CONFIG_HOME"), "muse-first") {
		return 1
	}
	out := json.NewEncoder(os.Stdout)
	stream := map[string]string{"kind": "session", "id": "fixture-muse-session"}
	_ = out.Encode(map[string]any{"payload_type": "run.output.delta", "stream": stream,
		"payload": map[string]string{"text": "fixture Muse answer"}})
	_ = out.Encode(map[string]any{"payload_type": "run.terminal.completed", "stream": stream,
		"payload": map[string]string{"terminal": "completed"}})
	return 0
}

func protocolPeer() int {
	if os.Getenv("CODEX_HOME") == "" || os.Getenv("OPENAI_API_KEY") != "" {
		return 1
	}
	scanner := bufio.NewScanner(os.Stdin)
	out := json.NewEncoder(os.Stdout)
	emit := func(method string, params any) {
		_ = out.Encode(map[string]any{"method": method, "params": params})
	}
	for scanner.Scan() {
		var req wire
		if json.Unmarshal(scanner.Bytes(), &req) != nil {
			return 1
		}
		if len(req.ID) == 0 {
			continue
		}
		var result any = map[string]any{}
		switch req.Method {
		case "initialize":
		case "account/read":
			result = map[string]any{"account": map[string]any{
				"type": "chatgpt", "email": filepath.Base(os.Getenv("CODEX_HOME")) + "@example.invalid", "planType": "plus",
			}}
		case "account/login/start":
			if !bytes.Contains(req.Params, []byte("chatgptDeviceCode")) {
				return 1
			}
			result = loginCode{"chatgptDeviceCode", "fixture-login", "https://auth.openai.com/codex/device", "TEST-ONLY"}
		case "account/rateLimits/read":
			result = map[string]any{"rateLimits": map[string]any{"limitId": "codex", "primary": map[string]any{"usedPercent": 1}}}
		case "model/list":
			result = map[string]any{"data": []map[string]string{{"model": "test-peer", "displayName": "Test peer"}}}
		case "thread/start", "thread/resume":
			result = map[string]any{
				"thread":                  map[string]string{"id": "fixture-thread"},
				"activePermissionProfile": map[string]string{"id": workspaceProfile},
			}
		case "turn/start":
			if !bytes.Contains(req.Params, []byte(workspaceProfile)) || !bytes.Contains(req.Params, []byte("never")) {
				return 1
			}
			result = map[string]any{"turn": map[string]string{"id": "fixture-turn"}}
		case "turn/interrupt":
			if !bytes.Contains(req.Params, []byte("fixture-turn")) {
				return 1
			}
		default:
			return 1
		}
		_ = out.Encode(map[string]any{"id": req.ID, "result": result})
		if req.Method == "account/login/start" {
			emit("account/login/completed", map[string]any{"loginId": "fixture-login", "success": true})
		}
		if req.Method == "turn/interrupt" {
			emit("turn/completed", map[string]any{"turn": map[string]string{"status": "interrupted"}})
		}
		if req.Method == "turn/start" {
			emit("item/agentMessage/delta", map[string]string{"delta": "protocol test"})
			emit("turn/diff/updated", map[string]string{"diff": "fixture diff"})
			if !bytes.Contains(req.Params, []byte("wait for cancel")) {
				emit("turn/completed", map[string]any{"turn": map[string]string{"status": "completed"}})
			}
		}
	}
	return 0
}

func testBridge(t *testing.T) *bridge {
	t.Helper()
	state, _ := filepath.EvalSymlinks(t.TempDir())
	project, _ := filepath.EvalSymlinks(t.TempDir())
	if err := os.Chmod(state, 0700); err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"jobs", "devices", "pairings", "worktrees", "account-records", "queue"} {
		if err := os.Mkdir(filepath.Join(state, name), 0700); err != nil {
			t.Fatal(err)
		}
	}
	program, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithCancel(context.Background())
	t.Cleanup(cancel)
	cfg := configuration{State: state, Codex: program, MaxMinutes: 1,
		Accounts: []named{{ID: "first", Name: "First"}, {ID: "second", Name: "Second"}},
		Projects: []named{{ID: "alpha", Name: "Alpha", Path: project}}}
	return &bridge{cfg: cfg, lifetime: ctx, jobs: make(map[string]*job), activeAccounts: make(map[string]bool),
		activeProjects: make(map[string]bool), registered: make(map[string]named)}
}

func TestQueueSealsPromptAndRunsDependenciesAfterReopen(t *testing.T) {
	s := testBridge(t)
	if err := s.openQueue(); err != nil {
		t.Fatal(err)
	}
	first := startRequest{ID: "prerequisite", Account: "first", Project: "alpha", Prompt: "private prompt marker"}
	second := startRequest{
		ID: "dependent", Account: "second", Project: "alpha", Prompt: "continue",
		Priority: 9, DependsOn: []string{first.ID},
	}
	if _, err := s.enqueue(first); err != nil {
		t.Fatal(err)
	}
	if _, err := s.enqueue(second); err != nil {
		t.Fatal(err)
	}
	sealed, err := os.ReadFile(s.queuedPath(first.ID))
	if err != nil || bytes.Contains(sealed, []byte(first.Prompt)) {
		t.Fatal("queue request was unavailable or stored as plain text")
	}
	if err := s.openQueue(); err != nil {
		t.Fatal(err)
	}
	if _, ok := s.queuedRecord(second.ID); !ok {
		t.Fatal("queued task lost after reopening")
	}
	s.dispatchQueue()
	if s.findJob(second.ID) != nil {
		t.Fatal("dependent task launched before its prerequisite")
	}
	task := s.findJob(first.ID)
	if task == nil {
		t.Fatal("prerequisite did not dispatch")
	}
	waitFor(t, task, "completed")
	s.dispatchQueue()
	following := s.findJob(second.ID)
	if following == nil {
		t.Fatal("dependent task did not dispatch after its prerequisite")
	}
	waitFor(t, following, "completed")
}

func TestAccountEnrollmentAndOfficialDeviceLoginRequireDeviceScope(t *testing.T) {
	s := testBridge(t)
	token, err := newSecret()
	if err != nil {
		t.Fatal(err)
	}
	path := s.devicePath(digest(token))
	if err := writePrivate(path, device{Label: "phone"}); err != nil {
		t.Fatal(err)
	}
	mux := http.NewServeMux()
	mux.HandleFunc("POST /v1/accounts", s.addAccount)
	mux.HandleFunc("POST /v1/accounts/{id}/login", s.startCodexLogin)
	mux.HandleFunc("GET /v1/accounts/{id}/login", s.getCodexLogin)
	handler := s.authenticate(mux)
	request := func(method, url, payload string) *httptest.ResponseRecorder {
		req := httptest.NewRequest(method, url, strings.NewReader(payload))
		req.Header.Set("Authorization", "Bearer "+token)
		result := httptest.NewRecorder()
		handler.ServeHTTP(result, req)
		return result
	}
	if denied := request("POST", "/v1/accounts", `{"name":"New account"}`); denied.Code != 403 {
		t.Fatal("device without enrollment scope created an account")
	}
	if err := writePrivate(path, device{Label: "phone", CanAuthorize: true}); err != nil {
		t.Fatal(err)
	}
	created := request("POST", "/v1/accounts", `{"name":"New account"}`)
	var newAccount named
	if json.Unmarshal(created.Body.Bytes(), &newAccount) != nil || created.Code != 201 || newAccount.ID == "" {
		t.Fatal("failed to create a persisted Codex account")
	}
	if err := s.loadRegisteredAccounts(); err != nil {
		t.Fatal(err)
	}
	if _, ok := s.findAccount(newAccount.ID); !ok {
		t.Fatal("account missing after reload")
	}
	endpoint := "/v1/accounts/" + newAccount.ID + "/login"
	started := request("POST", endpoint, "")
	if started.Code != 200 || !strings.Contains(started.Body.String(), "TEST-ONLY") {
		t.Fatalf("device flow did not issue the fixture code (%d)", started.Code)
	}
	deadline := time.Now().Add(4 * time.Second)
	for time.Now().Before(deadline) {
		state := request("GET", endpoint, "")
		if strings.Contains(state.Body.String(), "TEST-ONLY") {
			t.Fatal("status replayed the authorization code")
		}
		if strings.Contains(state.Body.String(), "completed") {
			return
		}
		time.Sleep(10 * time.Millisecond)
	}
	t.Fatal("authorization completion was not delivered")
}

func TestParallelWorktreesKeepBranchFilesIndependent(t *testing.T) {
	if _, err := exec.LookPath("git"); err != nil {
		t.Skip("Git is unavailable")
	}
	s := testBridge(t)
	project := &s.cfg.Projects[0]
	project.Worktrees = true
	git := func(args ...string) {
		t.Helper()
		if _, err := gitWorkspaceCommand(context.Background(), project.Path, args...); err != nil {
			t.Fatalf("git %v: %v", args, err)
		}
	}
	git("init")
	if err := os.WriteFile(filepath.Join(project.Path, "file.txt"), []byte("baseline"), 0600); err != nil {
		t.Fatal(err)
	}
	git("add", "file.txt")
	git("-c", "user.name=Bridge test", "-c", "user.email=test@example.invalid", "commit", "-m", "Baseline")
	first, err := s.launchJob(startRequest{ID: "parallel-one", Account: "first", Project: "alpha", Prompt: "wait for cancel"})
	if err != nil {
		t.Fatal(err)
	}
	second, err := s.launchJob(startRequest{ID: "parallel-two", Account: "second", Project: "alpha", Prompt: "wait for cancel"})
	if err != nil {
		t.Fatal(err)
	}
	deadline := time.Now().Add(5 * time.Second)
	for time.Now().Before(deadline) && (first.snapshot().Base == "" || second.snapshot().Base == "") {
		time.Sleep(10 * time.Millisecond)
	}
	one, two := first.snapshot(), second.snapshot()
	if one.Base == "" || one.Base != two.Base || one.Branch == two.Branch {
		t.Fatalf("independent worktrees were not created: %+v %+v", one, two)
	}
	path := func(item record) string {
		return filepath.Join(s.cfg.State, "worktrees", item.Worktree, "file.txt")
	}
	if err := os.WriteFile(path(one), []byte("changed"), 0600); err != nil {
		t.Fatal(err)
	}
	other, err := os.ReadFile(path(two))
	if err != nil || string(other) != "baseline" {
		t.Fatal("one worktree overwrote the other")
	}
	for _, task := range []*job{first, second} {
		task.mu.Lock()
		task.cancelling = true
		close(task.interrupt)
		task.mu.Unlock()
		waitFor(t, task, "cancelled")
	}
	t.Setenv("META_API_KEY", "must-not-pass-to-muse")
	s.cfg.Muse = s.cfg.Codex
	s.cfg.Accounts = append(s.cfg.Accounts, named{ID: "muse-first", Name: "Muse", Engine: "muse"})
	muse, err := s.launchJob(startRequest{ID: "muse-worktree", Account: "muse-first", Engine: "muse", Project: "alpha", Prompt: "fixture worktree"})
	if err != nil {
		t.Fatal(err)
	}
	waitFor(t, muse, "completed")
	result := muse.snapshot()
	if result.Thread != "fixture-muse-session" || result.Branch != "dualagent/muse-worktree" {
		t.Fatal("Muse Code did not receive its own account profile and Git worktree")
	}
}

func TestPairingIsSingleUseAndExpires(t *testing.T) {
	s := testBridge(t)
	exchange := func(code string) *httptest.ResponseRecorder {
		request := httptest.NewRequest(http.MethodPost, "/v1/pair", nil)
		request.Header.Set("Authorization", "Bearer "+code)
		result := httptest.NewRecorder()
		s.exchangePairing(result, request)
		return result
	}
	fresh, err := newSecret()
	if err != nil {
		t.Fatal(err)
	}
	if err := writePrivate(s.pairingPath(digest(fresh)), device{Label: "phone", At: time.Now()}); err != nil {
		t.Fatal(err)
	}
	response := exchange(fresh)
	var pair struct{ Token string }
	if err := json.Unmarshal(response.Body.Bytes(), &pair); err != nil || response.Code != 200 || pair.Token == fresh {
		t.Fatal("device token was not issued")
	}
	var deviceRecord device
	if err := readJSON(s.devicePath(digest(pair.Token)), &deviceRecord); err != nil || deviceRecord.Label != "phone" {
		t.Fatal("device was not saved")
	}
	if again := exchange(fresh); again.Code != 401 {
		t.Fatal("pairing code was reusable")
	}
	stale, err := newSecret()
	if err != nil {
		t.Fatal(err)
	}
	if err := writePrivate(s.pairingPath(digest(stale)), device{Label: "phone", At: time.Now().Add(-6 * time.Minute)}); err != nil {
		t.Fatal(err)
	}
	if response := exchange(stale); response.Code != 401 {
		t.Fatal("expired pairing code was accepted")
	}
}

func waitFor(t *testing.T, task *job, state string) {
	t.Helper()
	until := time.Now().Add(8 * time.Second)
	for time.Now().Before(until) {
		if task.snapshot().State == state {
			return
		}
		time.Sleep(10 * time.Millisecond)
	}
	task.mu.Lock()
	defer task.mu.Unlock()
	t.Fatalf("wanted %s, got %s (%+v)", state, task.State, task.entries)
}

func TestAccountHomesQuotasAndRevocationOverTLS(t *testing.T) {
	s := testBridge(t)
	t.Setenv("OPENAI_API_KEY", "must-not-pass-to-codex")
	token, err := newSecret()
	if err != nil {
		t.Fatal(err)
	}
	path := s.devicePath(digest(token))
	if err := writePrivate(path, device{Label: "phone"}); err != nil {
		t.Fatal(err)
	}
	mux := http.NewServeMux()
	mux.HandleFunc("GET /v1/accounts/{id}", s.account)
	server := httptest.NewTLSServer(s.authenticate(mux))
	defer server.Close()
	get := func(id, auth string) (*http.Response, string) {
		t.Helper()
		r, _ := http.NewRequest("GET", server.URL+"/v1/accounts/"+id, nil)
		r.Header.Set("Authorization", "Bearer "+auth)
		response, err := server.Client().Do(r)
		if err != nil {
			t.Fatal(err)
		}
		defer response.Body.Close()
		var body bytes.Buffer
		_, _ = body.ReadFrom(response.Body)
		return response, body.String()
	}
	if response, _ := get("first", "wrong"); response.StatusCode != 401 {
		t.Fatalf("unauthorized response %d", response.StatusCode)
	}
	for _, id := range []string{"first", "second"} {
		response, body := get(id, token)
		if response.StatusCode != 200 || !strings.Contains(body, id+"@example.invalid") ||
			!strings.Contains(body, "usedPercent") || !strings.Contains(body, "test-peer") {
			t.Fatalf("account response %d %s", response.StatusCode, body)
		}
	}
	if err := os.Remove(path); err != nil {
		t.Fatal(err)
	}
	if response, _ := get("first", token); response.StatusCode != 401 {
		t.Fatalf("revoked device response %d", response.StatusCode)
	}
}

func TestTaskSurvivesRequestAndResumesOnlyWithinAccount(t *testing.T) {
	s := testBridge(t)
	req := startRequest{ID: "one", Account: "first", Project: "alpha", Prompt: "add a test"}
	j, err := s.launchJob(req)
	if err != nil {
		t.Fatal(err)
	}
	waitFor(t, j, "completed")
	duplicate, err := s.launchJob(req)
	if err != nil || j != duplicate {
		t.Fatal("duplicate request did not return original task")
	}
	var onDisk record
	if err := readJSON(filepath.Join(s.cfg.State, "jobs", "one.json"), &onDisk); err != nil || onDisk.Thread == "" {
		t.Fatalf("missing persisted thread: %+v, %v", onDisk, err)
	}
	if _, err := s.launchJob(startRequest{ID: "two", Account: "second", Project: "alpha", Prompt: "continue", Resume: "one"}); err == nil {
		t.Fatal("resume crossed account boundary")
	}
	continuation, err := s.launchJob(startRequest{ID: "three", Account: "first", Project: "alpha", Prompt: "wait for cancel", Resume: "one"})
	if err != nil {
		t.Fatal(err)
	}
	if _, err := s.launchJob(startRequest{ID: "four", Account: "second", Project: "alpha", Prompt: "run in parallel"}); err == nil {
		t.Fatal("busy workspace used by multiple tasks")
	}
	mux := http.NewServeMux()
	mux.HandleFunc("POST /v1/jobs/{id}/cancel", s.cancelJob)
	w := httptest.NewRecorder()
	mux.ServeHTTP(w, httptest.NewRequest("POST", fmt.Sprintf("/v1/jobs/%s/cancel", continuation.ID), nil))
	if w.Code != 202 {
		t.Fatalf("failed to request cancellation: %d", w.Code)
	}
	waitFor(t, continuation, "cancelled")
}

func TestDeviceTokenExpiry(t *testing.T) {
	now := time.Now().UTC()
	fresh := device{Label: "phone", At: now}
	if fresh.expired(now) {
		t.Fatal("fresh device token reported expired")
	}
	if !fresh.expired(now.Add(deviceTokenTTL + time.Hour)) {
		t.Fatal("legacy device token without ExpiresAt did not expire after TTL")
	}
	stamped := device{Label: "phone", At: now.Add(-40 * 24 * time.Hour), ExpiresAt: now.Add(time.Hour)}
	if stamped.expired(now) {
		t.Fatal("device token with future ExpiresAt reported expired")
	}
	stamped.ExpiresAt = now.Add(-time.Minute)
	if !stamped.expired(now) {
		t.Fatal("device token with past ExpiresAt was accepted")
	}
}

func TestExpiredDeviceRejectedByAuthenticate(t *testing.T) {
	s := &bridge{cfg: configuration{State: t.TempDir()}}
	for _, name := range []string{"devices"} {
		if err := os.MkdirAll(filepath.Join(s.cfg.State, name), 0o700); err != nil {
			t.Fatal(err)
		}
	}
	token, err := newSecret()
	if err != nil {
		t.Fatal(err)
	}
	expired := device{Label: "phone", At: time.Now().UTC().Add(-deviceTokenTTL - time.Hour)}
	if err := writePrivate(s.devicePath(digest(token)), expired); err != nil {
		t.Fatal(err)
	}
	handler := s.authenticate(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { w.WriteHeader(200) }))
	req := httptest.NewRequest("GET", "/v1/jobs", nil)
	req.Header.Set("Authorization", "Bearer "+token)
	result := httptest.NewRecorder()
	handler.ServeHTTP(result, req)
	if result.Code != 401 {
		t.Fatalf("expired device token was accepted (%d)", result.Code)
	}
}

func TestJobDeviceIsolation(t *testing.T) {
	ownerRaw := strings.Repeat("a", 43)
	otherRaw := strings.Repeat("b", 43)
	s := &bridge{jobs: map[string]*job{}}
	j := &job{record: record{ID: "task1", Owner: digest(ownerRaw), State: "running"}, interrupt: make(chan struct{})}
	s.jobs["task1"] = j
	mux := http.NewServeMux()
	mux.HandleFunc("GET /v1/jobs", s.listJobs)
	mux.HandleFunc("GET /v1/jobs/{id}", s.getJob)
	mux.HandleFunc("POST /v1/jobs/{id}/cancel", s.cancelJob)
	do := func(method, path, raw string) *httptest.ResponseRecorder {
		req := httptest.NewRequest(method, path, nil)
		req.Header.Set("Authorization", "Bearer "+raw)
		rec := httptest.NewRecorder()
		mux.ServeHTTP(rec, req)
		return rec
	}
	if rec := do("GET", "/v1/jobs/task1", otherRaw); rec.Code != 404 {
		t.Fatalf("other device could read a job (%d)", rec.Code)
	}
	if rec := do("GET", "/v1/jobs/task1", ownerRaw); rec.Code != 200 {
		t.Fatalf("owner device could not read its job (%d)", rec.Code)
	}
	if rec := do("POST", "/v1/jobs/task1/cancel", otherRaw); rec.Code != 404 {
		t.Fatalf("other device could cancel a job (%d)", rec.Code)
	}
	if rec := do("GET", "/v1/jobs", otherRaw); strings.Contains(rec.Body.String(), "task1") {
		t.Fatal("other device saw the job in the list")
	}
	if rec := do("GET", "/v1/jobs", ownerRaw); !strings.Contains(rec.Body.String(), "task1") {
		t.Fatal("owner device did not see its job in the list")
	}
}

func TestCertificateFingerprintMatchesLeafDER(t *testing.T) {
	dir := t.TempDir()
	certPath := filepath.Join(dir, "cert.pem")
	keyPath := filepath.Join(dir, "key.pem")
	if err := writeSelfSigned(certPath, keyPath, nil); err != nil {
		t.Fatal(err)
	}
	raw, err := os.ReadFile(certPath)
	if err != nil {
		t.Fatal(err)
	}
	block, _ := pem.Decode(raw)
	if block == nil {
		t.Fatal("generated certificate is not PEM")
	}
	cert, err := x509.ParseCertificate(block.Bytes)
	if err != nil {
		t.Fatal(err)
	}
	sum := sha256.Sum256(cert.Raw)
	want := hex.EncodeToString(sum[:])
	got, err := certificateFingerprint(certPath)
	if err != nil {
		t.Fatal(err)
	}
	if got != want || len(got) != 64 {
		t.Fatalf("fingerprint = %q, want SHA-256 of leaf DER %q", got, want)
	}
	if _, err := certificateFingerprint(filepath.Join(dir, "missing.pem")); err == nil {
		t.Fatal("missing certificate did not fail")
	}
}

func TestInitLocalGeneratesValidConfig(t *testing.T) {
	dir := filepath.Join(t.TempDir(), "bridge-local")
	if err := initLocal([]string{"-dir", dir}); err != nil {
		t.Fatal(err)
	}
	cfg, err := loadConfig(filepath.Join(dir, "bridge.json"))
	if err != nil {
		t.Fatal(err)
	}
	if !strings.HasPrefix(cfg.Bind, "127.0.0.1:") {
		t.Fatalf("init-local did not bind loopback only: %s", cfg.Bind)
	}
	if _, err := tls.LoadX509KeyPair(cfg.Cert, cfg.Key); err != nil {
		t.Fatalf("generated certificate does not load: %v", err)
	}
	if err := initLocal([]string{"-dir", dir}); err == nil {
		t.Fatal("init-local overwrote an existing configuration")
	}
}
