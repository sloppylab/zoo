/* ideas.js: research ideas extracted from papers. Routes: #/ideas?q=&status=&sort= (ranked ideas, tab=review for the duplicate queue), #/idea/<slug> (one idea).
   Data: GET /api/ideas (ranked page, server-side filter/sort), /api/idea?slug= (one idea), /api/idea-queue (merge suggestions), POST /api/idea-decision {a,b,decision} -> seeds/idea_decisions.csv.
   Mentions are idea tags on paragraphs (paragraph labels of the papers read so far), so counts grow as more papers are labelled. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
function get(u){return fetch(u).then(function(r){if(!r.ok)throw new Error(u+' '+r.status);return r.json()})}
var REL={proposes:'proposes',uses:'uses',adopts_from:'adopts',compares:'compares',evidence_for:'evidence for',evidence_against:'evidence against',replaces:'replaces',motivates:'motivates',mentions:'mentions',details:'details'};
function n(x){return Number(x||0).toLocaleString('en-US')}
function ilink(i){return '<a href="'+esc(Z.link('idea',i.slug))+'">'+esc(i.name)+'</a>'}
function plink(p){return '<a href="'+esc(Z.link('paper',p.id))+'">'+esc(p.title||p.id)+'</a>'}
function short(s,k){s=s||'';return s.length>k?esc(s.slice(0,k-1))+'…':esc(s)}
var DIR={positive:['works','var(--c2)'],negative:['does not work','var(--c4)'],neutral:['no clear effect','var(--mute)'],mixed:['mixed','var(--c3)']};
function dirbar(i){var t=i.dir||{};return ['positive','negative','mixed','neutral'].filter(function(k){return t[k]}).map(function(k){return '<span title="'+esc(DIR[k][0])+'" style="color:'+DIR[k][1]+';font-weight:600;margin-right:6px">'+(k==='positive'?'+':k==='negative'?'−':k==='mixed'?'±':'○')+t[k]+'</span>'}).join('')}
function rels(o){return Object.keys(o.rels||{}).map(function(k){return (REL[k]||k)+' '+o.rels[k]}).join(', ')}

function impTip(m){return 'importance '+m.score+' = evidence '+m.evidence+' ('+m.measured+' measured, '+m.asserted+' asserted, '+m.cited+' cited claims) + citations '+m.citations+' ('+n(m.citations_raw)+' cites over '+m.n_papers+' papers) + contested '+m.contested+' + mentions '+m.mentions}
function impbar(i,max){var m=i.imp;return '<span title="'+esc(impTip(m))+'" style="display:inline-block;width:60px;height:8px;background:var(--line);border-radius:4px;vertical-align:middle"><span style="display:block;height:8px;width:'+Math.round(60*m.score/max)+'px;background:var(--c2);border-radius:4px"></span></span> <b>'+m.score+'</b>'}
function impbox(i){var m=i.imp;return '<section class="panel detail" style="margin-top:10px"><h3 class="h3">Importance <small>'+m.score+'; simple sum, see docs/PAPERS.md</small></h3>'+
  '<table class="t"><tr><td>Evidence</td><td class="num">'+m.evidence+'</td><td><small>per paper, strongest claim basis: measured 1, asserted .4, cited .2, mention only .1 ('+m.measured+' measured, '+m.asserted+' asserted, '+m.cited+' cited claims)</small></td></tr>'+
  '<tr><td>Citations</td><td class="num">'+m.citations+'</td><td><small>0.25 × Σ log(1+citations), '+n(m.citations_raw)+' citations over '+m.n_papers+' papers</small></td></tr>'+
  '<tr><td>Contested</td><td class="num">'+m.contested+'</td><td><small>+1.5 if two papers disagree</small></td></tr>'+
  '<tr><td>Mentions</td><td class="num">'+m.mentions+'</td><td><small>0.5 × log(1+'+n(i.mentions)+' mentions)</small></td></tr></table>'+
  '<p style="font-size:12px;color:var(--mute)">Not scored: '+m.papers_for+' papers for, '+m.papers_against+' against, outcome balance '+(m.balance==null?'n/a':(m.balance>0?'+':'')+m.balance)+' (+1 all positive). Adoption by models is shown above, not scored.</p></section>'}

function card(i,who){
  return '<div style="flex:1;min-width:260px;max-width:50%"><div style="font-size:11px;color:var(--mute)">'+who+'</div><div style="font-weight:600">'+ilink(i)+' <small style="font-weight:400;color:var(--mute)">'+esc(i.status||'')+'</small></div>'+
    '<div style="font-size:13px;margin:3px 0;max-width:60ch">'+(i.def?short(i.def,260):'<span style="color:var(--mute)">no definition yet</span>')+'</div>'+
    '<div style="font-size:12px;color:var(--mute)">'+n(i.mentions)+' mentions · '+(i.np||0)+' papers'+((i.aka||[]).length?' · aka '+esc(i.aka.join(', ')):'')+'</div></div>'}

function queue(el,S){
  var box=el.querySelector('#queue');if(!box)return;
  if(!S.length){box.innerHTML='<div class="empty">No pairs left to review.</div>';return}
  var b='style="font:inherit;font-size:12px;padding:4px 10px;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--ink);cursor:pointer"';
  box.innerHTML='<h3 class="h3">Review queue <small>'+S.length+' pairs that look like duplicates, gold-set pairs first; your answer is saved to seeds/idea_decisions.csv</small></h3>'+
    S.slice(0,10).map(function(p,k){
      return '<div class="pair" data-k="'+k+'" style="border-top:1px solid var(--line);padding:10px 0"><div style="display:flex;gap:24px;flex-wrap:wrap">'+card(p.A,'A')+card(p.B,'B')+'</div>'+
        '<div style="margin-top:6px;display:flex;gap:8px;flex-wrap:wrap;align-items:center"><button '+b+' data-d="same">Same idea</button><button '+b+' data-d="child_of">A is broader (B is a child)</button><button '+b+' data-d="different">Different</button>'+
        '<small style="color:var(--mute)">'+esc(p.why.join(', '))+'</small><small class="msg" style="color:var(--c4)"></small></div></div>'}).join('')+
    (S.length>10?'<p><small>'+(S.length-10)+' more after these.</small></p>':'');
  box.querySelectorAll('.pair').forEach(function(row){
    var p=S[+row.dataset.k];
    row.querySelectorAll('button').forEach(function(btn){btn.onclick=function(){
      row.querySelectorAll('button').forEach(function(x){x.disabled=true});
      fetch('api/idea-decision',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({a:p.a,b:p.b,decision:btn.dataset.d})})
        .then(function(r){return r.json().then(function(j){if(!r.ok||!j.ok)throw new Error(j.error||r.status)})})
        .then(function(){S.splice(S.indexOf(p),1);queue(el,S)})
        .catch(function(e){row.querySelectorAll('button').forEach(function(x){x.disabled=false});row.querySelector('.msg').textContent='Not saved: '+e.message})}})})}

/* claims as one stacked bar: works / does not work / mixed / no clear effect; each segment opens the idea (its "What works" section) */
function stack(i){
  var t=i.dir||{},tot=(t.positive||0)+(t.negative||0)+(t.mixed||0)+(t.neutral||0);if(!tot)return '<span style="color:var(--mute)">–</span>';
  var W=90,x=0,s='<svg width="'+W+'" height="12" viewBox="0 0 '+W+' 12" role="img" aria-label="'+tot+' claims">';
  ['positive','mixed','neutral','negative'].forEach(function(k){if(!t[k])return;var w=Math.max(2,W*t[k]/tot);
    s+='<a href="'+esc(Z.link('idea',i.slug))+'"><rect x="'+x.toFixed(1)+'" y="1" width="'+w.toFixed(1)+'" height="10" fill="'+DIR[k][1]+'"><title>'+t[k]+' '+esc(DIR[k][0])+'</title></rect></a>';x+=w});
  return s+'</svg> <small class="mono">'+(t.positive||0)+'/'+(t.negative||0)+'/'+((t.mixed||0))+'</small>'}

