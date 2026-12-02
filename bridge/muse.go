package main

import (
	"bufio"
	"context"
	"encoding/json"
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
)

func museCommand(ctx context.Context, executable, home, cwd string, args ...string) *exec.Cmd {
	cmd := codexCommand(ctx, executable, home, cwd, args...)
	environment := cmd.Env[:0]
	for _, item := range cmd.Env {
		name, _, _ := strings.Cut(item, "=")
		switch strings.ToUpper(name) {
		case "CODEX_HOME", "XDG_DATA_HOME", "APPDATA", "LOCALAPPDATA", "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY":
			continue
		}
		environment = append(environment, item)
	}
	cmd.Env = append(environment,
		"XDG_CONFIG_HOME="+filepath.Join(home, "config"),
		"XDG_DATA_HOME="+filepath.Join(home, "data"),
		"XDG_STATE_HOME="+filepath.Join(home, "state"),
		"XDG_CACHE_HOME="+filepath.Join(home, "cache"),
		"APPDATA="+filepath.Join(home, "appdata"),
		"LOCALAPPDATA="+filepath.Join(home, "localappdata"),
	)
	return cmd
}

type museEvent struct {
	Type   string `json:"payload_type"`
	Stream struct {
		ID   string `json:"id"`
		Kind string `json:"kind"`
	}
	Payload struct {
		Text     string `json:"text"`
		Terminal string `json:"terminal"`
		Event    struct {
			Kind     string `json:"kind"`
			Command  string `json:"command"`
			Output   string `json:"output"`
			ExitCode *int   `json:"exit_code"`
		}
	}
}

func (s *bridge) runMuseJob(parent context.Context, j *job, home, cwd string, in startRequest) error {
	ctx, cancel := context.WithCancel(parent)
	defer cancel()
	go func() {
		select {
		case <-j.interrupt:
			cancel()
		case <-ctx.Done():
		}
	}()
	prompt, err := os.CreateTemp(home, ".dualagent-prompt-")
	if err != nil {
		return errors.New("could not open a private Muse Code prompt")
	}
	defer os.Remove(prompt.Name())
	_, err = prompt.WriteString(in.Prompt)
	closeErr := prompt.Close()
	if err != nil || closeErr != nil {
		return errors.New("could not prepare the Muse Code prompt")
	}
	args := []string{"exec", "--provider", "meta", "--json", "--workspace", cwd,
		"--approval-mode", "on-request", "--approval-judge", "off", "--sandbox-network", "restricted",
		"--no-foreign-personal-context", "--disable-web-tools", "--disable-reminders",
		"--max-model-steps", "64", "--prompt-file", prompt.Name()}
	if j.Thread != "" {
		args = append(args, "--session-id", j.Thread)
	}
	if in.Model != "" {
		args = append(args, "--model", in.Model)
	}
	if in.Effort != "" {
		args = append(args, "--reasoning-effort", in.Effort)
	}
	cmd := museCommand(ctx, s.cfg.Muse, home, cwd, args...)
	out, err := cmd.StdoutPipe()
	if err != nil || cmd.Start() != nil {
		return errors.New("could not start the official Muse Code CLI")
	}
	lines := bufio.NewScanner(out)
	lines.Buffer(make([]byte, 64*1024), 8<<20)
	streamed, completed := false, false
	for lines.Scan() {
		var notification museEvent
		if json.Unmarshal(lines.Bytes(), &notification) != nil {
			continue
		}
		if j.Thread == "" && notification.Stream.Kind == "session" && identifier.MatchString(notification.Stream.ID) {
			j.mu.Lock()
			j.Thread = notification.Stream.ID
			err = s.persist(j.record)
			j.mu.Unlock()
			if err != nil {
				cancel()
				_ = cmd.Wait()
				return errors.New("could not save Muse Code session id")
			}
		}
		switch notification.Type {
		case "run.output.delta":
			if notification.Payload.Text != "" {
				streamed = true
				j.add("message", notification.Payload.Text)
			}
		case "run.terminal.completed":
			completed = notification.Payload.Terminal == "completed"
			if !streamed {
				j.add("message", notification.Payload.Text)
			}
		case "task.lifecycle.started":
			j.add("command", notification.Payload.Event.Command)
		case "task.lifecycle.completed":
			j.add("terminal", notification.Payload.Event.Output)
		}
	}
	if lines.Err() != nil {
		cancel()
		_ = cmd.Wait()
		return errors.New("Muse Code output exceeded the protocol limit")
	}
	err = cmd.Wait()
	if parent.Err() != nil {
		return parent.Err()
	}
	if err != nil || !completed {
		return errors.New("Muse Code did not complete the task; check host login and approval prompts")
	}
	if diff, err := gitWorkspaceCommand(parent, cwd, "diff", "--no-ext-diff", "--no-textconv", "HEAD", "--"); err == nil {
		j.add("diff", diff)
	}
	return nil
}
