// Tools center (v0.1.1): browser manager, network diagnostics, local Bridge
// manager and first-run guide. Self-contained overlay; talks to the new
// Tauri commands only, and never fabricates login or connectivity state.
import { invoke } from "@tauri-apps/api/core";

type AnyRecord = Record<string, unknown>;

function esc(value: unknown): string {
  return String(value ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

const STYLE = `
.tc-backdrop{position:fixed;inset:0;background:rgba(10,12,20,.45);backdrop-filter:blur(14px);-webkit-backdrop-filter:blur(14px);z-index:9990;display:flex;align-items:center;justify-content:center}
.tc-panel{width:min(880px,94vw);max-height:90vh;overflow:auto;border-radius:20px;padding:20px 22px;background:rgba(28,30,44,.72);color:#f2f3f7;border:1px solid rgba(255,255,255,.14);box-shadow:0 24px 60px rgba(0,0,0,.45);backdrop-filter:blur(22px) saturate(1.4);-webkit-backdrop-filter:blur(22px) saturate(1.4);font-family:-apple-system,"SF Pro Text","PingFang SC",sans-serif}
.tc-head{display:flex;justify-content:space-between;align-items:center;margin-bottom:12px}
.tc-title{font-size:19px;font-weight:700}
.tc-tabs{display:flex;gap:8px;flex-wrap:wrap;margin-bottom:14px}
.tc-tab{border:1px solid rgba(255,255,255,.16);background:rgba(255,255,255,.06);color:#e8e9ef;border-radius:999px;padding:6px 14px;cursor:pointer;font-size:13px}
.tc-tab.active{background:#0a84ff;border-color:#0a84ff;color:#fff}
.tc-card{background:rgba(255,255,255,.05);border:1px solid rgba(255,255,255,.1);border-radius:14px;padding:14px 16px;margin-bottom:12px}
.tc-card h4{margin:0 0 8px;font-size:15px}
.tc-muted{color:#a7abb8;font-size:12.5px;line-height:1.55}
.tc-row{display:flex;gap:8px;flex-wrap:wrap;align-items:center;margin-top:10px}
.tc-btn{border:none;border-radius:10px;padding:8px 14px;background:#0a84ff;color:#fff;cursor:pointer;font-size:13px}
.tc-btn.secondary{background:rgba(255,255,255,.1);color:#eef}
.tc-btn.danger{background:#d70015}
.tc-btn[disabled]{opacity:.5;cursor:wait}
.tc-input,.tc-select{background:rgba(0,0,0,.3);border:1px solid rgba(255,255,255,.18);color:#fff;border-radius:9px;padding:7px 10px;font-size:13px;min-width:200px}
.tc-ok{color:#30d158}.tc-bad{color:#ff453a}.tc-warn{color:#ffd60a}
.tc-table{width:100%;border-collapse:collapse;font-size:13px}
.tc-table td,.tc-table th{padding:6px 8px;border-bottom:1px solid rgba(255,255,255,.08);text-align:left;vertical-align:top}
.tc-pre{white-space:pre-wrap;word-break:break-all;background:rgba(0,0,0,.35);border-radius:10px;padding:10px;font-size:12px;max-height:220px;overflow:auto}
.tc-qr svg{width:180px;height:180px;background:#fff;border-radius:10px}
.tc-close{background:rgba(255,255,255,.1);border:none;color:#fff;width:30px;height:30px;border-radius:50%;cursor:pointer;font-size:15px}
`;

type TabId = "guide" | "browser" | "network" | "bridge" | "advanced";

let container: HTMLDivElement | null = null;
let activeTab: TabId = "guide";
let cache: AnyRecord = {};
let busy = false;

// 表单快照：paint() 用 innerHTML 重建界面、busy 时以「处理中…」替换 body，
// 都会销毁输入框。若动作在重建后才读取表单值，用户输入就会丢失。因此在
// 每次重建前把所有带 id 的输入控件值快照到这里，重建后回填；读取表单值
// 时元素不存在则回退到快照。
const formSnap: Record<string, { value?: string; checked?: boolean }> = {};

function snapshotForm(): void {
  if (!container) return;
  container
    .querySelectorAll<HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement>(
      "input[id], select[id], textarea[id]"
    )
    .forEach((node) => {
      if (node instanceof HTMLInputElement && (node.type === "checkbox" || node.type === "radio")) {
        formSnap[node.id] = { checked: node.checked };
      } else {
        formSnap[node.id] = { value: node.value };
      }
    });
}

function restoreForm(): void {
  if (!container) return;
  container
    .querySelectorAll<HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement>(
      "input[id], select[id], textarea[id]"
    )
    .forEach((node) => {
      const snap = formSnap[node.id];
      if (!snap) return;
      if (node instanceof HTMLInputElement && (node.type === "checkbox" || node.type === "radio")) {
        if (typeof snap.checked === "boolean") node.checked = snap.checked;
      } else if (typeof snap.value === "string") {
        node.value = snap.value;
      }
    });
}

function snapValue(selector: string): string | undefined {
  return formSnap[selector.replace(/^#/, "")]?.value;
}

function snapChecked(selector: string): boolean | undefined {
  return formSnap[selector.replace(/^#/, "")]?.checked;
}

function ensureContainer(): HTMLDivElement {
  if (container) return container;
  const style = document.createElement("style");
  style.textContent = STYLE;
  document.head.appendChild(style);
  container = document.createElement("div");
  document.body.appendChild(container);
  return container;
}

async function loadAll(): Promise<void> {
  const [browsers, settings, sysProxy, bridge, clis, state] = await Promise.all([
    invoke("detect_browsers").catch(() => []),
    invoke("get_browser_settings").catch(() => null),
    invoke("detect_system_proxy").catch(() => null),
    invoke("bridge_local_status").catch(() => null),
    invoke("detect_local_clis").catch(() => null),
    invoke("get_manager_state").catch(() => null),
  ]);
  cache = { browsers, settings, sysProxy, bridge, clis, state };
}

function accounts(): AnyRecord[] {
  const state = cache.state as AnyRecord | null;
  const list = (state?.accounts as AnyRecord[] | undefined) ?? [];
  return list;
}

function tabButton(id: TabId, label: string): string {
  return `<button class="tc-tab ${activeTab === id ? "active" : ""}" data-tc-tab="${id}" type="button">${label}</button>`;
}

function renderGuide(): string {
  const onboarded = localStorage.getItem("dualagent.onboarded") === "1";
  const browsers = (cache.browsers as AnyRecord[] | undefined) ?? [];
  const chrome = browsers.find((b) => b.id === "chrome");
  const bridge = cache.bridge as AnyRecord | null;
  const steps = [
    {
      title: "1. 选择浏览器",
      body: chrome?.path
        ? `已检测到 Google Chrome（${esc(chrome.version ?? "版本未知")}），Muse 登录将优先使用 Chrome 外部浏览器，每个账号使用独立配置目录。`
        : "未检测到 Google Chrome。Muse 登录会按 Edge → Brave → Firefox 顺序回退，也可在浏览器管理页设置自定义路径。内嵌 WebView 仅作兼容回退。",
      done: Boolean(chrome?.path),
    },
    {
      title: "2. 检测网络代理",
      body: "到「网络诊断」页一键检测系统代理与 Facebook / Meta AI / ChatGPT / OpenAI 连通性，ERR_CONNECTION_CLOSED 会给出具体排查建议。",
      done: false,
    },
    {
      title: "3. 连接 Bridge（开发中心）",
      body: bridge?.initialized
        ? "本机 Bridge 已初始化，可在「Bridge 服务」页一键启动并生成 iPhone 扫码配对串。"
        : "到「Bridge 服务」页一键初始化并启动本机 Bridge，再扫码把 iPhone 配对进来，不再需要手写 JSON、证书和连接串。",
      done: Boolean(bridge?.running),
    },
    {
      title: "4. 添加账号",
      body: "回到主界面添加 Muse 或 Codex 账号。Codex 使用官方 ChatGPT 设备码/浏览器授权，不强制 API Key；Muse 优先用 Chrome 完成官方登录，登录结果以应用内状态检测为准，不会伪造成功。",
      done: accounts().length > 0,
    },
  ];
  return `
    ${onboarded ? "" : `<div class="tc-card"><h4>欢迎使用 DualAgent 0.1.1</h4><div class="tc-muted">按下面四步完成首次设置。复杂选项都收进了「高级设置」，日常使用不需要接触。</div></div>`}
    ${steps
      .map(
        (s) => `<div class="tc-card"><h4>${s.done ? "✓" : "○"} ${esc(s.title)}</h4><div class="tc-muted">${esc(s.body)}</div></div>`
      )
      .join("")}
    <div class="tc-row"><button class="tc-btn" data-tc-action="finish-guide" type="button">完成引导</button></div>
  `;
}

function renderBrowser(): string {
  const browsers = (cache.browsers as AnyRecord[] | undefined) ?? [];
  const settings = (cache.settings as AnyRecord | null) ?? {};
  const museAccounts = accounts().filter((a) => a.providerId === "muse");
  return `
    <div class="tc-card"><h4>已检测到的浏览器</h4>
      <table class="tc-table"><tr><th>浏览器</th><th>路径</th><th>版本</th></tr>
      ${browsers
        .map(
          (b) => `<tr><td>${esc(b.name)}</td><td>${b.path ? esc(b.path) : '<span class="tc-bad">未安装</span>'}</td><td>${esc(b.version ?? "未知")}</td></tr>`
        )
        .join("")}
      </table>
      <div class="tc-muted">默认优先 Chrome 外部浏览器打开官方登录页；每个 Muse 账号使用独立配置目录（应用数据目录 browsers/&lt;账号&gt;），账号之间不会串登录数据。本应用不会读取其他浏览器里的 Cookie、密码或 Token，也不会靠修改 User-Agent 冒充 Chrome。</div>
    </div>
    <div class="tc-card"><h4>默认浏览器</h4>
      <div class="tc-row">
        <select id="tc-pref" class="tc-select">
          ${["auto", "chrome", "edge", "brave", "firefox", "custom"]
            .map((id) => `<option value="${id}" ${settings.preferred === id ? "selected" : ""}>${id === "auto" ? "自动（优先 Chrome）" : id}</option>`)
            .join("")}
        </select>
        <input id="tc-custom-path" class="tc-input" placeholder="自定义浏览器可执行文件路径" value="${esc(settings.customPath ?? "")}" />
        <label class="tc-muted"><input id="tc-webview-fallback" type="checkbox" ${settings.webviewFallback === false ? "" : "checked"} /> 保留内嵌 WebView 兼容模式</label>
        <button class="tc-btn" data-tc-action="save-browser-settings" type="button">保存</button>
      </div>
    </div>
    <div class="tc-card"><h4>用外部浏览器打开 Muse 登录</h4>
      <div class="tc-muted">选择账号后在外部浏览器中打开 Meta 官方登录页。登录完成后回到应用刷新状态确认；若某站点官方流程不支持外部浏览器回跳，页面会明确提示改用内嵌模式，不会显示虚假的登录成功。</div>
      <div class="tc-row">
        <select id="tc-login-account" class="tc-select">
          ${museAccounts.length === 0 ? '<option value="">（暂无 Muse 账号）</option>' : museAccounts.map((a) => `<option value="${esc(a.uuid)}">${esc(a.alias ?? a.uuid)}</option>`).join("")}
        </select>
        <button class="tc-btn" data-tc-action="open-external-login" type="button" ${museAccounts.length === 0 ? "disabled" : ""}>在外部浏览器登录 Muse</button>
      </div>
      <div id="tc-browser-msg" class="tc-muted"></div>
    </div>
  `;
}

function renderNetwork(): string {
  const sys = cache.sysProxy as AnyRecord | null;
  const diags = (cache.diags as AnyRecord[] | undefined) ?? [];
  const accs = accounts();
  return `
    <div class="tc-card"><h4>系统代理检测</h4>
      <div class="tc-muted">${sys ? `${esc(sys.detail)}${sys.proxyUrl ? `<br/>当前代理：<strong>${esc(sys.proxyUrl)}</strong>` : ""}` : "尚未检测"}</div>
      <div class="tc-row"><button class="tc-btn secondary" data-tc-action="detect-proxy" type="button">重新检测</button></div>
    </div>
    <div class="tc-card"><h4>一键连通性诊断</h4>
      <div class="tc-muted">逐项检测 DNS、TCP、TLS 与 HTTP 状态。选择某个账号时使用该账号自己的代理（不会串到其他账号）；选择「系统代理」则用上面检测到的代理。TLS 证书校验始终开启。</div>
      <div class="tc-row">
        <select id="tc-diag-account" class="tc-select">
          <option value="">系统代理 / 直连</option>
          ${accs.map((a) => `<option value="${esc(a.uuid)}">${esc(a.alias ?? a.uuid)}${a.proxyUrl ? `（${esc(a.proxyUrl)}）` : "（未设置代理）"}</option>`).join("")}
        </select>
        <button class="tc-btn" data-tc-action="run-diag" type="button">开始诊断</button>
      </div>
      <div id="tc-diag-result">
      ${diags
        .map((d) => {
          const steps = (d.steps as AnyRecord[] | undefined) ?? [];
          return `<div class="tc-card"><h4>${d.ok ? '<span class="tc-ok">✓</span>' : '<span class="tc-bad">✗</span>'} ${esc(d.site)} <span class="tc-muted">${esc(d.host)}</span></h4>
          ${steps.map((s) => `<div class="tc-muted">${s.ok ? "✓" : "✗"} ${esc(s.name)}：${esc(s.detail)}</div>`).join("")}
          ${d.suggestion ? `<div class="tc-warn" style="font-size:12.5px;line-height:1.55;margin-top:6px">建议：${esc(d.suggestion)}</div>` : ""}</div>`;
        })
        .join("")}
      </div>
    </div>
  `;
}

function renderBridge(): string {
  const b = cache.bridge as AnyRecord | null;
  const clis = cache.clis as AnyRecord | null;
  const devices = (cache.devices as AnyRecord[] | undefined) ?? [];
  const pairing = cache.pairing as AnyRecord | null;
  return `
    <div class="tc-card"><h4>本机 CLI 检测</h4>
      <div class="tc-muted">Codex CLI：${clis?.codex ? `<span class="tc-ok">${esc(clis.codex)}</span>` : '<span class="tc-bad">未检测到</span>'}<br/>Muse / Muse CLI：${clis?.Muse ? `<span class="tc-ok">${esc(clis.Muse)}</span>` : '<span class="tc-bad">未检测到</span>'}</div>
    </div>
    <div class="tc-card"><h4>Bridge 服务状态</h4>
      <div class="tc-muted">
        程序：${b?.binaryPath ? esc(b.binaryPath) : '<span class="tc-bad">未找到随应用分发的 Bridge</span>'}<br/>
        初始化：${b?.initialized ? '<span class="tc-ok">已完成</span>' : "未完成"}<br/>
        运行状态：${b?.running ? `<span class="tc-ok">运行中（${esc(b.bind ?? "")}，PID ${esc(b.pid ?? "")}）</span>` : "未运行"}<br/>
        ${b?.running ? `本机连接：<strong>https://${esc(b.bind ?? "")}</strong> —— Bridge 已在本机运行，Windows 端无需再手动填写或拼接连接串；iPhone 配对请直接使用下方生成的配对串扫码（配对串已包含本机连接信息）。<br/>` : ""}
        默认仅监听 127.0.0.1；局域网访问需在初始化时显式填写本机局域网 IP${b?.detectedLanIp ? `（已自动检测到本机局域网 IP：${esc(b.detectedLanIp)}，已预填到下方输入框，可手动修改）` : ""}，证书与防火墙确认走系统机制，本应用不会静默提权或自动信任证书。
      </div>
      <div class="tc-row">
        <button class="tc-btn" data-tc-action="bridge-init" type="button">一键初始化</button>
        <input id="tc-lan-ip" class="tc-input" placeholder="可选：局域网 IP（如 192.168.1.10，留空仅本机）" value="${esc(b?.lanIp ?? b?.detectedLanIp ?? "")}" />
        <button class="tc-btn" data-tc-action="bridge-start" type="button">启动</button>
        <button class="tc-btn secondary" data-tc-action="bridge-restart" type="button">重启</button>
        <button class="tc-btn danger" data-tc-action="bridge-stop" type="button">停止</button>
        <label class="tc-muted"><input id="tc-autostart" type="checkbox" ${b?.autoStart ? "checked" : ""} /> 登录后自动恢复 Bridge</label>
      </div>
      ${b?.logTail ? `<div class="tc-pre">${esc(b.logTail)}</div>` : ""}
    </div>
    <div class="tc-card"><h4>iPhone 扫码配对</h4>
      <div class="tc-muted">生成一次性配对串（5 分钟内有效、用后失效）。用 iPhone 相机扫码，或把配对串粘贴到手机端 DualAgent 的 Bridge 配对入口。配对全程走 TLS 并校验自签证书指纹，本应用不会跳过证书验证。</div>
      <div class="tc-row">
        <input id="tc-pair-label" class="tc-input" placeholder="设备名称，如 我的 iPhone" value="iPhone" />
        <button class="tc-btn" data-tc-action="bridge-pairing" type="button">生成配对二维码</button>
      </div>
      <div class="tc-row">
        <label class="tc-muted"><input id="tc-pair-allow-login" type="checkbox" /> 允许该设备新增账号并发起官方授权</label>
      </div>
      <div class="tc-muted">默认不勾选：设备只能查看状态与接收常规任务。勾选后，该设备经配对确认可获得以下授权范围：新增 Codex 账号、发起官方账号授权、登记获准访问的项目、执行授权范围内的开发任务。请仅为你本人持有的设备勾选。</div>
      ${pairing ? `<div class="tc-row"><span class="tc-qr">${String(pairing.qrSvg ?? "")}</span></div><div class="tc-pre">${esc(pairing.pairing)}</div><div class="tc-row"><button class="tc-btn secondary" data-tc-action="copy-pairing" type="button">复制配对串</button><span id="tc-pair-msg" class="tc-muted"></span></div>` : ""}
    </div>
    <div class="tc-card"><h4>已配对设备</h4>
      ${devices.length === 0 ? '<div class="tc-muted">暂无已配对设备</div>' : `<table class="tc-table"><tr><th>设备</th><th>配对时间</th><th>令牌过期</th><th></th></tr>${devices.map((d) => `<tr><td>${esc(d.label)}<br/><span class="tc-muted">${esc(String(d.id).slice(0, 12))}…</span></td><td>${esc(d.pairedAt ?? "")}</td><td>${d.expired ? '<span class="tc-bad">已过期</span>' : esc(d.expiresAt ?? "—")}</td><td><button class="tc-btn danger" data-tc-action="bridge-revoke" data-tc-id="${esc(d.id)}" type="button">撤销</button></td></tr>`).join("")}</table>`}
    </div>
  `;
}

function renderAdvanced(): string {
  return `
    <div class="tc-card"><h4>高级设置说明</h4>
      <div class="tc-muted" style="line-height:1.7">
        · 账号代理、代理池、时区等复杂配置仍在主界面的账号编辑与代理池入口中，本页不重复实现，避免两处配置互相覆盖。<br/>
        · Relay 中转同步的创建密钥通过环境变量 MAAM_RELAY_CREATE_SECRET 提供，不会写入 accounts.json，也不会出现在日志中。<br/>
        · 同步包使用 PBKDF2-HMAC-SHA256（120,000 次）派生密钥 + AES-256-GCM 加密；0.1.1 起局域网令牌派生已升级，与 0.1.0 客户端互传局域网同步时需两端同为 0.1.1 及以上。<br/>
        · accounts.json 中的 API Key 与代理凭据已改为本机密钥加密落盘（enc:v1:），旧明文会在下次保存时自动迁移。<br/>
        · CEF 内嵌 Chromium 评估结论见随附文档 docs/CEF-EVALUATION.md：本版采用外部 Chrome + WebView 回退，CEF 列为后续可选方案。
      </div>
    </div>
  `;
}

function paint(): void {
  const el = ensureContainer();
  // 重建前先快照当前表单值，重建后回填，避免用户未保存的输入被销毁。
  snapshotForm();
  const body =
    activeTab === "guide"
      ? renderGuide()
      : activeTab === "browser"
        ? renderBrowser()
        : activeTab === "network"
          ? renderNetwork()
          : activeTab === "bridge"
            ? renderBridge()
            : renderAdvanced();
  el.innerHTML = `
    <div class="tc-backdrop" data-tc-backdrop="1">
      <div class="tc-panel" role="dialog" aria-label="工具中心">
        <div class="tc-head"><span class="tc-title">工具中心</span><button class="tc-close" data-tc-action="close" type="button">✕</button></div>
        <div class="tc-tabs">
          ${tabButton("guide", "首次引导")}
          ${tabButton("browser", "浏览器管理")}
          ${tabButton("network", "网络诊断")}
          ${tabButton("bridge", "Bridge 服务")}
          ${tabButton("advanced", "高级设置")}
        </div>
        ${busy ? '<div class="tc-muted">处理中…</div>' : body}
      </div>
    </div>
  `;
  bind();
  restoreForm();
}

async function run(action: () => Promise<void>): Promise<void> {
  if (busy) return;
  // 进入 busy 重渲染前先锁定表单参数，action() 执行时输入框已被销毁，
  // 只能从快照读取（见 handleAction 中的 val/checkedVal）。
  snapshotForm();
  busy = true;
  paint();
  try {
    await action();
  } catch (err) {
    window.alert(`操作失败：${String(err)}`);
  } finally {
    busy = false;
    paint();
  }
}

function bind(): void {
  const el = ensureContainer();
  el.querySelectorAll<HTMLElement>("[data-tc-tab]").forEach((node) => {
    node.addEventListener("click", () => {
      activeTab = node.dataset.tcTab as TabId;
      paint();
    });
  });
  el.querySelector("[data-tc-backdrop]")?.addEventListener("click", (ev) => {
    if (ev.target === ev.currentTarget) closeToolsCenter();
  });
  const toggle = el.querySelector<HTMLInputElement>("#tc-autostart");
  toggle?.addEventListener("change", () => {
    void (async () => {
      try {
        cache.bridge = await invoke("set_bridge_autostart", { enabled: toggle.checked });
      } catch (err) {
        window.alert(`设置自动恢复失败：${String(err)}`);
      }
      paint();
    })();
  });
  el.querySelectorAll<HTMLElement>("[data-tc-action]").forEach((node) => {
    node.addEventListener("click", () => {
      const action = node.dataset.tcAction ?? "";
      void handleAction(action, node);
    });
  });
}

async function handleAction(action: string, node: HTMLElement): Promise<void> {
  const el = ensureContainer();
  // 元素存在时读元素；元素已被 busy 重渲染销毁时读快照（run() 进入前已快照）。
  const val = (id: string) => {
    const node = el.querySelector<HTMLInputElement | HTMLSelectElement>(id);
    if (node) return node.value.trim();
    return (snapValue(id) ?? "").trim();
  };
  const checkedVal = (id: string, fallback: boolean) => {
    const node = el.querySelector<HTMLInputElement>(id);
    if (node) return node.checked;
    return snapChecked(id) ?? fallback;
  };
  switch (action) {
    case "close":
      closeToolsCenter();
      return;
    case "finish-guide":
      localStorage.setItem("dualagent.onboarded", "1");
      activeTab = "browser";
      paint();
      return;
    case "save-browser-settings":
      await run(async () => {
        await invoke("save_browser_settings", {
          settings: {
            preferred: val("#tc-pref") || "auto",
            customPath: val("#tc-custom-path") || null,
            webviewFallback: checkedVal("#tc-webview-fallback", true),
          },
        });
        cache.settings = await invoke("get_browser_settings");
      });
      return;
    case "open-external-login": {
      const uuid = val("#tc-login-account");
      const msg = el.querySelector("#tc-browser-msg");
      try {
        const text = await invoke<string>("open_external_login", {
          accountUuid: uuid || null,
          url: "https://www.meta.ai/",
        });
        if (msg) msg.textContent = text;
      } catch (err) {
        if (msg) msg.textContent = `打开失败：${String(err)}`;
      }
      return;
    }
    case "detect-proxy":
      await run(async () => {
        cache.sysProxy = await invoke("detect_system_proxy");
      });
      return;
    case "run-diag":
      await run(async () => {
        const uuid = val("#tc-diag-account");
        const acc = accounts().find((a) => a.uuid === uuid);
        cache.diags = await invoke("run_network_diagnostics", {
          proxyUrl: acc ? ((acc.proxyUrl as string | null) ?? null) : null,
        });
      });
      return;
    case "bridge-init":
      await run(async () => {
        cache.bridge = await invoke("bridge_local_init", { lanIp: val("#tc-lan-ip") || null });
        cache.clis = await invoke("detect_local_clis");
      });
      return;
    case "bridge-start":
      await run(async () => {
        cache.bridge = await invoke("bridge_local_start");
      });
      return;
    case "bridge-stop":
      await run(async () => {
        cache.bridge = await invoke("bridge_local_stop");
      });
      return;
    case "bridge-restart":
      await run(async () => {
        cache.bridge = await invoke("bridge_local_restart");
      });
      return;
    case "bridge-pairing":
      await run(async () => {
        cache.pairing = await invoke("bridge_local_pairing", {
          label: val("#tc-pair-label") || "iPhone",
          allowAccountLogin: checkedVal("#tc-pair-allow-login", false),
        });
        cache.devices = await invoke("bridge_local_devices").catch(() => []);
      });
      return;
    case "copy-pairing": {
      const text = String((cache.pairing as AnyRecord | null)?.pairing ?? "");
      const msg = el.querySelector("#tc-pair-msg");
      if (!text) return;
      try {
        await navigator.clipboard.writeText(text);
        if (msg) msg.textContent = "配对串已复制（5 分钟内有效）。";
      } catch {
        if (msg) msg.textContent = "自动复制失败，请手动选中上方配对串复制。";
      }
      return;
    }
    case "bridge-revoke":
      await run(async () => {
        cache.devices = await invoke("bridge_local_devices");
        cache.devices = await invoke("bridge_local_revoke_device", { deviceId: node.dataset.tcId ?? "" });
      });
      return;
    default:
      return;
  }
}

export async function openToolsCenter(tab?: TabId): Promise<void> {
  if (tab) activeTab = tab;
  else if (localStorage.getItem("dualagent.onboarded") !== "1") activeTab = "guide";
  ensureContainer();
  busy = true;
  paint();
  try {
    await loadAll();
    cache.devices = await invoke("bridge_local_devices").catch(() => []);
  } finally {
    busy = false;
    paint();
  }
}

export function closeToolsCenter(): void {
  if (container) container.innerHTML = "";
}

export function maybeShowFirstRunGuide(): void {
  if (localStorage.getItem("dualagent.onboarded") !== "1") {
    void openToolsCenter("guide");
  }
}