function index(el,P){
  P=P||{};var tab=P.tab==='review'?'review':'ideas';
  function link(o){var p={q:P.q||'',status:P.status||'',sort:P.sort||'',contested:P.contested||'',basis:P.basis||'',tab:tab==='review'?'review':'',n:''};for(var k in o)p[k]=o[k];for(var k2 in p)if(!p[k2])delete p[k2];return Z.link('ideas','',p)}
  function chip(on,href,t){return '<a class="chip" href="'+esc(href)+'" aria-pressed="'+on+'" style="text-decoration:none">'+t+'</a>'}
  el.innerHTML='<section class="panel detail"><div class="empty">Loading ideas…</div></section>';
  var q=['q','status','sort','contested','basis','n'].map(function(k){return P[k]?k+'='+encodeURIComponent(P[k]):''}).filter(Boolean).join('&');
  return Promise.all([get('api/ideas'+(q?'?'+q:'')),get('api/idea-evidence').catch(function(){return {}})]).then(function(A){var d=A[0],EV=A[1];window.__EV=EV;
    var st=P.status||'',sort=P.sort||'importance',con=P.contested==='1',bs=P.basis||'',lim=+P.n||150;
    var h='<div class="dh"><div><h2>Ideas <small style="font-weight:400;color:var(--mute)">what the papers propose, and what works and what does not</small></h2><div class="sub"><span>'+n(d.all)+' ideas</span><span>'+n(d.papers_labelled)+' papers labelled</span><span>'+n(d.claims||0)+' claims</span><span>'+d.decided+' merge decisions made</span></div></div></div>';
    h+='<div class="chips" style="margin-top:8px">'+chip(tab==='ideas',link({tab:'',n:''}),'Ranked ideas')+chip(tab==='review',link({tab:'review',n:''}),'Review duplicates <small>'+n(d.queue)+'</small>')+'</div>';
    if(tab==='review'){
      el.innerHTML=h+'<section class="panel detail" style="margin-top:10px" id="queue"><div class="empty">Loading…</div></section>';
      return get('api/idea-queue').then(function(Q){queue(el,Q.suggestions.slice())})}
    h+='<section class="panel" style="margin-top:10px;display:flex;flex-direction:column;gap:8px">'+
      '<div class="chips"><b style="font-size:12px;align-self:center;width:60px">Status</b>'+chip(!st,link({status:''}),'All')+['seed','candidate'].map(function(s){return chip(st===s,link({status:s}),s+' <small>'+n(d.status[s]||0)+'</small>')}).join('')+'</div>'+
      '<div class="chips"><b style="font-size:12px;align-self:center;width:60px">Sort</b>'+[['','Importance'],['claims','Claims (papers)'],['positive','Works'],['negative','Does not work'],['papers','Papers'],['mentions','Mentions'],['name','Name']].map(function(x){return chip((P.sort||'')===x[0],link({sort:x[0]}),x[1])}).join('')+'</div>'+
      '<div class="chips"><b style="font-size:12px;align-self:center;width:60px">Evidence</b>'+chip(!bs,link({basis:''}),'All')+['measured','asserted','cited','none'].map(function(b){return chip(bs===b,link({basis:b}),b)}).join('')+chip(con,link({contested:con?'':'1'}),'Papers disagree <small>'+n(d.contested)+'</small>')+'</div>'+
      '<form class="chips" id="iq"><b style="font-size:12px;align-self:center;width:60px">Find</b><input name="q" value="'+esc(P.q||'')+'" placeholder="name, alias or definition" style="font:inherit;font-size:13px;padding:3px 8px;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--ink);width:280px"></form></section>';
    var rows=d.ideas.map(function(i,k){
      return '<tr><td class="num" style="color:var(--mute)">'+(k+1)+'</td><td style="max-width:300px">'+ilink(i)+(i.nm?' <small style="color:var(--mute)" title="merged ideas">+'+i.nm+'</small>':'')+(i.def?'<div style="font-size:12px;color:var(--mute)">'+short(i.def,110)+'</div>':'')+'</td>'+
        '<td class="num"><a href="'+esc(Z.link('idea',i.slug))+'" title="papers that mention it">'+(i.np||'')+'</a></td><td style="white-space:nowrap">'+stack(i)+'</td>'+
        evcells(i)+'<td>'+(i.contested?'<a href="'+esc(link({contested:'1',n:''}))+'" title="papers disagree: filter" style="color:var(--c4)">⚡ '+i.contested+'</a>':'')+'</td>'+
        '<td>'+(i.basis?'<a href="'+esc(link({basis:i.basis,n:''}))+'" title="'+i.meas+' measured, '+i.asrt+' asserted, '+i.cited+' cited claims"><small>'+i.basis+'</small></a>':'')+'</td>'+
        '<td style="white-space:nowrap" title="'+esc(impTip({score:i.score,evidence:i.imp.evidence,measured:i.meas,asserted:i.asrt,cited:i.cited,citations:i.imp.citations,citations_raw:i.imp.citations_raw,n_papers:i.imp.n_papers,contested:i.imp.contested,mentions:i.imp.mentions}))+'"><a href="'+esc(Z.link('idea',i.slug))+'">'+impbar({imp:{score:i.score}},d.max)+'</a></td>'+
        '<td><a href="'+esc(link({status:i.status,n:''}))+'"><small>'+esc(i.status)+'</small></a></td></tr>'});
    h+='<section class="panel" style="margin-top:10px"><p style="margin:0 0 6px;font-size:13px"><b>'+n(d.total)+'</b> ideas'+(d.total>lim?', top '+lim:'')+'</p>'+Z.tbl(['>#','Idea','>Papers','Claims works / not / mixed','>Results','>Median gain','>% better','Disagree','Evidence','Importance','Status'],rows,'No ideas match.')+
      (d.total>lim?'<p><a href="'+esc(link({n:String(lim+300)}))+'">Show more ('+n(d.total-lim)+' left)</a></p>':'')+
      '<p style="font-size:12px;color:var(--mute);margin:8px 0 0;max-width:110ch">Claims bar: green works, red does not work, amber mixed, grey no clear effect (a claim "A vs B" counts for both, flipped for B); click it to read them. ⚡ = two papers disagree on the same counterpart and outcome. Evidence = strongest basis among its claims (measured in the paper beats asserted beats cited). Importance: hover for the breakdown (formula in docs/PAPERS.md). Most ideas have no claims until their papers are read.</p></section>';
    el.innerHTML=h;
    var f=el.querySelector('#iq');if(f)f.onsubmit=function(e){e.preventDefault();location.hash=link({q:f.q.value.trim(),n:''})};
  })}

