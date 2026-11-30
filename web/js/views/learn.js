/* learn.js: learning path (#/learn): the next significant papers you have not read, prerequisites first. Data: GET /api/learn (py/open_api.py),
   POST /api/paper-read {id, read} -> seeds/paper_read.csv. Also Z.readBtn(el, ax): the mark-as-read button on #/paper and #/read. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc,ST=document.createElement('style');
ST.textContent='.rdbtn{font:inherit;font-size:12px;padding:2px 10px;border:1px solid var(--line);border-radius:99px;background:var(--bg);color:var(--ink);cursor:pointer}.rdbtn[aria-pressed="true"]{background:var(--c2);color:var(--accent-ink);border-color:var(--c2)}';document.head.appendChild(ST);
function post(id,read){return fetch('api/paper-read',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({id:id,read:read})}).then(function(r){return r.json().then(function(j){if(!r.ok||!j.ok)throw new Error(j.error||r.status)})})}
function btn(ax,on,cb){var b=document.createElement('button');b.className='rdbtn';b.type='button';
  function draw(){b.setAttribute('aria-pressed',on);b.textContent=on?'✓ read':'mark as read';b.title=on?'Click to mark as unread':'Saved in seeds/paper_read.csv; feeds the learning path'}
  draw();b.onclick=function(){b.disabled=true;post(ax,!on).then(function(){on=!on;draw();if(cb)cb(on)}).catch(function(e){b.title='Not saved: '+e.message}).then(function(){b.disabled=false})};return b}
Z.readBtn=function(el,ax){var host=el.querySelector('.sub')||el.querySelector('h2');if(!host)return;
  fetch('api/learn?read=1').then(function(r){return r.ok?r.json():null}).catch(function(){return null}).then(function(D){
    var on=!!(D&&D.read_list&&D.read_list.indexOf(ax)>=0);host.appendChild(btn(ax,on))})};
function row(p,i,done){
  var d=document.createElement('div');d.style.cssText='border-top:1px solid var(--line);padding:10px 0';
  var ideas=p.ideas.length?p.ideas.map(function(x){return '<a class="fl vchip" href="'+esc(Z.link('idea',x.slug))+'">'+esc(x.name)+(x.claims?' <small>'+x.claims+'</small>':'')+'</a>'}).join(''):'';
  d.innerHTML='<div><span class="mono" style="color:var(--mute)">'+(i+1)+'.</span> '+(Z.ico?Z.ico('l',p.labelled):'')+'<b><a href="'+esc(Z.link('paper',p.ax))+'">'+esc(p.t||p.ax)+'</a></b> <small style="color:var(--mute)">'+(p.y||'')+' · '+(p.c||0).toLocaleString('en-US')+' citations ('+p.c24.toLocaleString('en-US')+' in 24 months) · cited by '+p.b+' model reports</small>'+(i===0?' <b style="color:var(--c2)">read next</b>':'')+'</div>'+
    (p.need.length?'<div style="font-size:12px;color:var(--c3)">builds on: '+p.need.map(function(n){return '<a href="'+esc(Z.link('paper',n.ax))+'">'+esc(n.t||n.ax)+'</a>'}).join('; ')+'</div>':'')+
    '<div style="font-size:13px;max-width:110ch;margin:3px 0"><span style="color:var(--mute)">Why it matters: </span>'+(p.why?esc(p.why):esc(p.abs||'no abstract'))+'</div>'+
    '<div style="font-size:12px"><span style="color:var(--mute)">Ideas it introduces: </span>'+(ideas||(p.labelled?'<span style="color:var(--mute)">none matched</span>':'<span style="color:var(--mute)">not labelled yet (<a href="'+esc(Z.link('read',p.ax))+'">read it paragraph by paragraph</a>; labelling: scripts/pilot/label_v3.py)</span>'))+'</div>';
  var a=document.createElement('div');a.style.marginTop='4px';a.appendChild(btn(p.ax,false,function(on){if(on)d.style.opacity='.45';else d.style.opacity='';done(on)}));d.appendChild(a);return d}
/* ---- the learning card: #/learn (next paper) and #/learn/<arxiv> (that paper). Data: GET /api/learn-next?id= (py/learn_api.py). ---- */
var SI={  /* 16px line icons */
  why:'M8 2v4m0 0l-3-3m3 3l3-3M3 9h10M5 13h6',key:'M8 2l1.8 3.7 4 .6-2.9 2.8.7 4L8 11.2 4.4 13.1l.7-4L2.2 6.3l4-.6z',q:'M6 6a2 2 0 1 1 3 1.7c-.7.4-1 .8-1 1.6M8 12.5h.01M8 1.5a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13z',
  chg:'M3 8h8m-3-3l3 3-3 3M13 3v10',nxt:'M3 8h10M9 4l4 4-4 4',ok:'M3 8.5l3.2 3L13 4.5',lock:'M4.5 7V5.5a3.5 3.5 0 0 1 7 0V7M3.5 7h9v6.5h-9z'};
