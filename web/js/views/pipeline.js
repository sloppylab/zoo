/* pipeline.js: observability of the paper/data pipeline. Route: #/pipeline?step=<s>&status=<ok|error|killed>
   Data: GET /api/obs (stage map, live and failed runs, LLM spend vs the owner caps, quality per step, eval scores; py/obs_api.py, data/obs.db),
   GET /api/obs/run?id= (one run: metrics, log tail, re-run command). Every number links to the papers it counts or to the run behind it. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
var STEPS=['fetch','parse','label','resolve','embed','eval','import','other'];
var VCOL=['var(--c1)','var(--c2)','var(--c3)','var(--c5)','var(--c6)','var(--c8)'];
function nf(x){return x==null?'-':Number(x).toLocaleString('en-US')}
function usd(x){return '$'+(x<10?x.toFixed(2):x.toFixed(1))}
function ago(t,now){if(!t)return '-';var s=Math.max(0,now-t);return s<90?Math.round(s)+' s':s<5400?Math.round(s/60)+' min':s<172800?(s/3600).toFixed(1)+' h':Math.round(s/86400)+' d'}
function when(t){var d=new Date(t*1000);return d.toLocaleDateString('en-GB',{day:'2-digit',month:'short'})+' '+d.toLocaleTimeString('en-GB',{hour:'2-digit',minute:'2-digit'})}
function paperLink(ax){return ax?'<a href="'+esc(Z.link('paper',ax))+'">'+esc(ax)+'</a> <small><a href="'+esc(Z.link('read',ax))+'" title="read the labelled paper">read</a></small>':''}
function pl(p){return Z.link('papers','',p)}
function panel(title,sub,body){return '<section class="panel" style="margin-top:10px;padding:10px 12px"><h3 class="h3" style="margin-top:0">'+title+(sub?' <small>'+sub+'</small>':'')+'</h3>'+body+'</section>'}
function copyBtn(t){return '<button class="chip" data-copy="'+esc(t)+'" title="copy the command">copy</button>'}

/* ---- (c) spend gauges */
function gauge(label,v,cap,sub){
  var f=Math.min(1,v/cap),col=f>=0.9?'var(--c4)':f>=0.7?'var(--c3)':'var(--c2)';
  return '<div style="flex:1;min-width:260px"><div style="display:flex;justify-content:space-between;font-size:13px"><b>'+label+'</b><span style="font-family:var(--font-mono)">'+usd(v)+' / '+usd(cap)+'</span></div>'+
    '<div role="img" aria-label="'+label+': '+usd(v)+' of '+usd(cap)+'" style="height:12px;border-radius:6px;background:var(--soft);margin:5px 0;overflow:hidden"><div style="width:'+(f*100).toFixed(1)+'%;height:100%;background:'+col+'"></div></div>'+
    '<small style="color:var(--mute)">'+Math.round(f*100)+'% used'+(sub?' · '+sub:'')+'</small></div>'}
function dailyChart(D,now){
  if(!D.length)return '<div class="empty">No LLM calls recorded yet.</div>';
  var W=620,H=130,L=34,B=22,mx=Math.max.apply(null,D.map(function(d){return d.usd}))||1,bw=(W-L)/D.length;
  var s='<svg viewBox="0 0 '+W+' '+H+'" width="100%" style="max-width:'+W+'px" role="img" aria-label="LLM spend per day">';
  [0,0.5,1].forEach(function(f){var y=H-B-(H-B-8)*f;s+='<line x1="'+L+'" x2="'+W+'" y1="'+y+'" y2="'+y+'" style="stroke:var(--line)"/><text x="0" y="'+(y+4)+'" style="fill:var(--mute);font-size:10px">'+usd(mx*f)+'</text>'});
  D.forEach(function(d,i){var h=(H-B-8)*d.usd/mx,x=L+i*bw+3;
    s+='<a href="'+esc(pl({have:'l',sort:'new'}))+'"><title>'+d.day+': '+usd(d.usd)+', '+nf(d.calls)+' calls</title><rect x="'+x.toFixed(1)+'" y="'+(H-B-h).toFixed(1)+'" width="'+Math.max(2,bw-6).toFixed(1)+'" height="'+h.toFixed(1)+'" rx="3" style="fill:var(--c1)"/></a>';
    if(D.length<=10||i%2===0)s+='<text x="'+(x+bw/2-3).toFixed(1)+'" y="'+(H-6)+'" text-anchor="middle" style="fill:var(--mute);font-size:10px">'+d.day.slice(5)+'</text>'});
  return s+'</svg>'}
