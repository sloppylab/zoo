/* overlap.js: corpus ancestry/overlap (#/overlap, #/overlap/<dataset id>, #/overlap?a=<id>&b=<id>), contamination evidence (#/contamination[/<evidence id>]),
   data-repetition evidence (#/repeat), and extra blocks on #/dataset, #/bench and #/model (warning icons on results of models trained on a corpus with known contamination).
   Data: GET /api/overlap, /api/contam, /api/repeat (py/overlap_api.py). Every value links to its page or to the paper paragraph (#/read/<arxiv>?a=<anchor>); a missing value says "unknown", never zero. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
var UNK='<span style="color:var(--na);font-style:italic">unknown</span>';
function get(u){return fetch(u).then(function(r){return r.json().then(function(j){if(!r.ok)throw new Error(j.error||'HTTP '+r.status);return j})})}
function tok(x){return x==null?UNK:Z.fmt.params(x)}
(function(){var s=document.createElement('style');s.textContent='.ov-ic{display:inline-block;vertical-align:-3px;width:16px;height:16px}.ov-q{margin:4px 0 8px;padding:4px 10px;border-left:3px solid var(--line);font-size:12px;color:var(--fg)}.ov-q small{color:var(--mute)}'+
  '.ov-chain{display:flex;flex-wrap:wrap;align-items:center;gap:2px 4px;font-size:12px;margin:3px 0}.ov-chain .rel{color:var(--mute);font-size:10px}.ov-n{border:1px solid var(--line);border-radius:5px;padding:1px 6px;background:var(--panel);color:inherit;text-decoration:none}.ov-n:hover{border-color:var(--accent)}.ov-n.f{border-color:var(--accent);background:var(--soft)}'+
  '.ov-box{border:1px solid var(--line);border-radius:8px;padding:8px 12px;margin:8px 0;background:var(--panel)}.ov-mx td,.ov-mx th{padding:2px 6px}.ov-dot{display:inline-block;width:10px;height:10px;border-radius:50%}.ov-w a.ov-wi{margin-left:3px;text-decoration:none}';document.head.appendChild(s)})();
/* ---------- icons (inline svg, colours from the theme) ---------- */
var IC={warn:['--c3','<path d="M8 1.5 15 14H1z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/><path d="M8 6v4M8 11.6v.8" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>','Contamination found or stated'],
  shield:['--c2','<path d="M8 1.5 14 3.5v4.2c0 3.2-2.4 5.6-6 6.8-3.6-1.2-6-3.6-6-6.8V3.5z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/><path d="M5.2 8l2 2 3.6-4" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>','Decontaminated against the benchmark'],
  ok:['--c6','<circle cx="8" cy="8" r="6.3" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M5.2 8.2l2 2 3.6-4" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>','Checked, no contamination found'],
  gap:['--c4','<path d="M2 12 6 7l3 3 5-6" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>','Score gap between clean and contaminated subsets']};
function icon(k,tip){var d=IC[k]||IC.warn;return '<svg class="ov-ic" viewBox="0 0 16 16" role="img" aria-label="'+esc(tip||d[2])+'" style="color:var('+d[0]+')"><title>'+esc(tip||d[2])+'</title>'+d[1]+'</svg>'}
var KIC={overlap_found:'warn',known_contaminated:'warn',clean_dirty_gap:'gap',decontaminated:'shield',no_contamination:'ok'};
var KTXT={overlap_found:'Overlap measured',known_contaminated:'Stated as contaminated',clean_dirty_gap:'Clean vs contaminated gap',decontaminated:'Decontaminated',no_contamination:'No contamination found'};
function kindIcon(e){return icon(KIC[e.kind]||'warn',KTXT[e.kind]||e.kind)}
function readLink(paper,anchor){return Z.link('read',paper,anchor?{a:anchor}:null)}
function val(e){if(e.value==null)return '';var u=e.unit==='%'?'%':e.unit==='points'?' pts':e.unit?' '+e.unit:'';return '<b>'+(+e.value).toFixed(Math.abs(e.value)<10?1:0)+u+'</b> '}
function evCard(e,o){o=o||{};
  var b=e.bench?'<a href="'+esc(Z.link('bench',e.bench))+'">'+esc(e.bench)+'</a>':(e.benchmark_label?esc(e.benchmark_label)+' <small style="color:var(--mute)" title="not matched to a benchmark in the registry">(unmatched)</small>':'<span style="color:var(--mute)">evaluation sets in general</span>');
  var s=e.dataset_id?'<a href="'+esc(Z.link('dataset',e.dataset_id))+'">'+esc(e.dname)+'</a>':e.model_id?'<a href="'+esc(Z.link('model',e.mslug))+'">'+esc(e.mname)+'</a>':esc(e.subject_label||'?');
  return '<div class="ov-q" id="ev-'+esc(e.id_)+'" style="border-left-color:var('+IC[KIC[e.kind]||'warn'][0]+')">'+kindIcon(e)+' <b>'+esc(KTXT[e.kind]||e.kind)+'</b> · '+val(e)+(o.noBench?'':b+' · ')+(o.noSubject?'':s+' · ')+(e.method?'<span style="color:var(--mute)">'+esc(e.method)+'</span> · ':'')+
    '<a href="'+esc(Z.link('contamination',e.id_))+'" title="evidence page">details</a><br>“'+esc(e.quote)+'” <small><a href="'+esc(readLink(e.paper,e.anchor))+'">'+esc(e.paper)+' '+esc(e.anchor||'')+'</a>'+(e.check_ok===1?' · checked by Sonnet':e.check_ok===0?' · Sonnet disagrees':'')+'</small></div>'}
