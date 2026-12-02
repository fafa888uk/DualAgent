package main

import (
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"sort"
	"strings"
)

func (s *bridge) authorizingDevice(r *http.Request) (string, bool) {
	id, ok := bearerID(r)
	var record device
	return id, ok && readJSON(s.devicePath(id), &record) == nil && record.CanAuthorize
}

func (s *bridge) accountRecordPath(id string) string {
	return filepath.Join(s.cfg.State, "account-records", id+".json")
}

func (s *bridge) loadRegisteredAccounts() error {
	s.registered = make(map[string]named)
	folder := filepath.Join(s.cfg.State, "account-records")
	entries, err := os.ReadDir(folder)
	if err != nil {
		return err
	}
	for _, entry := range entries {
		id := strings.TrimSuffix(entry.Name(), ".json")
		if entry.IsDir() || !strings.HasSuffix(entry.Name(), ".json") || !identifier.MatchString(id) {
			continue
		}
		var account named
		_, conflicting := lookup(s.cfg.Accounts, id)
		if err := readJSON(s.accountRecordPath(id), &account); err != nil ||
			account.ID != id || conflicting || account.Path != "" || strings.TrimSpace(account.Name) == "" {
			return errors.New("invalid saved Bridge account")
		}
		s.registered[id] = account
	}
	return nil
}

func (s *bridge) findAccount(id string) (named, bool) {
	if fixed, ok := lookup(s.cfg.Accounts, id); ok {
		return fixed, true
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	account, ok := s.registered[id]
	return account, ok
}

func (s *bridge) allAccounts() []named {
	s.mu.Lock()
	defer s.mu.Unlock()
	accounts := append([]named{}, s.cfg.Accounts...)
	for _, account := range s.registered {
		accounts = append(accounts, account)
	}
	sort.Slice(accounts, func(i, j int) bool { return accounts[i].ID < accounts[j].ID })
	return accounts
}

func (s *bridge) addAccount(w http.ResponseWriter, r *http.Request) {
	if _, ok := s.authorizingDevice(r); !ok {
		failResponse(w, 403, "this device does not have permission to add accounts")
		return
	}
	decoder := json.NewDecoder(http.MaxBytesReader(w, r.Body, 2048))
	decoder.DisallowUnknownFields()
	var input struct{ Name string }
	if decoder.Decode(&input) != nil || decoder.Decode(new(any)) != io.EOF {
		failResponse(w, 400, "invalid account request")
		return
	}
	name := strings.TrimSpace(input.Name)
	if name == "" || len(name) > 160 || strings.ContainsAny(name, "\t\r\n") {
		failResponse(w, 400, "invalid account name")
		return
	}
	random, err := newSecret()
	if err != nil {
		failResponse(w, 500, "could not create account")
		return
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	if len(s.registered)+len(s.cfg.Accounts) >= 64 {
		failResponse(w, 409, "the Bridge account list is full")
		return
	}
	record := named{ID: "codex_" + digest(random)[:24], Name: name}
	if _, fixed := lookup(s.cfg.Accounts, record.ID); fixed {
		failResponse(w, 409, "account id already exists")
		return
	}
	if _, existing := s.registered[record.ID]; existing {
		failResponse(w, 409, "account id already exists")
		return
	}
	if err := writePrivate(s.accountRecordPath(record.ID), record); err != nil {
		failResponse(w, 500, "could not save account")
		return
	}
	s.registered[record.ID] = record
	s.audit("account-created", record.ID)
	respond(w, 201, record)
}
