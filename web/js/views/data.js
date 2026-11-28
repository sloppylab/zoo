/* data.js: #/data overview of pretraining datasets from published ablations (zoo report data --json via /api/report/data).
   Ranking, win-rate heatmap, best dataset per benchmark, gaps. Scores are only ever ranked inside one setup. Needs dcompare.js (Z.dviz). */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc,D=function(){return Z.dviz};
var TOPN=14;

function key(ids,l){return ids[l]!=null?String(ids[l]):'l:'+l}
function nameLink(ids,l){return ids[l]!=null?'<a href="'+Z.link('dataset',ids[l])+'">'+esc(l)+'</a>':'<span title="ablation label not linked to a registry dataset (plan item 4.4)">'+esc(l)+'</span> <span class="agg">unlinked</span>'}

function rankingHtml(rep,ids,all){
  var R=rep.ranking.filter(function(r){return all||ids[r.dataset]!=null}),mx=Math.max.apply(null,R.map(function(r){return Math.abs(r.bt)}).concat([1]));
  var rows=R.map(function(r,i){var w=Math.abs(r.bt)/mx*50,k=key(ids,r.dataset);
    return '<tr><td class="num">'+(i+1)+'</td><td>'+nameLink(ids,r.dataset)+'</td>'+
      '<td style="min-width:170px"><div class="dv" style="display:block;margin:0"><div class="ax" title="Bradley-Terry log-strength '+r.bt.toFixed(2)+'"><b class="'+(r.bt>=0?'r':'l')+'" style="width:'+w.toFixed(1)+'%;background:'+(r.bt>=0?'var(--c1)':'var(--c3)')+'"></b></div></div></td>'+
      '<td class="num">'+r.bt.toFixed(2)+'</td><td class="num">'+r.mean_rank01.toFixed(2)+'</td><td class="num">'+r.groups+'</td><td class="num">'+r.comparisons+(r.comparisons<3?' <span class="agg" title="fewer than 3 head-to-head comparisons: do not trust the rank">thin</span>':'')+'</td><td>'+Z.dpickBtn(k)+'</td></tr>'});
  return Z.tbl(['#','Dataset (ablation label)','Strength vs the others','BT','Mean rank 0-1','Setups','Comparisons',''],rows);
}

function heatHtml(rep,ids,all){
  var cnt={};rep.win_matrix.filter(function(m){return all||(ids[m.a]!=null&&ids[m.b]!=null)}).forEach(function(m){cnt[m.a]=(cnt[m.a]||0)+m.n;cnt[m.b]=(cnt[m.b]||0)+m.n});
  var top=Object.keys(cnt).sort(function(a,b){return cnt[b]-cnt[a]||(a<b?-1:1)}).slice(0,TOPN),cell={};
  rep.win_matrix.forEach(function(m){cell[m.a+'\u0001'+m.b]=[m.a_wins,m.n];cell[m.b+'\u0001'+m.a]=[m.n-m.a_wins,m.n]});
  var h='<div class="tw" style="border:0"><table class="hm"><tr><th></th>'+top.map(function(l,i){return '<th title="'+esc(l)+'" style="font-size:11px;writing-mode:vertical-rl;transform:rotate(180deg);white-space:nowrap;height:150px;min-width:0;padding:6px 2px">'+esc(l.length>34?l.slice(0,33)+'…':l)+'</th>'}).join('')+'</tr>';
  top.forEach(function(a){h+='<tr><th class="rl">'+nameLink(ids,a)+'</th>';
    top.forEach(function(b){if(a===b){h+='<td class="self">—</td>';return}
      var c=cell[a+'\u0001'+b];if(!c){h+='<td style="color:var(--na)" title="never scored in the same setup">·</td>';return}
      var p=c[0]/c[1];h+='<td style="background:'+D().heat(p)+'" title="'+esc(a+' beats '+b+' in '+c[0]+' of '+c[1]+' benchmark comparisons (ties count half)')+'">'+(Math.round(c[0]*2)/2)+'<small class="mut">/'+c[1]+'</small></td>'});
    h+='</tr>'});
  return h+'</table></div><p class="tabnote">Row beats column: wins out of benchmark comparisons made inside one setup (ties count half). Blue = row ahead, amber = row behind, dot = never in the same setup. The '+top.length+' most compared'+(all?'':' registry-linked')+' datasets.</p>';
}

