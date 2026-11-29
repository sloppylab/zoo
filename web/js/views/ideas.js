/* ideas.js: research ideas extracted from papers. Routes: #/ideas?q=&status=&sort= (review queue + list), #/idea/<slug> (one idea).
   Data: GET /api/ideas (ideas, mention counts, merge suggestions), POST /api/idea-decision {a,b,decision} -> seeds/idea_decisions.csv.
   Mentions are idea tags on paragraphs (paragraph labels of the papers read so far), so counts grow as more papers are labelled. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
var D=null;
function load(force){if(D&&!force)return D;return D=fetch('api/ideas').then(function(r){if(!r.ok)throw new Error('api/ideas '+r.status);return r.json()})}
window.addEventListener('zoo:dbchange',function(){D=null});
var REL={proposes:'proposes',uses:'uses',adopts_from:'adopts',compares:'compares',evidence_for:'evidence for',evidence_against:'evidence against',replaces:'replaces',motivates:'motivates',mentions:'mentions',details:'details'};
function n(x){return Number(x||0).toLocaleString('en-US')}
function by(D){var m={};D.ideas.forEach(function(i){m[i.slug]=i});return m}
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
  '<p style="font-size:12px;color:var(--mute)">Not scored: '+m.papers_for+' papers for, '+m.papers_against+' against, outcome balance '+(m.balance==null?'n/a':(m.balance>0?'+':'')+m.balance)+' (+1 all positive). Adoption by models is not included (no concept-to-model mapping for ideas yet).</p></section>'}

function card(M,s,who){
  var i=M[s];
  return '<div style="flex:1;min-width:260px;max-width:50%"><div style="font-size:11px;color:var(--mute)">'+who+'</div><div style="font-weight:600">'+ilink(i)+' <small style="font-weight:400;color:var(--mute)">'+esc(i.status)+'</small></div>'+
    '<div style="font-size:13px;margin:3px 0;max-width:60ch">'+(i.definition?short(i.definition,260):'<span style="color:var(--mute)">no definition yet</span>')+'</div>'+
    '<div style="font-size:12px;color:var(--mute)">'+n(i.mentions)+' mentions · '+i.papers.length+' papers'+(i.aliases.length?' · aka '+esc(i.aliases.filter(function(a){return !/_/.test(a)}).slice(0,4).join(', ')):'')+'</div></div>'}

function queue(el,M,S){
  var box=el.querySelector('#queue');if(!box)return;
  if(!S.length){box.innerHTML='';return}
  var b='style="font:inherit;font-size:12px;padding:4px 10px;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--ink);cursor:pointer"';
  box.innerHTML='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Review queue <small>'+S.length+' pairs that look like duplicates; your answer is saved to seeds/idea_decisions.csv</small></h3>'+
    S.slice(0,10).map(function(p,k){
      return '<div class="pair" data-k="'+k+'" style="border-top:1px solid var(--line);padding:10px 0"><div style="display:flex;gap:24px;flex-wrap:wrap">'+card(M,p.a,'A')+card(M,p.b,'B')+'</div>'+
        '<div style="margin-top:6px;display:flex;gap:8px;flex-wrap:wrap;align-items:center"><button '+b+' data-d="same">Same idea</button><button '+b+' data-d="child_of">A is broader (B is a child)</button><button '+b+' data-d="different">Different</button>'+
        '<small style="color:var(--mute)">'+esc(p.why.join(', '))+'</small><small class="msg" style="color:var(--c4)"></small></div></div>'}).join('')+
    (S.length>10?'<p><small>'+(S.length-10)+' more after these.</small></p>':'')+'</section>';
  box.querySelectorAll('.pair').forEach(function(row){
    var p=S[+row.dataset.k];
    row.querySelectorAll('button').forEach(function(btn){btn.onclick=function(){
      row.querySelectorAll('button').forEach(function(x){x.disabled=true});
      fetch('api/idea-decision',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({a:p.a,b:p.b,decision:btn.dataset.d})})
        .then(function(r){return r.json().then(function(j){if(!r.ok||!j.ok)throw new Error(j.error||r.status)})})
        .then(function(){S.splice(S.indexOf(p),1);D=null;queue(el,M,S)})   /* next pair comes up; the list refreshes on the next visit */
        .catch(function(e){row.querySelectorAll('button').forEach(function(x){x.disabled=false});row.querySelector('.msg').textContent='Not saved: '+e.message})}})})}