function stepBar(S){
  var tot=S.reduce(function(a,x){return a+x.usd},0);if(!tot)return '<div class="empty">Nothing spent in the last 7 days.</div>';
  return '<div style="display:flex;height:22px;border-radius:6px;overflow:hidden;gap:2px">'+S.map(function(x,i){return '<a href="'+esc(Z.link('pipeline','',{step:x.step}))+'" title="'+x.step+': '+usd(x.usd)+', '+nf(x.calls)+' calls" style="width:'+(100*x.usd/tot).toFixed(2)+'%;background:'+VCOL[i%VCOL.length]+'"></a>'}).join('')+'</div>'+
    '<div style="display:flex;gap:14px;flex-wrap:wrap;margin-top:6px;font-size:12px">'+S.map(function(x,i){return '<a href="'+esc(Z.link('pipeline','',{step:x.step}))+'" style="text-decoration:none;color:var(--ink)"><i style="display:inline-block;width:10px;height:10px;border-radius:2px;background:'+VCOL[i%VCOL.length]+'"></i> '+x.step+' <b>'+usd(x.usd)+'</b> <small style="color:var(--mute)">'+nf(x.calls)+' calls</small></a>'}).join('')+'</div>'}

/* ---- (a) stage map: spec in py/pipeline_stages.py (D.stages.stages); one card per stage, arrows from `after`, laid out by depth */
var STI={'ok':'<circle cx="8" cy="8" r="6.5"/><path d="M5 8.3l2.2 2.2L11 5.8"/>','running':'<circle cx="8" cy="8" r="6.5"/><path d="M6.5 5.3v5.4l4.3-2.7z"/>','stalled':'<circle cx="8" cy="8" r="6.5"/><path d="M6.3 5.5v5M9.7 5.5v5"/>','failing':'<circle cx="8" cy="8" r="6.5"/><path d="M8 4.8v3.8M8 11v.3"/>','not started':'<circle cx="8" cy="8" r="6.5" stroke-dasharray="2.5 2.5"/>'};
function sti(st,run){var k=run?'running':st;return '<svg width="18" height="18" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">'+(STI[k]||STI['not started'])+'</svg>'}
var SCOL={'ok':'var(--c2)','running':'var(--c1)','stalled':'var(--c3)','failing':'var(--c4)','not started':'var(--mute)'};
var PENDL={fetch:{have:'linked'},parse:{have:'f'},load:{have:'p'},label:{have:'p'},resolve:{have:'l'}};
function depths(S){var d={},by={};S.forEach(function(x){by[x.id]=x});function g(x){if(d[x.id]!=null)return d[x.id];return d[x.id]=x.after.length?1+Math.max.apply(null,x.after.map(function(a){return by[a]?g(by[a]):0})):0}S.forEach(g);return d}
function lk(spec,txt){return spec?'<a href="'+esc(Z.link(spec[0],'',spec[1]))+'">'+txt+'</a>':txt}
function card(x,now,names){
  var col=SCOL[x.status]||'var(--mute)',num=function(lab,v,link,c){return '<div style="min-width:0"><div style="font-size:11px;color:var(--mute)">'+lab+'</div><div style="font-family:var(--font-mono);font-weight:600;color:'+(c||'inherit')+'">'+lk(link,v==null?'-':nf(v))+'</div></div>'}.bind(null);
  var pl_=x.pending!=null&&PENDL[x.id]?['papers',PENDL[x.id]]:null,fl_=x.step?['pipeline',{step:x.step,status:'error'}]:null;
  var h='<div class="scard" data-id="'+x.id+'" style="border:1px solid var(--line);border-left:4px solid '+col+';border-radius:8px;background:var(--panel);padding:7px 8px;font-size:11.5px;line-height:1.35;overflow-wrap:anywhere;min-width:0">'+
   '<div style="display:flex;flex-wrap:wrap;justify-content:space-between;align-items:baseline;gap:2px 6px;overflow-wrap:normal"><b style="font-size:14px;white-space:nowrap">'+esc(x.name)+'</b> <a href="'+esc(Z.link('stage',x.id))+'" title="metrics of this stage: what is good and what is bad" style="font-size:11px;white-space:nowrap">metrics</a><span title="'+esc(x.status)+(x.running?' (running now)':'')+'" aria-label="'+esc(x.status)+'" style="color:'+col+';display:inline-flex;vertical-align:-3px">'+sti(x.status,x.running)+'</span></div>'+
   '<div style="margin:3px 0">'+esc(x.what)+'</div>'+
   '<div style="color:var(--mute)">'+esc(x.inp)+' &rarr; <span style="color:var(--ink)">'+esc(x.out)+'</span></div>'+
   '<div style="margin:3px 0"><code style="font-size:11px;user-select:all;word-break:break-all">'+esc(x.tool)+'</code>'+(x.version?' <span class="vchip">'+esc(x.version)+'</span>':'')+'</div>'+
   '<div style="display:grid;grid-template-columns:repeat(3,1fr);gap:6px;margin:5px 0">'+num('done',x.done,x.done_link)+num('pending',x.pending,pl_,x.pending?'var(--c3)':'')+num('failed',x.failed,fl_,x.failed?'var(--c4)':'')+'</div>';
  if(x.progress!=null||x.running){var f=x.progress!=null?Math.min(1,x.progress):0;
    h+='<div role="img" aria-label="progress '+Math.round(f*100)+'%" style="height:8px;border-radius:4px;background:var(--soft);overflow:hidden"><div style="width:'+(f*100).toFixed(1)+'%;height:100%;background:var(--c1)"></div></div><div style="color:var(--mute)">'+(x.progress!=null?(f*100).toFixed(1)+'% of '+nf(x.total):'running')+(x.eta?' · ETA '+(x.eta<5400?Math.round(x.eta/60)+' min':x.eta<172800?(x.eta/3600).toFixed(1)+' h':(x.eta/86400).toFixed(1)+' d'):'')+'</div>'}
  h+='<div style="color:var(--mute)">last run: '+(x.last?ago(x.last,now)+' ago':'unknown')+(x.cost?' · cost <b style="color:var(--ink)">'+usd(x.cost.usd)+'</b> ('+usd(x.cost.usd7)+' in 7 d, '+nf(x.cost.calls)+' calls)':'')+'</div>';
  if(x.audit)h+='<div style="margin-top:3px"><span class="vchip" style="background:var(--soft)">'+esc(x.audit)+'</span></div>';
  (x.quality||[]).forEach(function(q){h+='<div style="color:var(--mute)">'+esc(q[0])+' <b style="color:var(--ink)">'+esc(q[1])+'</b></div>'});
  if(x.note)h+='<div style="color:var(--mute);font-style:italic">'+esc(x.note)+'</div>';
  if(x.pending_ids&&x.pending_ids.length)h+='<div style="margin-top:3px">next: '+x.pending_ids.slice(0,4).map(function(a){return '<a href="'+esc(Z.link('paper',a))+'">'+esc(a)+'</a>'}).join(' ')+'</div>';
  if(x.after.length)h+='<div class="sfrom" style="color:var(--mute);margin-top:3px">after: '+x.after.map(function(a){return esc(names[a]||a)}).join(', ')+'</div>';
  return h+'</div>'}
