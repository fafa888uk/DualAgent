// DualAgent changes. See the repository LICENSE and NOTICE.
import { invoke } from "@tauri-apps/api/core";
import type { ManagerSnapshot } from "./types";
import "./codex.css";

type Named = { id: string; name: string; engine?: "codex" | "muse"; worktrees?: boolean };
type LoginStatus = { state: string; verificationUrl?: string; userCode?: string };
type PanelMode = "develop" | "projects" | "tasks" | "quota";
type Info = { accounts: Named[]; projects: Named[] };
type Job = { id: string; account: string; project: string; branch?: string; thread?: string; state: string; time: string; dependsOn?: string[] };
type JobEvent = { sequence: number; kind: string; text: string };
type QuotaWindow = { usedPercent: number; resetsAt?: number | null; windowDurationMins?: number | null };
type Quota = {
  limitId?: string;
  limitName?: string | null;
  primary?: QuotaWindow | null;
  secondary?: QuotaWindow | null;
  credits?: { hasCredits?: boolean; unlimited?: boolean; balance?: string | null } | null;
};
type Model = { model: string; displayName: string; supportedReasoningEfforts: { reasoningEffort: string }[] };
type Account = {
  account: { email: string; planType: string } | null;
  engine?: string;
  checkedAt?: string;
  models?: Model[];
  modelsError?: string;
  limits?: {
    rateLimits?: Quota;
    rateLimitsByLimitId?: Record<string, Quota> | null;
    rateLimitResetCredits?: { availableCount: number } | null;
  };
  limitsError?: string;
};

const stateLabels: Record<string, string> = {
  queued: "排队中", running: "运行中", completed: "已完成", failed: "失败", cancelled: "已取消",
  interrupted: "已中断", timedOut: "已超时",
};

function node<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  if (text) element.textContent = text;
  return element;
}

function label(text: string, control: HTMLElement): HTMLLabelElement {
  const element = node("label", text);
  element.append(control);
  return element;
}

function button(text: string): HTMLButtonElement {
  const element = node("button", text);
  element.type = "button";
  return element;
}

function options(select: HTMLSelectElement, items: Named[], placeholder?: string): void {
  const prior = select.value;
  select.replaceChildren();
  if (placeholder) select.add(new Option(placeholder, ""));
  for (const item of items) select.add(new Option(item.name, item.id));
  if (items.some((item) => item.id === prior)) select.value = prior;
}

function request<T>(operation: string, id?: string, body?: object, after?: number): Promise<T> {
  return invoke<T>("codex_bridge_operation", { operation, id, body, after });
}

function quotaWindow(container: HTMLElement, title: string, window?: QuotaWindow | null): void {
  if (!window || !Number.isFinite(window.usedPercent)) {
    container.append(node("p", title + " · 暂不支持"));
    return;
  }
  const remaining = Math.min(100, Math.max(0, 100 - window.usedPercent));
  const suffix = window.windowDurationMins ? " · " + window.windowDurationMins + " 分钟" : "";
  container.append(node("p", title + suffix + " · 剩余 " + remaining + "%"));
  const bar = node("progress");
  bar.max = 100;
  bar.value = remaining;
  bar.setAttribute("aria-label", title + "剩余额度");
  container.append(bar);
  const reset = typeof window.resetsAt === "number"
    ? new Date(window.resetsAt * 1000).toLocaleString()
    : "暂不支持";
  container.append(node("small", "重置时间 " + reset));
}

