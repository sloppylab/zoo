/* core.js: the Z namespace (see web/README.md). Loaded first. Owns routing, data cache, helpers, nav, compare tray, live poll, ingest. */
(function(){
'use strict';
var Z=window.Z=window.Z||{};
var $=function(s,r){return (r||document).querySelector(s)};
Z.$=$;

/* ---------- helpers ---------- */
Z.esc=function(s){return s==null?'':String(s).replace(/[&<>"]/g,function(c){return{'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'}[c]})};
var esc=Z.esc;
var TODAY=new Date();
Z.ageM=function(d){if(!d)return null;var t=new Date(d+'T00:00:00Z');return (TODAY-t)/2629800000};
Z.fmt={
  /* generic number; digits optional (default: integer if whole, else 1 decimal) */
  num:function(x,d){if(x==null||isNaN(x))return '—';return d==null?(Math.abs(x-Math.round(x))<1e-9?String(Math.round(x)):(+x).toFixed(1)):(+x).toFixed(d)},
  /* 1.2B, 15T, 340M, 8.0K: used for params, tokens, counts */
  params:function(n){if(n==null)return'—';if(n>=1e12)return(n/1e12).toFixed(n>=1e13?0:1)+'T';if(n>=1e9)return(n/1e9).toFixed(n>=1e10?0:1)+'B';if(n>=1e6)return(n/1e6).toFixed(n>=1e7?0:1)+'M';if(n>=1e3)return(n/1e3).toFixed(1)+'K';return String(n)},
  pct:function(x,d){return x==null||isNaN(x)?'—':(+x).toFixed(d==null?1:d)+'%'},
  date:function(s){return s?String(s).slice(0,10):''},
  ago:function(d){var a=Z.ageM(d);if(a==null)return '';if(a<1)return Math.max(0,Math.round(a*30.4))+' d ago';if(a<24)return Math.round(a)+' mo ago';return (a/12).toFixed(1)+' yr ago'}
};
Z.fmt.tokens=Z.fmt.params;
/* signed one-decimal number, used by divergence tables */
Z.f1=function(x){return x==null?'—':(+x).toFixed(1)};
/* value or a grey dash (html) */
Z.dash=function(v){return v==null||v===''?'<span style="color:var(--na)">—</span>':esc(v)};
/* external <a>; (Z.link is the route link) */
Z.ext=function(u,t){return u?'<a href="'+esc(u)+'" target="_blank" rel="noopener">'+esc(t||u.replace(/^https?:\/\//,'').slice(0,50))+'</a>':''};
Z.STAT_LABEL={open:'open',partial:'partial',closed:'closed',unknown:'unchecked',na:'n/a'};
Z.pill=function(s){return '<span class="pill p-'+s+'">'+Z.STAT_LABEL[s]+'</span>'};
Z.tbl=function(head,rows,empty){if(!rows.length)return '<div class="empty">'+esc(empty||'Nothing recorded.')+'</div>';return '<div class="tw"><table><thead><tr>'+head.map(function(x){return '<th>'+x+'</th>'}).join('')+'</tr></thead><tbody>'+rows.join('')+'</tbody></table></div>'};
Z.CLS={fully_open:['Fully open','p-open','Weights, training data, code and recipe all public (true OSS)'],
 open_science:['Open science','p-partial','Weights plus substantial data and code public, but not every part'],
 open_weights_permissive:['Open weights · permissive','p-unknown','Weights under an OSI license (Apache-2.0, MIT, …); data and code closed or not audited'],
 open_weights_restricted:['Open weights · restricted','p-na','Weights downloadable; commercial use allowed under a custom license or usage rules (Llama, Gemma, Qwen license, OpenRAIL, NVIDIA Open Model)'],
 open_weights_noncommercial:['Open weights · non-commercial','p-closed','Weights downloadable for research / non-commercial use only (CC-BY-NC, ResearchRAIL)'],
 open_weights_unknown_license:['Open weights · license ?','p-na','Weights public; license not determined yet'],
 proprietary:['Proprietary','p-closed','API only; weights not released']};
Z.cls=function(m){var c=Z.CLS[m.cls]||['Unclassified','p-na',''];return {k:m.cls,t:c[0],c:c[1],d:c[2]}};
Z.verdict=function(m){
  if(m.access==='api_only'||m.access==='closed')return{k:'api',t:'not applicable (API only)',c:'p-closed'};
  if(!m.audited)return{k:'na',t:'not audited',c:'p-na'};
  if(m.verdict===1)return{k:'yes',t:'fully open',c:'p-open'};
  if(m.verdict===0)return{k:'no',t:'not fully open',c:'p-closed'};
  return{k:'und',t:'undecided (one check missing)',c:'p-partial'};
};
Z.CAUSE={same_protocol:'same protocol: real disagreement',effort_mismatch:'different reasoning effort',harness_or_scaffold:'different harness / agent scaffold',vendor_vs_independent:'vendor vs independent run',unknown:'unknown',identical_copy:'identical (copied)'};
/* one divergence table row (benchmark, lowest, highest, spread, vendor gap, cause) with a tooltip of every source */
Z.divRow=function(d){var f1=Z.f1;var t=Object.keys(d.detail).map(function(k){var x=d.detail[k];return k+': '+f1(x.pct)+(x.effort?' ('+x.effort+')':'')+(x.harness?' ['+x.harness+']':'')}).join('\n');
  return '<tr title="'+esc(t)+'"><td>'+esc(d.bench)+(d.subset?' <small>'+esc(d.subset)+'</small>':'')+'</td><td class="num">'+f1(d.lo)+' <small>'+esc(d.lo_src)+'</small></td><td class="num">'+f1(d.hi)+' <small>'+esc(d.hi_src)+'</small></td><td class="num"><b>'+f1(d.spread)+'</b></td><td class="num">'+(d.gap!=null?(d.gap>0?'+':'')+f1(d.gap):'—')+'</td><td>'+esc(Z.CAUSE[d.cause]||d.cause)+'</td></tr>'};
/* data-pipeline step list of a dataset (html) */
Z.pipeHtml=function(x){var num=Z.fmt.params;
  return '<div class="pipe">'+x.pipe.map(function(p,i){var cnt=[];if(p.docs_in!=null||p.docs_out!=null)cnt.push('docs '+num(p.docs_in)+' → '+num(p.docs_out));if(p.tokens_in!=null||p.tokens_out!=null)cnt.push('tokens '+num(p.tokens_in)+' → '+num(p.tokens_out));
    return '<div class="step"><div class="dot"><b>'+p.o+'</b>'+(i<x.pipe.length-1?'<i></i>':'')+'</div><div class="body"><b>'+esc(p.t.replace(/_/g,' '))+'</b>'+(p.tool?' <span class="mono">'+esc(p.tool)+'</span>':'')+(cnt.length?'<div class="mono" style="color:var(--mute)">'+cnt.join(' · ')+'</div>':'')+(p.params?'<div class="mono" style="color:var(--mute);overflow-wrap:anywhere">'+esc(p.params)+'</div>':'')+(p.notes?'<div style="color:var(--mute)">'+esc(p.notes)+'</div>':'')+(p.url?'<div>'+Z.ext(p.url)+'</div>':'')+'</div></div>'}).join('')+'</div>'};

/* tiny DOM builder: Z.h('div',{class:'x',onclick:fn},'text',node,...) */
Z.h=function(tag,attrs){var e=document.createElement(tag);
  if(attrs)Object.keys(attrs).forEach(function(k){var v=attrs[k];if(v==null||v===false)return;if(k.slice(0,2)==='on'&&typeof v==='function')e.addEventListener(k.slice(2),v);else if(k==='html')e.innerHTML=v;else if(k==='class')e.className=v;else e.setAttribute(k,v===true?'':v)});
  for(var i=2;i<arguments.length;i++){(function add(c){if(c==null||c===false)return;if(Array.isArray(c))return c.forEach(add);e.appendChild(c.nodeType?c:document.createTextNode(String(c)))})(arguments[i])}
  return e};

/* ---------- eval provenance ---------- */
/* score with a provenance tooltip: source, url, kind, tier, harness, shots, effort */
Z.prov=function(ev){
  if(!ev)return '—';
  var s=ev.v!=null?(+ev.v).toFixed(1):ev.raw!=null?(+ev.raw).toFixed(0):'—';
  var t=[ev.src&&('source: '+ev.src),ev.kind&&('kind: '+ev.kind),ev.tier&&('tier: '+ev.tier),ev.harness&&('harness: '+ev.harness),ev.shot!=null&&ev.shot!==''&&('shots: '+ev.shot),ev.eff&&('effort: '+ev.eff),ev.url&&('url: '+ev.url),ev.mir&&'copy of another source'].filter(Boolean).join('\n');
  var h='<span class="prov" title="'+esc(t)+'">'+s+'</span>';
  return ev.url?'<a href="'+esc(ev.url)+'" target="_blank" rel="noopener" style="color:inherit;text-decoration:none">'+h+'</a>':h;
};
/* results are comparable only when effort, harness and shots match */
Z.comparable=function(a,b){var n=function(x){return x==null||x===''?'':String(x)};return !!a&&!!b&&n(a.eff)===n(b.eff)&&n(a.harness)===n(b.harness)&&n(a.shot)===n(b.shot)};

/* ---------- data ---------- */
var cache={};
function getJson(url){return fetch(url).then(function(r){if(!r.ok)throw new Error(url+': HTTP '+r.status);return r.json()})}
function once(k,fn){return cache[k]||(cache[k]=fn())}
Z.data={
  catalog:function(){return once('catalog',function(){return getJson('api/catalog').then(function(c){
    /* Dense models activate every parameter: fill active from total, flagged, so views can plot them on the active axis. */
    c.models.forEach(function(m){var moe=(m.facts&&m.facts.is_moe)||(m.layers||[]).some(function(l){return l.experts>1});
      if(m.active==null&&m.ptot&&!moe&&m.facts&&m.facts.is_moe===0){m.active=m.ptot;m.active_inferred=true}});
    c.models.sort(function(a,b){var o={yes:0,und:1,no:2,na:3,api:4};return o[Z.verdict(a).k]-o[Z.verdict(b).k]||(b.rel||'').localeCompare(a.rel||'')});return c})})},
  datasets:function(){return once('datasets',function(){return getJson('api/datasets')})},   /* object keyed by dataset id */
  divergence:function(){return once('divergence',function(){return getJson('api/divergence').catch(function(){return {items:[],bias:[],bench:[]}})})},
  external:function(){return once('external',function(){return getJson('api/external')})},
  hardware:function(){return once('hardware',function(){return getJson('api/hardware')})},
  /* the one serving calculation (zoo report fit via /api/fit); o = {gpu,gpus,ctx,batch,quant} */
  fit:function(slugs,o){var q='models='+encodeURIComponent(slugs.join(','))+'&gpu='+encodeURIComponent(o.gpu)+'&ctx='+(o.ctx||131072)+'&batch='+(o.batch||1)+(o.gpus?'&gpus='+o.gpus:'')+(o.quant?'&quant='+o.quant:'');return getJson('api/fit?'+q)},
  model:function(slug){return Z.data.catalog().then(function(c){return c.models.filter(function(m){return m.slug===slug})[0]})},
  modelById:function(id){return Z.data.catalog().then(function(c){return c.models.filter(function(m){return m.id==id})[0]})},
  invalidate:function(){cache={}}
};

/* ---------- compare picks ---------- */
Z.pick=(function(){
  var KEY='zoo.pick',MAX=6;
  function read(){try{var a=JSON.parse(localStorage.getItem(KEY)||'[]');return Array.isArray(a)?a.slice(0,MAX):[]}catch(e){return []}}
  function write(a){try{localStorage.setItem(KEY,JSON.stringify(a))}catch(e){}window.dispatchEvent(new CustomEvent('zoo:pick',{detail:a.slice()}))}
  return {max:MAX,
    list:function(){return read()},
    has:function(s){return read().indexOf(s)>=0},
    add:function(s){var a=read();if(a.indexOf(s)>=0)return true;if(a.length>=MAX)return false;a.push(s);write(a);return true},
    remove:function(s){var a=read().filter(function(x){return x!==s});write(a)},
    toggle:function(s){if(Z.pick.has(s)){Z.pick.remove(s);return false}return Z.pick.add(s)},
    clear:function(){write([])}};
})();

/* ---------- routing: #/<view>/<arg>[/<rest>]?k=v ---------- */
var views={},order=[],rendered={group:null,el:null};
var ALIAS={benches:'bench'};
var PLANNED=[['compare','Compare'],['frontier','Frontier'],['benches','Benchmarks'],['gpu','GPU fit']];
/* Z.view(name,{title,nav,render(el,arg,params,rest),group,keep}):
   group: nav highlight / shared pane (model -> 'models'); keep: re-render into the same element when the previous view had the same group (list+detail views). */
Z.view=function(name,o){o=o||{};o.name=name;o.group=o.group||name;if(!views[name])order.push(name);views[name]=o;if(booted)drawNav();return o};
Z.views=function(){return order.map(function(n){return views[n]})};
Z.renderModel=function(el){el.innerHTML='<div class="empty">Model view not loaded.</div>'};  /* replaced by model.js */

function seg(s){return encodeURIComponent(s).replace(/%2C/g,',')}
function qstr(p){var k=Object.keys(p||{}).filter(function(k){return p[k]!=null&&p[k]!==''});return k.length?'?'+k.map(function(x){return encodeURIComponent(x)+'='+encodeURIComponent(p[x]).replace(/%2C/g,',')}).join('&'):''}
Z.link=function(view,arg,params){var a=arg==null||arg===''?'':Array.isArray(arg)?'/'+arg.map(seg).join('/'):'/'+String(arg).split('/').map(seg).join('/');return '#/'+view+a+qstr(params)};
Z.go=function(view,arg,params){location.hash=Z.link(view,arg,params)};
function parse(){
  var h=location.hash.replace(/^#/,''),q='',i=h.indexOf('?');if(i>=0){q=h.slice(i+1);h=h.slice(0,i)}
  var parts=h.replace(/^\/+/,'').split('/').filter(function(x){return x!==''}).map(function(x){try{return decodeURIComponent(x)}catch(e){return x}});
  var p={};q.split('&').forEach(function(kv){if(!kv)return;var j=kv.indexOf('=');var k=j<0?kv:kv.slice(0,j),v=j<0?'':kv.slice(j+1);try{p[decodeURIComponent(k)]=decodeURIComponent(v.replace(/\+/g,' '))}catch(e){}});
  return {view:parts[0]||'',arg:parts[1]||'',rest:parts.slice(2).join('/'),params:p};
}
Z.params=function(){return parse()};
/* merge into the hash params without a history entry and without re-rendering; null/''/false removes a key */
Z.setParams=function(patch){var c=parse(),p=c.params;Object.keys(patch).forEach(function(k){var v=patch[k];if(v==null||v===''||v===false)delete p[k];else p[k]=v});
  var h=Z.link(c.view,[c.arg,c.rest].filter(Boolean).join('/'),p);if(h!==location.hash)history.replaceState(null,'',h)};

var LEGACY_VIEW={div:'divergence',coverage:'coverage',bar:'oss',ds:'datasets'};
/* old single-file hashes: #m<id>[:tab], #ds<id>, #ds, #div, #coverage, #bar */
function legacy(){
  var h=location.hash.replace(/^#/,'');
  if(h===''||h==='/'){location.replace('#/models');return true}
  if(h.charAt(0)==='/')return false;
  var mm=/^m(\d+)(?::(\w+))?$/.exec(h);
  if(mm){Z.data.modelById(mm[1]).then(function(m){location.replace(m?Z.link('model',m.slug+(mm[2]&&mm[2]!=='ov'?'/'+mm[2]:'')):'#/models')});return true}
  var dm=/^ds(\d+)$/.exec(h);if(dm){location.replace(Z.link('dataset',dm[1]));return true}
  if(LEGACY_VIEW[h]){location.replace('#/'+LEGACY_VIEW[h]);return true}
  location.replace('#/models');return true;
}
var seq=0;
function route(){
  if(legacy())return;
  var c=parse(),name=ALIAS[c.view]&&!views[c.view]?ALIAS[c.view]:c.view,v=views[name],main=$('#app');
  var n=++seq;
  drawNav(v?v.group:name);
  if(!v){
    rendered={group:null,el:null};
    main.innerHTML='<div class="soonbox"><h2>'+esc(planTitle(c.view)||c.view||'View')+'</h2><p>Coming soon.</p><p><a href="#/models">Back to models</a></p></div>';stats();return}
  document.title=(v.title?v.title+' · ':'')+'Open Model Registry';
  var el;
  if(v.keep&&rendered.group===v.group&&rendered.el&&rendered.el.parentNode===main)el=rendered.el;
  else{el=document.createElement('div');el.className='pane';main.innerHTML='';main.appendChild(el)}   /* a fresh element per navigation: late async writes of an old view land in a detached node */
  rendered={group:v.group,el:el};
  Z.data.catalog().then(function(){if(n!==seq)return;return v.render(el,c.arg,c.params,c.rest)}).then(function(){stats()}).catch(function(e){if(n===seq&&el.parentNode)el.innerHTML='<div class="empty">Failed to load: '+esc(e.message)+'</div>';console.error(e)});
}
function planTitle(n){var r=PLANNED.filter(function(p){return p[0]===n})[0];return r&&r[1]}
Z.refresh=route;   /* re-render the current view */

/* ---------- shell: nav ---------- */
var booted=false;
function drawNav(active){
  var nav=$('#nav');if(!nav)return;
  if(active===undefined)active=nav.dataset.active;nav.dataset.active=active||'';
  var items=order.map(function(n){return views[n]}).filter(function(v){return v.nav});
  PLANNED.forEach(function(p){if(!items.some(function(v){return v.name===p[0]||(ALIAS[p[0]]===v.name)}))items.push({name:p[0],title:p[1],group:p[0],soon:!views[ALIAS[p[0]]||p[0]]})});
  nav.innerHTML=items.map(function(v){return '<a href="'+Z.link(v.name)+'"'+(v.soon?' class="soon"':'')+(v.group===active||v.name===active?' aria-current="page"':'')+'>'+esc(v.title||v.name)+'</a>'}).join('');
}
function stats(){
  Z.data.catalog().then(function(CAT){
    var M=CAT.models,A=M.filter(function(m){return m.audited&&m.access!=='api_only'}),c=CAT.counts;
    $('#stats').innerHTML=[[M.filter(function(m){return m.cls==='fully_open'}).length,'fully open'],[M.filter(function(m){return m.cls==='open_science'}).length,'open science'],[M.filter(function(m){return (m.cls||'').indexOf('open_weights')===0}).length,'open weights only'],[M.filter(function(m){return m.cls==='proprietary'}).length,'proprietary'],[A.length,'audited'],[c.datasets,'datasets'],[c.training_stages,'training stages'],[c.pipeline_steps,'pipeline steps'],[c.eval_results,'benchmark results']].map(function(x){return '<div class="stat"><b>'+x[0]+'</b><span>'+x[1]+'</span></div>'}).join('');
  }).catch(function(){});
}

/* ---------- compare tray (global) ---------- */
function tray(){
  var t=$('#tray');if(!t)return;var L=Z.pick.list();
  document.body.classList.toggle('has-tray',L.length>0);
  t.hidden=!L.length;
  t.innerHTML=L.length?'<div class="in"><span class="tt">Compare ('+L.length+'/'+Z.pick.max+')</span>'+L.map(function(s){return '<span class="tc"><span>'+esc(s)+'</span><button data-rm="'+esc(s)+'" aria-label="Remove '+esc(s)+' from compare" title="Remove">×</button></span>'}).join('')+'<button class="chip" id="trayclear">Clear</button><a class="go" href="'+Z.link('compare',L.join(','))+'">Open compare</a></div>':'';
  t.querySelectorAll('[data-rm]').forEach(function(b){b.onclick=function(){Z.pick.remove(b.dataset.rm)}});
  var cl=$('#trayclear');if(cl)cl.onclick=function(){Z.pick.clear()};
  document.querySelectorAll('.pickbtn[data-slug]').forEach(function(b){var on=L.indexOf(b.dataset.slug)>=0;b.setAttribute('aria-pressed',on);b.textContent=on?'✓ compare':'+ compare'});
}
/* html of the "+ compare" toggle for a model; clicks are handled by one delegated listener */
Z.pickBtn=function(slug){var on=Z.pick.has(slug);return '<button type="button" class="pickbtn" data-slug="'+esc(slug)+'" aria-pressed="'+on+'" title="Add to the compare tray (max '+Z.pick.max+')">'+(on?'✓ compare':'+ compare')+'</button>'};
document.addEventListener('click',function(e){var b=e.target.closest&&e.target.closest('.pickbtn[data-slug]');if(!b)return;e.preventDefault();e.stopPropagation();
  if(!Z.pick.toggle(b.dataset.slug))alert('Compare holds at most '+Z.pick.max+' models.')},true);
window.addEventListener('zoo:pick',tray);
window.addEventListener('storage',function(e){if(e.key==='zoo.pick')tray()});

/* ---------- live poll + ingest ---------- */
var lastV=null;
function poll(){fetch('api/version').then(function(r){return r.json()}).then(function(j){var v=JSON.stringify(j.v),el=$('#live');
  if(el)el.textContent='live · '+new Date().toLocaleTimeString();
  if(lastV&&v!==lastV){Z.data.invalidate();route();if(el)el.textContent='updated '+new Date().toLocaleTimeString()}
  lastV=v}).catch(function(){var el=$('#live');if(el)el.textContent='offline'})}
function boot(){
  booted=true;drawNav();tray();
  window.addEventListener('hashchange',route);
  $('#add').onclick=function(){$('#file').click()};
  $('#file').onchange=function(e){var f=e.target.files[0];if(!f)return;f.text().then(function(t){return fetch('api/ingest',{method:'POST',headers:{'Content-Type':'application/json'},body:t})}).then(function(r){return r.json()}).then(function(j){$('#live').textContent=j.ok?'loaded '+j.file:'error: '+(j.error||j.log)}).catch(function(err){$('#live').textContent='error: '+err.message});e.target.value=''};
  setInterval(poll,5000);poll();
  route();
}
if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',boot);else boot();
})();