function benchHtml(rep,ids){
  var B=rep.benchmarks.slice().sort(function(a,b){return b.groups-a.groups||(a.benchmark<b.benchmark?-1:1)}),multi=B.filter(function(b){return b.sources>1}),single=B.filter(function(b){return b.sources<=1});
  var row=function(b){
    return '<tr><td>'+esc(b.benchmark)+'</td><td>'+esc(b.category||'?')+'</td><td class="num">'+b.groups+'</td><td class="num">'+b.sources+(b.sources===1?' <span class="agg" title="only one paper reports it">1 source</span>':'')+'</td><td>'+nameLink(ids,b.best)+' <small class="mono">'+(b.best_median_delta>=0?'+':'')+b.best_median_delta.toFixed(2)+'</small></td><td>'+(b.second?nameLink(ids,b.second)+' <small class="mono">'+(b.second_median_delta>=0?'+':'')+b.second_median_delta.toFixed(2)+'</small>':'')+'</td></tr>'};
  var H=['Benchmark','Category','Setups','Papers','Best (median Δ)','Second'];
  return Z.tbl(H,multi.map(row),'No benchmark is reported by two papers.')+'<details style="margin-top:8px"><summary class="tabnote">'+single.length+' benchmarks backed by a single paper (weak evidence)</summary>'+Z.tbl(H,single.map(row))+'</details>'+'<p class="tabnote">Δ is the score points above the mean of the datasets in the same setup, median over setups. Datasets seen in only one setup are skipped where another has two or more.</p>';
}

function gapsHtml(rep){
  var g=rep.gaps,lst=function(a,n){return a.slice(0,n).map(esc).join('; ')+(a.length>n?' …':'')};
  return '<ul class="caveats" style="list-style:none;padding:0;margin:0">'+
    '<li><div class="warn">'+g.datasets_lt3.length+' of '+rep.ranking.length+' datasets have fewer than 3 head-to-head comparisons ('+lst(g.datasets_lt3,8)+'): their rank is weak.</div></li>'+
    '<li><div class="warn">'+g.datasets_single_paper.length+' datasets appear in a single paper only; a different harness could reorder them.</div></li>'+
    '<li><div class="warn">'+g.single_source_benchmarks.length+' benchmarks are backed by one paper ('+lst(g.single_source_benchmarks,10)+').</div></li>'+
    '<li><div class="warn info">Known data issues (plan 4.4): many ablation rows are not linked to a registry dataset (shown as "unlinked"); Dolma v1 / 1.6++ / 1.7 share one label; DataDecide contributes hundreds of rows for 24 near-identical variants and dominates counts; post-training mixtures are excluded, lower-is-better rows are skipped.</div></li>'+
    '<li><div class="warn info">The lab targets Dolma 3 and SmolLM-Corpus have no ablation of their own here, so they do not appear in the ranking at all.</div></li></ul>';
}