function si(k,c){return '<svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="'+(c||'currentColor')+'" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" style="vertical-align:-3px;margin-right:6px"><path d="'+SI[k]+'"/></svg>'}
var CS=document.createElement('style');CS.textContent='.lc h3{font-size:15px;margin:18px 0 6px;display:flex;align-items:center}.lc .ki{border:1px solid var(--line);border-radius:8px;padding:10px 12px;margin:6px 0;background:var(--bg)}.lc .ki q{color:var(--mute);font-size:12px}.lc .nx{border:1px solid var(--line);border-radius:8px;padding:10px 12px;flex:1 1 280px;text-decoration:none;color:inherit;background:var(--bg)}.lc .nx:hover{border-color:var(--accent)}.lc .lock{opacity:.55}.lc ol{margin:4px 0;padding-left:22px}.lc li{margin:6px 0;max-width:100ch}.lc .meter{display:inline-block;height:6px;border-radius:3px;vertical-align:middle;background:var(--c2)}.lc svg text{font:11px var(--font-body);fill:var(--ink)}';document.head.appendChild(CS);
function strip(S){  /* the lineage as a graph: main line left to right, side branches hang below their parent */
  var P={},cnt={},W=124,mi=0;S.forEach(function(n){if(n.role==='main'){P[n.ax]={x:30+mi*W,y:26};mi++}});
  S.forEach(function(n){if(n.role!=='main'){var p=P[n.after]||{x:30,y:26};cnt[n.after]=(cnt[n.after]||0);P[n.ax]={x:p.x+cnt[n.after]*46,y:p.y+58+(P[n.after]&&P[n.after].side?0:0)};P[n.ax].side=1;cnt[n.after]++}});
  S.forEach(function(n){if(n.role!=='main'&&P[n.after]&&P[n.after].side){P[n.ax].y=P[n.after].y+54;P[n.ax].x=P[n.after].x}});
  var w=Math.max(mi*W,300)+30,h=Math.max.apply(null,S.map(function(n){return P[n.ax].y}))+44,o='<svg viewBox="0 0 '+w+' '+h+'" width="'+w+'" height="'+h+'" role="img" aria-label="DeepSeek lineage: read papers are ticked, the current one is ringed" style="min-width:'+w+'px">';
  S.forEach(function(n){var q=P[n.after];if(q){var a=P[n.ax];o+='<path d="M'+(n.role==='main'?q.x+11:q.x)+' '+(n.role==='main'?q.y:q.y+10)+(n.role==='main'?'L'+(a.x-11)+' '+a.y:'C'+q.x+' '+(q.y+30)+' '+a.x+' '+(a.y-30)+' '+a.x+' '+(a.y-11))+'" stroke="var(--line)" stroke-width="2" fill="none"'+(n.role==='main'?' marker-end="url(#ar)"':'')+'/>'}});
  S.forEach(function(n){var p=P[n.ax],fill=n.read?'var(--c2)':'var(--bg)',st=n.cur?'var(--accent)':n.read?'var(--c2)':'var(--mute)';
    o+='<a href="'+esc(Z.link('learn',n.ax))+'"><title>'+esc(n.t)+(n.read?' (read)':'')+'</title><circle cx="'+p.x+'" cy="'+p.y+'" r="'+(n.role==='main'?11:8)+'" fill="'+fill+'" stroke="'+st+'" stroke-width="'+(n.cur?4:2)+'"/>'+(n.read?'<path d="M'+(p.x-4)+' '+p.y+'l3 3 5-6" stroke="#fff" stroke-width="2" fill="none"/>':'')+
      '<text x="'+p.x+'" y="'+(p.y+(n.role==='main'?27:22))+'" text-anchor="middle"'+(n.cur?' style="font-weight:700"':'')+'>'+esc(n.t.replace('DeepSeek-','').replace('DeepSeek ',''))+'</text></a>'});
  return o.replace('<path d="M','<defs><marker id="ar" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="7" markerHeight="7" orient="auto"><path d="M0 0L8 4L0 8z" fill="var(--mute)"/></marker></defs><path d="M')+'</svg>'}