function norm(s){return String(s||'').toLowerCase().replace(/[^a-z0-9]+/g,'')}
/* adoption: does the idea map to an architecture feature the catalogue can detect in model configs? */
function adoption(box,i){
  Promise.all([Z.featConcepts?Z.featConcepts():Promise.resolve([]),Z.data.catalog()]).then(function(a){
    var rows=a[0],CAT=a[1],names={};
    [i.name,i.slug].concat(i.aliases||[]).forEach(function(x){if(norm(x))names[norm(x)]=1});
    var row=rows.filter(function(r){return [r.value,r.title].concat((r.aka||'').split('|')).some(function(x){return names[norm(x)]})})[0];
    var mt=row&&Z.featMatch(row.facet,row.value);
    if(!row||!mt){box.innerHTML+='<p style="color:var(--mute)">'+(row?'The feature <a href="'+esc(Z.featLink(row.facet,row.value))+'">'+esc(row.title)+'</a> has no config detector yet, so adoption is unknown.':'No model mapping: this idea does not match an architecture feature in seeds/arch_concepts.csv.')+'</p>';return}
    var M=CAT.models.filter(function(m){return m.params&&m.params.length}),hit=M.filter(function(m){try{return mt(m)}catch(e){return false}});
    var by={},tot={};M.forEach(function(m){var k=(m.rel||'').slice(0,4);if(k)tot[k]=(tot[k]||0)+1});hit.forEach(function(m){var k=(m.rel||'').slice(0,4);if(k)by[k]=(by[k]||0)+1});
    var ys=Object.keys(tot).sort(),W=240,H=44,bw=W/Math.max(1,ys.length),mx=Math.max.apply(null,ys.map(function(y){return (by[y]||0)/tot[y]}).concat([0.01]));
    var sp='<svg width="'+W+'" height="'+H+'" viewBox="0 0 '+W+' '+H+'" role="img" aria-label="Share of models with the feature per release year">'+ys.map(function(y,k){var v=(by[y]||0)/tot[y],h=(H-12)*v/mx;return '<rect x="'+(k*bw+1).toFixed(1)+'" y="'+(H-12-h).toFixed(1)+'" width="'+Math.max(1,bw-2).toFixed(1)+'" height="'+h.toFixed(1)+'" fill="var(--c1)"><title>'+y+': '+(by[y]||0)+' of '+tot[y]+' models ('+Math.round(100*v)+'%)</title></rect><text x="'+(k*bw+bw/2).toFixed(1)+'" y="'+(H-1)+'" font-size="9" text-anchor="middle" fill="var(--mute)">'+y.slice(2)+'</text>'}).join('')+'</svg>';
    box.innerHTML+='<p style="margin:0 0 6px"><b>'+n(hit.length)+'</b> of '+n(M.length)+' catalog models with a config ('+(M.length?+(100*hit.length/M.length).toPrecision(2):0)+'%) use <a href="'+esc(Z.featLink(row.facet,row.value))+'">'+esc(row.title)+'</a> · <a href="'+esc(Z.facet.href(row.facet,row.value,{merge:false}))+'">Filter models list</a></p>'+sp+
      '<div style="font-size:12px;color:var(--mute)">Share of models released each year that have it. Matched by name to a catalogue feature; detector shared with the feature page.</div>';
    if(Z.adopt)Z.adopt.one(row,'half').then(function(x){if(x){var d=document.createElement('div');d.style.marginTop='10px';d.innerHTML='<b>Per half-year</b>'+Z.adopt.panel(x,x.PD);box.appendChild(d)}})}).catch(function(e){box.innerHTML+='<p style="color:var(--mute)">Adoption not available: '+esc(e.message)+'</p>'})}


