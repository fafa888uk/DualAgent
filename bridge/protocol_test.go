package main

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

func protocolHandler(t *testing.T) (*bridge, http.Handler, string) {
	t.Helper()
	s := testBridge(t)
	token, err := newSecret()
	if err != nil {
		t.Fatal(err)
	}
	dev := device{Label: "phone", CanAuthorize: true}
	dev.stampExpiry(time.Now().UTC())
	if err := writePrivate(s.devicePath(digest(token)), dev); err != nil {
		t.Fatal(err)
	}
	mux := http.NewServeMux()
	s.registerProtocolRoutes(mux)
	mux.HandleFunc("GET /v1/jobs/{id}", s.getJob)
	return s, s.authenticate(mux), token
}

func doReq(handler http.Handler, token, method, url, payload string) *httptest.ResponseRecorder {
	req := httptest.NewRequest(method, url, strings.NewReader(payload))
	if token != "" {
		req.Header.Set("Authorization", "Bearer "+token)
	}
	result := httptest.NewRecorder()
	handler.ServeHTTP(result, req)
	return result
}

func TestProtocolMemoryIncrementalSyncAndConflict(t *testing.T) {
	_, handler, token := protocolHandler(t)
	create := `{"entry":{"id":"e1","projectId":"p1","kind":"goal","title":"目标","body":"v1","author":"a1"},"baseVersion":0}`
	res := doReq(handler, token, "POST", "/v1/protocol/memory", create)
	if res.Code != 201 {
		t.Fatalf("create: %d %s", res.Code, res.Body.String())
	}
	var created protocolMemoryEntry
	if err := json.Unmarshal(res.Body.Bytes(), &created); err != nil || created.Seq != 1 || created.Version != 1 {
		t.Fatalf("unexpected created entry: %+v err=%v", created, err)
	}
	// Stale base version must conflict, not overwrite.
	stale := `{"entry":{"id":"e1","projectId":"p1","kind":"goal","title":"目标","body":"bad","author":"a2"},"baseVersion":0}`
	if res := doReq(handler, token, "POST", "/v1/protocol/memory", stale); res.Code != 409 {
		t.Fatalf("expected 409 conflict, got %d", res.Code)
	}
	// Correct base version applies.
	good := `{"entry":{"id":"e1","projectId":"p1","kind":"goal","title":"目标","body":"v2","author":"a2"},"baseVersion":1}`
	if res := doReq(handler, token, "POST", "/v1/protocol/memory", good); res.Code != 200 {
		t.Fatalf("update: %d %s", res.Code, res.Body.String())
	}
	// Delta since seq 1 returns only the update.
	res = doReq(handler, token, "GET", "/v1/protocol/memory?projectId=p1&since=1", "")
	var delta struct {
		Entries []protocolMemoryEntry `json:"entries"`
	}
	if err := json.Unmarshal(res.Body.Bytes(), &delta); err != nil || len(delta.Entries) != 1 || delta.Entries[0].Body != "v2" {
		t.Fatalf("bad delta: %+v err=%v", delta, err)
	}
	// Unauthenticated access is refused.
	if res := doReq(handler, "", "GET", "/v1/protocol/memory?projectId=p1", ""); res.Code != 401 {
		t.Fatalf("expected 401 without device token, got %d", res.Code)
	}
}

func TestProtocolHandoverAndTaskControlIsolation(t *testing.T) {
	s, handler, token := protocolHandler(t)
	// Handover submission persists.
	handover := `{"id":"h1","projectId":"p1","taskId":"t1","author":"codex-1","nextOwner":"claude-1","changedFiles":["a.go"],"testResults":["ok"]}`
	if res := doReq(handler, token, "POST", "/v1/protocol/handover", handover); res.Code != 201 {
		t.Fatalf("handover: %d %s", res.Code, res.Body.String())
	}
	store := s.loadProtocol()
	if len(store.Handovers) != 1 || store.Handovers[0].NextOwner != "claude-1" {
		t.Fatalf("handover not persisted: %+v", store.Handovers)
	}
	// A job owned by another device is invisible to protocol task control.
	other := record{ID: "job-x", Owner: "someone-else", State: "running"}
	s.mu.Lock()
	s.jobs = map[string]*job{"job-x": {record: other}}
	s.mu.Unlock()
	if res := doReq(handler, token, "GET", "/v1/protocol/tasks/job-x", ""); res.Code != 404 {
		t.Fatalf("expected 404 for other device's task, got %d", res.Code)
	}
	body := `{"action":"pause"}`
	if res := doReq(handler, token, "POST", "/v1/protocol/tasks/job-x/control", body); res.Code != 404 {
		t.Fatalf("expected 404 controlling other device's task, got %d", res.Code)
	}
	// Unknown action on own (queued) record is rejected cleanly.
	own := record{ID: "job-y", Owner: digest(token), State: "queued"}
	s.mu.Lock()
	s.jobs["job-y"] = &job{record: own}
	s.mu.Unlock()
	if res := doReq(handler, token, "POST", "/v1/protocol/tasks/job-y/control", `{"action":"explode"}`); res.Code != 400 {
		t.Fatalf("expected 400 for unknown action, got %d", res.Code)
	}
}
