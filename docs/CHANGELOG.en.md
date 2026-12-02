## 0.3.0-rc.1 (2026-12-02)

- New: unified Windows workspace and rail navigation (PR #6) — real-count dashboard, 9 routes, account search, eight themes (system/light/dark/oled/aurora/glacier/graphite/custom, custom brand color with 4.5:1 contrast correction), progressive long-conversation loading (64 per page; median first-render of 2000 synthetic messages dropped from 253.3 ms to 10.0 ms).
- New: native SwiftUI iOS client aligned with the desktop workspace — five tabs, the same eight themes, Liquid Glass with dual guards (iOS 26 glassEffect, Material fallback, Reduce Transparency solid surface), on-demand public GitHub repository activity in Projects (credential-free ephemeral session, redirects refused, errors never disguised), task filtering/search with cancel confirmation, and race-safe same-project refresh merging.
- Fix (Issue #5): the Windows portable ZIP did not ship dualagent-bridge.exe. The portable package now stages the Bridge at three client probe locations and asserts the final archive contents (missing Bridge or client exe fails the build); verified against real CI artifacts.
- Fix: three Windows UI-evidence defects (target-matcher operator precedence, swallowed node errors with no WebView2 Runtime probe, one shared artifact-wait deadline). Evidence now reports Stage A/B diagnostics; the rerun pinned the failure to Stage A (the packaged app does not honour the injected WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS debugging arguments, so the CDP port never opens). Packaged-app screenshot acceptance is still NOT passed and is not claimed.
- Gates: Tauri ACL chain extended to 132/132 (new local-only workspace_github_read); frontend build, command guards and the CI test gate (cargo test, go test) all passed before merge.
- Devices: the 0.2.2 native IPA was verified on a real iPhone (home tab, Bridge online, 2026-12-02); per-tab real-device acceptance of 0.3.0 follows after installing this build. The stable (Latest) promotion remains gated by docs/acceptance.json real-account and real-device items, so this build ships as an rc pre-release with version and artifacts at 0.3.0.

## 0.2.2-beta.1 (2026-12-02)

- Critical fix: form parameters were lost in the Tools Center and Platform Center. run() entered the busy state and paint() rebuilt the panel with a "working…" placeholder, destroying the inputs before the action read them — browser choice, custom Chrome path, WebView fallback toggle, Bridge LAN IP, pairing device label, per-account diagnostics target, plus work mode, group repo/path, memory entries and the master-task title were all read as empty. A form snapshot mechanism now captures all input values before each rebuild, restores them afterwards, and value reads fall back to the snapshot; inputs also survive the error dialog.
- Fix: Bridge pairing no longer hard-codes allowAccountLogin to false. The pairing card has an explicit "allow this device to add accounts and start official authorization" checkbox (off by default) whose state is passed through to the Bridge device record, with the granted scope spelled out (add Codex accounts, official authorization, register projects, run tasks).
- New: when the local Bridge is already running, the Bridge page shows the local connection address directly and offers one-click copy of the pairing string — no manual connection-string assembly on Windows. TLS certificate verification is not relaxed.
- Fix: local CLI detection is strict now. A PATH filename hit alone could misidentify the Claude desktop app as the Muse CLI; detection now requires both the filename and a --version output marker (with a 3-second timeout so GUI programs cannot hang detection), and supports DUALAGENT_CODEX_CLI / DUALAGENT_CLAUDE_CLI manual path overrides.
- Fix: Bridge status recognises instances started outside the app (e.g. login auto-start). Without a runtime.json record it probes the configured bind address and reports running, so pressing Start no longer spawns a duplicate that fails on the occupied port; Stop still only targets the PID recorded by this app.
- New: Bridge status returns the saved LAN IP and the auto-detected LAN IP; the init form pre-fills the detected value and stays editable.
- New CI gate: scripts/ci/check-frontend-calls.py audits every frontend invoke call (including literal call sites of the callCommand dynamic dispatcher); a called-but-unregistered command fails the test gate, registered-but-uncalled commands only warn.
- New: scripts/ci/smoke-windows.ps1 portable-build smoke script (extract, launch, liveness assertion, stop by PID only) for the Windows CI job (the build.yml wiring patch must be applied via the web UI).

## 0.2.1-beta.1 (2026-12-02)

- Critical fix: broken Tauri ACL chain. lib.rs registered 131 commands but build.rs AppManifest declared only 55 and the capability granted only 55, so 76 commands were rejected by the ACL at runtime (including save_browser_settings and the browser, Bridge, memory, scheduler, approval, quota, group, update and proxy-pool commands). All 131 are now declared and granted.
- Permanent CI gate: scripts/ci/check-tauri-commands.py now checks the full chain (definition -> registration -> AppManifest -> capability -> least-privilege audit); any gap blocks release.
- Privilege boundary unchanged: app commands are granted only to the local manager webview (local: true); remote account pages receive none. No wildcard grants.
- Note: the v0.2.0-beta.1 Windows build carries this defect and its release run was cancelled; do not use it. This is the fixed build.

# DualAgent v0.2.0 (development, unreleased)

- New: Project Memory Engine — persistent shared project memory (goals, requirements, version, architecture, task states, known errors, test/build results, reviews, next steps); versioned entries with per-project sequence numbers for incremental sync; concurrent edits surface as conflicts instead of silent overwrites; sensitive entries encrypted at rest (enc:v1:); structured context packs for members (keyword/tag retrieval, not semantic search); structured handover reports stored in memory and exportable as Markdown.
- New: central task scheduler — unique task ids, dependencies, priorities, acceptance criteria and delivery evidence; pipeline template decomposition (not AI decomposition); capability- and load-based auto-assignment (Muse coordinates/reviews, Codex develops by default); context-pack gate (no pack, no start); task leases + heartbeat, offline reclaim/failover, idempotency keys, crash recovery (running tasks are re-queued, never faked as alive), global emergency stop; no evidence means no done; failed reviews return to the original assignee.
- New: Muse auto-approval policy engine — configure once per project/account/operation/risk; low-risk allow-list auto-approves with audit records; deleting repositories, changing account security, expanding permissions, spending money or exporting secrets always require a human and cannot be allow-listed; policies are revocable; platform-native approvals are never bypassed.
- New: group auto-initialisation and auto-teaming — creating a group materialises the memory space, task pool, capability/permission matrix, default approval policy, file-index snapshot, GitHub binding and free build config; roles are recommended from real capabilities; new members must receive a context pack before starting work.
- New: unified dual-end protocol v1 (docs/protocol/) — JSON Schemas for accounts, tasks, memory, handovers and approvals; new Bridge protocol endpoints (memory delta, handover submission, task query and pause/resume/cancel) reusing device-token auth and per-device task isolation.
- New: native SwiftUI iOS client source (ios/) — five tabs (Home, Groups, Tasks, Projects, Me), Liquid Glass (iOS 26 glassEffect with Material fallback), Keychain token storage, Face ID unlock, QR pairing (parses the real dualagent://bridge pairing string), remote task control, explicit offline state. Requires macOS CI to compile; not compiled locally.
- New: free build-quota ledger — local ledger for GitHub Actions and Codemagic (500 min/month shared with LilaShift), pre-flight checks that block over-budget builds and record actual usage; platforms expose no public real-time quota API, so the ledger only records locally known usage.
- New: one-stop first-run onboarding (sign in -> team up -> bind project -> start tasks) and three work modes (Manual / Smart / Auto unattended) plus a final-results-only mode, under the new "协同" (Platform) entry in the main UI.
- Note: version bumped to 0.2.0; this is a development entry — release depends on CI compilation and real-account end-to-end acceptance.

# DualAgent v0.1.1-beta.1 (beta)

- Fix: registered all 18 previously missing Tauri commands (93/93 now registered) and added an automated guard so defined-but-unregistered commands fail CI.
- Fix: wired the CI test gate — build and release jobs now depend on the test job.
- Security: API keys and proxy credentials in accounts.json are now encrypted at rest with a local AES-256-GCM key (legacy plaintext migrates automatically); LAN sync tokens use PBKDF2 with failure lockout; Bridge device tokens expire after 30 days and jobs are isolated per device; the Relay drop-creation endpoint now requires a shared secret.
- New: Browser Manager — detects Chrome/Edge/Brave/Firefox, Muse login prefers the real external Chrome with a per-account isolated profile directory, WebView remains as a compatibility fallback; includes a CEF evaluation document.
- New: Network diagnostics — automatic system-proxy detection (Clash Verge Rev friendly) and one-click DNS/TCP/TLS/HTTP checks for Facebook, Meta AI, ChatGPT and OpenAI with concrete ERR_CONNECTION_CLOSED remediation advice.
- New: one-click local Bridge — the Bridge binary ships inside the installers; one-click init (local HTTPS, free port, loopback-only by default), start/stop/restart, single-use QR pairing, device management and revocation, and optional auto-start at login.
- Improved: a Tools center (first-run guide, browser manager, network diagnostics, Bridge service, advanced notes) with a glass UI; accounts focus on Muse and Codex, and Codex official authorization no longer implies an API key.
- Known limitations: external-browser login depends on each site's official flow supporting external callbacks; Relay requires RELAY_CREATE_SECRET on the server; LAN sync needs 0.1.1+ on both ends. See docs/USER-GUIDE-v0.1.1.md and docs/SECURITY-REVIEW-v0.1.1.md.

# DualAgent development build

- Retains upstream Muse sessions and quota support, and adds a Codex development console and a mobile quota entry point.
- Adds official ChatGPT device and browser authorization using isolated Codex homes and OS credential stores.
- Adds Meta's official Muse Code execution adapter and support for mixed Muse Code and Codex project rooms.
- Adds a persistent task queue with priorities, dependencies and separate Git worktrees.
- Adds TLS device enrollment by QR code, device revocation, job output and conversation resumption.
- Adds build automation for Windows, macOS, iOS and Bridge. Stable release requires documented acceptance results.