class CodexPanel {
  readonly root = node("section");
  private readonly setup = node("form");
  private readonly pairing = node("input");
  private readonly scan = button("扫码连接");
  private readonly workspace = node("div");
  private readonly controls = node("section");
  private readonly account = node("select");
  private readonly project = node("select");
  private readonly model = node("select");
  private readonly effort = node("select");
  private readonly prompt = node("textarea");
  private readonly resume = node("select");
  private readonly jobs = node("select");
  private readonly dependencies = node("select");
  private readonly priority = node("input");
  private readonly quota = node("section");
  private readonly login = node("section");
  private readonly composer = node("form");
  private readonly output = node("section");
  private readonly log = node("pre");
  private readonly diff = node("pre");
  private readonly cancel = button("取消任务");
  private readonly status = node("p");
  private readonly jobStatus = node("p");
  private info?: Info;
  private models: Model[] = [];
  private selected?: string;
  private cursor = 0;
  private generation = 0;
  private accountGeneration = 0;
  private mode: PanelMode = "develop";
  private polling = false;
  private busy = false;
  private retryRestore = false;
  private pendingStart?: { key: string; id: string };
  private onMemberRegistered?: (state: ManagerSnapshot) => void;
  private onAuthorized?: () => void;
  private authorizingAccount?: string;
  private checkingAuthorization = false;

