package main

import (
	"bufio"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"strings"
	"sync"
	"sync/atomic"
	"time"
)

const workspaceProfile = "dualagent_bridge"

type wire struct {
	ID     json.RawMessage `json:"id,omitempty"`
	Method string          `json:"method,omitempty"`
	Params json.RawMessage `json:"params,omitempty"`
	Result json.RawMessage `json:"result,omitempty"`
	Error  *struct {
		Code int `json:"code"`
	} `json:"error,omitempty"`
}

type rpc struct {
	cmd     *exec.Cmd
	in      io.WriteCloser
	writeMu sync.Mutex
	mu      sync.Mutex
	waiters map[string]chan wire
	next    atomic.Uint64
	done    chan struct{}
	events  func(wire)
	stop    context.CancelFunc
}

func codexCommand(ctx context.Context, executable, home, cwd string, args ...string) *exec.Cmd {
	cmd := exec.CommandContext(ctx, executable, args...)
	cmd.Dir = cwd
	for _, entry := range os.Environ() {
		name, _, _ := strings.Cut(entry, "=")
		switch strings.ToUpper(name) {
		case "PATH", "HOME", "USER", "LOGNAME", "SHELL", "TERM", "LANG", "LC_ALL",
			"TMP", "TEMP", "TMPDIR", "SYSTEMROOT", "WINDIR", "COMSPEC", "PATHEXT",
			"USERPROFILE", "APPDATA", "LOCALAPPDATA", "PROGRAMDATA", "PROGRAMFILES",
			"XDG_DATA_HOME", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS",
			"SSL_CERT_FILE", "SSL_CERT_DIR", "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY":
			cmd.Env = append(cmd.Env, entry)
		}
	}
	cmd.Env = append(cmd.Env, "CODEX_HOME="+home)
	return cmd
}

func launch(ctx context.Context, executable, home, cwd string, events func(wire)) (*rpc, error) {
	lifetime, stop := context.WithCancel(ctx)
	cmd := codexCommand(lifetime, executable, home, cwd, "app-server",
		"-c", "cli_auth_credentials_store=\"keyring\"", "-c", "forced_login_method=\"chatgpt\"",
		"-c", "allow_login_shell=false", "-c", "web_search=\"disabled\"",
		"-c", `shell_environment_policy.exclude=["HTTP_PROXY","HTTPS_PROXY","ALL_PROXY","NO_PROXY","http_proxy","https_proxy","all_proxy","no_proxy"]`,
		"-c", "approval_policy=\"never\"",
		"-c", "default_permissions=\""+workspaceProfile+"\"",
		"-c", "permissions."+workspaceProfile+"={extends=\":workspace\", filesystem={\":root\"=\"deny\", \":minimal\"=\"read\", \":tmpdir\"=\"deny\", \":slash_tmp\"=\"deny\", \":workspace_roots\"={\".env\"=\"deny\", \"**/.env\"=\"deny\", \"**/.env.*\"=\"deny\"}}, network={enabled=false}}")
	out, err := cmd.StdoutPipe()
	if err != nil {
		stop()
		return nil, err
	}
	in, err := cmd.StdinPipe()
	if err != nil {
		stop()
		return nil, err
	}
	if err := cmd.Start(); err != nil {
		stop()
		return nil, errors.New("could not start Codex App Server")
	}
	r := &rpc{cmd: cmd, in: in, waiters: make(map[string]chan wire), done: make(chan struct{}), events: events, stop: stop}
	go r.read(out)
	initializeCtx, cancel := context.WithTimeout(ctx, 12*time.Second)
	defer cancel()
	if err := r.call(initializeCtx, "initialize", map[string]any{
		"clientInfo":   map[string]string{"name": "dualagent_bridge", "title": "DualAgent Bridge", "version": version},
		"capabilities": map[string]bool{"experimentalApi": true},
	}, nil); err != nil {
		r.close()
		return nil, err
	}
	if err := r.send(map[string]string{"method": "initialized"}); err != nil {
		r.close()
		return nil, err
	}
	return r, nil
}

func (r *rpc) read(out io.Reader) {
	defer close(r.done)
	defer r.cmd.Wait()
	defer r.stop()
	lines := bufio.NewScanner(out)
	lines.Buffer(make([]byte, 64*1024), 16<<20)
	for lines.Scan() {
		var msg wire
		if json.Unmarshal(lines.Bytes(), &msg) != nil {
			continue
		}
		if len(msg.ID) != 0 && msg.Method != "" {
			// Never grant an App Server request for extra permissions or tools.
			switch msg.Method {
			case "item/commandExecution/requestApproval", "item/fileChange/requestApproval":
				_ = r.send(map[string]any{"id": msg.ID, "result": map[string]string{"decision": "decline"}})
			default:
				_ = r.send(map[string]any{"id": msg.ID, "error": map[string]any{"code": -32601, "message": "Request unavailable"}})
			}
			continue
		}
		if len(msg.ID) != 0 {
			r.mu.Lock()
			waiter := r.waiters[string(msg.ID)]
			r.mu.Unlock()
			if waiter != nil {
				select {
				case waiter <- msg:
				default:
				}
			}
		} else if r.events != nil && msg.Method != "" {
			r.events(msg)
		}
	}
}

func (r *rpc) send(value any) error {
	r.writeMu.Lock()
	defer r.writeMu.Unlock()
	return json.NewEncoder(r.in).Encode(value)
}

func (r *rpc) call(ctx context.Context, method string, params any, target any) error {
	id := r.next.Add(1)
	key := fmt.Sprint(id)
	incoming := make(chan wire, 1)
	r.mu.Lock()
	r.waiters[key] = incoming
	r.mu.Unlock()
	defer func() {
		r.mu.Lock()
		delete(r.waiters, key)
		r.mu.Unlock()
	}()
	if err := r.send(map[string]any{"id": id, "method": method, "params": params}); err != nil {
		return errors.New("Codex App Server connection closed")
	}
	select {
	case msg := <-incoming:
		if msg.Error != nil {
			return fmt.Errorf("Codex rejected %s (code %d)", method, msg.Error.Code)
		}
		if target != nil && json.Unmarshal(msg.Result, target) != nil {
			return fmt.Errorf("invalid Codex response for %s", method)
		}
		return nil
	case <-ctx.Done():
		return ctx.Err()
	case <-r.done:
		return errors.New("Codex App Server stopped")
	}
}

func (r *rpc) close() {
	r.stop()
	_ = r.in.Close()
	<-r.done
}
