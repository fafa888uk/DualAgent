import { invoke } from "@tauri-apps/api/core";

export type View = "team"|"projects"|"tasks"|"builds";
type Member={accountId:string;provider:string;role:string};
type Project={projectId:string;projectName:string;repoBinding?:string;roleAssignments:Member[]};
type Job={id:string;title:string;status:string;assignee?:string;priority:number;dependsOn:string[];evidence:string[];events:{kind:string;detail:string}[]};
type Memory={kind:string;title:string;body:string;deleted:boolean;sensitive:boolean};
type GitRow={title?:string;status?:string;date?:string;branch?:string;assets?:string[];number?:number};
const names={team:"开发团队",projects:"项目管理",tasks:"任务中心",builds:"编译中心"};
const states:Record<string,string>={queued:"等待",assigned:"已分配",running:"执行中",review:"审核中",blocked:"阻塞",failed:"失败",done:"已完成",paused:"已暂停",cancelled:"已取消"};
const node=<K extends keyof HTMLElementTagNameMap>(k:K,text="")=>{const n=document.createElement(k);n.textContent=text;return n;};
const btn=(t:string,click:()=>void)=>{const b=node("button",t);b.type="button";b.className="mini-btn";b.onclick=click;return b;};
function note(t:string){return node("p",t)}
function row(title:string,sub:string){const n=node("article");n.append(node("strong",title),node("small",sub));return n}
export class Inspector {
 readonly root=node("div");private serial=0;private project="";private projects:Project[]=[];
 private jobs:Job[]=[];private records:Memory[]=[];private error="";private query="";private filter="";
 private body=node("section");private controls=node("div");private results=node("div");private remote=node("section");
 constructor(private readonly view:View, private readonly manage:(mode:View|"codex")=>void){
   this.root.className="ws-home ws-inspector";this.body.setAttribute("aria-live","polite");
   const kicker=node("div","DUALAGENT  /  WORKSPACE");kicker.className="ws-eyebrow";
   this.root.append(kicker,node("h1",names[view]),this.controls,this.body);this.controls.className="ws-controls";
 }
 async load(){const serial=++this.serial;this.body.replaceChildren(note("正在读取本机项目…"));
   try{const projects=await invoke<Project[]>("group_list_workspaces");if(serial!==this.serial)return;this.projects=projects;
     if(!projects.some(p=>p.projectId===this.project))this.project=projects[0]?.projectId??"";
     this.toolbar();await this.read();
   }catch(e){if(serial===this.serial){this.toolbar();this.body.replaceChildren(note("项目读取失败："+e),btn("重试",()=>void this.load()))}}
 }
 private toolbar(){const select=node("select");select.setAttribute("aria-label","项目");for(const p of this.projects)select.add(new Option(p.projectName||p.projectId,p.projectId));
   select.value=this.project;select.onchange=()=>{this.project=select.value;void this.read()};
   this.controls.replaceChildren(select,btn("刷新",()=>void this.load()),btn(this.view==="team"?"成员与审批设置":this.view==="tasks"?"调度与任务操作":this.view==="builds"?"编译额度台账":"项目配置",()=>this.manage(this.view)));
   if(this.view==="projects")this.controls.append(btn("Bridge 项目与会话",()=>this.manage("codex")));
 }
 private async read(){const nonce=++this.serial;this.body.replaceChildren(note("正在读取项目记录…"));this.remote.replaceChildren();this.jobs=[];this.records=[];this.error="";
   if(!this.project){this.body.replaceChildren(note("尚无已绑定的本机项目。可从项目配置或成员设置中创建工作区。"));return}
   const [jobs,mem]=await Promise.allSettled([invoke<Job[]>("scheduler_list_tasks",{projectId:this.project}),invoke<Memory[]>("memory_list",{projectId:this.project,kind:null})]);
   if(nonce!==this.serial)return;
   if(jobs.status==="fulfilled")this.jobs=jobs.value;else this.error+="任务读取失败："+String(jobs.reason)+"。";
   if(mem.status==="fulfilled")this.records=mem.value.filter(m=>!m.deleted&&!m.sensitive);else this.error+="项目记忆读取失败："+String(mem.reason)+"。";
   this.paint();
 }
 private paint(){const p=this.projects.find(g=>g.projectId===this.project);if(!p)return;
   this.body.replaceChildren();if(this.error)this.body.append(note(this.error));
   if(this.view==="tasks"){const input=node("input");input.type="search";input.placeholder="按任务、负责人或 ID 搜索";input.setAttribute("aria-label",input.placeholder);input.value=this.query;input.oninput=()=>{this.query=input.value;this.taskRows()};
     const select=node("select");select.setAttribute("aria-label","任务状态");select.add(new Option("全部状态",""));for(const [k,v] of Object.entries(states))select.add(new Option(v,k));select.value=this.filter;select.onchange=()=>{this.filter=select.value;this.taskRows()};
     this.body.append(input,select,this.results);this.taskRows();return;}
   if(this.view==="team"){this.body.append(node("h2","团队成员"));
     if(!p.roleAssignments?.length)this.body.append(note("尚无已分配角色的成员。"));
     for(const m of p.roleAssignments??[]){const jobs=this.jobs.filter(j=>j.assignee===m.accountId && j.status==="running");this.body.append(row(m.accountId,(m.provider||"未知服务")+" · "+(m.role||"角色未知")+" · 在线状态未知"),note(jobs.map(j=>j.title).join(" / ")||"暂无执行记录"));}
     this.notes(["handover","review","goal","next_step"],"协作与交接");return;}
   this.body.append(row(p.projectName||p.projectId,"绑定仓库："+(p.repoBinding||"未绑定")));
   if(this.view==="projects"){this.notes(["version","branch_pr","task_active"],"项目记录");this.body.append(node("h2","当前任务"));this.body.append(note(this.jobs.filter(j=>["running","assigned","review"].includes(j.status)).map(j=>j.title).join(" · ")||"暂无记录"));}
   this.notes(["build_result","test_result"],"构建与测试记录");
   if(p.repoBinding){this.body.append(this.remote);this.remote.replaceChildren(node("h2","GitHub 公开数据"),note("手动读取绑定仓库的分支、PR、Issue、构建、发布与安装包名称。不发送账号凭证；私有仓库会显示读取限制。"),btn("读取 GitHub",()=>void this.github()));}
 }
 private notes(kinds:string[],title:string){this.body.append(node("h2",title));const rows=this.records.filter(m=>kinds.includes(m.kind)).slice(-15).reverse();
   if(!rows.length)this.body.append(note("暂无可显示的记录。"));for(const m of rows)this.body.append(row(m.title,m.body));}
 private taskRows(){this.results.replaceChildren();const q=this.query.trim().toLowerCase();const jobs=this.jobs.filter(j=>(!this.filter||this.filter===j.status)&&[j.title,j.id,j.assignee].some(t=>(t??"").toLowerCase().includes(q)));
   if(!jobs.length)this.results.append(note("没有匹配的任务记录。"));
   for(const job of jobs){const card=node("details");const summary=node("summary",job.title+" · "+(states[job.status]??job.status));card.append(summary,note((job.assignee||"未分配")+" · 优先级 "+job.priority),note("依赖："+(job.dependsOn.join("、")||"无")),note("交付："+(job.evidence.join("、")||"未提交")),node("h3","历史记录"));
     for(const e of job.events)card.append(row(e.kind,e.detail));this.results.append(card);}
 }
 private async github(){const s=++this.serial;this.remote.replaceChildren(note("正在读取 GitHub…"));const sections=[["repository","默认分支"],["pulls","最近 PR"],["issues","最近公开条目中的 Issue"],["builds","最近构建"],["releases","发布与安装包"]];
   const nodes=await Promise.all(sections.map(async ([section,title])=>{const el=node("div");el.append(node("h3",title));try{
     if(section==="repository"){const meta=await invoke<{branch?:string}>("workspace_github_read",{projectId:this.project,section});el.append(note(meta.branch||"未知"));}else{
     const rows=await invoke<GitRow[]>("workspace_github_read",{projectId:this.project,section});if(!rows.length)el.append(note("本次返回中没有记录。"));
     for(const r of rows)el.append(row((r.number?"#"+r.number+" ":"")+(r.title||"标题未知"),[r.status,r.branch,r.date,...(r.assets??[])].filter(Boolean).join(" · ")));}}
     catch(e){el.append(note("未知 · "+String(e)))}return el;}));
   if(s===this.serial)this.remote.replaceChildren(...nodes,btn("重新读取 GitHub",()=>void this.github()));
 }
 dispose(){this.serial++;this.root.remove();}
}