var BAD={overlap_found:1,known_contaminated:1,clean_dirty_gap:1};

/* ---------- #/contamination ---------- */
function contamView(el,arg,P){
  el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';
  if(arg)return get('api/contam?id='+encodeURIComponent(arg)).then(function(R){var e=R.e;
    el.innerHTML='<section class="panel detail"><p class="mut" style="margin:0"><a href="'+esc(Z.link('contamination'))+'">← All contamination evidence</a></p><div class="dh"><div><h2>'+kindIcon(e)+' '+esc(KTXT[e.kind]||e.kind)+'</h2><div class="sub"><span>published in <a href="'+esc(readLink(e.paper,e.anchor))+'">'+esc(e.paper)+'</a>, paragraph '+esc(e.anchor||'?')+'</span></div></div></div>'+evCard(e)+
      (R.models.length?'<h3 class="h3">Results flagged because of this <small>'+R.models.length+' models trained on this corpus</small></h3><div style="display:flex;flex-wrap:wrap;gap:4px 10px;font-size:12px">'+R.models.map(function(m){var a=m.split('|');return '<a href="'+esc(Z.link('model',a[0]))+'">'+esc(a[1])+'</a>'}).join('')+'</div>':'')+
      (R.same.length?'<h3 class="h3">Other evidence on the same benchmark, corpus or model <small>'+R.same.length+'</small></h3>'+R.same.map(function(x){return evCard(x)}).join(''):'')+'</section>'
  }).catch(function(x){el.innerHTML='<section class="panel detail"><div class="empty">'+esc(x.message)+'</div></section>'});
  return get('api/contam').then(function(D){var k=P.kind||'',q=(P.q||'').toLowerCase(),rows=D.rows.filter(function(e){return(!k||e.kind===k)&&(!q||((e.bench||e.benchmark_label||'')+' '+(e.dname||e.mname||e.subject_label||'')).toLowerCase().indexOf(q)>=0)});
    var cnt={};D.rows.forEach(function(e){cnt[e.kind]=(cnt[e.kind]||0)+1});
    var u=function(o){return Z.link('contamination','',Object.assign({kind:k||null,q:q||null},o))};
    el.innerHTML='<section class="panel detail"><div class="dh"><div><h2>Contamination evidence <small style="font-weight:400;color:var(--mute)">what papers say about benchmarks leaking into training data</small></h2><div class="sub"><span>'+D.rows.length+' statements from parsed papers, each with its quote and paragraph. Warning icons on benchmark and model pages come from these.</span></div></div></div>'+
      '<div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;margin:8px 0">'+Object.keys(KTXT).map(function(x){return '<a class="chip" aria-pressed="'+(k===x)+'" href="'+esc(u({kind:k===x?null:x}))+'">'+icon(KIC[x],KTXT[x])+' '+(cnt[x]||0)+'</a>'}).join('')+'<input type="search" id="cq" value="'+esc(q)+'" placeholder="benchmark or corpus…" style="width:200px"></div>'+
      '<p style="font-size:12px;color:var(--mute)">Evidence is per paper and per statement: a paper can say a corpus was decontaminated and another that it was not. Nothing here is an own measurement.</p>'+rows.slice(0,300).map(function(e){return evCard(e)}).join('')+(rows.length>300?'<p>'+(rows.length-300)+' more: narrow the filter.</p>':'')+'</section>';
    var i=el.querySelector('#cq');i.onkeydown=function(ev){if(ev.key==='Enter')location.hash=u({q:i.value.trim()||null})};
  }).catch(function(x){el.innerHTML='<section class="panel detail"><div class="empty">'+esc(x.message)+'</div></section>'})}
Z.view('contamination',{title:'Contamination',nav:false,group:'datasets',render:contamView});

