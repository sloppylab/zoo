/* pipeline.js: observability of the paper/data pipeline. Route: #/pipeline?step=<s>&status=<ok|error|killed>
   Data: GET /api/obs (funnel, live and failed runs, LLM spend vs the owner caps, quality per step, eval scores; py/obs_api.py, data/obs.db),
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

/* ---- (a) funnel: bar width is log-scaled (indexed is ~10^6, labelled ~10^1) */
function funnel(F){
  var st=[['Indexed',F.indexed,pl({}),'arXiv CS + stat.ML, title and abstract'],['Downloaded',F.downloaded,pl({have:'f',sort:'new'}),'LaTeX source or PDF in library/'],['Parsed',F.parsed,pl({have:'p',sort:'new'}),'sections, tables, roles'],
    ['Labelled',F.labelled,'#labelled','labels cached (LLM done, not necessarily resolved)'],['Resolved',F.resolved,pl({have:'l',sort:'new'}),'ideas and claims merged into the registry (v3 file)']];
  var lm=Math.log10(Math.max(10,F.indexed||10));
  return st.map(function(s,i){var w=Math.max(2,100*Math.log10(Math.max(1,s[1]||1))/lm),prev=i?st[i-1][1]:null;
    return '<div style="display:flex;align-items:center;gap:10px;margin:5px 0"><div style="width:96px;font-size:13px">'+s[0]+'</div><div style="flex:1;background:var(--soft);border-radius:5px;height:22px" title="'+esc(s[3])+'"><div style="width:'+w.toFixed(1)+'%;height:100%;border-radius:5px;background:var(--c1);opacity:'+(1-i*0.12)+'"></div></div>'+
      '<a href="'+esc(s[2])+'" style="width:84px;text-align:right;font-family:var(--font-mono);font-weight:600">'+nf(s[1])+'</a><small style="width:150px;color:var(--mute)">'+(prev&&s[1]!=null?(100*s[1]/prev).toFixed(prev>1e4?3:1)+'% of previous':'')+'</small></div>'}).join('')+
    '<p style="font-size:12px;color:var(--mute);margin:6px 0 0">Bar length is logarithmic. Click a number for those papers.</p>'}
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

function render(el,arg,P){
  P=P||{};el.innerHTML='<section class="panel detail"><div class="empty">Loading pipeline state…</div></section>';
  return fetch('api/obs').then(function(r){if(!r.ok)throw new Error('api/obs '+r.status);return r.json()}).then(function(D){
    var now=D.now,B=D.budget,F=D.funnel,fs=P.step||'',fst=P.status||'';
    var h='<div class="dh"><div><h2>Pipeline <small style="font-weight:400;color:var(--mute)">what ran, what failed, what it cost</small></h2><div class="sub"><span>'+nf(Object.keys(D.runs).reduce(function(a,k){return a+D.runs[k]},0))+' runs recorded in data/obs.db</span></div></div></div>';
    h+=panel('Live runs',D.running.length+' running',D.running.length?D.running.map(function(r){return runRow(r,now,true)}).join(''):'<div class="empty">Nothing running. A run is "running" while its heartbeat is under 3 minutes old.</div>');
    h+=panel('Failed or killed','last 14 days, not fixed by a later successful run of the same paper and step',D.failed.length?D.failed.map(function(r){return runRow(r,now,false)}).join(''):'<div class="empty">No unresolved failures.</div>');
    h+=panel('LLM spend','OpenCode Go list price, caps from the owner: rolling 5 hours and 7 days','<div style="display:flex;gap:24px;flex-wrap:wrap">'+gauge('Last 5 hours',B.h5,B.caps.h5,'')+gauge('Last 7 days',B.d7,B.caps.d7,'')+'</div>'+
      '<h4 style="margin:14px 0 4px;font-size:13px">Per day</h4>'+dailyChart(D.daily,now)+'<h4 style="margin:12px 0 6px;font-size:13px">Per step, last 7 days</h4>'+stepBar(D.by_step));
    h+=panel('Funnel','how far the papers got',funnel(F)+'<div style="margin-top:8px;font-size:12px"><b>Parsed, not labelled</b> ('+nf(F.parsed-F.labelled>0?F.parsed-F.labelled:F.parsed_not_labelled.length)+'): '+idChips(F.parsed_not_labelled.slice(0,25),'none')+'</div>'+
      '<div id="labelled" style="margin-top:6px;font-size:12px"><b>Labelled, not resolved</b> ('+F.labelled_not_resolved.length+'): '+idChips(F.labelled_not_resolved,'none')+'</div>');
    h+='<h3 class="h3" style="margin-top:18px">Quality <small>one dot per paper, coloured by version; ringed dots are the worst 5% (click a dot for the paper, a listed id for the reading view)</small></h3>';
    ['parse','label','resolve'].forEach(function(st){h+='<section class="panel" style="margin-top:10px;padding:10px 12px"><h4 style="margin:0 0 6px;font-size:14px;text-transform:capitalize">'+st+'</h4><div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(320px,1fr));gap:14px">'+
      D.quality_keys[st].map(function(k){var kk=st+'.'+k;return '<div><b style="font-size:12px">'+esc(QT[kk][0])+'</b>'+strip(kk,D.quality[kk]||[])+'</div>'}).join('')+'</div></section>'});
    h+=panel('Eval scores','search recall, idea-linking precision and recall over time',evals(D.evals));
    var R=D.recent.filter(function(r){return (!fs||r.step===fs)&&(!fst||r.status===fst)});
    var chips='<div class="chips" style="margin-bottom:6px">'+[['','All steps']].concat(STEPS.filter(function(s){return D.runs[s]}).map(function(s){return [s,s]})).map(function(x){return '<a class="chip" style="text-decoration:none" aria-pressed="'+(fs===x[0])+'" href="'+esc(Z.link('pipeline','',{step:x[0],status:fst}))+'">'+x[1]+(x[0]?' <small>'+nf(D.runs[x[0]])+'</small>':'')+'</a>'}).join('')+
      ['ok','error','killed'].map(function(s){return '<a class="chip" style="text-decoration:none" aria-pressed="'+(fst===s)+'" href="'+esc(Z.link('pipeline','',{step:fs,status:fst===s?'':s}))+'">'+s+'</a>'}).join('')+'</div>';
    h+=panel('Recent runs','instrumented runs only (history imported from logs and library files is in the charts above)',chips+(R.length?R.map(function(r){return runRow(r,now,false)}).join(''):'<div class="empty">No runs match.</div>'));
    el.innerHTML=h;
    el.onclick=function(e){var cb=e.target.closest('[data-copy]');if(cb){e.stopPropagation();try{navigator.clipboard.writeText(cb.dataset.copy);cb.textContent='copied'}catch(x){}return}
      if(e.target.closest('a,pre,code'))return;var row=e.target.closest('.orow');if(row)runDetail(row.querySelector('.odet'),row.dataset.run)};
    el.querySelectorAll('.orow').forEach(function(row){if(row.parentNode&&row.querySelector('.vchip')&&D.failed.length&&P.open===row.dataset.run)runDetail(row.querySelector('.odet'),row.dataset.run)});
    if(P.open)el.querySelectorAll('.orow[data-run="'+P.open+'"]').forEach(function(row){runDetail(row.querySelector('.odet'),row.dataset.run)});
  })}
Z.view('pipeline',{title:'Pipeline',group:'papers',nav:false,render:render});
})();
