// Captures the packaged app's real local manager WebView on the empty CI VM.
// No production code enables a debug port. Never attach to provider/login pages.
import {writeFile} from "node:fs/promises";
const [port,output,kind] = process.argv.slice(2);
if(process.env.RUNNER_OS!=="Windows"||process.env.GITHUB_ACTIONS!=="true"||!/^\d{1,5}$/.test(port)||!["before","after"].includes(kind))throw Error("CI-only");
const sleep=ms=>new Promise(r=>setTimeout(r,ms)), end=Date.now()+60000;
let target;
while(!target&&Date.now()<end){try{const r=await fetch("http://127.0.0.1:"+port+"/json/list",{signal:AbortSignal.timeout(2000)});const list=await r.json();
 target=list.find(t=>{try{const u=new URL(t.url);return t.type==="page"&&(["http:","https:"].includes(u.protocol)&&u.hostname==="tauri.localhost" || u.protocol==="tauri:"&&u.hostname==="localhost")}catch{return false}});}catch{} if(!target)await sleep(250)}
if(!target)throw Error("Packaged local manager WebView did not become available");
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