function stageMap(SM,now){
  var S=SM.stages||[];if(!S.length)return '<div class="empty">Stage spec unavailable'+(SM.error?': '+esc(SM.error):'')+'.</div>';
  var d=depths(S),n=Math.max.apply(null,Object.keys(d).map(function(k){return d[k]}))+1,names={};S.forEach(function(x){names[x.id]=x.name});
  var cols='';for(var i=0;i<n;i++)cols+='<div class="scol" style="display:flex;flex-direction:column;gap:12px;justify-content:center">'+S.filter(function(x){return d[x.id]===i}).map(function(x){return card(x,now,names)}).join('')+'</div>';
  var leg='<div style="font-size:11px;color:var(--mute);margin-top:6px">'+Object.keys(SCOL).map(function(k){return '<span style="color:'+SCOL[k]+';vertical-align:-4px">'+sti(k)+'</span> '+k}).join(' &nbsp; ')+' &nbsp; · arrows follow the data; click a number for its papers or failed runs. Stages are declared in py/pipeline_stages.py.</div>';
  return '<div class="smapw" style="overflow-x:auto"><div class="smap" style="position:relative;display:grid;grid-template-columns:repeat('+n+',minmax(190px,1fr));column-gap:24px;min-width:'+(n*214)+'px">'+cols+'<svg class="sarr" style="position:absolute;left:0;top:0;width:100%;height:100%;pointer-events:none;overflow:visible" aria-hidden="true"></svg></div></div>'+leg}