function index(el,P){
  P=P||{};var q=(P.q||'').toLowerCase(),st=P.status||'',sort=P.sort||'importance',lim=+P.n||150,con=P.contested==='1';
  el.innerHTML='<section class="panel detail"><div class="empty">Loading ideas…</div></section>';
  return load().then(function(d){
    var M=by(d),A=d.ideas;
    var R=A.filter(function(i){return (!st||i.status===st)&&(!con||(i.contested||[]).length)&&(!q||(i.name+' '+i.aliases.join(' ')+' '+i.definition).toLowerCase().indexOf(q)>=0)});
    R.sort(sort==='mentions'?function(a,b){return b.mentions-a.mentions||b.papers.length-a.papers.length||a.name.localeCompare(b.name)}:sort==='name'?function(a,b){return a.name.localeCompare(b.name)}:sort==='claims'?function(a,b){return b.claim_papers-a.claim_papers||b.claims.length-a.claims.length||a.name.localeCompare(b.name)}:function(a,b){return b.imp.score-a.imp.score||a.name.localeCompare(b.name)});
    var mx=Math.max.apply(null,[0.01].concat(A.map(function(i){return i.imp.score})));
    function link(o){var p={q:P.q||'',status:st,sort:sort==='importance'?'':sort,contested:con?'1':'',n:''};for(var k in o)p[k]=o[k];return Z.link('ideas','',p)}
    function chip(on,href,t){return '<a class="chip" href="'+esc(href)+'" aria-pressed="'+on+'" style="text-decoration:none">'+t+'</a>'}
    var cs={};A.forEach(function(i){cs[i.status]=(cs[i.status]||0)+1});
    var h='<div class="dh"><div><h2>Ideas <small style="font-weight:400;color:var(--mute)">what the papers propose and use, merged into one list</small></h2><div class="sub"><span>'+n(A.length)+' ideas</span><span>'+n(d.papers_labelled)+' papers labelled</span><span>'+n(d.claims||0)+' claims</span><span>'+d.decided+' merge decisions made</span></div></div></div>';
    h+='<div id="queue"></div>';
    h+='<section class="panel" style="margin-top:10px;display:flex;flex-direction:column;gap:8px">'+
      '<div class="chips"><b style="font-size:12px;align-self:center;width:60px">Status</b>'+chip(!st,link({status:''}),'All')+['seed','candidate'].map(function(s){return chip(st===s,link({status:s}),s+' <small>'+n(cs[s]||0)+'</small>')}).join('')+'</div>'+
      '<div class="chips"><b style="font-size:12px;align-self:center;width:60px">Sort</b>'+chip(sort==='importance',link({sort:''}),'Importance')+chip(sort==='mentions',link({sort:'mentions'}),'Mentions')+chip(sort==='claims',link({sort:'claims'}),'Claims (papers)')+chip(sort==='name',link({sort:'name'}),'Name')+'</div>'+
      '<div class="chips"><b style="font-size:12px;align-self:center;width:60px">Claims</b>'+chip(!con,link({contested:''}),'All')+chip(con,link({contested:'1'}),'Papers disagree <small>'+n(A.filter(function(i){return (i.contested||[]).length}).length)+'</small>')+'</div>'+
      '<form class="chips" id="iq"><b style="font-size:12px;align-self:center;width:60px">Find</b><input name="q" value="'+esc(P.q||'')+'" placeholder="name, alias or definition" style="font:inherit;font-size:13px;padding:3px 8px;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--ink);width:280px"></form></section>';
    var rows=R.slice(0,lim).map(function(i){
      var par=i.parent&&M[i.parent];
      return '<tr><td style="max-width:260px">'+ilink(i)+(i.merged.length?' <small style="color:var(--mute)" title="merged: '+esc(i.merged.map(function(m){return m.name}).join(', '))+'">+'+i.merged.length+'</small>':'')+'</td>'+
        '<td style="white-space:nowrap">'+impbar(i,mx)+'</td><td style="max-width:520px;font-size:13px">'+short(i.definition,200)+'</td><td class="num">'+(i.mentions||'')+'</td><td class="num">'+(i.papers.length||'')+'</td><td style="white-space:nowrap">'+dirbar(i)+((i.contested||[]).length?' <span title="papers disagree" style="color:var(--c4)">⚡</span>':'')+'</td><td><small>'+(par?ilink(par):'')+'</small></td><td><small>'+esc(i.status)+'</small></td></tr>'});
    h+='<section class="panel" style="margin-top:10px">'+Z.tbl(['Concept','Importance','Definition','>Mentions','>Papers','Claims','Parent','Status'],rows,'No ideas match.')+
      (R.length>lim?'<p><a href="'+esc(link({n:String(lim+300)}))+'">Show more ('+n(R.length-lim)+' left)</a></p>':'')+
      '<p style="font-size:12px;color:var(--mute);margin:8px 0 0;max-width:110ch">Importance: hover the bar for the breakdown (evidence, citations, contested, mentions; formula in docs/PAPERS.md). Claims: + works, − does not work, ± mixed, ○ no clear effect (a claim "A vs B" counts for both, flipped for B); ⚡ = two papers disagree. Mentions = paragraph tags in the papers labelled so far (see Papers, Read), so most ideas are 0 until their papers are read. Seed = from the architecture catalogue, candidate = proposed by a paper. A merged idea keeps its mentions and takes the other name as an alias.</p></section>';
    el.innerHTML=h;
    queue(el,M,d.suggestions.slice());
    var f=el.querySelector('#iq');if(f)f.onsubmit=function(e){e.preventDefault();location.hash=link({q:f.q.value.trim(),n:''})};
  })}

