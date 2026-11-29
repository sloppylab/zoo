/* new.js: #/new, this week's arXiv CS/stat.ML papers ranked by a significance score that needs no citations, grouped by topic cluster.
   Data: GET /api/new (py/new_feed.py; reports/new_feed.json written by scripts/daily_new.sh). Each "why it's here" chip is one part of the score. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
var CH='display:inline-block;font-size:12px;line-height:1.5;border:1px solid;border-radius:99px;padding:0 8px;margin:1px 4px 1px 0';
var COL={authors:'var(--c1)',hf:'var(--c3)',links:'var(--c2)',ideas:'var(--c5)'};
var TIP={authors:'track record: authors of papers that model, dataset or benchmark cards cite',hf:'Hugging Face daily-papers upvotes',links:'code or repos, a release, or a model/benchmark of the registry named in the abstract',ideas:'embedding-close to papers of the most important ideas'};
function chip(c){return '<span title="'+esc(TIP[c.k]||'')+'" style="'+CH+';border-color:'+(COL[c.k]||'var(--line)')+'">'+(c.idea?'<a href="'+esc(Z.link('idea',c.idea))+'">'+esc(c.t)+'</a>':esc(c.t))+'</span>'}
function row(p){
  var bar='<span title="score '+p.score+' of 100: '+esc(Object.keys(p.comp).map(function(k){return k+' '+p.comp[k]}).join(', '))+'" style="display:inline-block;width:46px;height:8px;background:var(--line);border-radius:4px;vertical-align:middle;margin-right:6px"><span style="display:block;height:8px;border-radius:4px;background:var(--accent);width:'+Math.min(100,p.score*1.6)+'%"></span></span>';
  return '<div style="padding:8px 0;border-top:1px solid var(--line)"><div>'+bar+'<b style="font-variant-numeric:tabular-nums">'+p.score.toFixed(0)+'</b> <a href="'+esc(Z.link('paper',p.id))+'" style="font-weight:600">'+esc(p.title)+'</a> <small style="color:var(--mute)">'+esc(p.id)+' · '+esc(p.cat||'')+' · '+esc(p.published)+'</small></div>'+
    '<div style="margin:3px 0 0 52px">'+(p.chips.length?p.chips.map(chip).join(' '):'<small style="color:var(--mute)">no signal yet</small>')+'</div></div>'}
function render(el){
  el.innerHTML='<div class="empty">Loading…</div>';
  return fetch('api/new').then(function(r){if(!r.ok)throw new Error('api/new '+r.status);return r.json()}).then(function(D){
    var by={};D.top.forEach(function(p){by[p.id]=p});
    var h='<section class="panel"><h2 class="h3">What\'s new <small>'+esc(D.since)+' to '+esc(D.until)+' · '+D.n.toLocaleString('en-US')+' CS/stat.ML papers, '+D.with_vec.toLocaleString('en-US')+' with vectors · ranked without citations</small></h2>'+
      '<p style="font-size:13px;color:var(--mute);max-width:80ch">Score 0-100 = authors\' track record (30) + HF upvotes (25) + links to code, models, benchmarks (20) + closeness to important ideas (25). The newest days are thin because the arXiv API lags about two days.</p>'+
      '<div style="margin:6px 0">'+Object.keys(D.weights).map(function(k){return '<span title="'+esc(TIP[k])+'" style="'+CH+';border-color:'+COL[k]+'">'+k+' '+D.weights[k]+'</span>'}).join(' ')+'</div></section>';
    h+='<section class="panel" style="margin-top:12px"><h3 class="h3">Top 15 of the week</h3>'+D.top.slice(0,15).map(row).join('')+'</section>';
    D.clusters.forEach(function(c){
      var ps=c.papers.map(function(i){return by[i]}).filter(Boolean);if(!ps.length)return;
      h+='<section class="panel" style="margin-top:12px"><h3 class="h3">'+esc(c.name)+' <small>'+c.n+' papers in the top 400 · '+esc(c.cat)+'</small></h3>'+ps.slice(0,6).map(row).join('')+
        (ps.length>6?'<details><summary style="cursor:pointer;font-size:12px;color:var(--mute);padding:6px 0">'+(ps.length-6)+' more</summary>'+ps.slice(6).map(row).join('')+'</details>':'')+'</section>'});
    el.innerHTML=h;
  }).catch(function(e){el.innerHTML='<div class="empty">Could not load the feed: '+esc(String(e.message||e))+'</div>'})}
Z.view('new',{title:"What's new",group:'papers',nav:false,render:render});
})();
