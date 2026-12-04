/* sync.js: is everything we pull from outside up to date, and how complete is what we hold? Route: #/sync
   Data: GET /api/sync (py/sync_api.py): sources with age against their cadence, the 10-minute tick, coverage X-of-N, repos waiting for review.
   Polls every 10 s while the page is open. Every source links to its run log (#/pipeline), every coverage bar to the view that lists the gaps. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
var COL={fresh:'var(--c2)',running:'var(--c1)',stale:'var(--c3)',failing:'var(--c4)',never:'var(--mute)'};
var CAD=[['hourly','Every hour','light: stats and prices'],['daily','Every day','models, leaderboards, papers'],['weekly','Every week','heavy: bulk metadata and catalogues']];
function nf(x){return x==null?'-':Number(x).toLocaleString('en-US')}
function dur(s){s=Math.abs(s);return s<90?Math.round(s)+' s':s<5400?Math.round(s/60)+' min':s<172800?(s/3600).toFixed(1)+' h':Math.round(s/86400)+' d'}
function mb(b){return b==null?'':b>=1e6?(b/1e6).toFixed(1)+' MB':Math.round(b/1e3)+' kB'}
function css(){if(document.getElementById('sync-css'))return;var s=document.createElement('style');s.id='sync-css';s.textContent=
 '.sy-hero{display:flex;gap:22px;flex-wrap:wrap;align-items:center;padding:16px 18px;border:1px solid var(--line);border-radius:12px;background:var(--panel)}'+
 '.sy-ring{width:104px;height:104px;flex:none}.sy-big{font-size:34px;font-weight:700;line-height:1}.sy-hero small{color:var(--mute)}'+
 '.sy-kpi{display:flex;gap:26px;flex-wrap:wrap;margin-left:auto}.sy-kpi div{min-width:92px}.sy-kpi b{display:block;font-size:22px}.sy-kpi span{font-size:12px;color:var(--mute)}'+
 '.sy-dot{display:inline-block;width:9px;height:9px;border-radius:50%;margin-right:6px;background:var(--c2)}.sy-live .sy-dot{background:var(--c1);animation:sypulse 1.2s infinite}'+
 '@keyframes sypulse{0%{box-shadow:0 0 0 0 rgba(47,111,176,.6)}100%{box-shadow:0 0 0 9px rgba(47,111,176,0)}}'+
 '.sy-grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(330px,1fr));gap:10px}'+
 '.sy-card{border:1px solid var(--line);border-radius:10px;padding:10px 12px;background:var(--panel);color:inherit;text-decoration:none;display:block}.sy-card:hover{border-color:var(--accent)}'+
 '.sy-top{display:flex;justify-content:space-between;gap:8px;align-items:baseline}.sy-top b{font-size:13.5px}.sy-st{font-size:11px;white-space:nowrap}'+
 '.sy-bar{height:9px;border-radius:5px;background:var(--soft);overflow:hidden;margin:7px 0 5px;position:relative}.sy-bar i{display:block;height:100%;border-radius:5px;transition:width .6s}'+
 '.sy-run i{background-image:linear-gradient(45deg,rgba(255,255,255,.35) 25%,transparent 25%,transparent 50%,rgba(255,255,255,.35) 50%,rgba(255,255,255,.35) 75%,transparent 75%);background-size:16px 16px;animation:systripe .8s linear infinite}'+
 '@keyframes systripe{to{background-position:16px 0}}'+
 '.sy-meta{font-size:11.5px;color:var(--mute);display:flex;gap:10px;flex-wrap:wrap}.sy-err{font-size:11.5px;color:var(--c4);margin-top:3px}'+
 '.sy-cov{display:grid;grid-template-columns:minmax(210px,300px) 1fr 120px;gap:12px;align-items:center;padding:6px 0;border-top:1px solid var(--line);color:inherit;text-decoration:none;font-size:13px}.sy-cov:hover{background:var(--soft)}'+
 '.sy-cov .sy-bar{margin:0;height:12px}.sy-cov small{color:var(--mute);display:block;font-size:11px}.sy-cov span{text-align:right;font-family:var(--font-mono);font-size:12px}'+
 '.sy-h{margin:22px 0 8px;font-size:15px}.sy-h small{font-weight:400;color:var(--mute);margin-left:6px}.sy-q code{display:block;margin:6px 0;padding:6px 8px;background:var(--soft);border-radius:6px;font-size:12px;overflow-x:auto}';
 document.head.appendChild(s)}
function ring(p,col){var r=44,c=2*Math.PI*r;return '<svg class="sy-ring" viewBox="0 0 104 104" role="img" aria-label="'+Math.round(p*100)+'% of sources fresh"><circle cx="52" cy="52" r="'+r+'" fill="none" stroke="var(--soft)" stroke-width="10"/>'+
 '<circle cx="52" cy="52" r="'+r+'" fill="none" stroke="'+col+'" stroke-width="10" stroke-linecap="round" stroke-dasharray="'+(c*p).toFixed(1)+' '+c.toFixed(1)+'" transform="rotate(-90 52 52)" style="transition:stroke-dasharray .6s"/>'+
 '<text x="52" y="58" text-anchor="middle" style="font-size:22px;font-weight:700;fill:var(--ink)">'+Math.round(p*100)+'%</text></svg>'}
function card(r,now){
  var iv=r.interval,left=r.age==null?0:Math.max(0,1-r.age/iv),col=COL[r.status]||'var(--mute)',run=r.status==='running';
  var w=run?100:r.status==='never'?0:Math.max(4,left*100);
  var state=run?'running now':r.status==='never'?'never run':r.status==='failing'?'failing':r.status==='stale'?'overdue':'fresh';
  var next=run?'':r.status==='never'?'due on the next tick':r.due_in!=null&&r.due_in>0?'next in '+dur(r.due_in):'due on the next tick';
  var href=r.run?Z.link('pipeline','',{step:'import'}):Z.link('pipeline');
  return '<a class="sy-card" href="'+esc(href)+'" title="'+esc(r.pulls)+'"><div class="sy-top"><b>'+esc(r.name)+(r.heavy?' <small style="color:var(--mute);font-weight:400">heavy</small>':'')+'</b>'+
   '<span class="sy-st" style="color:'+col+'">&#9679; '+state+'</span></div>'+
   '<div class="sy-bar'+(run?' sy-run':'')+'" role="img" aria-label="'+esc(r.name)+': '+state+'"><i style="width:'+w.toFixed(1)+'%;background:'+col+'"></i></div>'+
   '<div class="sy-meta"><span>'+(r.age!=null?'ok '+dur(r.age)+' ago':'no success yet')+'</span>'+(next?'<span>'+next+'</span>':'')+
   (r.rows_added!=null?'<span>+'+nf(r.rows_added)+' / ~'+nf(r.rows_changed)+' rows</span>':'')+(r.bytes_down?'<span>'+mb(r.bytes_down)+'</span>':'')+(r.secs!=null?'<span>'+Math.round(r.secs)+' s</span>':'')+'</div>'+
   (r.error?'<div class="sy-err">'+esc(String(r.error).slice(0,140))+'</div>':'')+'</a>'}
function cov(c){var p=c.of?c.have/c.of:0,col=p>=0.95?'var(--c2)':p>=0.7?'var(--c3)':'var(--c4)';
  return '<a class="sy-cov" href="'+esc(Z.link(c.view))+'"><div>'+esc(c.label)+'<small>'+nf(c.have)+' of '+nf(c.of)+' '+esc(c.where)+'</small></div>'+
   '<div class="sy-bar" role="img" aria-label="'+esc(c.label)+' '+Math.round(p*100)+'%"><i style="width:'+(p*100).toFixed(1)+'%;background:'+col+'"></i></div><span>'+(p*100).toFixed(p<1&&p>0.995?1:0)+'%</span></a>'}
function draw(el,D){
  var S=D.sources,now=D.now,nfresh=S.filter(function(s){return s.status==='fresh'||s.status==='running'}).length,live=S.some(function(s){return s.status==='running'});
  var bad=S.filter(function(s){return s.status==='failing'}).length,p=S.length?nfresh/S.length:0,col=p>=0.9?'var(--c2)':p>=0.7?'var(--c3)':'var(--c4)';
  var nextTick=D.tick.last?Math.max(0,D.tick.last+D.tick.every_s-now):null;
  var h='<div class="dh"><div><h2>Sync <small style="font-weight:400;color:var(--mute)">is everything we pull from outside up to date</small></h2></div></div>'+
   '<div class="sy-hero'+(live?' sy-live':'')+'">'+ring(p,col)+'<div><div class="sy-big">'+nfresh+' of '+S.length+'</div><div>sources fresh'+(bad?' · <b style="color:var(--c4)">'+bad+' failing</b>':'')+'</div>'+
   '<small><span class="sy-dot"></span>'+(live?'syncing now':'idle')+' · checked every '+dur(D.tick.every_s)+(nextTick!=null?' · next check in '+dur(nextTick):'')+(D.tick.last?' · last check '+dur(now-D.tick.last)+' ago':'')+'</small></div>'+
   '<div class="sy-kpi"><div><b>'+nf(D.models.total)+'</b><span>models</span></div><div><b>'+nf(D.models.open)+'</b><span>open weights, synced with HF</span></div><div><b>'+nf(D.models.api)+'</b><span>API only, synced with OpenRouter</span></div></div></div>';
  h+='<h3 class="sy-h">Completeness<small>how much of what we should hold we actually hold; click a bar to see the gaps</small></h3><div>'+D.coverage.map(cov).join('')+'</div>';
  CAD.forEach(function(c){var R=S.filter(function(s){return s.cadence===c[0]});if(!R.length)return;
    var ord={failing:0,stale:1,never:2,running:3,fresh:4};R.sort(function(a,b){return ord[a.status]-ord[b.status]||String(a.name).localeCompare(b.name)});
    h+='<h3 class="sy-h">'+c[1]+'<small>'+c[2]+' · '+R.filter(function(s){return s.status==='fresh'||s.status==='running'}).length+' of '+R.length+' fresh</small></h3><div class="sy-grid">'+R.map(function(r){return card(r,now)}).join('')+'</div>'});
  var C=D.candidates;
  h+='<h3 class="sy-h">Found on Hugging Face, not in the registry yet<small>'+nf(C.n)+' repos waiting for review</small></h3><div class="sy-q">'+
    (C.sample.length?'<div style="font-size:12.5px;color:var(--mute)">newest first: '+C.sample.map(function(x){return '<a href="https://huggingface.co/'+esc(x)+'" target="_blank" rel="noopener">'+esc(x)+'</a>'}).join(' · ')+'</div>':'<div class="empty">Nothing waiting.</div>')+
    '<code>cd zoo &amp;&amp; py/add_many.sh seeds/models/hf_candidates.txt</code></div>';
  h+='<p style="color:var(--mute);font-size:12px;margin-top:18px">Bars show how much of a source\'s refresh interval is left: full = just synced, empty = due. Updates every 10 s. Schedule: docs/SOURCES.md.</p>';
  el.innerHTML=h}
function render(el){
  css();el.innerHTML='<section class="panel detail"><div class="empty">Loading sync state…</div></section>';
  var alive=true,t=null;
  function load(){if(!alive||!document.body.contains(el)){alive=false;return}
    fetch('api/sync').then(function(r){if(!r.ok)throw new Error('api/sync '+r.status);return r.json()}).then(function(D){if(alive&&document.body.contains(el))draw(el,D)})
     .catch(function(e){if(alive)el.innerHTML='<section class="panel detail"><div class="empty">Could not load sync state: '+esc(String(e.message))+'</div></section>'})
     .then(function(){if(alive)t=setTimeout(load,10000)})}
  load();return Promise.resolve()}
Z.view('sync',{title:'Sync',group:'models',nav:false,render:render});
})();