  constructor() {
    this.root.className = "da-codex";
    this.status.setAttribute("role", "status");
    this.jobStatus.setAttribute("role", "status");
    this.pairing.type = "password";
    this.pairing.required = true;
    this.pairing.autocomplete = "off";
    this.pairing.spellcheck = false;
    this.pairing.maxLength = 1024;
    const connect = node("button", "连接");
    connect.type = "submit";
    const restore = button("重新连接已配对设备");
    restore.onclick = () => void this.restore(true);
    this.setup.className = "da-card";
    this.setup.append(
      node("p", "在开发电脑生成设备连接串。配对后可登录账号、登记群成员和提交项目任务。"),
      label("设备连接串", this.pairing), connect, this.scan, restore,
    );
    this.setup.onsubmit = (event) => {
      event.preventDefault();
      const value = this.pairing.value;
      this.pairing.value = "";
      void this.pair(value);
    };
    this.scan.onclick = async () => {
      try {
        const result = await invoke<{ content: string; cancelled: boolean }>("scan_sync_qr_code");
        if (!result.cancelled) await this.pair(result.content);
      } catch (error) {
        this.status.textContent = String(error);
      }
    };

    this.controls.className = "da-card";
    const refresh = button("刷新账号与额度");
    refresh.onclick = () => void this.loadAccount();
    const authorize = button("使用 ChatGPT 登录");
    const startAuthorization = async () => {
      const id = this.account.value;
      if (!id) return;
      const generation = this.generation;
      authorize.disabled = true;
      this.login.replaceChildren(node("p", "正在申请官方授权码…"));
      try {
        const pending = await request<LoginStatus>("startLogin", id);
        if (generation !== this.generation) return;
        if (pending.verificationUrl !== "https://auth.openai.com/codex/device" || !pending.userCode) {
          throw new Error("Bridge 未返回可用的 OpenAI 官方授权信息。");
        }
        this.authorizingAccount = id;
        const open = button("打开 OpenAI 官方授权页");
        open.onclick = () => void invoke("open_external_url", { url: pending.verificationUrl }).catch((error) => {
          this.status.textContent = String(error);
        });
        this.login.replaceChildren(
          node("p", "在官方授权页完成身份验证，然后输入此设备码。"),
          node("code", pending.userCode),
          open,
        );
      } catch (error) {
        if (generation === this.generation) this.login.replaceChildren(node("p", String(error)));
      } finally {
        authorize.disabled = false;
      }
    };
    authorize.onclick = () => void startAuthorization();
    const addAccount = button("新增 Codex 账号");
    addAccount.dataset.codexNewAccount = "true";
    const accountForm = node("form");
    const alias = node("input");
    alias.required = true;
    alias.maxLength = 50;
    const addAndAuthorize = node("button", "创建并打开官方授权流程");
    addAndAuthorize.type = "submit";
    accountForm.hidden = true;
    accountForm.append(label("账号备注", alias), addAndAuthorize);
    addAccount.onclick = () => {
      if (!this.info) {
        this.status.textContent = "请先连接拥有账号授权权限的开发设备。";
        return;
      }
      accountForm.hidden = false;
      alias.focus();
    };
    accountForm.onsubmit = async (event) => {
      event.preventDefault();
      if (!this.info || !alias.value.trim()) return;
      const generation = this.generation;
      addAndAuthorize.disabled = true;
      try {
        const created = await request<Named>("addAccount", undefined, { name: alias.value.trim() });
        if (generation !== this.generation || !this.info) return;
        this.info.accounts.push(created);
        options(this.account, this.info.accounts);
        this.account.value = created.id;
        authorize.hidden = false;
        alias.value = "";
        accountForm.hidden = true;
        await startAuthorization();
      } catch (error) {
        if (generation === this.generation) this.status.textContent = String(error);
      } finally {
        addAndAuthorize.disabled = false;
      }
    };
    const disconnect = button("移除本机连接");
    disconnect.onclick = async () => {
      try {
        await invoke("forget_codex_bridge");
        this.generation++;
        this.accountGeneration++;
        this.info = undefined;
        this.selected = undefined;
        this.cursor = 0;
        this.models = [];
        this.pendingStart = undefined;
        this.retryRestore = false;
        this.authorizingAccount = undefined;
        this.login.replaceChildren();
        this.pairing.value = "";
        this.prompt.value = "";
        this.quota.replaceChildren();
        this.log.textContent = "";
        this.diff.textContent = "";
        this.jobStatus.textContent = "";
        this.status.textContent = "";
        this.visibility();
      } catch (error) {
        this.status.textContent = String(error);
      }
    };
    this.controls.append(label("开发账号", this.account), addAccount, authorize, refresh, disconnect, accountForm, this.login, this.quota);
    this.account.onchange = () => {
      authorize.hidden = this.info?.accounts.find((item) => item.id === this.account.value)?.engine === "muse";
      this.updateResume([]);
      void this.refreshJobs();
      void this.loadAccount();
    };
    this.project.onchange = () => void this.refreshJobs();
    this.model.onchange = () => this.updateEffort();

    this.prompt.required = true;
    this.prompt.maxLength = 10000;
    this.prompt.rows = 4;
    this.dependencies.multiple = true;
    this.dependencies.size = 3;
    this.priority.type = "number";
    this.priority.min = "-10";
    this.priority.max = "10";
    this.priority.value = "0";
    const submit = node("button", "发送开发任务");
    submit.type = "submit";
    const register = button("登记为项目群成员");
    register.onclick = async () => {
      if (!this.account.value || !this.project.value) return;
      register.disabled = true;
      try {
        const state = await invoke<ManagerSnapshot>("register_bridge_group_member", {
          account: this.account.value, project: this.project.value,
        });
        this.onMemberRegistered?.(state);
        this.status.textContent = "已登记，可在项目群的成员列表中选用。";
      } catch (error) {
        this.status.textContent = String(error);
      } finally {
        register.disabled = false;
      }
    };
    this.composer.className = "da-card";
    this.composer.append(
      label("开发项目", this.project), label("恢复会话", this.resume),
      label("模型", this.model), label("推理强度", this.effort),
      label("前置任务（可多选）", this.dependencies), label("优先级", this.priority),
      label("任务指令", this.prompt), submit, register,
    );
    this.composer.onsubmit = (event) => {
      event.preventDefault();
      void this.start(submit);
    };

    this.output.className = "da-card";
    const refreshTasks = button("刷新任务列表");
    refreshTasks.onclick = () => void this.refreshJobs();
    const copy = button("复制差异");
    copy.onclick = async () => {
      try {
        await navigator.clipboard.writeText(this.diff.textContent ?? "");
        this.jobStatus.textContent = "已复制差异";
      } catch {
        this.jobStatus.textContent = "无法复制差异";
      }
    };
    this.cancel.disabled = true;
    this.cancel.onclick = () => {
      const id = this.selected;
      if (!id) return;
      this.cancel.disabled = true;
      void request<Job>("cancel", id).then(() => this.poll()).catch((error) => {
        this.jobStatus.textContent = String(error);
        this.cancel.disabled = false;
      });
    };
    this.jobs.onchange = () => this.selectJob(this.jobs.value);
    this.output.append(
      label("最近任务", this.jobs), refreshTasks, this.jobStatus, this.cancel,
      node("h3", "消息和终端输出"), this.log, node("h3", "文件差异"), copy, this.diff,
    );
    this.workspace.append(this.controls, this.composer, this.output);
    this.root.append(this.setup, this.status, this.workspace);
    this.visibility();
    void this.restore(false);
    setInterval(() => {
      if (!this.root.isConnected || document.hidden || !this.info) return;
      if (this.selected && (this.mode === "develop" || this.mode === "tasks")) void this.poll();
      if (this.authorizingAccount) void this.pollAuthorization();
    }, 1500);
    setInterval(() => {
      if (this.retryRestore && !this.info && this.root.isConnected && !document.hidden) void this.restore(false);
    }, 15000);
    setInterval(() => {
      if (this.root.isConnected && !document.hidden && this.info) void this.loadAccount();
    }, 300000);
  }

