// Captures the packaged app's real local manager WebView on the empty CI VM.
// No production code enables a debug port. Never attach to provider/login pages.
//
// [v0.3.0 windows-proof] RETIRED as the capture driver: Stage A is root-caused
// (see capture-windows.ps1 header) — the debugging-port environment variable
// is not applied to Tauri/WRY WebView2 environments, so this CDP path can
// never connect to the shipped app. capture-windows.ps1 now verifies the app
// natively (UI Automation + PrintWindow). This file is kept for the Stage A/B
// diagnostic history only and is no longer invoked by the capture script.
//
// Muse takeover fix (WebView evidence root-cause instrumentation):
//  1. Fixed an operator-precedence bug in the target matcher: `a && b || c`
//     evaluated as `(a && b) || c`, so the `t.type === "page"` guard did not
//     apply to the `tauri:` branch. The host conditions are now parenthesised
//     and the page-type guard applies to every branch.
//  2. Split the single opaque failure "Packaged local manager WebView did not
//     become available" into two diagnosable stages:
//       Stage A: the CDP HTTP endpoint (/json/version) never opens ->
//                the remote-debugging arguments were not honoured by the
//                WebView2 environment the app created, or no WebView2
//                Runtime is present on the runner.
//       Stage B: the CDP endpoint opens but no target matches the local
//                manager URL -> the error now lists the observed target
//                types/hosts (hosts only, never full URLs or page content),
//                which distinguishes a URL-scheme mismatch from a missing
//                manager webview.
import {writeFile} from "node:fs/promises";
const [port,output,kind] = process.argv.slice(2);
if(process.env.RUNNER_OS!=="Windows"||process.env.GITHUB_ACTIONS!=="true"||!/^\d{1,5}$/.test(port)||!["before","after"].includes(kind))throw Error("CI-only");
const sleep=ms=>new Promise(r=>setTimeout(r,ms)), end=Date.now()+60000;
const isManagerUrl=u=>(["http:","https:"].includes(u.protocol)&&u.hostname==="tauri.localhost")||(u.protocol==="tauri:"&&u.hostname==="localhost");
let target, cdpAlive=false, lastSeen=[];
while(!target&&Date.now()<end){try{
 const v=await fetch("http://127.0.0.1:"+port+"/json/version",{signal:AbortSignal.timeout(2000)});
 if(v.ok)cdpAlive=true;
 const r=await fetch("http://127.0.0.1:"+port+"/json/list",{signal:AbortSignal.timeout(2000)});const list=await r.json();
 lastSeen=list.map(t=>{try{const u=new URL(t.url);return t.type+":"+u.protocol+"//"+u.hostname}catch{return t.type+":<unparsable>"}});
 target=list.find(t=>{try{const u=new URL(t.url);return t.type==="page"&&isManagerUrl(u)}catch{return false}});
}catch{} if(!target)await sleep(250)}
if(!target){
 if(!cdpAlive)throw Error("Stage A: CDP endpoint /json/version never opened on the debugging port; remote-debugging arguments not honoured or WebView2 Runtime missing");
 throw Error("Stage B: CDP endpoint open but no local manager WebView target; observed targets: "+lastSeen.join(", "));
}
const local=new URL(target.webSocketDebuggerUrl);
if(!["127.0.0.1","localhost","[::1]"].includes(local.hostname)||local.port!==port)throw Error("Unexpected test transport");
const socket=new WebSocket(local);let seq=0;const pending=new Map();
const globalTimeout=setTimeout(()=>{console.error("Timed out waiting for the real app");process.exit(1)},90000);
try{
 await new Promise((ok,no)=>{socket.addEventListener("open",ok,{once:true});socket.addEventListener("error",no,{once:true})});
 socket.onmessage=e=>{const m=JSON.parse(e.data);const p=pending.get(m.id);if(p){pending.delete(m.id);m.error?p[1](Error(m.error.message)):p[0](m.result)}};
 const send=(method,params={})=>new Promise((ok,no)=>{const id=++seq;pending.set(id,[ok,no]);socket.send(JSON.stringify({id,method,params}))});
 const evaluate=async(expression)=>(await send("Runtime.evaluate",{expression,returnByValue:true,awaitPromise:true})).result.value;
 const until=async(exp)=>{for(let i=0;i<120;i++){if(await evaluate(exp))return;await sleep(200)}throw Error("Expected application view did not render: "+exp)};
 const capture=async(name)=>{const {data}=await send("Page.captureScreenshot",{format:"png",fromSurface:true});if(!data||data.length<1500)throw Error("Empty image");await writeFile(name,Buffer.from(data,"base64"))};
 await until('!!(window.__TAURI_INTERNALS__ && document.querySelector(".desktop-shell"))');
 await evaluate('document.fonts.ready.then(()=>true)');await capture(output+".png");
 if(kind==="after"){
  await evaluate('document.querySelector(".ws-rail [data-ws=palette]").click()');await until('!!document.querySelector("#ws-theme")');
  await capture(output+"-appearance.png");
  await evaluate('document.querySelector("#da-close-codex").click()');await until('!document.querySelector("#ws-theme")');
 }
 console.log("Captured real app manager surface; no fixture or external account page.");
}finally{clearTimeout(globalTimeout);socket.close()}
