/* open.js: open questions (#/open). Data: GET /api/open (py/open_api.py). Quadrant chart idea adoption x evidence, then lists:
   mixed evidence, adopted without proof, proven but unused, popular pairs never compared, benchmarks where sources disagree.
   Adoption = models whose tech report cites a paper of the idea (a proxy). Evidence = measured claims (+0.4 per asserted claim) from labelled papers. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
function ilink(s,t){return '<a href="'+esc(Z.link('idea',s))+'">'+esc(t)+'</a>'}
function mlinks(a){return (a||[]).map(function(s){return '<a class="fl vchip" href="'+esc(Z.link('model',s))+'">'+esc(s)+'</a>'}).join('')}
function counts(p){return '<span class="mono" style="color:var(--mute)">'+p.models+' models · '+p.meas+' measured / '+p.asrt+' asserted / '+p.cited+' cited claims · '+p.pf+' papers for, '+p.pa+' against · '+p.np+' papers</span>'}
function list(title,sub,L,row){
  return '<section class="panel detail" style="margin-top:10px"><h3 class="h3">'+title+' <small>'+sub+'</small></h3>'+(L.length?L.map(row).join(''):'<div class="empty">None found.</div>')+'</section>'}
function idearow(p){return '<div style="border-top:1px solid var(--line);padding:7px 0"><b>'+ilink(p.slug,p.name)+'</b> <small style="color:var(--c3)">'+esc(p.why||'')+'</small><div style="font-size:12px">'+counts(p)+'</div>'+
  (p.def?'<div style="font-size:12px;color:var(--mute);max-width:100ch">'+esc(p.def)+'</div>':'')+(p.ex&&p.ex.length?'<div>'+mlinks(p.ex)+'</div>':'')+'</div>'}
function quad(D){
  var P=D.points,W=900,H=420,L=56,R=16,T=16,B=40,mx=Math.log1p(Math.max.apply(null,P.map(function(p){return p.models})))*1.02,my=Math.log1p(Math.max.apply(null,P.map(function(p){return p.ev})))*1.02;
  var X=function(v){return L+(W-L-R)*Math.log1p(v)/mx},Y=function(v){return H-B-(H-T-B)*Math.log1p(v)/my},xa=X(D.adopt_min),ya=Y(2);
  var s='<svg viewBox="0 0 '+W+' '+H+'" style="width:100%;min-width:620px;max-width:1100px;height:auto" role="img" aria-label="Ideas by adoption and evidence">';
  s+='<rect x="'+L+'" y="'+T+'" width="'+(W-L-R)+'" height="'+(H-T-B)+'" fill="none" stroke="var(--line)"/><line x1="'+xa+'" x2="'+xa+'" y1="'+T+'" y2="'+(H-B)+'" stroke="var(--line)" stroke-dasharray="4 4"/><line x1="'+L+'" x2="'+(W-R)+'" y1="'+ya+'" y2="'+ya+'" stroke="var(--line)" stroke-dasharray="4 4"/>';
  [[xa+8,H-B-8,'adopted without proof','var(--c4)','start'],[W-R-6,H-B-8,'','',''],[L+8,T+14,'proven but unused','var(--c3)','start'],[W-R-8,T+14,'adopted and proven','var(--c2)','end'],[L+8,H-B-8,'untested, unused','var(--mute)','start']].forEach(function(q){if(q[2])s+='<text x="'+q[0]+'" y="'+q[1]+'" fill="'+q[3]+'" font-size="12" font-weight="600" text-anchor="'+q[4]+'">'+q[2]+'</text>'});
  [0,1,3,10,30,100].forEach(function(v){if(Math.log1p(v)<=mx)s+='<text x="'+X(v)+'" y="'+(H-B+16)+'" fill="var(--mute)" font-size="11" text-anchor="middle">'+v+'</text>'});
  [0,2,5,20,60].forEach(function(v){if(Math.log1p(v)<=my)s+='<text x="'+(L-6)+'" y="'+(Y(v)+4)+'" fill="var(--mute)" font-size="11" text-anchor="end">'+v+'</text>'});
  s+='<text x="'+(W/2)+'" y="'+(H-6)+'" fill="var(--mute)" font-size="12" text-anchor="middle">adoption: models whose tech report cites the idea’s papers (log)</text><text transform="translate(12 '+(H/2)+') rotate(-90)" fill="var(--mute)" font-size="12" text-anchor="middle">evidence: measured claims + 0.4 × asserted (log)</text>';
  var jit=function(p,k){return ((p.slug.charCodeAt(k)||0)%7-3)*0.9};
  P.forEach(function(p){var c=p.pf&&p.pa?'var(--c3)':p.models>=D.adopt_min&&p.ev<2?'var(--c4)':p.models<D.adopt_min&&p.ev>=2?'var(--c1)':'var(--c2)';
    s+='<a href="'+esc(Z.link('idea',p.slug))+'"><circle cx="'+(X(p.models)+jit(p,0)).toFixed(1)+'" cy="'+(Y(p.ev)+jit(p,1)).toFixed(1)+'" r="'+(3+Math.min(5,Math.log1p(p.np))).toFixed(1)+'" fill="'+c+'" fill-opacity=".55" stroke="'+c+'"><title>'+esc(p.name)+': '+p.models+' models, '+p.meas+' measured, '+p.asrt+' asserted claims</title></circle></a>'});
  return s+'</svg>'}
Z.view('open',{title:'Open questions',nav:true,render:function(el){
  el.innerHTML='<section class="panel detail"><div class="empty">Loading (first load can take 15 s)…</div></section>';
  return fetch('api/open').then(function(r){if(!r.ok)throw new Error('api/open '+r.status);return r.json()}).then(function(D){
    var c=D.counts,h='<section class="panel detail"><h2>Open questions</h2><p style="color:var(--mute);max-width:90ch;margin:4px 0">Where the evidence is thin, contested or unused. Every dot is an idea from the labelled papers; click it. Adoption is a proxy (models whose tech report cites the idea’s papers), evidence counts only claims extracted from the papers labelled so far, so “no proof” may just mean “not labelled yet”.</p>'+quad(D)+
      '<div class="chips" style="font-size:12px;margin-top:6px"><span><b style="color:var(--c3)">●</b> papers disagree</span><span><b style="color:var(--c4)">●</b> adopted without proof</span><span><b style="color:var(--c1)">●</b> proven but unused</span><span><b style="color:var(--c2)">●</b> other</span><span style="color:var(--mute)">'+c.plotted+' of '+c.ideas+' ideas have models or claims</span></div></section>';
    h+=list('Mixed or contested evidence','papers for and against, or papers that disagree ('+c.mixed+' ideas)',D.mixed,idearow);
    h+=list('Adopted without proof','cited by '+D.adopt_min+'+ models, at most one measured claim ('+c.noproof+' ideas)',D.noproof,idearow);
    h+=list('Proven but unused','3+ measured claims, more for than against, at most one model ('+c.unused+' ideas)',D.unused,idearow);
    h+=list('Popular pairs never tested together','both cited by 4+ of the same models, no claim compares them ('+c.pairs+' pairs)',D.pairs,function(p){return '<div style="border-top:1px solid var(--line);padding:7px 0"><b>'+ilink(p.a,p.an)+'</b> + <b>'+ilink(p.b,p.bn)+'</b> <small style="color:var(--c3)">'+esc(p.why)+'</small><div>'+mlinks(p.ex)+'</div></div>'});
    h+=list('Benchmarks where sources disagree','median gap between the highest and lowest published number per model ('+c.bench+' benchmarks with 2+ sources; <a href="'+Z.link('divergence')+'">all divergence</a>)',D.bench,function(b){return '<div style="border-top:1px solid var(--line);padding:7px 0"><b><a href="'+esc(Z.link('bench',b.bench))+'">'+esc(b.bench)+'</a></b> <small style="color:var(--c3)">'+esc(b.why)+'</small> <small style="color:var(--mute)">worst '+b.mx.toFixed(0)+' points; vendor vs independent gap '+(b.gap!=null?b.gap.toFixed(0):'n/a')+'</small></div>'});
    el.innerHTML=h})}});
})();
