// Platform center (v0.2.0): one-stop onboarding, group auto-init, project
// memory, task scheduler console, approval policies, build quota ledger and
// work-mode controls. Every panel talks to real Tauri commands; nothing is
// rendered from fabricated data.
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
.pc-backdrop{position:fixed;inset:0;background:rgba(10,12,20,.45);backdrop-filter:blur(14px);-webkit-backdrop-filter:blur(14px);z-index:9991;display:flex;align-items:center;justify-content:center}
.pc-panel{width:min(960px,96vw);max-height:92vh;overflow:auto;border-radius:20px;padding:20px 22px;background:rgba(26,28,42,.74);color:#f2f3f7;border:1px solid rgba(255,255,255,.14);box-shadow:0 24px 60px rgba(0,0,0,.45);backdrop-filter:blur(22px) saturate(1.4);-webkit-backdrop-filter:blur(22px) saturate(1.4);font-family:-apple-system,"SF Pro Text","PingFang SC",sans-serif}
.pc-head{display:flex;justify-content:space-between;align-items:center;margin-bottom:12px}
.pc-title{font-size:19px;font-weight:700}
.pc-tabs{display:flex;gap:8px;flex-wrap:wrap;margin-bottom:14px}
.pc-tab{border:1px solid rgba(255,255,255,.16);background:rgba(255,255,255,.06);color:#e8e9ef;border-radius:999px;padding:6px 14px;cursor:pointer;font-size:13px}
.pc-tab.active{background:#5e5ce6;border-color:#5e5ce6;color:#fff}
.pc-card{background:rgba(255,255,255,.05);border:1px solid rgba(255,255,255,.1);border-radius:14px;padding:14px 16px;margin-bottom:12px}
.pc-card h4{margin:0 0 8px;font-size:15px}
.pc-muted{color:#a7abb8;font-size:12.5px;line-height:1.55}
.pc-row{display:flex;gap:8px;flex-wrap:wrap;align-items:center;margin-top:10px}
.pc-btn{border:none;border-radius:10px;padding:8px 14px;background:#5e5ce6;color:#fff;cursor:pointer;font-size:13px}
.pc-btn.secondary{background:rgba(255,255,255,.12);color:#eef}
.pc-btn.danger{background:#d70015}
.pc-btn[disabled]{opacity:.5;cursor:wait}
.pc-input,.pc-select{background:rgba(0,0,0,.3);border:1px solid rgba(255,255,255,.18);color:#fff;border-radius:9px;padding:7px 10px;font-size:13px;min-width:180px}
.pc-table{width:100%;border-collapse:collapse;font-size:12.5px}
.pc-table td,.pc-table th{padding:6px 8px;border-bottom:1px solid rgba(255,255,255,.08);text-align:left;vertical-align:top}
.pc-pre{white-space:pre-wrap;word-break:break-word;background:rgba(0,0,0,.35);border-radius:10px;padding:10px;font-size:12px;max-height:260px;overflow:auto}
.pc-ok{color:#30d158}.pc-bad{color:#ff453a}.pc-warn{color:#ffd60a}
.pc-close{background:rgba(255,255,255,.1);border:none;color:#fff;width:30px;height:30px;border-radius:50%;cursor:pointer;font-size:15px}
.pc-step{display:flex;gap:10px;align-items:flex-start;margin-bottom:10px}
.pc-stepnum{width:24px;height:24px;border-radius:50%;background:#5e5ce6;color:#fff;display:flex;align-items:center;justify-content:center;font-size:13px;flex:none}
`;

type TabId = "guide" | "groups" | "memory" | "tasks" | "approval" | "quota";

let container: HTMLDivElement | null = null;
let activeTab: TabId = "guide";
let cache: AnyRecord = {};
let busy = false;

// 表单快照：与工具中心同一问题——run() 进入 busy 后 paint() 会以「加载中…」
// 替换整个面板，输入框被销毁，动作内再读表单值就会丢失用户输入。因此在
// 每次重建前把带 id 的输入控件值快照到这里，重建后回填；读取时元素不存
// 在则回退到快照。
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

function ensureContainer(): HTMLDivElement {
  if (container) return container;
  const style = document.createElement("style");
  style.textContent = STYLE;
  document.head.appendChild(style);
  container = document.createElement("div");
  document.body.appendChild(container);
  return container;
}

function agentProfiles(): AnyRecord[] {
  const state = cache.state as AnyRecord | null;
  const list = (state?.accounts as AnyRecord[] | undefined) ?? [];
  return list.map((a) => ({
    accountId: String(a.uuid ?? a.id ?? ""),
    provider: String(a.providerId ?? a.provider ?? "muse"),
    capabilities: [],
  })).filter((a) => a.accountId);
}

async function loadAll(): Promise<void> {
  const [state, workspaces, tasks, policies, audit, pools, usage, settings] = await Promise.all([
    invoke("get_manager_state").catch(() => null),
    invoke("group_list_workspaces").catch(() => []),
    invoke("scheduler_list_tasks", { projectId: null }).catch(() => []),
    invoke("approval_list_policies", { projectId: null }).catch(() => []),
    invoke("approval_list_audit", { projectId: null, limit: 50 }).catch(() => []),
    invoke("quota_list_pools").catch(() => []),
    invoke("quota_list_usage", { poolId: null }).catch(() => []),
    invoke("scheduler_get_settings").catch(() => null),
  ]);
  Object.assign(cache, { state, workspaces, tasks, policies, audit, pools, usage, settings });
  const projectId = currentProject();
  if (projectId) {
    cache.memory = await invoke("memory_list", { projectId, kind: null }).catch(() => []);
  }
}

function currentProject(): string {
  const groups = (cache.workspaces as AnyRecord[] | undefined) ?? [];
  return groups.length ? String(groups[0].projectId ?? "") : "";
}

function tabButton(id: TabId, label: string): string {
  return `<button class="pc-tab ${activeTab === id ? "active" : ""}" data-pc-tab="${id}" type="button">${label}</button>`;
}

function renderGuide(): string {
  const profiles = agentProfiles();
  const settings = (cache.settings as AnyRecord | null) ?? {};
  const groups = (cache.workspaces as AnyRecord[] | undefined) ?? [];
  return `
  <div class="pc-card"><h4>一站式配置：一共四步</h4>
    <div class="pc-step"><div class="pc-stepnum">1</div><div><b>登录账号</b>
      <div class="pc-muted">已检测到 ${profiles.length} 个账号。Codex 走官方 ChatGPT 设备授权，Muse 优先用 Chrome 外部登录（在「工具中心 → 浏览器管理」设置）。登录后系统按平台自动生成能力标签，不需要手动填配置。</div></div></div>
    <div class="pc-step"><div class="pc-stepnum">2</div><div><b>自动组队</b>
      <div class="pc-muted">到「群组」页填写项目信息并创建，系统按真实能力推荐角色（Muse 统筹/审核、Codex 开发），并生成记忆空间、任务池、审批策略与文件索引。</div></div></div>
    <div class="pc-step"><div class="pc-stepnum">3</div><div><b>绑定项目</b>
      <div class="pc-muted">创建群组时填写 GitHub 仓库（owner/repo）与本地路径即完成绑定；当前已绑定 ${groups.length} 个群组工作区。</div></div></div>
    <div class="pc-step"><div class="pc-stepnum">4</div><div><b>启动任务</b>
      <div class="pc-muted">到「任务」页输入一个总任务，系统按流水线模板拆解并自动分配。成员开始任务前必须先领取上下文包（调度器强制校验）。</div></div></div>
  </div>
  <div class="pc-card"><h4>工作模式</h4>
    <div class="pc-muted">当前模式：<b>${esc(settings.mode ?? "smart")}</b>${settings.emergencyStopped ? ' · <span class="pc-bad">紧急停止已激活</span>' : ""}。手动模式全程人工推进；智能协同（默认）自动分配但由人启动；自动执行（无人值守）会按审批策略自动推进低风险任务。最终成果模式开启后，日常进度不再打扰，只推送完成、异常、安全验证与验收报告。</div>
    <div class="pc-row">
      <select id="pc-mode" class="pc-select">
        <option value="manual" ${settings.mode === "manual" ? "selected" : ""}>手动模式</option>
        <option value="smart" ${settings.mode === "smart" ? "selected" : ""}>智能协同（默认）</option>
        <option value="auto" ${settings.mode === "auto" ? "selected" : ""}>自动执行（无人值守）</option>
      </select>
      <label class="pc-muted"><input type="checkbox" id="pc-final-only" ${settings.finalResultsOnly ? "checked" : ""}> 最终成果模式</label>
      <button class="pc-btn" data-pc-action="set-mode" type="button">保存模式</button>
      <button class="pc-btn danger" data-pc-action="emergency-stop" type="button">紧急停止全部任务</button>
      <button class="pc-btn secondary" data-pc-action="clear-stop" type="button">解除紧急停止</button>
    </div>
  </div>`;
}

function renderGroups(): string {
  const groups = (cache.workspaces as AnyRecord[] | undefined) ?? [];
  const rows = groups.map((g) => {
    const roles = ((g.roleAssignments as AnyRecord[]) ?? [])
      .map((r) => `${esc(r.accountId)} → ${esc(r.role)}`).join("；");
    return `<tr><td>${esc(g.projectName)}</td><td>${esc(g.repoBinding ?? "未绑定")}</td><td>${roles || "—"}</td><td>${((g.fileIndex as unknown[]) ?? []).length} 个文件</td></tr>`;
  }).join("");
  return `
  <div class="pc-card"><h4>创建群组并自动初始化</h4>
    <div class="pc-muted">提交后自动生成：项目记忆空间、任务池、能力与权限矩阵、默认审批策略、工作日志与交接记录区、仓库文件索引、GitHub 仓库绑定、编译配置（GitHub Actions 免费 Runner）。成员使用当前已登录账号（${agentProfiles().length} 个）。</div>
    <div class="pc-row">
      <input id="pc-g-name" class="pc-input" placeholder="项目名称，如 紫序 LilaShift">
      <input id="pc-g-repo" class="pc-input" placeholder="GitHub 仓库 owner/repo（可选）">
      <input id="pc-g-path" class="pc-input" placeholder="本地仓库路径（可选，用于文件索引）">
      <button class="pc-btn" data-pc-action="group-init" type="button">创建并自动组队</button>
    </div>
    <div id="pc-group-result" class="pc-muted"></div>
  </div>
  <div class="pc-card"><h4>已有群组工作区</h4>
    ${rows ? `<table class="pc-table"><tr><th>项目</th><th>仓库</th><th>角色分配</th><th>文件索引</th></tr>${rows}</table>` : '<div class="pc-muted">暂无群组工作区。</div>'}
  </div>`;
}

function renderMemory(): string {
  const projectId = currentProject();
  const entries = (cache.memory as AnyRecord[] | undefined) ?? [];
  const rows = entries.map((e) => `<tr><td>${esc(e.kind)}</td><td>${esc(e.title)}</td><td>v${esc(e.version)} · seq ${esc(e.seq)}${e.conflicted ? ' · <span class="pc-warn">冲突</span>' : ""}</td><td>${esc(e.author)}</td></tr>`).join("");
  return `
  <div class="pc-card"><h4>项目共享记忆 ${projectId ? `· ${esc(projectId)}` : ""}</h4>
    ${projectId ? `<div class="pc-muted">新成员领取任务前，先为其生成上下文包：</div>
    <div class="pc-row">
      <input id="pc-m-agent" class="pc-input" placeholder="成员账号 id">
      <input id="pc-m-task" class="pc-input" placeholder="任务 id（可选）">
      <input id="pc-m-query" class="pc-input" placeholder="检索关键词（可选）">
      <button class="pc-btn" data-pc-action="context-pack" type="button">生成上下文包</button>
      <button class="pc-btn secondary" data-pc-action="export-memory" type="button">导出 Markdown</button>
    </div>
    <div id="pc-pack-result"></div>
    <table class="pc-table"><tr><th>类型</th><th>标题</th><th>版本</th><th>作者</th></tr>${rows || '<tr><td colspan="4" class="pc-muted">暂无记忆条目</td></tr>'}</table>` : '<div class="pc-muted">先在「群组」页创建项目，记忆空间会随群组自动生成。</div>'}
  </div>
  <div class="pc-card"><h4>写入记忆条目</h4>
    <div class="pc-row">
      <select id="pc-m-kind" class="pc-select"><option>goal</option><option>requirement</option><option>version</option><option>architecture</option><option>known_error</option><option>attempted_fix</option><option>test_result</option><option>build_result</option><option>review</option><option>next_step</option><option>knowledge</option><option>note</option></select>
      <input id="pc-m-title" class="pc-input" placeholder="标题">
    </div>
    <div class="pc-row"><input id="pc-m-body" class="pc-input" style="min-width:420px" placeholder="内容">
    <button class="pc-btn" data-pc-action="memory-upsert" type="button">写入</button></div>
  </div>`;
}

function renderTasks(): string {
  const tasks = (cache.tasks as AnyRecord[] | undefined) ?? [];
  const rows = tasks.map((t) => `<tr><td>${esc(t.title)}</td><td>${esc(t.requiredCapability)}</td><td>${esc(t.status)}</td><td>${esc(t.assignee ?? "未分配")}</td><td>${((t.evidence as unknown[]) ?? []).length} 条</td>
    <td><button class="pc-btn secondary" data-pc-action="task-start" data-pc-id="${esc(t.id)}" type="button">开始</button>
    <button class="pc-btn secondary" data-pc-action="task-pause" data-pc-id="${esc(t.id)}" type="button">暂停</button>
    <button class="pc-btn secondary" data-pc-action="task-cancel" data-pc-id="${esc(t.id)}" type="button">取消</button></td></tr>`).join("");
  return `
  <div class="pc-card"><h4>发布总任务（模板拆解）</h4>
    <div class="pc-muted">按流水线模板拆解为 分析 → 开发 → 界面 → 审核 → 测试 → 构建（→ 发布），子任务带依赖链自动分配。这是模板化拆解，不是 AI 语义拆解。</div>
    <div class="pc-row">
      <input id="pc-t-master" class="pc-input" style="min-width:320px" placeholder="总任务，如：检查当前所有问题并修复">
      <label class="pc-muted"><input type="checkbox" id="pc-t-release"> 含发布阶段</label>
      <button class="pc-btn" data-pc-action="decompose" type="button">拆解并自动分配</button>
      <button class="pc-btn secondary" data-pc-action="auto-assign" type="button">重新自动分配</button>
      <button class="pc-btn secondary" data-pc-action="reclaim" type="button">回收超时租约</button>
    </div>
  </div>
  <div class="pc-card"><h4>任务池</h4>
    <table class="pc-table"><tr><th>任务</th><th>能力</th><th>状态</th><th>责任人</th><th>证据</th><th>操作</th></tr>${rows || '<tr><td colspan="6" class="pc-muted">暂无任务</td></tr>'}</table>
    <div class="pc-muted">开始任务前必须先在「记忆」页为责任人生成上下文包并在此登记：<input id="pc-t-grant-task" class="pc-input" placeholder="任务 id"> <input id="pc-t-grant-pack" class="pc-input" placeholder="上下文包 id"> <button class="pc-btn secondary" data-pc-action="grant" type="button">登记上下文包</button></div>
  </div>`;
}

function renderApproval(): string {
  const policies = (cache.policies as AnyRecord[] | undefined) ?? [];
  const audit = (cache.audit as AnyRecord[] | undefined) ?? [];
  const pRows = policies.map((p) => `<tr><td>${esc(p.projectId)}</td><td>${((p.allowedOperations as string[]) ?? []).join(", ")}</td><td>${esc(p.maxRisk)}</td><td>${p.enabled ? '<span class="pc-ok">生效</span>' : '<span class="pc-bad">已撤销</span>'}</td>
    <td><button class="pc-btn secondary" data-pc-action="revoke-policy" data-pc-id="${esc(p.id)}" type="button">撤销</button></td></tr>`).join("");
  const aRows = audit.slice(0, 20).map((a) => `<tr><td>${esc(a.operation)}</td><td>${esc(a.object)}</td><td>${esc(a.requester)}</td><td>${esc(a.approver)}</td><td>${esc(a.result)}</td></tr>`).join("");
  return `
  <div class="pc-card"><h4>审批策略（一次配置，持续生效）</h4>
    <div class="pc-muted">低风险白名单操作自动通过并写审计；删仓库、改账号安全、扩权限、产生费用、导出密钥永远人工确认，策略无法白名单化。平台原生审批（GitHub 保护规则、系统弹窗）不会被绕过。</div>
    <div class="pc-row"><button class="pc-btn" data-pc-action="ensure-policy" type="button">为当前项目启用默认策略</button></div>
    <table class="pc-table"><tr><th>项目</th><th>白名单</th><th>最高风险</th><th>状态</th><th></th></tr>${pRows || '<tr><td colspan="5" class="pc-muted">暂无策略</td></tr>'}</table>
  </div>
  <div class="pc-card"><h4>审批试算与审计记录</h4>
    <div class="pc-row">
      <select id="pc-a-op" class="pc-select"><option>edit_code</option><option>read_code</option><option>local_test</option><option>git_push_branch</option><option>free_ci_build</option><option>release_per_policy</option><option>delete_repository</option><option>paid_spend</option></select>
      <input id="pc-a-object" class="pc-input" placeholder="操作对象，如 src/main.ts">
      <button class="pc-btn secondary" data-pc-action="decide" type="button">试算审批</button>
      <span id="pc-a-result"></span>
    </div>
    <table class="pc-table"><tr><th>操作</th><th>对象</th><th>申请者</th><th>审批者</th><th>结果</th></tr>${aRows || '<tr><td colspan="5" class="pc-muted">暂无审计记录</td></tr>'}</table>
  </div>`;
}

function renderQuota(): string {
  const pools = (cache.pools as AnyRecord[] | undefined) ?? [];
  const usage = (cache.usage as AnyRecord[] | undefined) ?? [];
  const pRows = pools.map((p) => `<tr><td>${esc(p.provider)}</td><td>${p.monthlyBudgetMinutes ? `${esc(p.monthlyBudgetMinutes)} 分钟/月` : "不设上限"}</td><td>${esc(p.note)}</td></tr>`).join("");
  const uRows = usage.map((u) => `<tr><td>${esc(u.poolId)}</td><td>${esc(u.project)}</td><td>${esc(u.minutes)} 分钟</td><td>${esc(u.month)}</td><td>${esc(u.source)}</td></tr>`).join("");
  return `
  <div class="pc-card"><h4>免费编译额度台账（全局）</h4>
    <div class="pc-muted">台账只记录本机已知用量：本应用发起的构建自动回写，其他项目（如紫序 LilaShift）占用需手工登记。平台没有公开的实时额度 API，台账不伪造实时数字；发起构建前先用下方校验，超额会阻止并说明原因。</div>
    <table class="pc-table"><tr><th>平台</th><th>预算</th><th>说明</th></tr>${pRows}</table>
    <div class="pc-row">
      <select id="pc-q-pool" class="pc-select">${pools.map((p) => `<option value="${esc(p.id)}">${esc(p.id)}</option>`).join("")}</select>
      <input id="pc-q-project" class="pc-input" placeholder="项目名，如 DualAgent / LilaShift">
      <input id="pc-q-min" class="pc-input" placeholder="分钟数" style="min-width:90px">
      <button class="pc-btn secondary" data-pc-action="quota-check" type="button">构建前校验</button>
      <button class="pc-btn secondary" data-pc-action="quota-record" type="button">登记占用</button>
      <span id="pc-q-result"></span>
    </div>
    <table class="pc-table"><tr><th>额度池</th><th>项目</th><th>用量</th><th>月份</th><th>来源</th></tr>${uRows || '<tr><td colspan="5" class="pc-muted">暂无用量记录</td></tr>'}</table>
  </div>`;
}

function paint(): void {
  const el = ensureContainer();
  // 重建前先快照当前表单值，重建后回填，避免未保存输入被销毁。
  snapshotForm();
  const body = activeTab === "guide" ? renderGuide()
    : activeTab === "groups" ? renderGroups()
    : activeTab === "memory" ? renderMemory()
    : activeTab === "tasks" ? renderTasks()
    : activeTab === "approval" ? renderApproval()
    : renderQuota();
  el.innerHTML = `<div class="pc-backdrop"><div class="pc-panel">
    <div class="pc-head"><div class="pc-title">协同平台 · v0.2.0</div><button class="pc-close" data-pc-action="close" type="button">✕</button></div>
    <div class="pc-tabs">${tabButton("guide", "首次引导")}${tabButton("groups", "群组")}${tabButton("memory", "项目记忆")}${tabButton("tasks", "任务")}${tabButton("approval", "自动审批")}${tabButton("quota", "编译额度")}</div>
    ${busy ? '<div class="pc-muted">加载中…</div>' : body}
  </div></div>`;
  bind();
  restoreForm();
}

function val(sel: string): string {
  const node = container?.querySelector(sel) as HTMLInputElement | null;
  if (node) return node.value.trim();
  // 元素已被 busy 重渲染销毁时读快照（run() 进入前已快照）。
  return (formSnap[sel.replace(/^#/, "")]?.value ?? "").trim();
}

function fieldValue(sel: string, fallback: string): string {
  const node = container?.querySelector(sel) as HTMLSelectElement | HTMLInputElement | null;
  if (node) return node.value;
  return formSnap[sel.replace(/^#/, "")]?.value ?? fallback;
}

function fieldChecked(sel: string, fallback: boolean): boolean {
  const node = container?.querySelector(sel) as HTMLInputElement | null;
  if (node) return node.checked;
  return formSnap[sel.replace(/^#/, "")]?.checked ?? fallback;
}

async function run(fn: () => Promise<void>): Promise<void> {
  // 进入 busy 重渲染前先锁定表单参数，fn() 执行时从快照读取。
  snapshotForm();
  busy = true;
  paint();
  try {
    await fn();
  } catch (err) {
    alert(`操作失败：${String(err)}`);
  } finally {
    busy = false;
    paint();
  }
}

function bind(): void {
  container?.querySelectorAll("[data-pc-tab]").forEach((node) => {
    node.addEventListener("click", () => {
      activeTab = (node as HTMLElement).dataset.pcTab as TabId;
      paint();
    });
  });
  container?.querySelectorAll("[data-pc-action]").forEach((node) => {
    node.addEventListener("click", () => {
      void handleAction((node as HTMLElement).dataset.pcAction ?? "", node as HTMLElement);
    });
  });
}

async function handleAction(action: string, node: HTMLElement): Promise<void> {
  const projectId = currentProject();
  switch (action) {
    case "close":
      if (container) container.innerHTML = "";
      return;
    case "set-mode":
      await run(async () => {
        const mode = fieldValue("#pc-mode", "smart");
        const finalOnly = fieldChecked("#pc-final-only", false);
        cache.settings = await invoke("scheduler_set_mode", { mode, finalResultsOnly: finalOnly });
      });
      return;
    case "emergency-stop":
      await run(async () => {
        await invoke("scheduler_emergency_stop", { actor: "user" });
        cache.settings = await invoke("scheduler_get_settings");
      });
      return;
    case "clear-stop":
      await run(async () => {
        await invoke("scheduler_clear_emergency_stop");
        cache.settings = await invoke("scheduler_get_settings");
      });
      return;
    case "group-init": {
      const name = val("#pc-g-name");
      if (!name) { alert("请填写项目名称"); return; }
      const slug = name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "project";
      await run(async () => {
        const ws = await invoke("group_init_workspace", {
          input: {
            groupId: `group-${slug}`,
            projectId: `proj-${slug}`,
            projectName: name,
            repoBinding: val("#pc-g-repo") || null,
            localPath: val("#pc-g-path") || null,
            members: agentProfiles(),
          },
        });
        cache.workspaces = await invoke("group_list_workspaces").catch(() => [ws]);
        activeTab = "groups";
      });
      return;
    }
    case "context-pack": {
      const agent = val("#pc-m-agent");
      if (!agent) { alert("请填写成员账号 id"); return; }
      const pack = await invoke("memory_context_pack", {
        projectId, agentId: agent, taskId: val("#pc-m-task") || null, query: val("#pc-m-query") || null,
      }).catch((e) => { alert(String(e)); return null; });
      const target = container?.querySelector("#pc-pack-result");
      if (pack && target) {
        const p = pack as AnyRecord;
        target.innerHTML = `<div class="pc-pre">上下文包 id：${esc(p.packId)}\n水位 seq：${esc(p.watermarkSeq)}\n摘要：\n${esc(p.summary)}\n条目数：${((p.entries as unknown[]) ?? []).length}</div>`;
      }
      return;
    }
    case "export-memory": {
      const md = await invoke("memory_export_markdown", { projectId }).catch(() => "");
      const target = container?.querySelector("#pc-pack-result");
      if (target) target.innerHTML = `<div class="pc-pre">${esc(md)}</div>`;
      return;
    }
    case "memory-upsert": {
      if (!projectId) { alert("先创建群组项目"); return; }
      await run(async () => {
        await invoke("memory_upsert", {
          entry: {
            id: "", projectId, kind: fieldValue("#pc-m-kind", "note"),
            title: val("#pc-m-title"), body: val("#pc-m-body"), tags: [], author: "user",
            sourceTaskId: null, seq: 0, version: 0, updatedAtMs: 0, deleted: false, sensitive: false, conflicted: false,
          },
          baseVersion: null,
        });
        cache.memory = await invoke("memory_list", { projectId, kind: null }).catch(() => []);
      });
      return;
    }
    case "decompose": {
      if (!projectId) { alert("先创建群组项目"); return; }
      await run(async () => {
        cache.tasks = await invoke("scheduler_decompose", {
          projectId, groupId: null, masterTitle: val("#pc-t-master") || "未命名总任务",
          description: "", projectType: "app",
          includeRelease: fieldChecked("#pc-t-release", false),
          agents: agentProfiles(),
        });
        cache.tasks = await invoke("scheduler_list_tasks", { projectId: null }).catch(() => cache.tasks);
      });
      return;
    }
    case "auto-assign":
      await run(async () => {
        await invoke("scheduler_auto_assign", { agents: agentProfiles() });
        cache.tasks = await invoke("scheduler_list_tasks", { projectId: null }).catch(() => []);
      });
      return;
    case "reclaim":
      await run(async () => {
        await invoke("scheduler_reclaim");
        cache.tasks = await invoke("scheduler_list_tasks", { projectId: null }).catch(() => []);
      });
      return;
    case "grant": {
      const taskId = val("#pc-t-grant-task");
      const packId = val("#pc-t-grant-pack");
      const task = ((cache.tasks as AnyRecord[]) ?? []).find((t) => t.id === taskId);
      if (!task || !packId) { alert("请填写有效的任务 id 与上下文包 id"); return; }
      await run(async () => {
        await invoke("scheduler_grant_context", { taskId, agentId: String(task.assignee ?? ""), packId });
      });
      return;
    }
    case "task-start":
    case "task-pause":
    case "task-cancel": {
      const to = action === "task-start" ? "running" : action === "task-pause" ? "paused" : "cancelled";
      await run(async () => {
        await invoke("scheduler_transition", { taskId: node.dataset.pcId ?? "", to, actor: "user", detail: "" });
        cache.tasks = await invoke("scheduler_list_tasks", { projectId: null }).catch(() => []);
      });
      return;
    }
    case "ensure-policy": {
      if (!projectId) { alert("先创建群组项目"); return; }
      await run(async () => {
        await invoke("approval_ensure_default_policy", { projectId });
        cache.policies = await invoke("approval_list_policies", { projectId: null }).catch(() => []);
      });
      return;
    }
    case "revoke-policy":
      await run(async () => {
        await invoke("approval_revoke_policy", { policyId: node.dataset.pcId ?? "" });
        cache.policies = await invoke("approval_list_policies", { projectId: null }).catch(() => []);
      });
      return;
    case "decide": {
      if (!projectId) { alert("先创建群组项目"); return; }
      const profiles = agentProfiles();
      const decision = await invoke("approval_decide", {
        projectId, accountId: String(profiles[0]?.accountId ?? "user"),
        operation: (container?.querySelector("#pc-a-op") as HTMLSelectElement)?.value ?? "edit_code",
        object: val("#pc-a-object") || "-",
      }).catch((e) => { alert(String(e)); return null; });
      const target = container?.querySelector("#pc-a-result");
      if (decision && target) {
        const d = decision as AnyRecord;
        target.innerHTML = `<span class="${d.outcome === "auto_approved" ? "pc-ok" : "pc-warn"}">${esc(d.outcome)}：${esc(d.reason)}</span>`;
      }
      cache.audit = await invoke("approval_list_audit", { projectId: null, limit: 50 }).catch(() => cache.audit);
      return;
    }
    case "quota-check":
    case "quota-record": {
      const poolId = (container?.querySelector("#pc-q-pool") as HTMLSelectElement)?.value ?? "";
      const project = val("#pc-q-project") || "DualAgent";
      const minutes = Number(val("#pc-q-min") || "0");
      if (action === "quota-check") {
        const check = await invoke("quota_check", { poolId, project, estimatedMinutes: minutes }).catch((e) => { alert(String(e)); return null; });
        const target = container?.querySelector("#pc-q-result");
        if (check && target) {
          const c = check as AnyRecord;
          target.innerHTML = `<span class="${c.allowed ? "pc-ok" : "pc-bad"}">${esc(c.reason)}</span>`;
        }
      } else {
        await run(async () => {
          await invoke("quota_record_usage", { poolId, project, minutes, source: "manual", buildRef: "" });
          cache.usage = await invoke("quota_list_usage", { poolId: null }).catch(() => []);
        });
      }
      return;
    }
    default:
      return;
  }
}

export async function openPlatformCenter(tab?: TabId): Promise<void> {
  if (tab) activeTab = tab;
  ensureContainer();
  busy = true;
  paint();
  try {
    await loadAll();
  } finally {
    busy = false;
    paint();
  }
}

export function closePlatformCenter(): void {
  if (container) container.innerHTML = "";
}
