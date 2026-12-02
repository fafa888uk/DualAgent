package main

import (
	"context"
	"encoding/json"
	"errors"
	"path/filepath"
	"strings"
	"sync"
	"time"
	"unicode/utf8"
)

type startRequest struct {
	// Owner is set server-side from the authenticated device token digest;
	// any client-supplied value is overwritten in startJob.
	Owner     string   `json:"ownerDevice,omitempty"`
	ID        string   `json:"id"`
	Account   string   `json:"account"`
	Engine    string   `json:"engine"`
	Project   string   `json:"project"`
	Prompt    string   `json:"prompt"`
	Model     string   `json:"model"`
	Effort    string   `json:"effort"`
	Resume    string   `json:"resume"`
	Priority  int      `json:"priority"`
	DependsOn []string `json:"dependsOn"`
}

type event struct {
	Sequence int    `json:"sequence"`
	Kind     string `json:"kind"`
	Text     string `json:"text"`
}

type record struct {
	// Owner is the digest ID of the device that created the task. Tasks are
	// only visible to / operable by their owner device. It is never the raw
	// bearer token. Legacy in-memory tasks have an empty owner and are
	// visible to any authenticated device until restart.
	Owner     string    `json:"ownerDevice,omitempty"`
	ID        string    `json:"id"`
	Account   string    `json:"account"`
	Project   string    `json:"project"`
	Thread    string    `json:"thread,omitempty"`
	Engine    string    `json:"engine,omitempty"`
	Worktree  string    `json:"worktree,omitempty"`
	Branch    string    `json:"branch,omitempty"`
	Base      string    `json:"base,omitempty"`
	State     string    `json:"state"`
	Time      time.Time `json:"time"`
	Priority  int       `json:"priority,omitempty"`
	DependsOn []string  `json:"dependsOn,omitempty"`
}

type job struct {
	record
	mu          sync.Mutex
	entries     []event
	next        int
	cancel      context.CancelFunc
	interrupt   chan struct{}
	projectLock string
	cancelling  bool
}

func (j *job) add(kind, value string) {
	if value == "" {
		return
	}
	const maxEventBytes = 16 << 10
	if len(value) > maxEventBytes {
		value = value[:maxEventBytes]
		for !utf8.ValidString(value) {
			value = value[:len(value)-1]
		}
	}
	j.mu.Lock()
	defer j.mu.Unlock()
	j.next++
	if len(j.entries) == 128 {
		copy(j.entries, j.entries[1:])
		j.entries = j.entries[:127]
	}
	j.entries = append(j.entries, event{j.next, kind, value})
}

func (j *job) snapshot() record {
	j.mu.Lock()
	defer j.mu.Unlock()
	return j.record
}

func (j *job) notification(msg wire, completed chan<- string) {
	var p struct {
		Delta string
		Diff  string
		Turn  struct{ Status string }
		Item  struct {
			Type     string
			Command  string
			Status   string
			ExitCode *int
		}
	}
	if json.Unmarshal(msg.Params, &p) != nil {
		return
	}
	switch msg.Method {
	case "item/agentMessage/delta":
		j.add("message", p.Delta)
	case "item/commandExecution/outputDelta":
		j.add("terminal", p.Delta)
	case "turn/diff/updated":
		j.add("diff", p.Diff)
	case "item/completed":
		if p.Item.Type == "commandExecution" {
			if p.Item.ExitCode != nil && *p.Item.ExitCode == 0 {
				j.add("command", "命令完成，退出码为 0")
			} else {
				j.add("command", "命令状态 "+p.Item.Status)
			}
		}
	case "turn/completed":
		switch p.Turn.Status {
		case "completed", "interrupted", "failed":
			select {
			case completed <- p.Turn.Status:
			default:
			}
		}
	}
}

func (s *bridge) persist(item record) error {
	return writePrivate(filepath.Join(s.cfg.State, "jobs", item.ID+".json"), item)
}

var errTaskBusy = errors.New("a task is already using this account or project")

func validateStart(in startRequest) error {
	if !identifier.MatchString(in.ID) || strings.TrimSpace(in.Prompt) == "" || len(in.Prompt) > 32<<10 {
		return errors.New("invalid task id or prompt")
	}
	if len(in.Model) > 160 || strings.ContainsAny(in.Model, "\r\n\x00") {
		return errors.New("invalid model id")
	}
	if in.Effort != "" && !identifier.MatchString(in.Effort) {
		return errors.New("invalid reasoning effort")
	}
	if in.Priority < -10 || in.Priority > 10 || len(in.DependsOn) > 8 {
		return errors.New("invalid task priority or dependency count")
	}
	return nil
}