/* ---------- #/overlap ---------- */
function chain(path,focusId){if(!path.length)return '';var h='<div class="ov-chain">';
  path.forEach(function(p,i){if(!i)h+=nd(p.s,p.sn);h+='<span class="rel" title="'+esc(p.rel.replace(/_/g,' '))+'">—'+esc(p.rel.replace(/_/g,' '))+(p.share!=null?' '+(+p.share).toFixed(1)+'%':'')+'→</span>'+nd(p.t,p.tn)});return h+'</div>'}
function nd(id,name){return '<a class="ov-n" href="'+esc(Z.link('overlap',id))+'">'+esc(name)+'</a>'}
function yearOf(x){var m=/(\d{4})/.exec(x||'');return m?+m[1]:null}
function ccBars(P){var rows=[[P.a.name,P.cc.a],[P.b.name,P.cc.b]],Y0=2012,Y1=2026,W=520,x=function(y){return 150+(y-Y0)/(Y1-Y0)*(W-160)};
  var s='<svg viewBox="0 0 '+W+' 86" width="100%" style="max-width:640px" role="img" aria-label="Common Crawl year span of the two corpora">';
  for(var y=2013;y<=2025;y+=2)s+='<text x="'+x(y)+'" y="80" font-size="9" fill="var(--mute)" text-anchor="middle">'+y+'</text><line x1="'+x(y)+'" x2="'+x(y)+'" y1="8" y2="68" stroke="var(--line)"/>';
  rows.forEach(function(r,i){var c=r[1].filter(function(z){return yearOf(z.first)||yearOf(z.last)})[0],y=i*30+14;
    s+='<text x="146" y="'+(y+9)+'" font-size="10" fill="var(--fg)" text-anchor="end">'+esc(r[0].length>22?r[0].slice(0,21)+'…':r[0])+'</text>';
    if(c){var a=yearOf(c.first)||yearOf(c.last),b=yearOf(c.last)||a;s+='<a href="'+esc(c.paper?readLink(c.paper,c.anchor):'#')+'"><rect x="'+x(a)+'" y="'+y+'" width="'+Math.max(4,x(b+1)-x(a))+'" height="14" rx="3" fill="var(--c'+(i?2:1)+')"><title>'+esc((c.n?c.n+' dumps, ':'')+(c.first||'?')+' to '+(c.last||'?')+': '+(c.quote||''))+'</title></rect></a>'}
    else s+='<text x="'+x(2013)+'" y="'+(y+11)+'" font-size="10" fill="var(--na)" font-style="italic">dump span unknown</text>'});
  return s+'</svg>'}
function pairReport(el,P){
  var a=P.a,b=P.b,dc=P.double_count,h='<h3 class="h3">'+esc(a.name)+' + '+esc(b.name)+' <small>what a mix of both counts twice</small></h3>';
  if(dc&&dc.tokens_max)h+='<div class="ov-box">'+icon('warn','double counting')+' <b>Up to '+tok(dc.tokens_max)+' tokens are counted twice.</b> '+esc(dc.why)+'.'+
    '<div style="display:flex;height:16px;border-radius:4px;overflow:hidden;margin-top:6px;background:var(--soft)" title="grey: tokens only in the larger corpus, amber: tokens in both"><i style="width:'+Math.min(100,100*dc.tokens_max/Math.max(a.size_tokens||1,b.size_tokens||1)).toFixed(1)+'%;background:var(--c3)"></i></div><small style="color:var(--mute)">amber = share of the larger corpus that is in both (upper bound: assumes nothing was removed).</small></div>';
  else if(dc)h+='<div class="ov-box">'+icon('warn','overlap')+' <b>Partly the same data.</b> '+esc(dc.why)+'.</div>';
  else if(P.shared.length)h+='<div class="ov-box">'+icon('warn','shared source')+' <b>Same raw source, overlap unknown.</b> Both descend from '+P.shared.filter(function(s){return s.root}).map(function(s){return esc(s.name)}).join(', ')+'. How many documents coincide depends on which crawl dumps each took (below); no published overlap is recorded.</div>';
  else h+='<div class="ov-box">'+icon('ok','no link')+' <b>No recorded link.</b> No shared ancestor in the registry, which means unknown, not proven disjoint.</div>';
  if(P.relations.length)P.relations.forEach(function(r){h+='<div style="font-size:12px;color:var(--mute);margin-top:6px">'+(r.kind==='a_upstream_of_b'?esc(a.name)+' is upstream of '+esc(b.name):esc(b.name)+' is upstream of '+esc(a.name))+'</div>'+chain(r.path)});
  if(P.shared.length){h+='<h3 class="h3">Shared ancestors <small>'+P.shared.length+'</small></h3>';
    P.shared.slice(0,10).forEach(function(s){h+='<div style="font-size:12px;margin:6px 0"><b>'+nd(s.id,s.name)+'</b> '+(s.root?'<small style="color:var(--mute)">raw source</small>':'<small style="color:var(--mute)">intermediate corpus</small>')+'</div><div style="margin-left:14px"><div style="font-size:11px;color:var(--mute)">to '+esc(a.name)+'</div>'+chain(s.path_a)+'<div style="font-size:11px;color:var(--mute)">to '+esc(b.name)+'</div>'+chain(s.path_b)+'</div>'})}
  h+='<h3 class="h3">Published overlap <small>'+P.published.length+'</small></h3>';
  h+=P.published.length?P.published.map(function(o){return '<div class="ov-q">'+(o.pct!=null?'<b>'+(+o.pct).toFixed(1)+'%</b> ':'')+esc(o.what||'')+' <small>('+esc(o.a_label)+' vs '+esc(o.b_label)+(o.method?', '+esc(o.method):'')+')</small><br>“'+esc(o.quote)+'” <small><a href="'+esc(readLink(o.paper,o.anchor))+'">'+esc(o.paper)+' '+esc(o.anchor||'')+'</a></small></div>'}).join(''):'<div class="empty" style="margin:0">No paper in the library reports an overlap between these two. '+UNK+'.</div>';
  h+='<h3 class="h3">Common Crawl dumps <small>year span of the crawl each corpus took</small></h3>'+ccBars(P)+'<p style="font-size:11px;color:var(--mute)">Two corpora from the same dump can still differ after filtering; different years rule overlap out only for the pages that changed. Hover a bar for the quote.</p>';
  el.innerHTML=h}
