package main

import (
	"crypto/aes"
	"crypto/cipher"
	"crypto/rand"
	"encoding/base64"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"sync"
	"time"
)

type taskQueue struct {
	mu    sync.Mutex
	key   cipher.AEAD
	items map[string]plannedTask
}

type plannedTask struct {
	Input startRequest
	Time  time.Time
}

func (item plannedTask) status(state string) record {
	return record{
		Owner: item.Input.Owner,
		ID:    item.Input.ID, Account: item.Input.Account, Project: item.Input.Project,
		Engine: item.Input.Engine, State: state, Time: item.Time,
		Priority: item.Input.Priority, DependsOn: item.Input.DependsOn,
	}
}

func (s *bridge) queuedPath(id string) string {
	return filepath.Join(s.cfg.State, "queue", id+".json")
}

func (s *bridge) openQueue() error {
	keyPath := filepath.Join(s.cfg.State, "queue-key")
	var secret string
	err := readJSON(keyPath, &secret)
	if errors.Is(err, os.ErrNotExist) {
		secret, err = newSecret()
		if err == nil {
			err = writePrivate(keyPath, secret)
		}
	}
	if err != nil {
		return errors.New("could not load task queue key")
	}
	key, err := base64.RawURLEncoding.DecodeString(secret)
	if err != nil || len(key) != 32 {
		return errors.New("invalid task queue key")
	}
	block, err := aes.NewCipher(key)
	if err != nil {
		return err
	}
	aead, err := cipher.NewGCM(block)
	if err != nil {
		return err
	}
	s.queue = &taskQueue{key: aead, items: make(map[string]plannedTask)}
	entries, err := os.ReadDir(filepath.Join(s.cfg.State, "queue"))
	if err != nil {
		return err
	}
	for _, entry := range entries {
		id := strings.TrimSuffix(entry.Name(), ".json")
		if entry.IsDir() || !strings.HasSuffix(entry.Name(), ".json") || !identifier.MatchString(id) {
			continue
		}
		if existing := s.findJob(id); existing != nil {
			_ = os.Remove(s.queuedPath(id))
			continue
		}
		var sealed []byte
		if readJSON(s.queuedPath(id), &sealed) != nil || len(sealed) < aead.NonceSize() {
			return errors.New("could not read a saved queued task")
		}
		size := aead.NonceSize()
		plain, err := aead.Open(nil, sealed[:size], sealed[size:], []byte(id))
		var item plannedTask
		if err != nil || json.Unmarshal(plain, &item) != nil || item.Input.ID != id {
			return errors.New("could not decrypt a saved queued task")
		}
		s.queue.items[id] = item
	}
	return nil
}

func (s *bridge) enqueue(in startRequest) (record, error) {
	if err := validateStart(in); err != nil {
		return record{}, err
	}
	account, ok := s.findAccount(in.Account)
	if !ok || (in.Engine != "" && in.Engine != engineName(account.Engine)) {
		return record{}, errors.New("unknown account or engine mismatch")
	}
	if _, ok := lookup(s.cfg.Projects, in.Project); !ok {
		return record{}, errors.New("unknown project")
	}
	in.Engine = engineName(account.Engine)
	q := s.queue
	q.mu.Lock()
	defer q.mu.Unlock()
	if current := s.findJob(in.ID); current != nil {
		item := current.snapshot()
		if item.Project == in.Project && item.Account == in.Account {
			return item, nil
		}
		return record{}, errors.New("task id belongs to another assignment")
	}
	if current, ok := q.items[in.ID]; ok {
		if current.Input.Project == in.Project && current.Input.Account == in.Account {
			return current.status("queued"), nil
		}
		return record{}, errors.New("task id belongs to another assignment")
	}
	if len(q.items) >= 128 {
		return record{}, errors.New("the task queue is full")
	}
	for _, id := range in.DependsOn {
		item, exists := q.items[id]
		if !exists {
			task := s.findJob(id)
			if task == nil || task.snapshot().Project != in.Project {
				return record{}, errors.New("dependencies must be existing tasks from the same project")
			}
		} else if item.Input.Project != in.Project {
			return record{}, errors.New("dependencies must be from the same project")
		}
	}
	item := plannedTask{Input: in, Time: time.Now().UTC()}
	plain, err := json.Marshal(item)
	if err != nil {
		return record{}, err
	}
	nonce := make([]byte, q.key.NonceSize())
	if _, err := rand.Read(nonce); err != nil {
		return record{}, err
	}
	sealed := q.key.Seal(nonce, nonce, plain, []byte(in.ID))
	if err := writePrivate(s.queuedPath(in.ID), sealed); err != nil {
		return record{}, errors.New("could not save queued task")
	}
	q.items[in.ID] = item
	s.audit("task-queued", in.ID)
	return item.status("queued"), nil
}