function ideaBlock(i,ax){
  var nm=i.slug?'<a class="fl vchip" href="'+esc(Z.link('idea',i.slug))+'" title="idea page: every paper, claim and number about it">'+esc(i.name)+'</a>':'<a class="fl vchip" href="'+esc(Z.link('ideas',null,{q:i.name}))+'" title="not in the idea registry yet: search the registry for it">'+esc(i.name)+'</a>';
  var ev=i.slug?'<span style="color:var(--mute);font-size:12px" title="measured / asserted claims in the registry; papers for / against">'+i.meas+' measured · '+i.asrt+' asserted · '+i.pf+' for / '+i.pa+' against · <a href="'+esc(Z.link('idea',i.slug))+'">evidence</a></span>':'<span style="color:var(--mute);font-size:12px">from the abstract and introduction (paper not labelled yet; no registry idea matched)</span>';
  var q=i.quote?'<div><q>'+esc(i.quote.length>220?i.quote.slice(0,217)+'…':i.quote)+'</q> '+(i.anchor?'<a href="'+esc(Z.link('read',ax,{a:i.anchor}))+'" title="open the paragraph">paragraph</a>':'')+'</div>':'';
  var c=i.claim?'<div style="font-size:12px;margin-top:3px"><span style="color:var(--mute)">'+(i.n_claims||1)+' claim'+(i.n_claims===1?'':'s')+' here, e.g. </span>'+esc(i.claim)+(i.claim_anchor?' <a href="'+esc(Z.link('read',ax,{a:i.claim_anchor}))+'">paragraph</a>':'')+'</div>':'';
  return '<div class="ki"><div>'+nm+' '+ev+'</div><div style="margin:3px 0;max-width:110ch">'+esc(i.what||'')+'</div>'+q+c+'</div>'}