/* evidence: structured results with numbers (table idea_results); every value links to the idea's Evidence section */
function evcells(i){var e=(window.__EV||{})[i.slug],L=esc(Z.link('idea',i.slug,{ev:'1'}));
  if(!e)return '<td></td><td></td><td></td>';
  return '<td class="num"><a href="'+L+'" title="'+e.n+' results from '+e.papers+' papers">'+e.n+'</a></td>'+
    '<td class="num">'+(e.median_gain==null?'':'<a href="'+L+'" style="color:'+(e.median_gain>0?'var(--c2)':e.median_gain<0?'var(--c4)':'var(--mute)')+'" title="median relative change of A vs the baseline, metric direction applied">'+(e.median_gain>0?'+':'')+e.median_gain+'%</a>')+'</td>'+
    '<td class="num"><a href="'+L+'" title="'+e.better+' better, '+e.worse+' worse, '+e.same+' no change">'+e.pct_better+'%</a></td>'}
var GROUPS={};
function bkey(s){return String(s||'').toLowerCase().replace(/[^a-z0-9]+/g,' ').trim()}
function fnum(x){var a=Math.abs(x);return (x>0?'+':x<0?'−':'')+(a>=100?a.toFixed(0):a>=10?a.toFixed(1):+a.toPrecision(3))}
function forest(box,i){
  get('api/idea-results?slug='+encodeURIComponent(i.slug)).then(function(D){
    var ALL=D.results||[],S=D.summary||{},R=ALL.filter(function(r){return r.fit!=='nofit'}),X=ALL.filter(function(r){return r.fit==='nofit'});
    if(!R.length&&!X.length){box.innerHTML+='<p style="color:var(--mute)">No numeric results extracted for this idea yet.</p>';return}
    var COL={better:'var(--c2)',worse:'var(--c4)',same:'var(--mute)'},LAB={better:'better',worse:'worse',same:'no change'};
    var g=R.map(function(r){return Math.abs(r.gain==null?0:r.gain)}).sort(function(a,b){return a-b}),cap=Math.max(5,g[Math.floor(g.length*.9)]||5);
    var groups={},order=[];R.forEach(function(r){var k=bkey(r.benchmark)||'other';if(!groups[k]){groups[k]={name:r.benchmark||'other',rows:[]};order.push(k)}groups[k].rows.push(r)});
    order.sort(function(a,b){return groups[b].rows.length-groups[a].rows.length});
    var W=220,H=14,z=W/2;
    function plot(r){var v=r.gain==null?0:r.gain,c=Math.max(-cap,Math.min(cap,v)),w=Math.abs(c)/cap*(z-4),x=c>=0?z:z-w;
      return '<svg width="'+W+'" height="'+H+'" viewBox="0 0 '+W+' '+H+'" role="img" aria-label="'+esc(LAB[r.direction])+' '+esc(String(r.gain))+'%"><line x1="'+z+'" x2="'+z+'" y1="0" y2="'+H+'" stroke="var(--line)"/>'+
        '<rect x="'+x.toFixed(1)+'" y="2" width="'+Math.max(2,w).toFixed(1)+'" height="'+(H-4)+'" rx="2" fill="'+(r.fit==='partial'?'var(--mute)':COL[r.direction])+'"'+(r.fit==='partial'?' opacity=".45"':Math.abs(v)>cap?' opacity=".6"':'')+'><title>'+esc(LAB[r.direction])+(r.gain==null?'':', '+(v>0?'+':'')+r.gain+'% relative')+(Math.abs(v)>cap?' (bar clipped)':'')+'</title></rect>'+(Math.abs(v)>cap?'<text x="'+(c>0?W-1:1)+'" y="11" font-size="10" text-anchor="'+(c>0?'end':'start')+'" fill="var(--bg)">'+(c>0?'▶':'◀')+'</text>':'')+'</svg>'}
    var pt={};(i.papers||[]).forEach(function(p){pt[p.id]=p.title});
    var h='<p style="margin:0 0 6px;font-size:14px"><b>'+S.n+'</b> results from <b>'+S.papers+'</b> papers: <b style="color:var(--c2)">'+S.better+' better</b>, <b style="color:var(--c4)">'+S.worse+' worse</b>, <b style="color:var(--mute)">'+S.same+' no change</b>'+(S.median_gain==null?'':' · median '+(S.median_gain>0?'+':'')+S.median_gain+'%')+(S.partial?' · <span style="color:var(--mute)">'+S.partial+' partial (greyed)</span>':'')+(S.excluded?' · <span style="color:var(--mute)">'+S.excluded+' excluded</span>':'')+'</p>'+
      '<div style="font-size:12px;color:var(--mute);margin-bottom:6px">Bars: relative change of the idea (A) against its baseline (B), metric direction applied, so right = better; axis ±'+cap.toFixed(0)+'% (clipped bars are paler). Only comparisons that isolate the idea are counted; partial fits are greyed. Each row opens the table row in the paper.</div>';
    function row(r){var u=r.unit==='%'?'%':'',lnk=esc(Z.link('read',r.paper,{idea:i.slug,a:r.anchor}));
      return '<div style="display:grid;grid-template-columns:minmax(160px,1.2fr) '+W+'px 230px minmax(110px,.8fr) minmax(110px,.8fr);gap:10px;align-items:center;font-size:12px;padding:2px 0;border-top:1px solid var(--line)">'+
        '<span title="'+esc(r.comparison+' · '+(r.metric||'')+(r.setting?' · '+r.setting:''))+'">'+esc(r.a_label)+' <span style="color:var(--mute)">vs</span> '+esc(r.b_label)+'</span>'+plot(r)+
        '<a href="'+lnk+'" class="mono" style="color:'+COL[r.direction]+'" title="'+esc(r.quote)+'">'+esc(String(r.value_a)+u)+' vs '+esc(String(r.value_b)+u)+' ('+fnum(r.delta)+(r.gain==null?'':', '+fnum(r.gain)+'%')+')</a>'+
        '<span style="color:var(--mute)">'+esc(r.scale||'')+'</span><a href="'+lnk+'" title="'+esc(pt[r.paper]||r.paper)+'">'+esc(r.paper)+' '+esc(r.anchor||'')+'</a></div>'}
    var shown=0;
    order.forEach(function(k){var G=groups[k];if(shown>=80)return;
      h+='<h4 style="margin:12px 0 2px;font-size:13px">'+esc(G.name)+' <small style="font-weight:400;color:var(--mute)">'+G.rows.length+'</small></h4>';
      G.rows.slice(0,Math.max(1,80-shown)).forEach(function(r){h+=row(r);shown++})});
    if(!R.length)h+='<p style="color:var(--mute)">No comparison isolates this idea.</p>';
    if(R.length>shown)h+='<p style="font-size:12px;color:var(--mute)">'+(R.length-shown)+' more results not drawn; the biggest groups come first.</p>';
    if(X.length){var xg={};X.forEach(function(r){var k=r.paper+'|'+r.anchor+'|'+r.a_label+'|'+r.b_label;(xg[k]=xg[k]||[]).push(r)});
      h+='<details style="margin-top:12px"><summary style="cursor:pointer;font-size:13px">Excluded comparisons <small style="color:var(--mute)">'+X.length+' numbers in '+Object.keys(xg).length+' comparisons that do not isolate this idea</small></summary>'+Object.keys(xg).map(function(k){var g=xg[k],r=g[0];
        return '<div style="font-size:12px;margin:4px 0;color:var(--mute)">'+esc(r.a_label)+' vs '+esc(r.b_label)+' <a href="'+esc(Z.link('read',r.paper,{idea:i.slug,a:r.anchor}))+'">'+esc(r.paper)+' '+esc(r.anchor||'')+'</a> · '+g.length+' numbers · '+esc(r.fit_reason||'')+'</div>'}).join('')+'</details>'}
    var d=document.createElement('div');d.innerHTML=h;box.appendChild(d);
    if(location.hash.indexOf('ev=1')>=0)box.scrollIntoView();
  }).catch(function(){box.innerHTML+='<p style="color:var(--mute)">Evidence is not available.</p>'})}

