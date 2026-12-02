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
