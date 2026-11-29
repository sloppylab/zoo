/* stage.js: metrics page of one pipeline stage. Route: #/stage/<id>  Data: GET /api/stage?id= (spec py/pipeline_stages.py METRICS, values py/stage_metrics.py).
   Per metric: value, status colour against the target, series (versions or runs), worst examples as links. GOOD = output correct, RIGHT = output is what we need. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
var COL={green:'var(--c2)',amber:'var(--c3)',red:'var(--c4)',none:'var(--mute)',info:'var(--c1)'};
var LBL={green:'good',amber:'watch',red:'bad',none:'not measured yet',info:'info'};
function nf(x){return Number(x).toLocaleString('en-US')}
function fmt(m){
  if(m.value==null)return '-';if(m.text)return m.text;var v=m.value;
  switch(m.fmt){case 'pct':return (100*v).toFixed(v<0.1&&v>0?1:0)+'%';case 'usd':return '$'+v.toFixed(3);case 'int':return nf(Math.round(v));case 'sec':return v.toFixed(2)+' s';case 'days':return v.toFixed(0)+' days';default:return Math.abs(v)>=100?nf(Math.round(v)):(Math.round(v*100)/100)+''}}
function tgt(m){
  if(m.green==null)return 'no target (information)';var f=function(x){return fmt({value:x,fmt:m.fmt})};
  return m.dir==='down'?'green &le; '+f(m.green)+', amber &le; '+f(m.amber):'green &ge; '+f(m.green)+', amber &ge; '+f(m.amber)}
function spark(S,col){
  if(!S||S.length<2)return S&&S.length===1?'<small style="color:var(--mute)">one point: '+esc(S[0][0])+' '+(Math.round(S[0][1]*1000)/1000)+'</small>':'';
  var W=200,H=44,mx=Math.max.apply(null,S.map(function(s){return s[1]})),mn=Math.min(0,Math.min.apply(null,S.map(function(s){return s[1]}))),r=(mx-mn)||1;
  var X=function(i){return 4+(W-8)*i/(S.length-1)},Y=function(v){return 4+(H-8)*(1-(v-mn)/r)};
  return '<svg viewBox="0 0 '+W+' '+H+'" width="200" height="44" role="img" aria-label="trend"><polyline fill="none" style="stroke:'+col+';stroke-width:2" points="'+S.map(function(s,i){return X(i).toFixed(1)+','+Y(s[1]).toFixed(1)}).join(' ')+'"/>'+
    S.map(function(s,i){return '<circle cx="'+X(i).toFixed(1)+'" cy="'+Y(s[1]).toFixed(1)+'" r="3.5" style="fill:'+col+'"><title>'+esc(s[0])+': '+(Math.round(s[1]*1000)/1000)+'</title></circle>'}).join('')+'</svg><div style="font-size:10px;color:var(--mute)">'+esc(S[0][0])+' &rarr; '+esc(S[S.length-1][0])+'</div>'}
function ex(w){
  var t=esc(w.label)+(w.note?' <small style="color:var(--mute)">'+esc(w.note)+'</small>':'');
  return w.link&&w.link[1]!==undefined&&(w.link[1]!==''||w.link[0]==='papers'||w.link[0]==='pipeline')?'<a href="'+esc(Z.link(w.link[0],w.link[1],w.link[2]||{}))+'">'+t+'</a>':t}
function card(m){
  var col=COL[m.status]||COL.none;
  var h='<section class="panel mcard" id="m-'+esc(m.id)+'" style="padding:10px 12px;border-left:5px solid '+col+';min-width:0"><div style="display:flex;justify-content:space-between;gap:8px;align-items:baseline"><b>'+esc(m.name)+'</b>'+
    '<span class="vchip" title="GOOD: output is correct. RIGHT: output is what we need.">'+esc(m.kind.toUpperCase())+'</span></div>'+
    '<div style="display:flex;gap:14px;align-items:flex-end;flex-wrap:wrap;margin:6px 0"><div><div style="font-size:30px;font-weight:700;font-family:var(--font-mono);color:'+col+';line-height:1.1">'+esc(fmt(m))+'</div>'+
    '<div style="color:'+col+';font-weight:600;font-size:12px">'+LBL[m.status]+(m.ci?' <span style="color:var(--mute);font-weight:400">95% CI '+(100*m.ci[0]).toFixed(0)+'-'+(100*m.ci[1]).toFixed(0)+'%, n='+nf(m.n)+'</span>':m.n!=null?' <span style="color:var(--mute);font-weight:400">n='+nf(m.n)+'</span>':'')+'</div></div><div>'+spark(m.series,col)+'</div></div>'+
    '<div style="font-size:12px;margin:2px 0">'+esc(m.defn)+'</div><div style="font-size:12px;color:var(--mute)">target: '+tgt(m)+'</div>';
  if(m.detail)h+='<div style="font-size:12px;margin-top:4px">'+esc(m.detail)+'</div>';
  if(m.todo)h+='<div style="font-size:12px;margin-top:4px;padding:6px;background:var(--soft);border-radius:6px"><b>How to measure:</b> '+esc(m.todo)+'</div>';
  h+='<div style="font-size:11px;color:var(--mute);margin-top:4px">computed from: <code>'+esc(m.how)+'</code></div>';
  if(m.worst&&m.worst.length)h+='<div style="font-size:12px;margin-top:6px"><b>Worst examples</b><ul style="margin:2px 0 0 16px;padding:0">'+m.worst.map(function(w){return '<li>'+ex(w)+'</li>'}).join('')+'</ul></div>';
  return h+'</section>'}
function render(el,id,P){
  if(!id){location.replace(Z.link('pipeline'));return}
  el.innerHTML='<section class="panel detail"><div class="empty">Computing metrics…</div></section>';
  return fetch('api/stage?id='+encodeURIComponent(id)).then(function(r){if(!r.ok)throw new Error('api/stage '+r.status);return r.json()}).then(function(D){
    var ms=D.metrics||[],cnt={red:0,amber:0,green:0,none:0};ms.forEach(function(m){if(cnt[m.status]!=null)cnt[m.status]++});
    var a=D.audit;
    var h='<div class="dh"><div><h2>'+esc(D.name)+' <small style="font-weight:400;color:var(--mute)">stage metrics</small></h2><div class="sub"><span><a href="'+esc(Z.link('pipeline'))+'">&larr; Pipeline</a></span></div></div></div>'+
      '<section class="panel" style="margin-top:10px;padding:10px 12px"><div>'+esc(D.what)+'</div><div style="margin-top:6px"><b>What good looks like:</b> '+esc(D.looks)+'</div>'+
      '<div style="margin-top:6px;font-size:12px;color:var(--mute)"><span style="color:var(--c4);font-weight:600">'+cnt.red+' bad</span> · <span style="color:var(--c3);font-weight:600">'+cnt.amber+' watch</span> · <span style="color:var(--c2);font-weight:600">'+cnt.green+' good</span> · '+cnt.none+' not measured yet · <code>'+esc(D.tool)+'</code></div>'+
      '<div style="margin-top:4px;font-size:12px">'+(a?'Last audit <b>'+esc(a.date)+'</b>, sample n='+a.n+': wrong '+a.wrong+' = '+Math.round(100*a.wrong/a.n)+'% (95% CI '+Math.round(100*a.wrong_ci[0])+'-'+Math.round(100*a.wrong_ci[1])+'%), wrong or partly '+Math.round(100*a.partly/a.n)+'% (CI '+Math.round(100*a.partly_ci[0])+'-'+Math.round(100*a.partly_ci[1])+'%). Report: tests/audit/REPORT.md':'No audit sample for this stage; metrics come from live counts and eval series.')+'</div></section>'+
      '<div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(340px,1fr));gap:10px;margin-top:10px"><style>.mcard code{word-break:break-all}</style>'+ms.map(card).join('')+'</div>';
    el.innerHTML=h})
  .catch(function(e){el.innerHTML='<section class="panel detail"><div class="empty">'+esc(e.message)+'</div></section>'})}
Z.view('stage',{title:'Stage metrics',group:'papers',nav:false,render:render});
})();