func (s *bridge) queuedRecords() []record {
	s.queue.mu.Lock()
	defer s.queue.mu.Unlock()
	items := make([]record, 0, len(s.queue.items))
	for _, item := range s.queue.items {
		if s.findJob(item.Input.ID) == nil {
			items = append(items, item.status("queued"))
		}
	}
	return items
}

func (s *bridge) queuedRecord(id string) (record, bool) {
	s.queue.mu.Lock()
	defer s.queue.mu.Unlock()
	item, exists := s.queue.items[id]
	return item.status("queued"), exists
}

func (s *bridge) cancelQueued(id string) (record, bool, error) {
	s.queue.mu.Lock()
	defer s.queue.mu.Unlock()
	item, exists := s.queue.items[id]
	if !exists || s.findJob(id) != nil {
		return record{}, false, nil
	}
	err := s.finishQueued(item, "cancelled", "")
	return item.status("cancelled"), true, err
}

func (s *bridge) finishQueued(item plannedTask, state, reason string) error {
	meta := item.status(state)
	if err := s.persist(meta); err != nil {
		return err
	}
	s.mu.Lock()
	task := &job{record: meta}
	task.add("error", reason)
	s.jobs[meta.ID] = task
	s.mu.Unlock()
	s.dropQueued(meta.ID)
	s.audit("task-"+state, meta.ID)
	return nil
}

func (s *bridge) dropQueued(id string) {
	if err := os.Remove(s.queuedPath(id)); err != nil && !errors.Is(err, os.ErrNotExist) {
		s.audit("queue-cleanup-failed", id)
	}
	delete(s.queue.items, id)
}

func (s *bridge) runQueue() {
	poll := time.NewTicker(time.Second)
	defer poll.Stop()
	for {
		select {
		case <-s.lifetime.Done():
			return
		case <-poll.C:
			s.dispatchQueue()
		}
	}
}

func (s *bridge) dispatchQueue() {
	q := s.queue
	q.mu.Lock()
	defer q.mu.Unlock()
	items := make([]plannedTask, 0, len(q.items))
	for _, item := range q.items {
		items = append(items, item)
	}
	sort.Slice(items, func(i, j int) bool {
		if items[i].Input.Priority == items[j].Input.Priority {
			return items[i].Time.Before(items[j].Time)
		}
		return items[i].Input.Priority > items[j].Input.Priority
	})
	for _, item := range items {
		id := item.Input.ID
		switch s.dependencyStatus(item.Input.DependsOn) {
		case "pending":
			continue
		case "failed":
			_ = s.finishQueued(item, "failed", "a required task did not complete")
			continue
		}
		_, err := s.launchJob(item.Input)
		if errors.Is(err, errTaskBusy) {
			continue
		}
		if err != nil {
			_ = s.finishQueued(item, "failed", err.Error())
			continue
		}
		s.dropQueued(id)
		s.audit("task-dispatched", id)
	}
}

func (s *bridge) dependencyStatus(ids []string) string {
	for _, id := range ids {
		task := s.findJob(id)
		if task == nil {
			if _, exists := s.queue.items[id]; exists {
				return "pending"
			}
			return "failed"
		}
		switch task.snapshot().State {
		case "completed":
			continue
		case "running":
			return "pending"
		default:
			return "failed"
		}
	}
	return "ready"
}