function page(el,slug){
  el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';
  return load().then(function(d){
    var M=by(d),i=M[slug];
    if(!i){var gone=null;d.ideas.forEach(function(x){x.merged.forEach(function(m){if(m.slug===slug)gone=x})});
      if(gone){location.replace(Z.link('idea',gone.slug));return}
      el.innerHTML='<section class="panel detail"><div class="empty">No idea "'+esc(slug)+'". <a href="'+esc(Z.link('ideas'))+'">All ideas</a></div></section>';return}
    var par=i.parent&&M[i.parent];
    var h='<div class="dh"><div><p style="margin:0 0 6px"><a href="'+esc(Z.link('ideas'))+'">← All ideas</a></p><h2>'+esc(i.name)+'</h2>'+
      '<div class="sub"><span>'+esc(i.status)+'</span><span>'+n(i.mentions)+' mentions</span><span>'+i.papers.length+' papers</span>'+(rels(i)?'<span>'+esc(rels(i))+'</span>':'')+'</div></div></div>';
    h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Definition</h3><p style="max-width:90ch;line-height:1.5">'+(i.definition?esc(i.definition):'<span style="color:var(--mute)">none yet</span>')+'</p>'+
      (i.aliases.length?'<div class="chips">'+i.aliases.map(function(a){return '<span class="vchip">'+esc(a)+'</span>'}).join('')+'</div>':'')+
      (i.merged.length?'<p style="font-size:12px;color:var(--mute)">Merged in by your decisions: '+esc(i.merged.map(function(m){return m.name}).join(', '))+'</p>':'')+'</section>';
    if(par||i.children.length)h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Place in the tree</h3>'+(par?'<p style="margin:0 0 6px">Parent: '+ilink(par)+'</p>':'')+
      (i.children.length?'<div class="chips">'+i.children.map(function(c){return '<a class="fl vchip" href="'+esc(Z.link('idea',c))+'">'+esc(M[c].name)+'</a>'}).join('')+'</div>':'')+'</section>';
    h+=impbox(i);
    h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Papers <small>'+i.papers.length+'; reading view filtered to this idea</small></h3>'+
      Z.tbl(['Paper','>Mentions',''],i.papers.map(function(p){return '<tr><td>'+plink(p)+' <small class="mono" style="color:var(--mute)">'+esc(p.id)+'</small></td><td class="num">'+(p.n||'')+'</td><td>'+(p.n?'<a href="'+esc(Z.link('read',p.id,{idea:i.slug}))+'">read</a>':'')+'</td></tr>'}),'No paper yet.')+'</section>';
    if((i.claims||[]).length){
      var G={};i.claims.forEach(function(c){(G[c.vs||'']=G[c.vs||'']||[]).push(c)});
      var keys=Object.keys(G).sort(function(a,b){return a===''?1:b===''?-1:G[b].length-G[a].length});
      var con={};(i.contested||[]).forEach(function(c){con[c.vs||'']=c});
      var pt={};i.papers.forEach(function(p){pt[p.id]=p.title});
      h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">What works and what does not <small>'+i.claims.length+' claims from '+i.claim_papers+' papers '+dirbar(i)+'</small></h3>'+
        keys.map(function(k){var vs=k&&M[k];
          return '<h4 style="margin:12px 0 4px">'+(k?'vs '+(vs?ilink(vs):esc(k)):'On its own')+' <small style="font-weight:400">'+G[k].length+'</small>'+(con[k]?' <span style="color:var(--c4);font-weight:400;font-size:12px">⚡ papers disagree</span>':'')+'</h4>'+
            G[k].map(function(c){var dd=DIR[c.direction]||DIR.neutral;
              return '<div style="font-size:13px;margin:4px 0;padding-left:8px;border-left:3px solid '+dd[1]+';max-width:110ch"><b style="color:'+dd[1]+'">'+dd[0]+'</b>'+(c.outcome?' <span style="color:var(--mute)">on '+esc(c.outcome)+'</span>':'')+': '+esc(c.claim)+
                (c.side==='vs'?' <small style="color:var(--mute)">(stated from the other side)</small>':'')+
                '<div style="font-size:12px;color:var(--mute)">'+esc(c.basis)+(c.conditions?' · '+esc(c.conditions):'')+' · <a href="'+esc(Z.link('read',c.paper,{idea:i.slug}))+'">'+short(pt[c.paper]||c.paper,60)+'</a> · “'+short(c.quote,160)+'”</div></div>'}).join('')}).join('')+'</section>'}
    h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Quotes <small>first '+i.quotes.length+' of '+n(i.mentions)+'</small></h3>'+
      (i.quotes.length?i.quotes.map(function(x){return '<blockquote style="margin:8px 0;padding-left:10px;border-left:3px solid var(--line);max-width:100ch;font-size:13px">“'+esc(x.quote)+'”<div style="font-size:12px;color:var(--mute)">'+esc(REL[x.rel]||x.rel)+' · <a href="'+esc(Z.link('read',x.paper,{idea:i.slug}))+'">'+esc(x.paper)+'</a></div></blockquote>'}).join(''):'<div class="empty">No labelled paragraph mentions this idea yet.</div>')+'</section>';
    el.innerHTML=h;
  })}

Z.view('ideas',{title:'Ideas',nav:true,render:function(el,arg,P){return index(el,P||{})}});
Z.view('idea',{title:'Idea',nav:false,group:'ideas',render:function(el,arg){if(!arg){location.replace(Z.link('ideas'));return}return page(el,arg)}});
})();