/* ---------- gaps: which datasets were never compared, and what to run first (zoo report data --gaps via /api/report/data-gaps) ---------- */
function famName(F,k){var f=F[k];if(!f)return esc(k);var n=esc(f.name);return f.ids&&f.ids.length?'<a href="'+Z.link('dataset',f.ids[0])+'">'+n+'</a>':n+' <span class="agg" title="no registry dataset linked">not in registry</span>'}
function gapsSection(G){
  var F={};G.families.forEach(function(f){F[f.key]=f});
  var top=G.missing.slice(0,5),z=G.zero_ablation;
  var cards=top.map(function(m,i){var r=m.run_in;
    return '<li style="margin:8px 0"><b>'+famName(F,m.a)+' vs '+famName(F,m.b)+'</b> <span class="mut">· priority '+m.score+(m.no_ablation_side?' · '+(F[m.a].zero?esc(F[m.a].name):'')+(F[m.a].zero&&F[m.b].zero?' and ':'')+(F[m.b].zero?esc(F[m.b].name):'')+' has no ablation at all':'')+'</span>'+
      (r?'<div class="mut" style="font-size:13px">Cheapest way: train '+r.needs.map(function(k){return esc(F[k]?F[k].name:k)}).join(' and ')+' in <a href="'+Z.link('ablation',r.key)+'">'+esc(r.paper)+' · '+esc(r.setup.replace(/ \(.*$/,''))+'</a> ('+(r.params?Z.fmt.params(r.params)+' params':'?')+', '+(r.tokens?Z.fmt.params(r.tokens)+' tokens':'?')+', '+esc(r.harness)+'), where '+(r.important_present.length?r.important_present.map(function(k){return esc(F[k]?F[k].name:k)}).join(', '):'no other lab-relevant dataset')+' already have scores, so the new rows join an existing table.</div>':'')+'</li>'}).join('');
  var rows=G.matrix.rows,cols=G.matrix.cols.slice(0,16),ci=cols.map(function(k){return G.matrix.cols.indexOf(k)});
  var h='<div class="tw" style="border:0"><table class="hm"><tr><th></th>'+cols.map(function(k){return '<th title="'+esc(F[k].name)+'" style="font-size:11px;writing-mode:vertical-rl;transform:rotate(180deg);white-space:nowrap;height:130px;min-width:0;padding:6px 2px">'+esc(F[k].name)+(F[k].weight>=6?'':'')+'</th>'}).join('')+'</tr>';
  rows.forEach(function(a,ri){h+='<tr><th class="rl">'+famName(F,a)+'</th>';
    cols.forEach(function(b,j){var c=G.matrix.cells[ri][ci[j]];
      if(!c){h+='<td class="self">—</td>';return}
      if(!c.setups)h+='<td style="background:color-mix(in srgb,var(--c3) 45%,var(--panel));font-weight:700" title="'+esc(F[a].name+' and '+F[b].name+' never share a setup: no published table trains both')+'">0</td>';
      else h+='<td style="background:color-mix(in srgb,var(--c1) '+Math.min(60,10+c.setups*8)+'%,var(--panel))" title="'+esc(c.setups+' shared setups from '+c.papers+' paper'+(c.papers>1?'s':''))+'">'+c.setups+(c.papers<2?'<small class="mut" title="one paper only"> *</small>':'')+'</td>'});
    h+='</tr>'});
  h+='</table></div><p class="tabnote">Cell = number of setups (same paper, table, harness, size, tokens) where both datasets are scored on a shared benchmark. Amber 0 = never compared. * = all from a single paper. Variants are lumped into one family (e.g. every DCLM-Baseline filter variant is DCLM); mixtures of datasets stay apart.</p>';
  var more=G.missing.slice(5,30).map(function(m){return '<tr><td>'+famName(F,m.a)+'</td><td>'+famName(F,m.b)+'</td><td class="num">'+m.score+'</td><td class="num">'+m.setups_a+' / '+m.setups_b+'</td><td>'+(m.run_in?'<a href="'+Z.link('ablation',m.run_in.key)+'">'+esc(m.run_in.paper)+' · '+esc(m.run_in.setup.replace(/ \(.*$/,''))+'</a>':'')+'</td></tr>'});
  var zi=z.important.map(function(k){return famName(F,k)});
  var thin=G.thin.slice(0,6).map(function(m){return famName(F,m.a)+' vs '+famName(F,m.b)+' <span class="mut">('+m.shared_setups+' setup'+(m.shared_setups>1?'s':'')+', one paper)</span>'});
  var sec=function(t,sub,body){return '<section class="panel detail" id="gaps"><h2 class="sec">'+t+'</h2>'+(sub?'<p class="sec-sub">'+sub+'</p>':'')+'<div class="body">'+body+'</div></section>'};
  return sec('Never compared: what experiment to run first','Pairs of lab-relevant datasets that no published ablation trains side by side, ranked by relevance to the lab goal (beat Dolma 3 and SmolLM3 data at equal proxy budget). Priority = weight x weight; the lab targets weigh 10, DCLM, FineWeb-Edu and Nemotron-CC 9, FineWeb2 8, FineWeb 7, Dolma 1.x 6.',
    '<h3 class="h3">Run these first</h3><ol style="padding-left:20px;margin:0">'+cards+'</ol>'+
    '<h3 class="h3">No ablation at all</h3><div class="warn bad">'+(zi.length?zi.join(', ')+' ha'+(zi.length>1?'ve':'s')+' no published data ablation, so '+(zi.length>1?'they cannot':'it cannot')+' be ranked against anything. ':'')+z.registry_pretrain_without_ablation+' of '+z.registry_pretrain_total+' pretraining datasets in the registry appear in no ablation setup'+(z.registry_important_without_ablation.length?', including '+z.registry_important_without_ablation.slice(0,10).map(function(r){return '<a href="'+Z.link('dataset',r.id)+'">'+esc(r.name)+'</a>'}).join(', ')+(z.registry_important_without_ablation.length>10?' …':''):'')+'.</div>'+
    '<h3 class="h3">Matrix: shared setups</h3>'+h+
    (thin.length?'<h3 class="h3">Compared only once</h3><div class="warn">'+thin.join('; ')+'. One paper is thin evidence; a second harness could reorder them.</div>':'')+
    '<h3 class="h3">More missing comparisons <small>'+G.missing.length+' pairs in total</small></h3>'+Z.tbl(['Dataset','vs','Priority','Setups each','Cheapest setup to add them'],more));
}

function render(el,arg,P){
  var all=P&&P.unlinked==='1';
  Z.dviz.css();
  el.innerHTML='<div class="dc"><section class="panel detail"><div class="empty">Loading…</div></section></div>';
  return Promise.all([Z.data.datasets(),Z.dviz.report(),fetch('api/report/data-gaps').then(function(x){return x.ok?x.json():null}).catch(function(){return null})]).then(function(r){
    var DS=r[0],rep=r[1],GP=r[2],ids=Z.dviz.labelIds(DS);
    var tog='<label class="mut" style="display:block;margin-bottom:8px"><input type="checkbox" id="dt-un"'+(all?' checked':'')+'> also show '+(rep.ranking.length-rep.ranking.filter(function(r){return ids[r.dataset]!=null}).length)+' ablation labels not linked to a registry dataset (mostly DataDecide / DCLM quality-filter variants)</label>';
    var sec=function(t,sub,body){return '<section class="panel detail"><h2 class="sec">'+t+'</h2>'+(sub?'<p class="sec-sub">'+sub+'</p>':'')+'<div class="body">'+body+'</div></section>'};
    el.innerHTML='<div class="dc">'+sec('Datasets: which pretraining data wins','From '+rep.ranking.length+' labelled datasets in published data ablations (a model trained on each, same paper, model size, token budget and harness). Scores of different setups are never compared. Use <span class="pickbtn" style="display:inline-block">+ compare</span> and the tray to open a head-to-head, or <a href="'+Z.link('dcompare')+'">search datasets to compare</a>.',tog+rankingHtml(rep,ids,all))+
      sec('Win-rate matrix','How often the row dataset beats the column dataset on the same benchmark in the same setup.',heatHtml(rep,ids,all))+
      sec('Best dataset per benchmark','',benchHtml(rep,ids))+
      (GP?gapsSection(GP):'')+sec('Gaps and caveats','What limits the ranking.',gapsHtml(rep))+'</div>';
    Z.dtray();var cb=el.querySelector('#dt-un');if(cb)cb.onchange=function(){Z.go('data','',{unlinked:cb.checked?'1':null})};
  }).catch(function(e){el.innerHTML='<div class="dc"><section class="panel detail"><div class="empty">Could not load the dataset report: '+esc(e.message)+'</div></section></div>'});
}
Z.view('data',{title:'Dataset ablation ranking',nav:false,group:'datasets',render:render});
})();