  mount(container: HTMLElement, mobile: boolean, mode: PanelMode, onMemberRegistered: (state: ManagerSnapshot) => void, onAuthorized: () => void): void {
    if (mode === "tasks" && this.mode !== mode && this.info) void this.refreshJobs();
    this.mode = mode;
    this.onMemberRegistered = onMemberRegistered;
    this.onAuthorized = onAuthorized;
    this.scan.hidden = !mobile;
    this.visibility();
    if (this.root.parentElement !== container) container.append(this.root);
  }

  private async pollAuthorization(): Promise<void> {
    const id = this.authorizingAccount;
    if (!id || this.checkingAuthorization) return;
    this.checkingAuthorization = true;
    try {
      const result = await request<LoginStatus>("loginState", id);
      if (id !== this.authorizingAccount || result.state === "awaiting" || result.state === "starting") return;
      this.authorizingAccount = undefined;
      if (result.state === "completed") {
        this.account.value = id;
        this.login.replaceChildren(node("p", "OpenAI 授权已完成。"));
        await this.loadAccount();
        this.onAuthorized?.();
      } else {
        this.login.replaceChildren(node("p", "设备授权已失效或失败，请重新发起。"));
      }
    } catch (error) {
      this.status.textContent = String(error);
    } finally {
      this.checkingAuthorization = false;
    }
  }

  private visibility(): void {
    this.setup.hidden = Boolean(this.info);
    this.workspace.hidden = !this.info;
    this.controls.hidden = this.mode === "tasks";
    this.composer.hidden = this.mode === "quota" || this.mode === "tasks";
    this.output.hidden = this.mode === "quota" || this.mode === "projects";
  }

