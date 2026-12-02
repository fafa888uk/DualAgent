import type { ManagerSnapshot } from "../types";
export const themes = {system:"跟随系统", light:"纯净浅色", dark:"深色模式", oled:"OLED 纯黑", aurora:"Aurora 极光", glacier:"冰川蓝", graphite:"石墨灰", custom:"自定义品牌色"} as const;
export type Appearance = keyof typeof themes;
export const isAppearance = (s: string | null): s is Appearance => s !== null && Object.prototype.hasOwnProperty.call(themes, s);
export const validHex = (s: string | null): string => s && /^#[0-9a-f]{6}$/i.test(s) ? s : "#4268b4";
// Preserve hue while meeting 4.5:1 for custom text on the theme surface.
export function readableBrand(raw:string, dark:boolean):string {
  const parse=(h:string)=>[1,3,5].map(i=>parseInt(h.slice(i,i+2),16));
  const lum=(rgb:number[])=>rgb.map(c=>{const v=c/255;return v<=.04045?v/12.92:((v+.055)/1.055)**2.4}).reduce((a,v,i)=>a+v*[.2126,.7152,.0722][i],0);
  let rgb=parse(validHex(raw));const bg=lum(parse(dark?"#21252d":"#f5f7fa"));
  for(let i=0;i<32;i++){const l=lum(rgb);if((Math.max(bg,l)+.05)/(Math.min(bg,l)+.05)>=4.5)break;rgb=rgb.map(c=>Math.round(c*.88+(dark?255:0)*.12));}
  return "#"+rgb.map(c=>c.toString(16).padStart(2,"0")).join("");
}
const paths = {
 home:'M3 10 12 3l9 7v10h-6v-6H9v6H3z', messages:'M4 4h16v12H9l-5 4zM8 8h8m-8 4h5',
 accounts:'M3 4h18v16H3zM7 9h4m-4 5h4m4-5h2m-2 4h2',team:'M3 19v-2c0-5 12-5 12 0v2m1-14c4 0 4 6 0 6m1 3c3 0 4 2 4 5M12 8a3 3 0 1 1-6 0 3 3 0 0 1 6 0',
 projects:'M3 7V5h6l2 2h10v12H3z',tasks:'M4 3h16v18H4zM7 9l1 1 2-3m2 2h5m-10 6 1 1 2-3m2 2h5',
 codex:'M2 4h20v16H2zM6 9l3 3-3 3m6 0h5', builds:'m12 2 9 5-9 5-9-5zm-9 10 9 5 9-5m-18 5 9 5 9-5',
 settings:'M4 6h7m4 0h5M4 12h2m4 0h10M4 18h10m4 0h2M11 4v4m-5 2v4m8 2v4',bridge:'m9 15 6-6m-4-2 2-2a4 4 0 0 1 6 6l-2 2m-4 4-2 2a4 4 0 0 1-6-6l2-2',
 palette:'M12 3a9 9 0 1 1 0 18 9 9 0 0 1 0-18zm0 0v18',sync:'M20 10a8 8 0 0 0-14-4L3 9m0-5v5h5m-4 5a8 8 0 0 0 14 4l3-3m0 5v-5h-5',rail:'M3 4h18v16H3zM9 4v16',arrow:'M5 12h14m-6-6 6 6-6 6'
};
export const glyph=(id:keyof typeof paths)=>'<svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="'+paths[id]+'"/></svg>';
const routes = [["home","首页"],["messages","消息"],["accounts","AI 账号"],["team","开发团队"],["projects","项目管理"],["tasks","任务中心"],["codex","Codex"],["builds","编译中心"],["settings","设置"]] as const;
export function rail(active:string, attention:boolean) {
 const btn=(id:keyof typeof paths,label:string)=>'<button type="button" class="ws-route" aria-label="'+label+'" title="'+label+'" data-ws="'+id+'" '+(id===active?'aria-current="page"':'')+'>'+glyph(id)+'<span>'+label+'</span>'+(id==='messages'&&attention?'<i aria-label="需要授权"></i>':'')+'</button>';
 const buttons=routes.map(([id,label])=>btn(id,label));
 return '<aside class="service-rail ws-rail"><div class="ws-brand"><b aria-hidden="true">D<span>∕</span></b><strong>DualAgent</strong></div><nav aria-label="工作区导航">'+buttons.slice(0,3).join('')+'<hr>'+buttons.slice(3).join('')+'</nav><div class="ws-utility">'+([['bridge','Bridge 连接'],['sync','加密同步'],['palette','外观'],['rail','侧栏宽度']] as const).map(([i,l])=>btn(i,l)).join('')+'</div></aside>';
}
export function home(s: ManagerSnapshot) {
 return '<div class="ws-home"><div class="ws-eyebrow"><i></i> DUALAGENT &nbsp;/&nbsp; WORKSPACE</div><h1>开发工作台</h1><p>管理独立账号，与开发团队一起推进项目。</p><dl>'+[['AI 账号',s.accounts.length],['开发群组',s.groupChats.length],['外部成员',s.externalAgents?.length??0]].map(([k,v])=>'<div><dt>'+k+'</dt><dd>'+v+'</dd></div>').join('')+'</dl><h2>工作入口</h2>'+([['team','开发团队','成员、共享记忆与协作策略'],['tasks','任务中心','调度、进度与交付结果'],['bridge','Bridge 连接','检查服务与设备配对']] as const).map(([id,label,sub])=>'<button type="button" class="ws-jump" data-ws="'+id+'">'+glyph(id)+'<span><strong>'+label+'</strong><small>'+sub+'</small></span>'+glyph('arrow')+'</button>').join('')+'</div>';
}
export function appearancePicker(current:Appearance, hex:string) {
 return '<div class="ws-home"><div class="ws-eyebrow">PREFERENCES &nbsp;/&nbsp; DISPLAY</div><h1>外观</h1><p>只更改此设备上的外观，不影响账号设置。</p><label>主题 <select id="ws-theme">'+Object.entries(themes).map(([k,v])=>'<option value="'+k+'" '+(k===current?'selected':'')+'>'+v+'</option>').join('')+'</select></label><label>品牌色 <input id="ws-color" type="color" value="'+validHex(hex)+'"></label><small role="status" id="ws-theme-status"></small></div>';
}