function sel(id,list,cur){return '<select id="'+id+'" style="max-width:260px">'+list.map(function(c){return '<option value="'+c.id+'"'+(String(c.id)===String(cur)?' selected':'')+'>'+esc(c.name)+'</option>'}).join('')+'</select>'}
function overlapIndex(el,P){
  return get('api/overlap').then(function(D){
    var all=P.all==='1',C=D.corpora.filter(function(c){return all||c.kind==null||/pretrain|midtrain/.test(c.kind)||c.tokens>1e10}),R=D.roots.slice(0,8),byId={};D.corpora.forEach(function(c){byId[c.id]=c});
    var pick=D.corpora.slice().sort(function(a,b){return (b.tokens||0)-(a.tokens||0)});
    C.sort(function(a,b){return (b.roots.length-a.roots.length)||((b.tokens||0)-(a.tokens||0))});
    var h='<section class="panel detail"><div class="dh"><div><h2>Corpus overlap <small style="font-weight:400;color:var(--mute)">which corpora share sources, and what a mix double-counts</small></h2><div class="sub"><span>'+D.corpora.length+' corpora in the ancestry graph ('+D.edges+' links from <code>dataset_relations</code> + mix components), '+D.published.length+' published pairwise overlaps. Extends <a href="'+esc(Z.link('lineage'))+'">Lineage</a>.</span></div></div></div>'+
      '<div class="ov-box" style="display:flex;gap:8px;flex-wrap:wrap;align-items:center"><b>Mix A + B</b> '+sel('oa',pick,P.a||133)+' <span>+</span> '+sel('ob',pick,P.b||117)+' <button type="button" class="chip" id="ogo">Compare</button></div><div id="opair"></div>'+
      '<h3 class="h3">Raw sources by corpus <small>'+(all?'all kinds':'pre/mid-training corpora')+' · <a href="'+esc(Z.link('overlap','',{all:all?null:'1'}))+'">'+(all?'only pre/mid-training':'show all kinds')+'</a></small></h3>'+
      '<div style="overflow-x:auto"><table class="ln-tbl ov-mx"><thead><tr><th>Corpus</th><th class="r">Tokens</th>'+R.map(function(r){return '<th title="'+esc(r.name)+'"><a href="'+esc(Z.link('overlap',r.id))+'">'+esc(r.name.replace(/\s*\(.*/,''))+'</a></th>'}).join('')+'<th class="r" title="corpora upstream / downstream">up / down</th></tr></thead><tbody>'+
      C.slice(0,80).map(function(c){return '<tr><td><a href="'+esc(Z.link('overlap',c.id))+'">'+esc(c.name)+'</a></td><td class="r">'+tok(c.tokens)+'</td>'+R.map(function(r){var has=c.roots.indexOf(r.id)>=0||c.id===r.id;return '<td style="text-align:center">'+(has?'<a href="'+esc(Z.link('overlap','',{a:r.id,b:c.id}))+'" title="'+esc(c.name+' descends from '+r.name)+'"><i class="ov-dot" style="background:var(--c1)"></i></a>':'')+'</td>'}).join('')+'<td class="r">'+c.anc+' / '+c.desc+'</td></tr>'}).join('')+'</tbody></table></div>'+
      '<p style="font-size:11px;color:var(--mute)">A dot means the corpus descends from that raw source in the registry. Click a dot for that pair, a name for its ancestry. Missing dot = no recorded link, not proof of none.</p></section>';
    el.innerHTML=h;var run=function(a,b){location.hash=Z.link('overlap','',{a:a,b:b,all:all?'1':null})};
    el.querySelector('#ogo').onclick=function(){run(el.querySelector('#oa').value,el.querySelector('#ob').value)};
    if(P.a&&P.b)get('api/overlap?view=pair&a='+encodeURIComponent(P.a)+'&b='+encodeURIComponent(P.b)).then(function(Q){pairReport(el.querySelector('#opair'),Q)}).catch(function(x){el.querySelector('#opair').innerHTML='<div class="empty">'+esc(x.message)+'</div>'})
  })}
function dsList(title,rows,more){if(!rows.length)return '';return '<h3 class="h3">'+title+' <small>'+rows.length+'</small></h3>'+rows.slice(0,40).map(function(r){return '<div class="ov-chain">'+(r.path&&r.path.length?chain(r.path):nd(r.id,r.name))+(r.tokens?'<small style="color:var(--mute)">'+tok(r.tokens)+' tokens</small>':'')+(more?more(r):'')+'</div>'}).join('')}
function datasetOverlap(el,id){
  return get('api/overlap?view=ds&id='+encodeURIComponent(id)).then(function(D){var d=D.dataset;
    var h='<section class="panel detail"><p class="mut" style="margin:0"><a href="'+esc(Z.link('overlap'))+'">← Corpus overlap</a> · <a href="'+esc(Z.link('dataset',d.id))+'">dataset page</a></p><div class="dh"><div><h2>'+esc(d.name)+' <small style="font-weight:400;color:var(--mute)">ancestry and overlap</small></h2><div class="sub"><span>'+tok(d.size_tokens)+' tokens · '+D.ancestors.length+' upstream · '+D.descendants.length+' downstream</span></div></div></div>';
    h+=dsList('Built from (upstream)',D.ancestors.map(function(a){return Object.assign({},a,{path:a.path})}));
    h+=dsList('Used to build (downstream)',D.descendants);
    h+='<h3 class="h3">Shares a source with <small>'+D.siblings.length+'</small></h3>'+(D.siblings.length?'<div style="display:flex;flex-wrap:wrap;gap:4px 12px;font-size:12px">'+D.siblings.map(function(s){return '<span><a href="'+esc(Z.link('overlap','',{a:d.id,b:s.id}))+'" title="compare: both descend from '+esc(s.via)+'">'+esc(s.name)+'</a> <small style="color:var(--mute)">via '+esc(s.via)+'</small></span>'}).join('')+'</div>':'<div class="empty" style="margin:0">None recorded.</div>');
    if(D.sources.length||D.cc.length){h+='<h3 class="h3">Source statements <small>from papers and dataset cards</small></h3>'+D.sources.map(function(s){return '<div class="ov-q"><b>'+esc(s.source.replace(/_/g,' '))+(s.source_name?' · '+esc(s.source_name):'')+'</b> '+esc((s.relation||'').replace(/_/g,' '))+(s.detail?' · '+esc(s.detail):'')+'<br>“'+esc(s.quote)+'” <small><a href="'+esc(readLink(s.paper,s.anchor))+'">'+esc(s.paper)+' '+esc(s.anchor||'')+'</a></small></div>'}).join('')+
      D.cc.filter(function(c){return c.src==='pipeline_steps'}).map(function(c){return '<div class="ov-q"><b>Common Crawl</b> '+esc(c.detail||'')+'<br>“'+esc(c.quote||'')+'” <small>pipeline step'+(c.url?' · <a href="'+esc(c.url)+'">source</a>':'')+'</small></div>'}).join('')}
    h+='<h3 class="h3">Published overlap <small>'+D.published.length+'</small></h3>'+(D.published.length?D.published.map(function(o){return '<div class="ov-q">'+(o.pct!=null?'<b>'+(+o.pct).toFixed(1)+'%</b> ':'')+esc(o.what||'')+' <small>('+esc(o.a_label)+' vs '+esc(o.b_label)+')</small><br>“'+esc(o.quote)+'” <small><a href="'+esc(readLink(o.paper,o.anchor))+'">'+esc(o.paper)+' '+esc(o.anchor||'')+'</a></small></div>'}).join(''):'<div class="empty" style="margin:0">No paper reports a pairwise overlap for it. '+UNK+'.</div>');
    h+='<h3 class="h3">Contamination evidence <small>'+D.contam.length+'</small></h3>'+(D.contam.length?D.contam.map(function(e){return evCard(e,{noSubject:true})}).join(''):'<div class="empty" style="margin:0">No contamination statement about this corpus in parsed papers.</div>');
    el.innerHTML=h+'</section>'
  }).catch(function(x){el.innerHTML='<section class="panel detail"><div class="empty">'+esc(x.message)+'</div></section>'})}
Z.view('overlap',{title:'Corpus overlap',nav:false,group:'datasets',render:function(el,arg,P){el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';P=P||{};return arg&&/^\d+$/.test(arg)?datasetOverlap(el,arg):overlapIndex(el,P)}});

/* ---------- #/repeat: epochs vs value of repeated data ---------- */
function eff(E,R){return 1+R*(1-Math.exp(-(E-1)/R))}   /* effective unique-token multiple of U for E epochs (Muennighoff et al. 2023, eq. 5) */
function repeatView(el,arg,P){
  el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';
  return get('api/repeat').then(function(D){
    var R=D.fit.R_star,T=Math.max(1,+(P.t||25)),EV=D.evidence;
    var EM=[1,2,4,8,16,32],W=620,H=250,L=48,Rr=14,Tp=14,B=34,E1=40;
    var x=function(e){return L+(e-1)/(E1-1)*(W-L-Rr)},y=function(v){return H-B-v/T*(H-B-Tp)};
    var path=function(f){var s='';for(var e=1;e<=E1;e+=0.5)s+=(s?'L':'M')+x(e).toFixed(1)+' '+y(f(e)).toFixed(1);return s};
    var svg='<svg viewBox="0 0 '+W+' '+H+'" width="100%" style="max-width:760px" role="img" aria-label="effective unique tokens against epochs for a fixed token budget">';
    [0,.25,.5,.75,1].forEach(function(f){svg+='<line x1="'+L+'" x2="'+(W-Rr)+'" y1="'+y(f*T)+'" y2="'+y(f*T)+'" stroke="var(--line)"/><text x="'+(L-5)+'" y="'+(y(f*T)+3)+'" font-size="10" fill="var(--mute)" text-anchor="end">'+(f*T).toFixed(f*T%1?1:0)+'B</text>'});
    [1,4,8,16,24,32,40].forEach(function(e){svg+='<text x="'+x(e)+'" y="'+(H-B+14)+'" font-size="10" fill="var(--mute)" text-anchor="middle">'+e+'</text>'});
    svg+='<text x="'+((L+W)/2)+'" y="'+(H-4)+'" font-size="10" fill="var(--mute)" text-anchor="middle">epochs over the same unique data (budget fixed at '+T+'B tokens seen)</text>';
    svg+='<path d="M'+x(1)+' '+y(T)+'L'+x(E1)+' '+y(T)+'" stroke="var(--na)" stroke-dasharray="4 3" fill="none"><title>all tokens unique: the ideal</title></path>';
    svg+='<path d="'+path(function(e){return T*eff(e,R)/e})+'" stroke="var(--c1)" stroke-width="2.4" fill="none"><title>effective unique tokens under the published fit</title></path>';
    var ev=EV.filter(function(e){return e.epochs!=null&&e.epochs>=1&&e.epochs<=E1});
    ev.forEach(function(e,i){var cx=x(e.epochs),cy=y(T*eff(e.epochs,R)/e.epochs),c=e.effect==='degrades'?'--c4':e.effect==='small_loss'?'--c3':'--c2';
      svg+='<a href="javascript:void 0" data-ev="'+esc(e.uid)+'" style="cursor:pointer"><circle cx="'+cx+'" cy="'+cy+'" r="5" fill="var('+c+')" stroke="var(--panel)" stroke-width="1.5"><title>'+esc((e.epochs)+' epochs: '+(e.claim||e.quote)+' ('+e.paper+')')+'</title></circle></a>'});
    svg+='</svg>';
    var tbl='<table class="ln-tbl"><thead><tr><th class="r">Epochs</th><th class="r">Unique tokens needed</th><th class="r">Worth (unique-token equivalent)</th><th class="r">Kept</th></tr></thead><tbody>'+EM.map(function(e){var u=T/e,ef=u*eff(e,R);return '<tr><td class="r">'+e+'</td><td class="r">'+u.toFixed(u<10?1:0)+'B</td><td class="r">'+ef.toFixed(1)+'B</td><td class="r"><b>'+(100*ef/T).toFixed(0)+'%</b></td></tr>'}).join('')+'</tbody></table>';
    var h='<section class="panel detail"><div class="dh"><div><h2>Data repetition <small style="font-weight:400;color:var(--mute)">can a fixed token budget repeat its data, and for how many epochs?</small></h2><div class="sub"><span>'+EV.length+' evidence rows from '+new Set(EV.map(function(e){return e.paper})).size+' papers; the curve is the published data-constrained fit of <a href="https://arxiv.org/abs/2305.16264">Muennighoff et al.</a> (R* = '+R.toFixed(1)+' repeats), not an own run.</span></div></div></div>'+
      '<div class="ov-box" style="display:flex;gap:10px;align-items:center;flex-wrap:wrap"><label>Token budget (B tokens seen) <input type="number" id="rt" value="'+T+'" min="1" step="1" style="width:80px"></label><small style="color:var(--mute)">default 25B: the v1 budget</small></div>'+
      '<h3 class="h3">What '+T+'B tokens of repeated data are worth <small>dots = published evidence (green: no loss, amber: small loss, red: degrades)</small></h3>'+svg+tbl+
      '<p style="font-size:12px;color:var(--mute)">Reading: with '+T+'B tokens seen and <b>'+(T/4).toFixed(1)+'B</b> unique tokens repeated 4 times, the run is worth '+(T/4*eff(4,R)).toFixed(1)+'B unique tokens ('+(100*eff(4,R)/4).toFixed(0)+'%). Repeats stop paying around 16 epochs; the fit was measured on web-text (C4-like) data with 7M-9B models up to 900B tokens. '+
      'Quality does not protect: Xue et al. found Wikipedia repeated 28 times degraded like C4, and a larger unique set (2<sup>29</sup> vs 2<sup>27</sup> tokens) did not.</p>'+
      '<h3 class="h3">Evidence <small>'+EV.length+' · each with quote and paragraph</small></h3>'+EV.map(function(e){var c=e.effect==='degrades'?'--c4':e.effect==='small_loss'?'--c3':'--c2';
        return '<div class="ov-q" id="ev-'+esc(e.uid)+'" style="border-left-color:var('+c+')"><b>'+(e.epochs!=null?(+e.epochs).toFixed(e.epochs%1?1:0)+' epochs':'epochs unknown')+'</b> '+(e.unique_tokens?'· '+tok(e.unique_tokens)+' unique tokens ':'')+(e.model_params?'· '+tok(e.model_params)+' params ':'')+(e.data?'· '+esc(e.data.replace(/_/g,' '))+' ':'')+(e.metric&&e.value!=null?'· '+esc(e.metric)+' '+(+e.value)+(e.baseline_value!=null?' vs '+e.baseline_value:''):'')+'<br>'+esc(e.claim||'')+'<br>“'+esc(e.quote)+'” <small><a href="'+esc(e.origin==='seed'||!e.anchor?(e.url||readLink(e.paper)):readLink(e.paper,e.anchor))+'">'+esc(e.title||e.paper)+' '+esc(e.paper)+'</a></small></div>'}).join('')+'</section>';
    el.innerHTML=h;el.querySelectorAll('[data-ev]').forEach(function(a){a.onclick=function(ev){ev.preventDefault();var t=el.querySelector('[id="ev-'+a.dataset.ev+'"]');if(t){t.scrollIntoView({block:'center'});t.style.background='var(--soft)'}}});el.querySelector('#rt').onchange=function(ev){location.hash=Z.link('repeat','',{t:ev.target.value})}
  }).catch(function(x){el.innerHTML='<section class="panel detail"><div class="empty">'+esc(x.message)+'</div></section>'})}
Z.view('repeat',{title:'Data repetition',nav:false,group:'datasets',render:repeatView});

/* ---------- hooks: dataset, bench, model pages ---------- */
function hook(name,fn){var v=Z.views().filter(function(x){return x.name===name})[0];if(!v)return;var r0=v.render;
  v.render=function(el,arg,P,rest){var out=r0.apply(this,arguments);return Promise.resolve(out).then(function(x){try{fn(el,arg,P,rest)}catch(e){console.error(e)}return x})}}
function slot(el,cls){var d=el.querySelector('#detail')||el.querySelector('.panel.detail')||el;var o=d.querySelector('.'+cls);if(o)o.remove();o=document.createElement('div');o.className=cls;d.appendChild(o);return o}
hook('dataset',function(el,arg){if(!arg)return;var b=slot(el,'ovx');
  get('api/overlap?view=ds&id='+encodeURIComponent(arg)).then(function(D){
    var bad=D.contam.filter(function(e){return BAD[e.kind]}),good=D.contam.length-bad.length;
    b.innerHTML='<h3 class="h3">Overlap and contamination <small><a href="'+esc(Z.link('overlap',arg))+'">full page</a></small></h3><div style="font-size:12px;display:flex;gap:6px 14px;flex-wrap:wrap;align-items:center">'+
      '<span>'+D.ancestors.length+' upstream, '+D.descendants.length+' downstream, shares a source with '+D.siblings.length+' corpora</span>'+(bad.length?'<span>'+icon('warn')+' '+bad.length+' contamination statements</span>':'')+(good?'<span>'+icon('shield')+' '+good+' decontamination / clean statements</span>':'')+'</div>'+
      D.contam.slice(0,4).map(function(e){return evCard(e,{noSubject:true})}).join('')+(D.contam.length>4?'<p style="font-size:12px"><a href="'+esc(Z.link('overlap',arg))+'">all '+D.contam.length+' statements</a></p>':'')}).catch(function(){b.innerHTML=''})});
function markLinks(root,flag,re,keyOf){root.querySelectorAll('a[href*="'+re+'"]').forEach(function(a){if(a.dataset.f7)return;var k=keyOf(a);var f=flag[k];if(!f||!f.ev||!f.ev.length)return;a.dataset.f7='1';
  var e=f.ev[0];a.insertAdjacentHTML('afterend','<a class="ov-wi" href="'+esc(Z.link('contamination',e.id))+'" title="Trained on a corpus with stated contamination for this benchmark'+(e.via?' ('+esc(e.via)+')':'')+' - click for the evidence">'+icon('warn')+'</a>')})}
hook('bench',function(el,arg){if(!arg)return;
  get('api/contam?bench='+encodeURIComponent(arg)).then(function(D){var b=document.createElement('div');b.className='ovx';var old=el.querySelector('.ovx');if(old)old.remove();
    var bad=D.evidence.filter(function(e){return BAD[e.kind]}),nf=Object.keys(D.flagged).length;
    b.innerHTML='<section class="panel detail"><h3 class="h3" style="margin-top:0">Contamination evidence <small>'+D.evidence.length+' statements from papers'+(nf?', '+nf+' models flagged':'')+' · <a href="'+esc(Z.link('contamination','',{q:arg}))+'">all</a></small></h3>'+
      (D.evidence.length?'<p style="font-size:12px;color:var(--mute);margin:0 0 4px">'+icon('warn')+' marks a model trained on a corpus that a paper says is contaminated for this benchmark. It is evidence, not a verdict on the score.</p>'+D.evidence.slice(0,12).map(function(e){return evCard(e,{noBench:true})}).join('')+(D.evidence.length>12?'<p style="font-size:12px"><a href="'+esc(Z.link('contamination','',{q:arg}))+'">'+(D.evidence.length-12)+' more</a></p>':''):'<div class="empty" style="margin:0">No contamination statement about this benchmark in parsed papers. '+UNK+'.</div>')+'</section>';
    el.appendChild(b);
    var mark=function(){markLinks(el,D.flagged,'#/model/',function(a){var m=/#\/model\/([^/?#]+)/.exec(a.getAttribute('href'));return m?decodeURIComponent(m[1]):''})};mark();
    if(!el.__f7o){el.__f7o=new MutationObserver(function(){clearTimeout(el.__f7t);el.__f7t=setTimeout(mark,80)});el.__f7o.observe(el,{childList:true,subtree:true})}}).catch(function(){})});
hook('model',function(el,arg,P,rest){if(!arg)return;
  get('api/contam?model='+encodeURIComponent(arg)).then(function(D){if(!Object.keys(D.flagged).length)return;
    var byName={};Object.keys(D.flagged).forEach(function(b){(D.names[b]||[]).forEach(function(n){byName[n.toLowerCase()]=D.flagged[b]})});
    var mark=function(){el.querySelectorAll('table tbody tr').forEach(function(tr){var td=tr.firstElementChild;if(!td||td.dataset.f7)return;var f=byName[(td.textContent||'').trim().toLowerCase()];if(!f)return;td.dataset.f7='1';var e=f[0];
      td.insertAdjacentHTML('beforeend',' <a class="ov-wi" href="'+esc(Z.link('contamination',e.id))+'" title="This model trained on a corpus with stated contamination for this benchmark'+(e.via?' ('+esc(e.via)+')':'')+' - click for the evidence">'+icon('warn')+'</a>')})};
    mark();if(!el.__f7o){el.__f7o=new MutationObserver(function(){clearTimeout(el.__f7t);el.__f7t=setTimeout(mark,80)});el.__f7o.observe(el,{childList:true,subtree:true})}}).catch(function(){})});
})();