  private async pair(value: string): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    this.status.textContent = "正在连接开发设备…";
    try {
      this.connected(await invoke<Info>("pair_codex_bridge", { pairing: value }));
    } catch (error) {
      this.status.textContent = String(error);
    } finally {
      this.busy = false;
    }
  }

  private async restore(showMissing: boolean): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    try {
      const info = await invoke<Info | null>("restore_codex_bridge");
      this.retryRestore = false;
      if (info) {
        this.connected(info);
      } else if (showMissing) {
        this.status.textContent = "本机没有保存的开发设备连接。";
      }
    } catch (error) {
      const message = String(error);
      this.retryRestore = message === "无法到达 Bridge 地址，请确认手机与电脑在同一网络且 Bridge 已启动" || message === "Bridge 响应中断";
      this.status.textContent = this.retryRestore ? `${message} 将自动重连。` : message;
    } finally {
      this.busy = false;
    }
  }

  private connected(info: Info): void {
    this.info = info;
    this.retryRestore = false;
    this.generation++;
    options(this.account, info.accounts);
    options(this.project, info.projects);
    this.status.textContent = info.accounts.length ? "开发设备已连接" : "请添加或在电脑上配置开发账号";
    this.visibility();
    this.account.dispatchEvent(new Event("change"));
  }

  private async loadAccount(): Promise<void> {
    const id = this.account.value;
    const generation = ++this.accountGeneration;
    if (!id) return;
    this.quota.replaceChildren(node("p", "正在查询 Codex…"));
    this.models = [];
    options(this.model, [], "账号默认模型");
    this.updateEffort();
    try {
      const result = await request<Account>("account", id);
      if (generation !== this.accountGeneration) return;
      this.quota.replaceChildren();
      if (result.engine === "muse") {
        this.quota.append(node("p", "Muse Code 使用电脑端单独授权，登录状态及额度暂无法通过 Bridge 查询。"));
        return;
      }
      if (!result.account) {
        this.quota.append(node("p", "尚未登录。使用上方的 ChatGPT 登录，或从开发电脑发起官方授权。"));
        return;
      }
      this.quota.append(node("p", [result.account.email, result.account.planType].filter(Boolean).join(" · ")));
      if (result.checkedAt) this.quota.append(node("small", "最近同步 " + new Date(result.checkedAt).toLocaleString()));
      const buckets = Object.values(result.limits?.rateLimitsByLimitId ?? {});
      if (buckets.length === 0 && result.limits?.rateLimits) buckets.push(result.limits.rateLimits);
      if (buckets.length === 0) {
        this.quota.append(node("p", "额度暂不可用" + (result.limitsError ? " · " + result.limitsError : "")));
      }
      for (const bucket of buckets) {
        const section = node("div");
        section.append(node("h3", bucket.limitName || bucket.limitId || "Codex"));
        quotaWindow(section, "主额度窗口", bucket.primary);
        quotaWindow(section, "次额度窗口", bucket.secondary);
        const balance = bucket.credits?.unlimited
          ? "无限额"
          : bucket.credits?.balance ?? "暂不支持";
        section.append(node("p", "额外额度 " + balance));
        this.quota.append(section);
      }
      const resetCredits = result.limits?.rateLimitResetCredits?.availableCount;
      if (typeof resetCredits === "number") this.quota.append(node("p", "可用的额度重置次数 " + resetCredits));
      this.models = result.models ?? [];
      options(this.model, this.models.map((model) => ({ id: model.model, name: model.displayName || model.model })), "账号默认模型");
      this.updateEffort();
      if (result.modelsError) this.quota.append(node("p", "暂时无法列出模型 · " + result.modelsError));
    } catch (error) {
      if (generation === this.accountGeneration) this.quota.replaceChildren(node("p", String(error)));
    }
  }

  private updateEffort(): void {
    const model = this.models.find((item) => item.model === this.model.value);
    options(this.effort, (model?.supportedReasoningEfforts ?? []).map(({ reasoningEffort }) => ({
      id: reasoningEffort, name: reasoningEffort,
    })), "默认");
  }

  private updateResume(items: Job[]): void {
    const available = items.filter((item) => item.account === this.account.value && item.project === this.project.value && item.thread && item.state !== "running");
    options(this.resume, available.map((item) => ({ id: item.id, name: new Date(item.time).toLocaleString() })), "新会话");
  }

  private async refreshJobs(): Promise<void> {
    const generation = this.generation;
    try {
      const items = await request<Job[]>("list");
      if (generation !== this.generation) return;
      this.updateResume(items);
      const selectedDependencies = new Set(Array.from(this.dependencies.selectedOptions, (option) => option.value));
      options(this.dependencies, items.filter((item) => item.project === this.project.value).map((item) => ({
        id: item.id,
        name: [item.branch ?? item.id, stateLabels[item.state] ?? item.state].join(" · "),
      })));
      for (const option of this.dependencies.options) option.selected = selectedDependencies.has(option.value);
      options(this.jobs, items.map((item) => {
        const project = this.info?.projects.find((entry) => entry.id === item.project)?.name ?? item.project;
        const account = this.info?.accounts.find((entry) => entry.id === item.account)?.name ?? item.account;
        return { id: item.id, name: [project, account, item.branch, stateLabels[item.state] ?? item.state, new Date(item.time).toLocaleString()].filter(Boolean).join(" · ") };
      }), "选择任务");
      if (this.selected) this.jobs.value = this.selected;
    } catch (error) {
      if (generation === this.generation) this.jobStatus.textContent = String(error);
    }
  }

  private async start(submit: HTMLButtonElement): Promise<void> {
    if (!this.account.value || !this.project.value || !this.prompt.value.trim()) {
      this.jobStatus.textContent = "请选择账号和项目，并输入任务指令。";
      return;
    }
    const generation = this.generation;
    submit.disabled = true;
    try {
      const body = {
        account: this.account.value, project: this.project.value,
        prompt: this.prompt.value, model: this.model.value, effort: this.effort.value, resume: this.resume.value,
        priority: Number(this.priority.value),
        dependsOn: Array.from(this.dependencies.selectedOptions, (option) => option.value),
      };
      const key = JSON.stringify(body);
      if (this.pendingStart?.key !== key) {
        const random = crypto.getRandomValues(new Uint8Array(16));
        const id = Array.from(random, (byte) => byte.toString(16).padStart(2, "0")).join("");
        this.pendingStart = { key, id };
      }
      const item = await request<Job>("start", undefined, { ...body, id: this.pendingStart.id });
      if (generation !== this.generation) return;
      this.pendingStart = undefined;
      this.prompt.value = "";
      this.selectJob(item.id);
      await this.refreshJobs();
    } catch (error) {
      if (generation === this.generation) {
        this.jobStatus.textContent = String(error);
        void this.refreshJobs();
      }
    } finally {
      submit.disabled = false;
    }
  }

  private selectJob(id: string): void {
    this.selected = id || undefined;
    this.cursor = 0;
    this.log.textContent = "";
    this.diff.textContent = "";
    this.jobStatus.textContent = "";
    this.cancel.disabled = true;
    if (id) void this.poll();
  }

  private async poll(): Promise<void> {
    if (!this.selected || this.polling) return;
    const id = this.selected;
    const generation = this.generation;
    this.polling = true;
    try {
      const result = await request<{ job: Job; events: JobEvent[]; cursor: number }>("read", id, undefined, this.cursor);
      if (generation !== this.generation || id !== this.selected) return;
      const wasRunning = !this.cancel.disabled;
      this.cursor = result.cursor;
      const dependencies = result.job.dependsOn ?? [];
      const [status, branch] = [stateLabels[result.job.state] ?? result.job.state, result.job.branch];
      this.jobStatus.textContent = [status, branch, dependencies.length ? "前置任务 " + dependencies.join(", ") : ""].filter(Boolean).join(" · ");
      this.cancel.disabled = !["queued", "running"].includes(result.job.state);
      let output = "";
      for (const entry of result.events) {
        if (entry.kind === "diff") {
          this.diff.textContent = entry.text;
        } else {
          output += entry.kind === "message" ? entry.text : "\n" + entry.text;
        }
      }
      if (output) this.log.textContent = ((this.log.textContent ?? "") + output).slice(-120000);
      if (wasRunning && this.cancel.disabled) void this.refreshJobs();
    } catch (error) {
      if (generation === this.generation && id === this.selected) this.jobStatus.textContent = String(error);
    } finally {
      this.polling = false;
    }
  }
}

let panel: CodexPanel | undefined;

export function mountCodexPanel(container: HTMLElement, mobile: boolean, mode: PanelMode, onMemberRegistered: (state: ManagerSnapshot) => void, onAuthorized: () => void): void {
  panel ??= new CodexPanel();
  panel.mount(container, mobile, mode, onMemberRegistered, onAuthorized);
}