function arrows(el,S){
  var m=el.querySelector('.smap');if(!m)return;var svg=m.querySelector('.sarr'),wide=window.innerWidth>760;svg.innerHTML='';
  if(!wide){m.style.display='flex';m.style.flexDirection='column';m.style.minWidth='0';m.style.columnGap='0';m.style.width='100%';m.querySelectorAll('.scol').forEach(function(c){c.style.gap='10px';c.style.minWidth='0';c.style.width='100%'});m.style.gap='10px';return}
  m.style.display='grid';m.style.flexDirection='';
  var R=m.getBoundingClientRect(),P={};m.querySelectorAll('.scard').forEach(function(c){var r=c.getBoundingClientRect();P[c.dataset.id]={l:r.left-R.left,r:r.right-R.left,y:r.top-R.top+Math.min(22,r.height/2)}});
  var h='<defs><marker id="ah" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="7" markerHeight="7" orient="auto"><path d="M0,0 L8,4 L0,8 z" style="fill:var(--mute)"/></marker></defs>';
  S.forEach(function(x){x.after.forEach(function(a){var f=P[a],t=P[x.id];if(!f||!t)return;var far=Math.abs(t.l-f.r)>60;var dx=Math.max(14,(t.l-f.r)/2);
    h+='<path d="M'+f.r+','+f.y+' C'+(f.r+dx)+','+f.y+' '+(t.l-dx)+','+t.y+' '+(t.l-2)+','+t.y+'" fill="none" style="stroke:var(--mute)" stroke-width="1.5"'+(far?' stroke-dasharray="4 3" opacity=".7"':'')+' marker-end="url(#ah)"/>'})});
  svg.innerHTML=h}
function idChips(ids,empty){return ids.length?ids.map(function(a){return '<a class="chip" style="text-decoration:none" href="'+esc(Z.link('paper',a))+'">'+esc(a)+'</a>'}).join(' '):'<span style="color:var(--mute)">'+empty+'</span>'}

/* ---- (b) runs */
function runRow(r,now,live){
  var stale=live&&now-r.heartbeat>90;
  return '<div class="orow" data-run="'+r.id+'" style="border-bottom:1px solid var(--line);padding:6px 0;cursor:pointer"><div style="display:flex;gap:10px;align-items:baseline;flex-wrap:wrap"><span class="vchip">'+esc(r.step)+'</span>'+
    '<span style="font-family:var(--font-mono)">'+(r.item?paperLink(r.item):'#'+r.id)+'</span><span style="color:var(--mute);font-size:12px">'+(r.batch?esc(r.batch)+' · ':'')+(live?'started '+ago(r.started,now)+' ago · heartbeat <b style="color:'+(stale?'var(--c4)':'var(--c2)')+'">'+ago(r.heartbeat,now)+'</b> ago':esc(r.status)+' '+ago(r.ended,now)+' ago')+'</span>'+
    (r.error?'<span style="color:var(--c4);font-size:12px">'+esc(r.error.slice(0,140))+'</span>':'')+'</div><div class="odet"></div></div>'}
