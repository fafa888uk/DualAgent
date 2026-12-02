// Runs the shipped renderer against a deterministic, in-memory IPC fixture.
// Not a native Bridge, device, account, network, or sustained-frame-rate test.
const fs=require('node:fs'), path=require('node:path'), assert=require('node:assert/strict');
const {chromium}=require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const [original, candidate, output]=process.argv.slice(2);
if(!output) throw Error('Pass baseline dist, candidate dist and output folder');
fs.mkdirSync(output,{recursive:true});
function fixture() {
 const provider={id:"muse",name:"Muse",shortName:"Muse",enabled:true,statusText:"",entryUrl:"",homepageUrl:"",callbackOrigins:[],verifiedMethods:[]};
 const account=i=>({providerId:"muse",uuid:"demo-"+i,alias:"测试账号 "+i,createdAtMs:1,autoAlias:false,proxyUrl:null,timezone:null,avatarUrl:null,quotaText:null,quotaPercent:null,quotaDetail:null,authState:"unknown",cookieExpiresAtMs:null,cookieSessionOnly:false});
 const messages=Array.from({length:2000},(_,i)=>({id:"m"+i,role:i%2?"assistant":"user",sender:null,senderName:i%2?"测试成员":"测试用户",content:"回归样本 "+i+" **render**\n\n- 条目\n- 记录",createdAtMs:1700000000000+i*1000,status:"done",targets:[],error:null}));
 return {platform:"windows",providers:[provider],accounts:[account(1),account(2)],selectedProviderId:"muse",activeAccount:null,switchingAccount:null,lastCommitted:null,warmAccounts:[],pendingCleanup:[],conflicts:[],notice:null,modalActive:false,settings:{minimizeToTray:false,globalShortcut:"",autoApprove:false,isolateSameProxyKeepAlive:true,silentSyncIntervalMins:0},groupChats:[{id:"demo",name:"回归用群组",members:[],messages,createdAtMs:0,sharedContext:"",sharedSkills:[],memberRoles:[]}],activeGroupId:"demo",externalAgents:[],proxyPools:[],globalShortcutActive:false,globalShortcutError:null};
}
async function test(browser,dir,label){
 const ctx=await browser.newContext({viewport:{width:1280,height:800},deviceScaleFactor:1}); const p=await ctx.newPage(); const errors=[];
 p.on("pageerror",e=>errors.push(String(e)));p.setDefaultTimeout(8000);
 await p.route("**/*",async route=>{const url=new URL(route.request().url());if(url.hostname!=="workspace.test")return route.abort();
   const name=url.pathname==='/'?'index.html':url.pathname.slice(1),target=path.resolve(dir,name);
   if(!target.startsWith(path.resolve(dir)+path.sep)||!fs.existsSync(target))return route.fulfill({status:404,body:''});
   await route.fulfill({path:target,contentType:({'.html':'text/html; charset=utf-8','.js':'text/javascript','.css':'text/css','.svg':'image/svg+xml'})[path.extname(name)]??'application/octet-stream'});
 });
 await p.addInitScript(s=>{
   let index=0;const callbacks=new Map(),events=new Map();
   window.fixtureCalls=[];
   window.__TAURI_INTERNALS__={transformCallback:f=>{callbacks.set(++index,f);return index},invoke:async(cmd,args)=>{
     window.fixtureCalls.push(cmd);
     if(cmd==="plugin:event|listen"){events.set(args.event,args.handler);return args.handler}
     if(cmd==="get_manager_state")return s;
     if(cmd==="set_modal_active"){s.modalActive=args.active;return s}
     if(cmd==="select_provider"){s.activeGroupId=null;return s}
     if(cmd==="select_group_chat"){s.activeGroupId=args.groupId;return s}
     if(cmd==="check_accounts_proxy_health")return [];
     if(cmd==="group_list_workspaces")return [{projectId:"project",projectName:"公开测试项目",repoBinding:"invalid-here/example",roleAssignments:[]}];
     if(cmd==="memory_list")return [{kind:"version",title:"受保护样本",body:"不得在仪表盘展示",sensitive:true}];
     if(cmd==="scheduler_list_tasks")return [{id:"T1",title:"编译任务",status:"blocked",priority:2,dependsOn:["T0"],evidence:[],events:[{kind:"blocked",detail:"依赖未完成"}]}];
     if(cmd==="workspace_github_read"){if(args.section==="issues")throw Error("fixture 403");return args.section==="repository"?{branch:"test-main"}:[]}
     throw Error("No fixture for "+cmd);
   }};
   window.measureRefresh=()=>{const t=performance.now();callbacks.get(events.get("manager-state-changed"))({payload:s});const box=document.querySelector(".group-messages");void box.scrollHeight;return +(performance.now()-t).toFixed(2)};
 },fixture());
 try{
 await p.goto("https://workspace.test/");await p.locator(".group-messages").waitFor();
 await p.locator("#group-chat-input").fill("未发送草稿");
 const duration=[],count=()=>p.locator(".group-messages .group-msg-text").count();
 for(let n=0;n<9;n++)duration.push(await p.evaluate(()=>window.measureRefresh()));
 const visible=await count();assert.equal(visible,label==="before"?2000:64);assert.equal(await p.locator("#group-chat-input").inputValue(),"未发送草稿");
 const checks=["背景状态刷新保留草稿","首屏消息数量"];
 if(label==="after"){
   const ime=await p.evaluate(()=>{const box=document.querySelector("#group-chat-input");box.focus();box.dispatchEvent(new CompositionEvent("compositionstart",{bubbles:true}));window.measureRefresh();const kept=box===document.activeElement&&box.isConnected;box.dispatchEvent(new CompositionEvent("compositionend",{bubbles:true}));return kept});assert(ime);checks.push("中文组合输入期间刷新保留原控件");
   await p.locator("[data-ws-older]").click();assert.equal(await count(),128);checks.push("更早消息可取回");
   await p.locator('[data-ws="accounts"]').click();await p.locator('#ws-account-query').fill('测试账号 2');
   assert.equal(await p.locator('.account-row:visible').count(),1);
   await p.locator(".account-row:visible summary").click();assert(await p.locator(".account-row:visible .ws-account-info").getAttribute("open")!==null);assert.equal(await p.evaluate(()=>window.fixtureCalls.includes("switch_account")),false);checks.push("查看账号详情不触发切换");
   await p.locator('#ws-account-query').fill('不匹配');await p.locator('#ws-filter-empty').waitFor();checks.push("账号搜索与空结果");
   await p.locator('.ws-rail [data-ws=projects]').click();await p.getByRole('button',{name:'读取 GitHub',exact:true}).waitFor();
   assert.equal(await p.evaluate(()=>window.fixtureCalls.includes("workspace_github_read")),false);
   assert.equal(await p.getByText("受保护样本").count(),0);
   await p.getByRole('button',{name:'读取 GitHub',exact:true}).click();await p.getByText("test-main",{exact:true}).waitFor();await p.getByText("fixture 403",{exact:false}).waitFor();
   await p.locator('#da-close-codex').click();await p.locator('.ws-rail [data-ws=tasks]').click();
   await p.getByRole('combobox',{name:'任务状态'}).selectOption('blocked');await p.getByText('编译任务 · 阻塞',{exact:true}).click();await p.getByText("依赖未完成",{exact:true}).waitFor();
   await p.locator('#da-close-codex').click();checks.push('项目读取须主动触发、敏感记忆不显示、403 不伪装成功、任务状态与依赖历史');
   await p.locator('.ws-rail [data-ws=palette]').click();
   for(const id of ["system","light","dark","oled","aurora","glacier","graphite","custom"]){await p.locator("#ws-theme").selectOption(id);assert.equal(await p.locator("html").getAttribute("data-appearance"),id)}
   await p.reload();await p.locator(".ws-rail").waitFor();assert.equal(await p.locator("html").getAttribute("data-appearance"),"custom");checks.push("八种主题即时生效与重载保留");
   for(const [width,height] of [[800,600],[1920,1080],[2560,1440],[3840,2160],[380,700]]){
      await p.setViewportSize({width,height});const overflow=await p.evaluate(()=>document.documentElement.scrollWidth>innerWidth);assert.equal(overflow,false);
      const b=await p.locator(".ws-rail").boundingBox();assert(b&&b.x>=0&&b.width<=140);
   }checks.push("5种逻辑视口与固定原生分隔");
 }
 assert.deepEqual(errors,[]);
 return {label,checks,messages:2000,visible,refreshMs:duration,medianMs:[...duration].sort((a,b)=>a-b)[4]};
 }catch(e){console.error("page errors",errors,"page excerpt",(await p.locator('body').innerText()).slice(0,350));throw e}finally{await ctx.close()}
}
(async()=>{const browser=await chromium.launch({executablePath:process.env.CHROMIUM_EXECUTABLE,headless:true});try{
 const results=[];for(const [dir,label] of [[original,"before"],[candidate,"after"]])results.push(await test(browser,dir,label));
 const report={metric:"同步渲染 manager-state-changed 至读取消息列表 scrollHeight；非帧率，不含原生 IPC、网络、GPU 呈现",browser:browser.version(),order:"顺序：基线、候选；独立浏览器上下文，固定 1280×800，9 次/版，合成数据",results};
 fs.writeFileSync(path.join(output,"renderer-regression.json"),JSON.stringify(report,null,2));console.log(JSON.stringify(report));
}finally{await browser.close()}})().catch(e=>{console.error(e);process.exitCode=1});