/* Opus study guide (data/study/<arxiv>.md via api/study): tiny markdown -> HTML; [s2.1p1]-style anchors link into the reader */
function mdLite(md,ax){
  var out=[],list=false;function inl(t){return esc(t).replace(/`([^`]+)`/g,'<code>$1</code>').replace(/\*\*([^*]+)\*\*/g,'<b>$1</b>')
    .replace(/\[((?:s|T|abstract)[\w.]*)\]/g,function(m,a){return '<a class="fl" href="'+esc(Z.link('read',ax))+'?a='+encodeURIComponent(a)+'">['+esc(a)+']</a>'})
    .replace(/\b(\d{4}\.\d{4,5})\b/g,function(m,x){return x===ax?m:'<a class="fl" href="'+esc(Z.link('paper',x))+'">'+x+'</a>'})}
  md.split('\n').forEach(function(l){var m;
    if(/^\s*[-*] /.test(l)){if(!list){out.push('<ul>');list=true}out.push('<li>'+inl(l.replace(/^\s*[-*] /,''))+'</li>');return}
    if(list){out.push('</ul>');list=false}
    if((m=l.match(/^(#{1,4}) (.*)/))){var n=Math.min(6,m[1].length+2);out.push('<h'+n+'>'+inl(m[2])+'</h'+n+'>');return}
    if(l.trim())out.push('<p>'+inl(l)+'</p>')});
  if(list)out.push('</ul>');return out.join('')}
function loadStudy(el,ax){fetch('api/study?id='+encodeURIComponent(ax)).then(function(r){return r.ok?r.json():null}).catch(function(){return null}).then(function(J){
  var d=el.querySelector('#sg');if(!J||!d)return;el.querySelector('#sgb').innerHTML=mdLite(J.md,ax);d.hidden=false})}
function render1(el,ax){
  el.innerHTML='<section class="panel detail lc"><div class="empty">Loading…</div></section>';
  return fetch('api/learn-next'+(ax?'?id='+encodeURIComponent(ax):'')).then(function(r){if(!r.ok)throw new Error('api/learn-next '+r.status);return r.json()}).then(function(D){draw1(el,D)})}
function draw1(el,D){
  var h='<section class="panel detail lc"><h2>Your next paper</h2><div style="margin:6px 0 2px;overflow-x:auto">'+strip(D.strip)+'</div><div style="color:var(--mute);font-size:12px">DeepSeek lineage: main line left to right, side branches below; ticked = read, ringed = this card.</div></section>';
  if(D.done){h+='<section class="panel detail"><h2>Lineage finished</h2><div class="empty">Every paper of the DeepSeek lineage is marked read. General path:</div><div id="lp"></div></section>';el.innerHTML=h;var b=el.querySelector('#lp');(D.general||[]).forEach(function(p,i){b.appendChild(row(p,i,function(){}))});return}
  h+='<section class="panel detail lc" id="card"><div style="display:flex;flex-wrap:wrap;gap:8px 14px;align-items:baseline"><h2 style="margin:0"><a href="'+esc(Z.link('paper',D.ax))+'">'+esc(D.t)+'</a></h2><small style="color:var(--mute)">'+(D.y||'')+' · '+(D.c||0).toLocaleString('en-US')+' citations · <a href="'+esc(Z.link('read',D.ax))+'">read it paragraph by paragraph</a></small><span id="rb"></span></div>'+
    '<h3>'+si('why')+'Why this one next</h3><div style="max-width:110ch">'+esc(D.why||'It is the next significant paper on the general path.')+'</div>';
  var ch=[];if(D.prev)ch.push('builds on <a class="fl vchip" href="'+esc(Z.link('learn',D.prev.ax))+'">'+esc(D.prev.t)+'</a> '+(D.prev.read?'<span style="color:var(--c2)">'+si('ok','var(--c2)')+'read</span>':'<span style="color:var(--c3)">not read yet</span>'));
  if(D.cites_path&&D.cites_path.length)ch.push('cites on this path: '+D.cites_path.map(function(c){return '<a class="fl vchip" href="'+esc(Z.link('learn',c.ax))+'">'+esc(c.t)+(c.read?' ✓':'')+'</a>'+(c.later?'<small title="comes later on the path">(later) </small>':'')}).join(''));
  if(ch.length)h+='<div style="font-size:12px;margin-top:4px;color:var(--mute)">'+ch.join(' · ')+'</div>';
  h+='<h3>'+si('key')+'Three key ideas</h3>'+(D.ideas.length?D.ideas.map(function(i){return ideaBlock(i,D.ax)}).join(''):'<div class="empty">No key ideas yet: this paper is not labelled and no reading guide was generated (scripts/learn_cards.py '+esc(D.ax)+').</div>');
  h+='<h3>'+si('q')+'Questions to answer while reading</h3>'+(D.questions.length?'<ol>'+D.questions.map(function(q){return '<li>'+esc(q.q)+(q.where?' <small style="color:var(--mute)">('+esc(q.where)+')</small>':'')+'</li>'}).join('')+'</ol><div style="font-size:11px;color:var(--mute)">Written by Claude Haiku from the abstract, introduction and labels ('+esc(D.q_made||'')+'); cached in seeds/learn_cards.jsonl.</div>':'<div class="empty">No questions generated yet (scripts/learn_cards.py '+esc(D.ax)+').</div>');
  h+='<details id="sg" style="margin-top:12px" hidden><summary><b>Study guide</b> <small style="color:var(--mute)">written by Opus from the parsed text; numbers cite the paragraph</small></summary><div id="sgb" style="max-width:110ch"></div></details>';
  if(D.read){
    h+='<h3>'+si('chg')+'What this paper changed</h3>';
    var any=false;D.ideas.forEach(function(i){if(i.adopters&&i.adopters.length){any=true;h+='<div style="margin:4px 0"><b>'+esc(i.name)+'</b> was then used by '+i.adopters.map(function(a){return '<a class="fl vchip" href="'+esc(Z.link('read',a.ax,{a:a.anchor}))+'" title="'+esc(a.rel+': '+(a.quote||''))+'">'+esc(a.t)+(a.y?' '+a.y:'')+'</a>'}).join('')+'</div>'}});
    var C=D.changed;if(C.cited_by_path.length){any=true;h+='<div style="margin:4px 0">Cited by later papers on this path: '+C.cited_by_path.map(function(c){return '<a class="fl vchip" href="'+esc(Z.link('learn',c.ax))+'">'+esc(c.t)+(c.read?' ✓':'')+'</a>'}).join('')+'</div>'}
    if(C.n_models){any=true;h+='<div style="margin:4px 0">'+C.n_models+' model tech reports cite it: '+C.models.map(function(m){return '<a class="fl vchip" href="'+esc(Z.link('model',m))+'">'+esc(m)+'</a>'}).join('')+(C.n_models>C.models.length?' …':'')+'</div>'}
    if(!any)h+='<div class="empty">No adopters found in the labels or citations yet.</div>'}
  else h+='<h3 class="lock">'+si('lock')+'What this paper changed, and what to read next</h3><div class="lock" style="font-size:12px">Unlocks when you mark the paper as read.</div>';
  if(D.read){h+='<h3>'+si('nxt')+'Read next</h3><div style="display:flex;flex-wrap:wrap;gap:10px">'+(D.next.length?D.next.map(function(n){return '<a class="nx" href="'+esc(Z.link('learn',n.ax))+'"><b>'+esc(n.t)+'</b> <small style="color:var(--mute)">'+(n.role==='main'?'main line':'side branch')+'</small><div style="font-size:12px;margin-top:3px">'+esc(n.why)+'</div></a>'}).join(''):'<span class="empty">Nothing left in this lineage.</span>')+'</div>'}
  h+='</section><section class="panel detail"><details id="more"><summary style="cursor:pointer">Beyond DeepSeek: the general reading path (papers cited by model reports, prerequisites first)</summary><div id="lp" style="margin-top:8px"></div></details></section>';
  el.innerHTML=h;
  loadStudy(el,D.ax);
  el.querySelector('#rb').appendChild(btn(D.ax,D.read,function(){history.replaceState(null,'',Z.link('learn',D.ax));render1(el,D.ax)}));
  var mo=el.querySelector('#more');mo.addEventListener('toggle',function(){var b=el.querySelector('#lp');if(mo.open&&!b.children.length)fetch('api/learn').then(function(r){return r.json()}).then(function(G){G.path.forEach(function(p,i){b.appendChild(row(p,i,function(){}))})})})}
Z.view('learn',{title:'Learn',nav:true,render:function(el,arg){return render1(el,arg||'')}});
})();