function runDetail(box,id){
  if(box.dataset.open){box.innerHTML='';delete box.dataset.open;return}
  box.dataset.open=1;box.innerHTML='<small>loading…</small>';
  fetch('api/obs/run?id='+id).then(function(r){return r.json()}).then(function(o){
    var m=Object.keys(o.metrics||{}).map(function(k){return '<span class="cov"><span>'+esc(k)+' <b>'+(Math.round(o.metrics[k]*100)/100)+'</b></span></span>'}).join(' ');
    box.innerHTML='<div style="margin:6px 0;font-size:12px;color:var(--mute)">run #'+o.id+' · '+esc(o.version||'')+' · pid '+(o.pid||'-')+' @ '+esc(o.host||'')+' · LLM '+nf(o.llm.calls)+' calls, '+nf(o.llm.tokens_in)+' in / '+nf(o.llm.tokens_out)+' out = '+usd(o.llm.usd)+(o.llm.failed?' · '+o.llm.failed+' failed':'')+'</div>'+
      (m?'<div style="margin:4px 0">'+m+'</div>':'')+(o.cmd?'<div style="margin:6px 0"><b style="font-size:12px">Re-run</b> <code style="user-select:all">'+esc(o.cmd)+'</code> '+copyBtn(o.cmd)+'</div>':'')+
      (o.log_tail?'<pre style="font-size:11px;max-height:220px;overflow:auto;background:var(--bg);border:1px solid var(--line);border-radius:6px;padding:8px;white-space:pre-wrap">'+esc(o.log_tail)+'</pre>':'')}).catch(function(e){box.innerHTML='<small>'+esc(e.message)+'</small>'})}

/* ---- (d) quality: strip plot per metric, x = time, one dot per paper, colour = version, lowest 5% ringed and listed */
var QT={'parse.chunks':['Chunks per paper','parse'],'parse.tables':['Tables per paper','parse'],'parse.other_share':['Share of chunks with role "other"','parse'],
  'label.aligned_pct':['Chunks aligned to the paper, %','label'],'label.quote_ok_pct':['Summary quotes verified, %','label'],'label.claims_kept_pct':['Claims kept after checks, %','label'],
  'resolve.judged':['Idea pairs judged','resolve'],'resolve.new_ideas':['New ideas per paper','resolve'],'resolve.ideas_kept_pct':['Ideas kept, %','resolve']};
var HIGHBAD={'parse.other_share':1};
function strip(key,pts){
  var W=330,H=120,L=34,B=18,T=6;if(!pts.length)return '<div class="empty" style="padding:30px 6px">no data</div>';
  var t0=Math.min.apply(null,pts.map(function(p){return p.ts})),t1=Math.max.apply(null,pts.map(function(p){return p.ts}));if(t1-t0<3600)t1=t0+3600;
  var vals=pts.map(function(p){return p.v}).sort(function(a,b){return a-b}),lo=Math.min(0,vals[0]),hi=vals[vals.length-1];if(hi<=lo)hi=lo+1;
  var vers=[];pts.forEach(function(p){if(vers.indexOf(p.ver||'?')<0)vers.push(p.ver||'?')});
  var q=function(f){return vals[Math.min(vals.length-1,Math.floor(f*vals.length))]},bad=HIGHBAD[key]?q(0.95):q(0.05),isOut=function(p){return HIGHBAD[key]?p.v>bad&&p.v>q(0.5):p.v<bad&&p.v<q(0.5)};
  var X=function(t){return L+(W-L-6)*(t-t0)/(t1-t0)},Y=function(v){return T+(H-T-B)*(1-(v-lo)/(hi-lo))};
  var s='<svg viewBox="0 0 '+W+' '+H+'" width="100%" role="img" aria-label="'+esc(QT[key][0])+' per paper over time">';
  [lo,(lo+hi)/2,hi].forEach(function(v){s+='<line x1="'+L+'" x2="'+W+'" y1="'+Y(v)+'" y2="'+Y(v)+'" style="stroke:var(--line)"/><text x="0" y="'+(Y(v)+3)+'" style="fill:var(--mute);font-size:10px">'+(Math.abs(v)<10&&v%1?v.toFixed(2):Math.round(v))+'</text>'});
  s+='<text x="'+L+'" y="'+(H-4)+'" style="fill:var(--mute);font-size:10px">'+when(t0)+'</text><text x="'+W+'" y="'+(H-4)+'" text-anchor="end" style="fill:var(--mute);font-size:10px">'+when(t1)+'</text>';
  var out=[];
  pts.forEach(function(p){var o=isOut(p);if(o)out.push(p);
    s+='<a href="'+esc(Z.link('paper',p.ax))+'"><title>'+p.ax+' · '+(p.ver||'')+' · '+(Math.round(p.v*100)/100)+' · '+when(p.ts)+'</title><circle cx="'+X(p.ts).toFixed(1)+'" cy="'+Y(p.v).toFixed(1)+'" r="'+(o?4.5:3)+'" style="fill:'+VCOL[vers.indexOf(p.ver||'?')%VCOL.length]+';fill-opacity:.8;stroke:'+(o?'var(--ink)':'var(--panel)')+';stroke-width:'+(o?1.5:1)+'"/></a>'});
  out.sort(function(a,b){return HIGHBAD[key]?b.v-a.v:a.v-b.v});
  return s+'</svg><div style="font-size:11px;color:var(--mute);margin-top:2px">'+vers.map(function(v,i){return '<i style="display:inline-block;width:8px;height:8px;border-radius:50%;background:'+VCOL[i%VCOL.length]+'"></i> '+esc(v)}).join(' &nbsp; ')+' · '+nf(pts.length)+' papers, median '+(Math.round(q(0.5)*100)/100)+'</div>'+
    (out.length?'<div style="font-size:11px;margin-top:3px">'+(HIGHBAD[key]?'highest':'lowest')+': '+out.slice(0,5).map(function(p){return '<a href="'+esc(Z.link('read',p.ax))+'" title="read '+p.ax+'">'+p.ax+'</a> <b>'+(Math.round(p.v*100)/100)+'</b>'}).join(' · ')+'</div>':'')}