function page(el,slug){
  el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';
  return get('api/idea?slug='+encodeURIComponent(slug)).catch(function(){return null}).then(function(i){
    if(i&&i.redirect){location.replace(Z.link('idea',i.redirect));return}
    if(!i){el.innerHTML='<section class="panel detail"><div class="empty">No idea "'+esc(slug)+'". <a href="'+esc(Z.link('ideas'))+'">All ideas</a></div></section>';return}
    var NM=i.names||{};function nlink(s){return '<a href="'+esc(Z.link('idea',s))+'">'+esc(NM[s]||s)+'</a>'}
    var h='<div class="dh"><div><p style="margin:0 0 6px"><a href="'+esc(Z.link('ideas'))+'">← All ideas</a></p><h2>'+esc(i.name)+'</h2>'+
      '<div class="sub"><span>'+esc(i.status)+'</span><span>'+n(i.mentions)+' mentions</span><span>'+i.papers.length+' papers</span>'+(rels(i)?'<span>'+esc(rels(i))+'</span>':'')+'</div></div></div>';
    h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Definition</h3><p style="max-width:90ch;line-height:1.5">'+(i.definition?esc(i.definition):'<span style="color:var(--mute)">none yet</span>')+'</p>'+
      (i.aliases.length?'<div class="chips">'+i.aliases.map(function(a){return '<span class="vchip">'+esc(a)+'</span>'}).join('')+'</div>':'')+
      (i.merged.length?'<p style="font-size:12px;color:var(--mute)">Merged in by your decisions: '+esc(i.merged.map(function(m){return m.name}).join(', '))+'</p>':'')+'</section>';
    if(i.parent||i.children.length)h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Place in the tree</h3>'+(i.parent?'<p style="margin:0 0 6px">Parent: '+nlink(i.parent)+'</p>':'')+
      (i.children.length?'<div class="chips">'+i.children.map(function(c){return '<a class="fl vchip" href="'+esc(Z.link('idea',c))+'">'+esc(NM[c]||c)+'</a>'}).join('')+'</div>':'')+'</section>';
    h+='<section class="panel detail" id="adopt" style="margin-top:10px"><h3 class="h3">Used by models <small>adoption in the model catalogue</small></h3></section>';
    h+='<section class="panel detail" id="evidence" style="margin-top:10px"><h3 class="h3">Evidence <small>numbers from paper tables and claims, with the row they come from</small></h3></section>';
    h+='<section class="panel detail" id="effects" style="margin-top:10px"><h3 class="h3">Does it work? <small>baseline vs baseline + this idea in ablation tables, grouped by model scale · <a href="'+esc(Z.link('effect',i.slug))+'">full page</a> · <a href="'+esc(Z.link('effects'))+'">all ideas</a></small></h3></section>';
    h+=impbox(i);
    h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Papers <small>'+i.papers.length+'; reading view filtered to this idea</small></h3>'+
      Z.tbl(['Paper','>Mentions',''],i.papers.map(function(p){return '<tr><td>'+plink(p)+' <small class="mono" style="color:var(--mute)">'+esc(p.id)+'</small></td><td class="num">'+(p.n||'')+'</td><td>'+(p.n?'<a href="'+esc(Z.link('read',p.id,{idea:i.slug}))+'">read</a>':'')+'</td></tr>'}),'No paper yet.')+'</section>';
    if((i.claims||[]).length){
      var G={};i.claims.forEach(function(c){(G[c.vs||'']=G[c.vs||'']||[]).push(c)});
      var keys=Object.keys(G).sort(function(a,b){return a===''?1:b===''?-1:G[b].length-G[a].length});
      var con={};(i.contested||[]).forEach(function(c){con[c.vs||'']=c});
      var pt={};i.papers.forEach(function(p){pt[p.id]=p.title});
      h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">What works and what does not <small>'+i.claims.length+' claims from '+i.claim_papers+' papers '+dirbar(i)+'</small></h3>'+
        keys.map(function(k){var vs=k;
          return '<h4 style="margin:12px 0 4px">'+(k?'vs '+(vs?nlink(k):esc(k)):'On its own')+' <small style="font-weight:400">'+G[k].length+'</small>'+(con[k]?' <span style="color:var(--c4);font-weight:400;font-size:12px">⚡ papers disagree</span>':'')+'</h4>'+
            G[k].map(function(c){var dd=DIR[c.direction]||DIR.neutral;
              return '<div style="font-size:13px;margin:4px 0;padding-left:8px;border-left:3px solid '+dd[1]+';max-width:110ch"><b style="color:'+dd[1]+'">'+dd[0]+'</b>'+(c.outcome?' <span style="color:var(--mute)">on '+esc(c.outcome)+'</span>':'')+': '+esc(c.claim)+
                (c.side==='vs'?' <small style="color:var(--mute)">(stated from the other side)</small>':'')+
                '<div style="font-size:12px;color:var(--mute)">'+esc(c.basis)+(c.conditions?' · '+esc(c.conditions):'')+' · <a href="'+esc(Z.link('read',c.paper,{idea:i.slug}))+'">'+short(pt[c.paper]||c.paper,60)+'</a> · “'+short(c.quote,160)+'”</div></div>'}).join('')}).join('')+'</section>'}
    h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Quotes <small>first '+i.quotes.length+' of '+n(i.mentions)+'</small></h3>'+
      (i.quotes.length?i.quotes.map(function(x){return '<blockquote style="margin:8px 0;padding-left:10px;border-left:3px solid var(--line);max-width:100ch;font-size:13px">“'+esc(x.quote)+'”<div style="font-size:12px;color:var(--mute)">'+esc(REL[x.rel]||x.rel)+' · <a href="'+esc(Z.link('read',x.paper,{idea:i.slug}))+'">'+esc(x.paper)+'</a></div></blockquote>'}).join(''):'<div class="empty">No labelled paragraph mentions this idea yet.</div>')+'</section>';
    el.innerHTML=h;adoption(el.querySelector('#adopt'),i);forest(el.querySelector('#evidence'),i);if(Z.effects)Z.effects.chart(el.querySelector('#effects'),i.slug,{idea:1});
  })}

Z.view('ideas',{title:'Ideas',nav:true,render:function(el,arg,P){return index(el,P||{})}});
Z.view('idea',{title:'Idea',nav:false,group:'ideas',render:function(el,arg){if(!arg){location.replace(Z.link('ideas'));return}return page(el,arg)}});
})();
