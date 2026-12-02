package main

// DualAgent unified protocol v1 endpoints (docs/protocol/README.md).
//
// These endpoints expose the same JSON shapes the desktop app uses
// internally (Project Memory entries, handover reports, scheduler task
// control) so the iOS client and the Windows client speak one protocol.
// Authentication reuses the device-token middleware; task control enforces
// the same per-device owner isolation as /v1/jobs. Project memory is a
// SHARED space by design: any device paired to this Bridge may read and
// append entries for a project (that is what makes cross-device context
// sync work), and every entry records the digest of the writing device.

import (
	"encoding/json"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"sync"
	"time"
)

type protocolMemoryEntry struct {
	ID          string   `json:"id"`
	ProjectID   string   `json:"projectId"`
	Kind        string   `json:"kind"`
	Title       string   `json:"title"`
	Body        string   `json:"body"`
	Tags        []string `json:"tags,omitempty"`
	Author      string   `json:"author"`
	Device      string   `json:"authorDevice,omitempty"`
	SourceTask  string   `json:"sourceTaskId,omitempty"`
	Seq         uint64   `json:"seq"`
	Version     uint64   `json:"version"`
	UpdatedAtMs int64    `json:"updatedAtMs"`
	Deleted     bool     `json:"deleted,omitempty"`
}

type protocolHandover struct {
	ID             string   `json:"id"`
	ProjectID      string   `json:"projectId"`
	TaskID         string   `json:"taskId"`
	Author         string   `json:"author"`
	Device         string   `json:"authorDevice,omitempty"`
	ChangedFiles   []string `json:"changedFiles,omitempty"`
	Commits        []string `json:"commits,omitempty"`
	PullRequests   []string `json:"pullRequests,omitempty"`
	TestResults    []string `json:"testResults,omitempty"`
	PendingReviews []string `json:"pendingReviews,omitempty"`
	NextOwner      string   `json:"nextOwner"`
	Notes          string   `json:"notes,omitempty"`
	CreatedAtMs    int64    `json:"createdAtMs"`
}

type protocolStore struct {
	Memory    []protocolMemoryEntry `json:"memory"`
	Handovers []protocolHandover    `json:"handovers"`
	// Per-project sequence counters for incremental sync.
	Seq map[string]uint64 `json:"seq"`
	// Job control intent: jobID -> "paused" (resume clears the entry).
	Control map[string]string `json:"control"`
}

var protocolMu sync.Mutex

func (s *bridge) protocolPath() string {
	return filepath.Join(s.cfg.State, "protocol.json")
}

func (s *bridge) loadProtocol() *protocolStore {
	store := &protocolStore{Seq: map[string]uint64{}, Control: map[string]string{}}
	_ = readJSON(s.protocolPath(), store)
	if store.Seq == nil {
		store.Seq = map[string]uint64{}
	}
	if store.Control == nil {
		store.Control = map[string]string{}
	}
	return store
}

func (s *bridge) saveProtocol(store *protocolStore) error {
	raw, err := json.Marshal(store)
	if err != nil {
		return err
	}
	path := s.protocolPath()
	tmp := path + ".tmp"
	if err := os.WriteFile(tmp, raw, 0o600); err != nil {
		return err
	}
	return os.Rename(tmp, path)
}

func decodeBody(w http.ResponseWriter, r *http.Request, value any) bool {
	decoder := json.NewDecoder(http.MaxBytesReader(w, r.Body, 256<<10))
	if decoder.Decode(value) != nil || decoder.Decode(new(any)) != io.EOF {
		failResponse(w, 400, "invalid request body")
		return false
	}
	return true
}

// GET /v1/protocol/memory?projectId=X&since=N — incremental pull.
func (s *bridge) protocolMemoryDelta(w http.ResponseWriter, r *http.Request) {
	projectID := r.URL.Query().Get("projectId")
	if projectID == "" {
		failResponse(w, 400, "projectId is required")
		return
	}
	since, err := strconv.ParseUint(r.URL.Query().Get("since"), 10, 64)
	if err != nil {
		since = 0
	}
	protocolMu.Lock()
	store := s.loadProtocol()
	protocolMu.Unlock()
	out := make([]protocolMemoryEntry, 0)
	for _, e := range store.Memory {
		if e.ProjectID == projectID && e.Seq > since {
			out = append(out, e)
		}
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Seq < out[j].Seq })
	respond(w, 200, map[string]any{"projectId": projectID, "entries": out})
}

// POST /v1/protocol/memory — append or update one entry. The server assigns
// the per-project sequence; version conflicts are reported with 409 and the
// current version so the client can surface a merge conflict instead of
// silently overwriting.
func (s *bridge) protocolMemoryUpsert(w http.ResponseWriter, r *http.Request) {
	var in struct {
		Entry       protocolMemoryEntry `json:"entry"`
		BaseVersion uint64              `json:"baseVersion"`
	}
	if !decodeBody(w, r, &in) {
		return
	}
	if in.Entry.ProjectID == "" || in.Entry.ID == "" || in.Entry.Kind == "" {
		failResponse(w, 400, "entry.projectId, entry.id and entry.kind are required")
		return
	}
	deviceID, _ := bearerID(r)
	protocolMu.Lock()
	defer protocolMu.Unlock()
	store := s.loadProtocol()
	for i, e := range store.Memory {
		if e.ProjectID == in.Entry.ProjectID && e.ID == in.Entry.ID && !e.Deleted {
			if in.BaseVersion != e.Version {
				respond(w, 409, map[string]any{
					"error":          "version conflict",
					"currentVersion": e.Version,
				})
				return
			}
			store.Seq[in.Entry.ProjectID]++
			updated := in.Entry
			updated.Seq = store.Seq[in.Entry.ProjectID]
			updated.Version = e.Version + 1
			updated.Device = deviceID
			updated.UpdatedAtMs = time.Now().UTC().UnixMilli()
			store.Memory[i] = updated
			if err := s.saveProtocol(store); err != nil {
				failResponse(w, 500, "could not persist memory entry")
				return
			}
			respond(w, 200, updated)
			return
		}
	}
	store.Seq[in.Entry.ProjectID]++
	created := in.Entry
	created.Seq = store.Seq[in.Entry.ProjectID]
	created.Version = 1
	created.Device = deviceID
	created.UpdatedAtMs = time.Now().UTC().UnixMilli()
	store.Memory = append(store.Memory, created)
	if err := s.saveProtocol(store); err != nil {
		failResponse(w, 500, "could not persist memory entry")
		return
	}
	respond(w, 201, created)
}