/* ---- (e) evals: one line per suite/method/metric, points over time */
function evals(E){
  if(!E.length)return '<div class="empty">No eval scores recorded yet. Eval scripts call <code>obs.eval_record(suite, method, metric, value)</code> (docs/OBSERVABILITY.md).</div>';
  var g={};E.forEach(function(e){var k=e.suite+'|'+e.metric;(g[k]=g[k]||{suite:e.suite,metric:e.metric,m:{}}).m[e.method||'-']=(g[k].m[e.method||'-']||[]).concat([e])});
  return '<div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(320px,1fr));gap:12px">'+Object.keys(g).map(function(k){
    var G=g[k],W=320,H=110,L=34,B=16,all=E.filter(function(e){return e.suite===G.suite&&e.metric===G.metric}),t0=Math.min.apply(null,all.map(function(e){return e.ts})),t1=Math.max.apply(null,all.map(function(e){return e.ts}));if(t1-t0<3600)t1=t0+3600;
    var lo=0,hi=Math.max(1,Math.max.apply(null,all.map(function(e){return e.v})));hi=hi>1?hi:1;
    var X=function(t){return L+(W-L-8)*(t-t0)/(t1-t0)},Y=function(v){return 6+(H-6-B)*(1-(v-lo)/(hi-lo))},ms=Object.keys(G.m);
    var s='<svg viewBox="0 0 '+W+' '+H+'" width="100%">';[0,hi/2,hi].forEach(function(v){s+='<line x1="'+L+'" x2="'+W+'" y1="'+Y(v)+'" y2="'+Y(v)+'" style="stroke:var(--line)"/><text x="0" y="'+(Y(v)+3)+'" style="fill:var(--mute);font-size:10px">'+(Math.round(v*100)/100)+'</text>'});
    ms.forEach(function(m,i){var P=G.m[m];s+='<polyline fill="none" style="stroke:'+VCOL[i%VCOL.length]+';stroke-width:2" points="'+P.map(function(e){return X(e.ts).toFixed(1)+','+Y(e.v).toFixed(1)}).join(' ')+'"/>'+
      P.map(function(e){return '<circle cx="'+X(e.ts).toFixed(1)+'" cy="'+Y(e.v).toFixed(1)+'" r="4" style="fill:'+VCOL[i%VCOL.length]+';stroke:var(--panel);stroke-width:2"><title>'+esc(m)+' '+(Math.round(e.v*1000)/1000)+' · '+when(e.ts)+(e.git?' · '+e.git:'')+'</title></circle>'}).join('')});
    s+='<text x="'+L+'" y="'+(H-3)+'" style="fill:var(--mute);font-size:10px">'+when(t0)+'</text><text x="'+W+'" y="'+(H-3)+'" text-anchor="end" style="fill:var(--mute);font-size:10px">'+when(t1)+'</text></svg>';
    var lastv=ms.map(function(m,i){var P=G.m[m],e=P[P.length-1];return '<i style="display:inline-block;width:10px;height:10px;border-radius:2px;background:'+VCOL[i%VCOL.length]+'"></i> '+esc(m)+' <b>'+(Math.round(e.v*1000)/1000)+'</b>'}).join(' &nbsp; ');
    return '<div><b style="font-size:13px">'+esc(G.suite)+' · '+esc(G.metric)+'</b>'+s+'<div style="font-size:12px">'+lastv+'</div></div>'}).join('')+'</div>'}