func (s *bridge) launchJob(in startRequest) (*job, error) {
	if err := validateStart(in); err != nil {
		return nil, err
	}
	account, ok := s.findAccount(in.Account)
	if !ok {
		return nil, errors.New("unknown account")
	}
	if in.Engine != "" && in.Engine != engineName(account.Engine) {
		return nil, errors.New("account engine does not match the requested assignment")
	}
	project, ok := lookup(s.cfg.Projects, in.Project)
	if !ok {
		return nil, errors.New("unknown project")
	}
	path, err := filepath.EvalSymlinks(project.Path)
	if err != nil || path != project.Path {
		return nil, errors.New("project location changed from the approved path")
	}
	home, err := s.cfg.home(account.ID)
	if err != nil {
		return nil, errors.New("invalid account home")
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	if existing := s.jobs[in.ID]; existing != nil {
		meta := existing.snapshot()
		if meta.Account != in.Account || meta.Project != in.Project {
			return nil, errors.New("task id belongs to another task")
		}
		if meta.Owner != "" && in.Owner != "" && meta.Owner != in.Owner {
			return nil, errors.New("task id belongs to another device")
		}
		return existing, nil
	}
	if len(s.jobs) >= 5000 {
		return nil, errors.New("task history is full")
	}
	var thread string
	var worktree string
	var branch string
	var base string
	if in.Resume != "" {
		previous := s.jobs[in.Resume]
		if previous == nil {
			return nil, errors.New("unknown task to resume")
		}
		meta := previous.snapshot()
		if meta.Account != in.Account || meta.Project != in.Project || meta.Thread == "" || engineName(meta.Engine) != engineName(account.Engine) {
			return nil, errors.New("session does not belong to this account and project")
		}
		thread = meta.Thread
		worktree, branch, base = meta.Worktree, meta.Branch, meta.Base
	}
	if project.Worktrees != (worktree != "") && thread != "" {
		return nil, errors.New("the project worktree policy changed; start a new session")
	}
	projectLock := project.ID
	if project.Worktrees {
		if worktree == "" {
			worktree = in.ID
			branch = "dualagent/" + in.ID
		}
		projectLock += "/" + worktree
	}
	if s.activeAccounts[account.ID] || s.activeProjects[projectLock] ||
		(s.cfg.ParallelLimit > 0 && len(s.activeProjects) >= s.cfg.ParallelLimit) {
		return nil, errTaskBusy
	}
	meta := record{Owner: in.Owner, ID: in.ID, Account: account.ID, Project: project.ID, Thread: thread, Engine: account.Engine,
		Worktree: worktree, Branch: branch, Base: base, State: "running", Time: time.Now().UTC(),
		Priority: in.Priority, DependsOn: in.DependsOn}
	if err := s.persist(meta); err != nil {
		return nil, errors.New("could not save task")
	}
	ctx, cancel := context.WithTimeout(s.lifetime, time.Duration(s.cfg.MaxMinutes)*time.Minute)
	j := &job{record: meta, cancel: cancel, interrupt: make(chan struct{}), projectLock: projectLock}
	s.jobs[in.ID] = j
	s.activeAccounts[account.ID] = true
	s.activeProjects[projectLock] = true
	go s.runJob(ctx, j, home, project.Path, in)
	return j, nil
}

type accountResult struct {
	Account *struct {
		Type     string `json:"type"`
		Email    string `json:"email"`
		PlanType string `json:"planType"`
	} `json:"account"`
}

func readAccount(ctx context.Context, r *rpc) (accountResult, error) {
	var result accountResult
	err := r.call(ctx, "account/read", map[string]bool{"refreshToken": false}, &result)
	if result.Account != nil && result.Account.Type != "chatgpt" {
		return accountResult{}, errors.New("this account must use official ChatGPT login")
	}
	return result, err
}

type threadResult struct {
	Thread                  struct{ ID string }
	ActivePermissionProfile *struct{ ID string }
}

func (s *bridge) runJob(ctx context.Context, j *job, home, cwd string, in startRequest) {
	status := "failed"
	defer func() {
		j.cancel()
		s.mu.Lock()
		defer s.mu.Unlock()
		j.mu.Lock()
		defer j.mu.Unlock()
		if j.cancelling && status != "completed" {
			status = "cancelled"
		}
		j.State = status
		if s.persist(j.record) != nil {
			s.audit("task-persist-failed", j.ID)
		}
		delete(s.activeAccounts, j.Account)
		delete(s.activeProjects, j.projectLock)
		s.audit("task-"+status, j.ID)
	}()
	fail := func(err error) {
		if ctx.Err() == context.DeadlineExceeded {
			status = "timedOut"
		}
		j.add("error", err.Error())
	}
	if j.Worktree != "" {
		workdir, base, err := s.prepareWorktree(ctx, j.snapshot(), cwd)
		if err != nil {
			fail(err)
			return
		}
		cwd = workdir
		j.mu.Lock()
		j.Base = base
		err = s.persist(j.record)
		j.mu.Unlock()
		if err != nil {
			fail(errors.New("could not save Git worktree metadata"))
			return
		}
	}
	if j.Engine == "muse" {
		if err := s.runMuseJob(ctx, j, home, cwd, in); err != nil {
			fail(err)
			return
		}
		status = "completed"
		return
	}
	complete := make(chan string, 1)
	r, err := launch(ctx, s.cfg.Codex, home, cwd, func(msg wire) { j.notification(msg, complete) })
	if err != nil {
		fail(err)
		return
	}
	defer r.close()
	account, err := readAccount(ctx, r)
	if err != nil {
		fail(err)
		return
	}
	if account.Account == nil {
		fail(errors.New("authorize this Codex account on the Bridge host"))
		return
	}
	params := map[string]any{"cwd": cwd, "approvalPolicy": "never", "permissions": workspaceProfile}
	method := "thread/start"
	if j.Thread != "" {
		method = "thread/resume"
		params["threadId"] = j.Thread
		params["excludeTurns"] = true
	}
	var thread threadResult
	if err := r.call(ctx, method, params, &thread); err != nil {
		fail(err)
		return
	}
	if thread.Thread.ID == "" {
		fail(errors.New("Codex did not return a session id"))
		return
	}
	if thread.ActivePermissionProfile == nil || thread.ActivePermissionProfile.ID != workspaceProfile {
		fail(errors.New("Codex did not confirm the required workspace permission profile"))
		return
	}
	j.mu.Lock()
	j.Thread = thread.Thread.ID
	err = s.persist(j.record)
	j.mu.Unlock()
	if err != nil {
		fail(errors.New("could not save Codex session id"))
		return
	}
	turn := map[string]any{
		"threadId": thread.Thread.ID, "cwd": cwd, "approvalPolicy": "never",
		"permissions": workspaceProfile,
		"input":       []map[string]string{{"type": "text", "text": in.Prompt}},
	}
	if in.Model != "" {
		turn["model"] = in.Model
	}
	if in.Effort != "" {
		turn["effort"] = in.Effort
	}
	var started struct {
		Turn struct{ ID string }
	}
	if err := r.call(ctx, "turn/start", turn, &started); err != nil {
		fail(err)
		return
	}
	select {
	case status = <-complete:
	case <-j.interrupt:
		cancelCtx, stop := context.WithTimeout(ctx, 5*time.Second)
		defer stop()
		params := map[string]string{"threadId": thread.Thread.ID, "turnId": started.Turn.ID}
		if err := r.call(cancelCtx, "turn/interrupt", params, nil); err != nil {
			fail(err)
			return
		}
		select {
		case status = <-complete:
		case <-cancelCtx.Done():
			fail(cancelCtx.Err())
		}
	case <-ctx.Done():
		fail(ctx.Err())
	case <-r.done:
		if ctx.Err() != nil {
			fail(ctx.Err())
		} else {
			fail(errors.New("Codex App Server stopped during the task"))
		}
	}
	if status == "completed" && j.Worktree != "" {
		if diff, err := gitWorkspaceCommand(ctx, cwd, "diff", "--no-ext-diff", "--no-textconv", "HEAD", "--"); err == nil {
			j.add("diff", diff)
		}
	}
}

func engineName(configured string) string {
	if configured == "muse" {
		return "muse"
	}
	return "codex"
}
