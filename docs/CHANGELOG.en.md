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