var SRC_COL={fresh:'var(--c2)',running:'var(--c1)',stale:'var(--c3)',failing:'var(--c4)',never:'var(--mute)'};
function sourcesTable(R,now){
  if(!R.length)return '<div class="empty">No source list.</div>';
  var ord={failing:0,stale:1,never:2,running:3,fresh:4},S=R.slice().sort(function(a,b){return ord[a.status]-ord[b.status]});
  return '<div style="overflow-x:auto"><table style="width:100%;font-size:12px;border-collapse:collapse"><thead><tr style="text-align:left;color:var(--mute)"><th>Source</th><th>Cadence</th><th>State</th><th>Last success</th><th>Age / limit</th><th>Rows +/~</th><th>Down</th><th>Run</th></tr></thead><tbody>'+S.map(function(r){
    var lim=r.limit?ago(now-r.limit,now):'';
    return '<tr style="border-top:1px solid var(--line)"><td title="'+esc(r.pulls)+'"><b>'+esc(r.name)+'</b>'+(r.heavy?' <small style="color:var(--mute)">heavy</small>':'')+'<div style="color:var(--mute);font-size:11px">'+esc(r.id)+(r.own?' via '+esc(r.own):'')+'</div></td><td>'+esc(r.cadence)+'</td>'+
      '<td><span style="color:'+SRC_COL[r.status]+'">&#9679;</span> '+esc(r.status)+(r.error?'<div style="color:var(--mute);font-size:11px;max-width:260px">'+esc(r.error.slice(0,120))+'</div>':'')+'</td><td>'+(r.last_ok?when(r.last_ok):'-')+'</td><td>'+(r.age!=null?ago(now-r.age,now):'-')+' / '+lim+'</td>'+
      '<td>'+(r.rows_added!=null?nf(r.rows_added)+' / '+nf(r.rows_changed):'-')+'</td><td>'+(r.bytes_down!=null?(r.bytes_down>=1e6?(r.bytes_down/1e6).toFixed(1)+' MB':Math.round(r.bytes_down/1e3)+' kB'):'-')+'</td><td>'+(r.run?'<a href="api/obs/run?id='+r.run+'" target="_blank" rel="noopener" title="run record with metrics and the log tail">log</a>':'-')+' '+copyBtn(r.cmd||'')+'</td></tr>'}).join('')+'</tbody></table></div>'}

