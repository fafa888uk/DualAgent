package main

import (
	"context"
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strings"
)

var commitID = regexp.MustCompile("^[a-f0-9]{40}([a-f0-9]{24})?$")

func gitWorkspaceCommand(ctx context.Context, directory string, args ...string) (string, error) {
	params := append([]string{"-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false", "-C", directory}, args...)
	cmd := exec.CommandContext(ctx, "git", params...)
	cmd.Dir = directory
	for _, item := range os.Environ() {
		name, _, _ := strings.Cut(item, "=")
		if !strings.HasPrefix(strings.ToUpper(name), "GIT_") {
			cmd.Env = append(cmd.Env, item)
		}
	}
	cmd.Env = append(cmd.Env, "GIT_TERMINAL_PROMPT=0")
	out, err := cmd.Output()
	return strings.TrimSpace(string(out)), err
}

func (s *bridge) prepareWorktree(ctx context.Context, task record, project string) (string, string, error) {
	if !identifier.MatchString(task.Worktree) || task.Branch != "dualagent/"+task.Worktree {
		return "", "", errors.New("invalid task worktree identity")
	}
	folder := filepath.Join(s.cfg.State, "worktrees", task.Worktree)
	if task.Thread != "" {
		canonical, err := filepath.EvalSymlinks(folder)
		if err != nil || canonical != folder {
			return "", "", errors.New("the saved session worktree is unavailable")
		}
		branch, err := gitWorkspaceCommand(ctx, folder, "symbolic-ref", "--short", "HEAD")
		if err != nil || branch != task.Branch {
			return "", "", errors.New("the saved session Git branch changed")
		}
		return folder, task.Base, nil
	}
	root, err := gitWorkspaceCommand(ctx, project, "rev-parse", "--show-toplevel")
	if err != nil {
		return "", "", errors.New("the configured project is not a Git checkout")
	}
	canonical, err := filepath.EvalSymlinks(filepath.FromSlash(root))
	if err != nil || canonical != project {
		return "", "", errors.New("Git worktrees require the configured path to be the Git root")
	}
	base, err := gitWorkspaceCommand(ctx, project, "rev-parse", "--verify", "HEAD^{commit}")
	if err != nil || !commitID.MatchString(base) {
		return "", "", errors.New("could not resolve the project base commit")
	}
	if _, err := gitWorkspaceCommand(ctx, project, "worktree", "add", "-b", task.Branch, folder, base); err != nil {
		return "", "", errors.New("Git could not create an independent worktree and branch")
	}
	return folder, base, nil
}