// POST /v1/protocol/handover — submit a structured handover report.
func (s *bridge) protocolHandoverSubmit(w http.ResponseWriter, r *http.Request) {
	var report protocolHandover
	if !decodeBody(w, r, &report) {
		return
	}
	if report.ProjectID == "" || report.TaskID == "" || report.ID == "" {
		failResponse(w, 400, "handover id, projectId and taskId are required")
		return
	}
	deviceID, _ := bearerID(r)
	report.Device = deviceID
	if report.CreatedAtMs == 0 {
		report.CreatedAtMs = time.Now().UTC().UnixMilli()
	}
	protocolMu.Lock()
	defer protocolMu.Unlock()
	store := s.loadProtocol()
	store.Handovers = append(store.Handovers, report)
	if err := s.saveProtocol(store); err != nil {
		failResponse(w, 500, "could not persist handover")
		return
	}
	respond(w, 201, report)
}

// GET /v1/protocol/tasks/{id} — task status in protocol terms (wraps a job).
func (s *bridge) protocolTaskGet(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	deviceID, _ := bearerID(r)
	j := s.findJob(id)
	if j == nil {
		if item, ok := s.queuedRecord(id); ok && deviceVisible(item.Owner, deviceID) {
			respond(w, 200, map[string]any{"task": item, "control": s.taskControl(id)})
			return
		}
		failResponse(w, 404, "unknown task")
		return
	}
	snap := j.snapshot()
	if !deviceVisible(snap.Owner, deviceID) {
		failResponse(w, 404, "unknown task")
		return
	}
	respond(w, 200, map[string]any{"task": snap, "control": s.taskControl(id)})
}

func (s *bridge) taskControl(id string) string {
	protocolMu.Lock()
	defer protocolMu.Unlock()
	if v, ok := s.loadProtocol().Control[id]; ok {
		return v
	}
	return ""
}

// POST /v1/protocol/tasks/{id}/control {"action":"pause|resume|cancel"}
// pause interrupts the current turn and records paused intent; resume only
// clears that intent (it never fabricates a restart — the desktop scheduler
// re-queues the task); cancel performs the real job cancellation.
func (s *bridge) protocolTaskControl(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	var in struct {
		Action string `json:"action"`
	}
	if !decodeBody(w, r, &in) {
		return
	}
	deviceID, _ := bearerID(r)
	j := s.findJob(id)
	if j == nil {
		if item, ok := s.queuedRecord(id); ok {
			if !deviceVisible(item.Owner, deviceID) {
				failResponse(w, 404, "unknown task")
				return
			}
			if in.Action == "cancel" {
				if _, ok, err := s.cancelQueued(id); ok && err == nil {
					respond(w, 202, map[string]any{"task": id, "control": "cancelled"})
					return
				}
			}
			failResponse(w, 409, "queued task only supports cancel")
			return
		}
		failResponse(w, 404, "unknown task")
		return
	}
	snap := j.snapshot()
	if !deviceVisible(snap.Owner, deviceID) {
		failResponse(w, 404, "unknown task")
		return
	}
	switch in.Action {
	case "pause", "cancel":
		j.mu.Lock()
		if j.State == "running" && !j.cancelling {
			j.cancelling = true
			close(j.interrupt)
			s.audit("task-"+in.Action+"-request", j.ID)
		}
		j.mu.Unlock()
		if in.Action == "pause" {
			protocolMu.Lock()
			store := s.loadProtocol()
			store.Control[id] = "paused"
			_ = s.saveProtocol(store)
			protocolMu.Unlock()
		}
		respond(w, 202, map[string]any{"task": id, "control": in.Action})
	case "resume":
		protocolMu.Lock()
		store := s.loadProtocol()
		delete(store.Control, id)
		_ = s.saveProtocol(store)
		protocolMu.Unlock()
		respond(w, 202, map[string]any{"task": id, "control": "resumed"})
	default:
		failResponse(w, 400, "action must be pause, resume or cancel")
	}
}

func (s *bridge) registerProtocolRoutes(mux *http.ServeMux) {
	mux.HandleFunc("GET /v1/protocol/memory", s.protocolMemoryDelta)
	mux.HandleFunc("POST /v1/protocol/memory", s.protocolMemoryUpsert)
	mux.HandleFunc("POST /v1/protocol/handover", s.protocolHandoverSubmit)
	mux.HandleFunc("GET /v1/protocol/tasks/{id}", s.protocolTaskGet)
	mux.HandleFunc("POST /v1/protocol/tasks/{id}/control", s.protocolTaskControl)
}