function render(el,arg,P){
  P=P||{};el.innerHTML='<section class="panel detail"><div class="empty">Loading pipeline state…</div></section>';
  return fetch('api/obs').then(function(r){if(!r.ok)throw new Error('api/obs '+r.status);return r.json()}).then(function(D){
    var now=D.now,B=D.budget,fs=P.step||'',fst=P.status||'';
    var h='<div class="dh"><div><h2>Pipeline <small style="font-weight:400;color:var(--mute)">what ran, what failed, what it cost</small></h2><div class="sub"><span>'+nf(Object.keys(D.runs).reduce(function(a,k){return a+D.runs[k]},0))+' runs recorded in data/obs.db</span></div></div></div>';
    h+=panel('Stage map','what each stage does, what it has done and what is waiting; one card per stage, declared in py/pipeline_stages.py',stageMap(D.stages,now));
    h+=panel('Sources','every connector, last success against its cadence; rows are from the last run; click a source for its run log ('+(D.sources||[]).filter(function(s){return s.status==='fresh'||s.status==='running'}).length+' of '+(D.sources||[]).length+' fresh)',sourcesTable(D.sources||[],now));
    h+=panel('Live runs',D.running.length+' running',D.running.length?D.running.map(function(r){return runRow(r,now,true)}).join(''):'<div class="empty">Nothing running. A run is "running" while its heartbeat is under 3 minutes old.</div>');
    h+=panel('Failed or killed','last 14 days, not fixed by a later successful run of the same paper and step',D.failed.length?D.failed.map(function(r){return runRow(r,now,false)}).join(''):'<div class="empty">No unresolved failures.</div>');
    h+=panel('LLM spend','OpenCode Go list price, caps from the owner: rolling 5 hours and 7 days','<div style="display:flex;gap:24px;flex-wrap:wrap">'+gauge('Last 5 hours',B.h5,B.caps.h5,'')+gauge('Last 7 days',B.d7,B.caps.d7,'')+'</div>'+
      '<h4 style="margin:14px 0 4px;font-size:13px">Per day</h4>'+dailyChart(D.daily,now)+'<h4 style="margin:12px 0 6px;font-size:13px">Per step, last 7 days</h4>'+stepBar(D.by_step));
    h+='<h3 class="h3" style="margin-top:18px">Quality <small>one dot per paper, coloured by version; ringed dots are the worst 5% (click a dot for the paper, a listed id for the reading view)</small></h3>';
    ['parse','label','resolve'].forEach(function(st){h+='<section class="panel" style="margin-top:10px;padding:10px 12px"><h4 style="margin:0 0 6px;font-size:14px;text-transform:capitalize">'+st+'</h4><div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(320px,1fr));gap:14px">'+
      D.quality_keys[st].map(function(k){var kk=st+'.'+k;return '<div><b style="font-size:12px">'+esc(QT[kk][0])+'</b>'+strip(kk,D.quality[kk]||[])+'</div>'}).join('')+'</div></section>'});
    h+=panel('Eval scores','search recall, idea-linking precision and recall over time',evals(D.evals));
    var R=D.recent.filter(function(r){return (!fs||r.step===fs)&&(!fst||r.status===fst)});
    var chips='<div class="chips" style="margin-bottom:6px">'+[['','All steps']].concat(STEPS.filter(function(s){return D.runs[s]}).map(function(s){return [s,s]})).map(function(x){return '<a class="chip" style="text-decoration:none" aria-pressed="'+(fs===x[0])+'" href="'+esc(Z.link('pipeline','',{step:x[0],status:fst}))+'">'+x[1]+(x[0]?' <small>'+nf(D.runs[x[0]])+'</small>':'')+'</a>'}).join('')+
      ['ok','error','killed'].map(function(s){return '<a class="chip" style="text-decoration:none" aria-pressed="'+(fst===s)+'" href="'+esc(Z.link('pipeline','',{step:fs,status:fst===s?'':s}))+'">'+s+'</a>'}).join('')+'</div>';
    h+=panel('Recent runs','newest 400 runs, including history imported from logs and library files; click a row for the log',chips+(R.length?R.slice(0,60).map(function(r){return runRow(r,now,false)}).join(''):'<div class="empty">No runs match.</div>'));
    el.innerHTML=h;
    var SS=(D.stages&&D.stages.stages)||[],redraw=function(){if(!document.body.contains(el)){window.removeEventListener('resize',redraw);return}arrows(el,SS)};redraw();window.addEventListener('resize',redraw);setTimeout(redraw,300);
    el.onclick=function(e){var cb=e.target.closest('[data-copy]');if(cb){e.stopPropagation();try{navigator.clipboard.writeText(cb.dataset.copy);cb.textContent='copied'}catch(x){}return}
      if(e.target.closest('a,pre,code'))return;var row=e.target.closest('.orow');if(row)runDetail(row.querySelector('.odet'),row.dataset.run)};
    el.querySelectorAll('.orow').forEach(function(row){if(row.parentNode&&row.querySelector('.vchip')&&D.failed.length&&P.open===row.dataset.run)runDetail(row.querySelector('.odet'),row.dataset.run)});
    if(P.open)el.querySelectorAll('.orow[data-run="'+P.open+'"]').forEach(function(row){runDetail(row.querySelector('.odet'),row.dataset.run)});
  })}
Z.view('pipeline',{title:'Pipeline',group:'papers',nav:false,render:render});
})();
