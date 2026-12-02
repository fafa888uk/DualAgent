package main

import (
	"context"
	"encoding/json"
	"net/http"
	"net/url"
	"strings"
	"sync"
	"time"
)

type loginAttempt struct {
	owner string
	mu    sync.Mutex
	state string
}

type loginCode struct {
	Type            string `json:"type"`
	ID              string `json:"loginId"`
	VerificationURL string `json:"verificationUrl"`
	UserCode        string `json:"userCode"`
}

func (s *bridge) startCodexLogin(w http.ResponseWriter, r *http.Request) {
	deviceID, ok := s.authorizingDevice(r)
	if !ok {
		failResponse(w, 403, "this device does not have permission to apply for account authorization")
		return
	}
	id := r.PathValue("id")
	account, ok := s.findAccount(id)
	if !ok {
		failResponse(w, 404, "unknown account")
		return
	}
	if account.Engine == "muse" {
		failResponse(w, 400, "use the official Muse Code sign-in on the Bridge host")
		return
	}
	home, err := s.cfg.home(id)
	if err != nil {
		failResponse(w, 500, "invalid account home")
		return
	}
	s.mu.Lock()
	if s.activeAccounts[id] {
		s.mu.Unlock()
		failResponse(w, 409, "this account is currently in use")
		return
	}
	attempt := &loginAttempt{owner: deviceID, state: "starting"}
	if s.logins == nil {
		s.logins = make(map[string]*loginAttempt)
	}
	s.logins[id] = attempt
	s.activeAccounts[id] = true
	s.mu.Unlock()

	ctx, stop := context.WithTimeout(s.lifetime, 10*time.Minute)
	startCtx, cancelStart := context.WithTimeout(ctx, 20*time.Second)
	defer cancelStart()
	notifications := make(chan wire, 8)
	p, err := launch(ctx, s.cfg.Codex, home, home, func(message wire) {
		if message.Method == "account/login/completed" {
			select {
			case notifications <- message:
			default:
			}
		}
	})
	var code loginCode
	if err == nil {
		err = p.call(startCtx, "account/login/start", map[string]string{"type": "chatgptDeviceCode"}, &code)
	}
	if err != nil || !validLoginCode(code) {
		stop()
		if p != nil {
			p.close()
		}
		s.finishLogin(id, attempt, "failed")
		failResponse(w, 502, "Codex could not start official device authorization")
		return
	}
	attempt.mu.Lock()
	attempt.state = "awaiting"
	attempt.mu.Unlock()
	s.audit("account-device-login-start", id)
	go func() {
		terminal := awaitLogin(ctx, code.ID, p.done, notifications)
		if terminal == "completed" {
			verifyCtx, cancelVerify := context.WithTimeout(ctx, 10*time.Second)
			account, err := readAccount(verifyCtx, p)
			cancelVerify()
			if err != nil || account.Account == nil {
				terminal = "failed"
			}
		}
		stop()
		p.close()
		s.finishLogin(id, attempt, terminal)
	}()
	respond(w, 200, map[string]string{"state": "awaiting", "verificationUrl": code.VerificationURL, "userCode": code.UserCode})
}

func validLoginCode(code loginCode) bool {
	u, err := url.Parse(code.VerificationURL)
	return err == nil && code.Type == "chatgptDeviceCode" && code.ID != "" &&
		u.Scheme == "https" && u.Host == "auth.openai.com" && u.User == nil &&
		u.Path == "/codex/device" && u.RawQuery == "" && u.Fragment == "" &&
		len(code.UserCode) >= 4 && len(code.UserCode) <= 32 &&
		!strings.ContainsAny(code.UserCode, "\r\n\t ")
}

func awaitLogin(ctx context.Context, loginID string, done <-chan struct{}, notifications <-chan wire) string {
	for {
		select {
		case message := <-notifications:
			var completed struct {
				LoginID string `json:"loginId"`
				Success bool   `json:"success"`
			}
			if json.Unmarshal(message.Params, &completed) != nil || completed.LoginID != loginID {
				continue
			}
			if completed.Success {
				return "completed"
			}
			return "failed"
		case <-ctx.Done():
			return "expired"
		case <-done:
			return "failed"
		}
	}
}

func (s *bridge) finishLogin(id string, attempt *loginAttempt, terminal string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	attempt.mu.Lock()
	attempt.state = terminal
	attempt.mu.Unlock()
	delete(s.activeAccounts, id)
	s.audit("account-device-login-"+terminal, id)
}

func (s *bridge) getCodexLogin(w http.ResponseWriter, r *http.Request) {
	deviceID, _ := bearerID(r)
	s.mu.Lock()
	attempt := s.logins[r.PathValue("id")]
	s.mu.Unlock()
	if attempt == nil || attempt.owner != deviceID {
		failResponse(w, 404, "no authorization attempt for this device")
		return
	}
	attempt.mu.Lock()
	defer attempt.mu.Unlock()
	respond(w, 200, map[string]string{"state": attempt.state})
}
