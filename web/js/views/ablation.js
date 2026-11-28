/* ablation.js: published data-ablation setups. #/ablations (index of every setup) and #/ablation/<key> (one setup: facts, results table, chart).
   Data: /api/report/data-setups (zoo report data --setups --json). A setup = same paper, table, harness, model size, token budget:
   scores are only ever read inside one setup. Also exposes Z.abl.* for the dataset page. Needs dcompare.js (Z.dviz.css, Z.dviz.short). */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc,num=Z.fmt.params;
var CACHE=null;
function setups(){return CACHE||(CACHE=fetch('api/report/data-setups').then(function(r){return r.json().then(function(j){if(!r.ok)throw new Error(j&&j.error||('HTTP '+r.status));return j.setups})}))}
Z.abl={setups:setups,link:function(k){return Z.link('ablation',k)}};
var NIR='<span class="agg" title="this ablation label is not linked to a dataset in the registry yet">not in registry</span>';
function dsName(DS,d){return d.id!=null&&DS[d.id]?'<a href="'+Z.link('dataset',d.id)+'">'+esc(d.label)+'</a>':esc(d.label)+' '+NIR}
function f1(v){return v==null?'—':Math.abs(v)<=1.5?(+v).toFixed(3):(+v).toFixed(1)}
function size(s){return (s.params?num(s.params)+' params':'? params')+' · '+(s.tokens?num(s.tokens)+' tokens':'? tokens')}
function title(s){return s.paper_short+' · '+(s.setup||'').replace(/ \(.*$/,'')}
function winner(s){var h=s.headline!=null?s.headline:null,d=s.datasets[0];return d?d.label:''}
function css(){Z.dviz.css();if(document.getElementById('ab-css'))return;var st=document.createElement('style');st.id='ab-css';
  st.textContent=['.ab .rt td,.ab .rt th{white-space:nowrap}.ab .rt td.best{font-weight:700;background:color-mix(in srgb,var(--c1) 18%,var(--panel))}.ab .rt td.num,.ab .rt th.r{text-align:right;font-family:var(--font-mono);font-size:12px}',
  '.ab .rt td small{color:var(--mute);font-weight:400;margin-left:3px}.ab .rt th.first,.ab .rt td.first{position:sticky;left:0;background:var(--panel);z-index:1;white-space:normal;min-width:190px;max-width:260px}',
  '.ab .facts{display:grid;grid-template-columns:repeat(auto-fill,minmax(210px,1fr));gap:8px 18px;margin:8px 0}.ab .facts small{display:block;color:var(--mute);font-size:11px;text-transform:uppercase;letter-spacing:.04em}',
  '.ab .chips{display:flex;flex-wrap:wrap;gap:6px}.ab .chips span{border:1px solid var(--line);border-radius:99px;padding:1px 9px;font-size:12px;background:var(--bg)}',
  '.ab .brow{display:grid;grid-template-columns:minmax(150px,230px) 1fr;gap:8px;align-items:center;font-size:12px;border-bottom:1px solid var(--line);padding:3px 0}.ab svg{display:block;width:100%;max-width:760px;height:auto}.ab .brow svg{max-width:560px}',
  '.ab th.sortable{cursor:pointer}.ab th.sortable:hover{color:var(--ink)}.ab .abf{display:flex;gap:10px;flex-wrap:wrap;margin:6px 0 10px;align-items:center}'].join('\n');document.head.appendChild(st)}

/* ---------- index ---------- */
var IS={sort:'tokens',dir:1,q:''};
var COLS=[['paper','Paper · table',function(s){return title(s).toLowerCase()}],['params','Model size',function(s){return s.params||0}],['tokens','Tokens',function(s){return s.tokens||0}],['nd','Datasets',function(s){return s.n_datasets}],['nb','Benchmarks',function(s){return s.n_benchmarks}],['win','Top dataset',function(s){return winner(s).toLowerCase()}]];
function indexHtml(S,DS){
  var q=IS.q.trim().toLowerCase(),L=S.filter(function(s){return !q||s.datasets.some(function(d){return d.label.toLowerCase().indexOf(q)>=0})||s.paper.toLowerCase().indexOf(q)>=0});
  var c=COLS.filter(function(c){return c[0]===IS.sort})[0]||COLS[2];L=L.slice().sort(function(a,b){var x=c[2](a),y=c[2](b);return (x<y?-1:x>y?1:0)*IS.dir||(a.key<b.key?-1:1)});
  var th=COLS.map(function(c){var on=c[0]===IS.sort;return '<th class="sortable'+(c[0]==='params'||c[0]==='tokens'||c[0]==='nd'||c[0]==='nb'?' r':'')+'" data-sort="'+c[0]+'" aria-sort="'+(on?(IS.dir>0?'ascending':'descending'):'none')+'">'+c[1]+(on?(IS.dir>0?' ▲':' ▼'):'')+'</th>'}).join('')+'<th>Harness</th>';
  var rows=L.map(function(s){return '<tr><td><a href="'+Z.abl.link(s.key)+'"><b>'+esc(s.paper_short)+'</b></a> <span class="mut">· '+esc(s.setup)+'</span>'+(s.datadecide?' <span class="agg" title="DataDecide trains 24 near-identical variants">sweep</span>':'')+'</td><td class="num">'+(s.params?num(s.params):'?')+'</td><td class="num">'+(s.tokens?num(s.tokens):'?')+'</td><td class="num">'+s.n_datasets+'</td><td class="num">'+s.n_benchmarks+'</td><td>'+(s.datasets[0]?esc(s.datasets[0].label):'')+'</td><td class="mut">'+esc(s.harness)+'</td></tr>'});
  return '<div class="abf"><label class="mut">Filter by dataset or paper <input id="ab-q" type="search" value="'+esc(IS.q)+'" placeholder="e.g. DCLM, Dolma, FineWeb-Edu" style="width:260px"></label><span class="mut">'+L.length+' of '+S.length+' setups</span></div>'+
    (L.length?'<div class="tw ab"><table><thead><tr>'+th+'</tr></thead><tbody>'+rows.join('')+'</tbody></table></div>':'<div class="empty">No setup has a dataset or paper matching "'+esc(IS.q)+'".</div>')+
    '<p class="tabnote">One row per published ablation setup: the same paper, table, harness, model size and token budget, so all datasets in it were trained and scored alike. Top dataset = best on the setup headline (CORE or macro average) or by mean rank. '+S.reduce(function(a,s){return a+s.n_datasets},0)+' dataset entries in total.</p>';
}
function renderIndex(el){
  css();el.innerHTML='<div class="dc ab"><section class="panel detail"><div class="empty">Loading…</div></section></div>';
  return Promise.all([setups(),Z.data.datasets()]).then(function(r){var S=r[0],DS=r[1];
    function draw(){el.innerHTML='<div class="dc ab"><section class="panel detail"><h2 class="sec">Ablations: every published data-ablation setup</h2><p class="sec-sub">Open one to see its full results table. Missing pairs and the next experiment to run: <a href="'+Z.link('data')+'#gaps">Never compared</a>.</p><div id="ab-body">'+indexHtml(S,DS)+'</div></section></div>';wire()}
    function wire(){var b=el.querySelector('#ab-body');
      b.querySelectorAll('th[data-sort]').forEach(function(t){t.onclick=function(){var k=t.dataset.sort;if(IS.sort===k)IS.dir=-IS.dir;else{IS.sort=k;IS.dir=1}b.innerHTML=indexHtml(S,DS);wire()}});
      var q=b.querySelector('#ab-q');q.oninput=function(){IS.q=q.value;var p=q.selectionStart;b.innerHTML=indexHtml(S,DS);wire();var n=b.querySelector('#ab-q');n.focus();n.setSelectionRange(p,p)}}
    draw()}).catch(function(e){el.innerHTML='<div class="dc"><section class="panel detail"><div class="empty">Could not load ablations: '+esc(e.message)+'</div></section></div>'});
}

/* ---------- one setup ---------- */
function tableHtml(s,DS){
  var B=s.benches,order=B.map(function(b,i){return i}).sort(function(x,y){return (B[x].aggregate?0:1)-(B[y].aggregate?0:1)||x-y});
  var th='<th class="first">Dataset (ablation label)</th><th class="r" title="mean of rank-1/(n-1) over the single benchmarks: 0 is best everywhere, 1 is last everywhere">Mean rank <small>single benchmarks, 0 = best</small></th><th class="r" title="single benchmarks (not averages like CORE) where it is best">Wins <small>single benchmarks</small></th>'+order.map(function(i){var b=B[i];return '<th class="r" title="'+esc(b.metric)+(b.lower_better?' (lower is better)':'')+'">'+esc(b.bench)+(b.n_shot!=null?' <small>'+b.n_shot+'-shot</small>':'')+(b.aggregate?'<span class="agg">avg</span>':'')+(b.lower_better?'<span class="agg">lower=better</span>':'')+'</th>'}).join('');
  var rows=s.datasets.map(function(d){
    return '<tr><td class="first">'+dsName(DS,d)+(d.lumped?' <span class="agg" title="several rows for one benchmark were averaged">mean of rows</span>':'')+(d.variants.length?'<div class="mut" style="font-size:11px">'+esc(d.variants.join('; ').slice(0,90))+'</div>':'')+'</td><td class="num">'+(d.mean_rank01!=null?d.mean_rank01.toFixed(2):'—')+'</td><td class="num">'+d.wins+'</td>'+
      order.map(function(i){var v=d.values[i],rk=d.ranks[i],b=B[i];if(v==null)return '<td class="num" style="color:var(--na)">—</td>';var best=rk===1&&b.n>1;
        return '<td class="num'+(best?' best':'')+'" title="'+esc(d.label+': '+v+' · rank '+rk+' of '+b.n)+'">'+f1(v)+'<small>#'+rk+'</small></td>'}).join('')+'</tr>'});
  return '<div class="tw ab"><table class="rt"><thead><tr>'+th+'</tr></thead><tbody>'+rows.join('')+'</tbody></table></div><p class="tabnote">Best score per benchmark is shaded and bold; <b>#n</b> is the rank among the '+s.n_datasets+' datasets (ties share a rank). Scores are in the metric of the source table; they are comparable only inside this table. Rows are ordered by the setup headline'+(s.headline!=null?' ('+esc(B[s.headline].bench)+')':' (mean rank)')+'.</p>';
}
/* ranked horizontal bars on the headline (aggregate) benchmark, else on mean rank score (1 - mean_rank01) */
function rankChart(s,DS){
  var h=s.headline,rows=s.datasets.map(function(d){return {d:d,v:h!=null?d.values[h]:(d.mean_rank01!=null?1-d.mean_rank01:null)}}).filter(function(r){return r.v!=null}).sort(function(a,b){return b.v-a.v});
  if(!rows.length)return '<div class="empty">Nothing to rank.</div>';
  var lab=h!=null?s.benches[h].bench+' ('+s.benches[h].metric+')':'1 − mean rank (1 = best on every benchmark)',mn=h!=null?Math.min(0,Math.min.apply(null,rows.map(function(r){return r.v}))):0,mx=Math.max.apply(null,rows.map(function(r){return r.v})),W=640,LW=190,RH=22,H=rows.length*RH+26,X=function(v){return LW+(v-mn)/((mx-mn)||1)*(W-LW-60)};
  var g='<svg viewBox="0 0 '+W+' '+H+'" role="img" aria-label="Datasets ranked by '+esc(lab)+'"><line x1="'+X(mn)+'" y1="4" x2="'+X(mn)+'" y2="'+(H-22)+'" stroke="var(--line)"/>';
  rows.forEach(function(r,i){var y=6+i*RH,w=Math.max(2,X(r.v)-X(mn)),t=r.d.label.length>30?r.d.label.slice(0,29)+'…':r.d.label;
    g+='<text x="'+(LW-8)+'" y="'+(y+12)+'" text-anchor="end" font-size="11" fill="var(--ink)">'+esc(t)+'</text><path d="M'+X(mn)+','+y+'h'+(w-4)+'a4,4 0 0 1 4,4v6a4,4 0 0 1 -4,4h-'+(w-4)+'z" fill="var(--c1)" opacity="'+(i===0?1:.75)+'"><title>'+esc(r.d.label+': '+(+r.v).toFixed(3))+'</title></path><text x="'+(X(r.v)+6)+'" y="'+(y+12)+'" font-size="11" fill="var(--mute)">'+(+r.v).toFixed(h!=null?1:2)+'</text>'});
  g+='<text x="'+LW+'" y="'+(H-6)+'" font-size="11" fill="var(--mute)">'+esc(lab)+'</text></svg>';
  var tab='<details><summary class="tabnote">table view</summary>'+Z.tbl(['Dataset','Value'],rows.map(function(r){return '<tr><td>'+esc(r.d.label)+'</td><td class="num">'+(+r.v).toFixed(3)+'</td></tr>'}))+'</details>';
  return g+tab;
}
/* dot strip per single benchmark: one dot per dataset, the best in the accent colour */
function dotPlots(s){
  var out='';s.benches.forEach(function(b,bi){if(b.aggregate&&bi===s.headline)return;var pts=s.datasets.map(function(d){return {l:d.label,v:d.values[bi],r:d.ranks[bi]}}).filter(function(p){return p.v!=null});if(pts.length<2)return;
    var mn=Math.min.apply(null,pts.map(function(p){return p.v})),mx=Math.max.apply(null,pts.map(function(p){return p.v})),W=520,X=function(v){return 10+(v-mn)/((mx-mn)||1)*(W-20)};
    var g='<svg viewBox="0 0 '+W+' 26" role="img" aria-label="'+esc(b.bench)+' scores by dataset"><line x1="10" y1="13" x2="'+(W-10)+'" y2="13" stroke="var(--line)"/>';
    pts.sort(function(a,b2){return (a.r===1?1:0)-(b2.r===1?1:0)}).forEach(function(p){var best=p.r===1;g+='<circle cx="'+X(p.v).toFixed(1)+'" cy="13" r="'+(best?6:4.5)+'" fill="'+(best?'var(--c2)':'var(--c1)')+'" opacity="'+(best?1:.6)+'" stroke="var(--panel)" stroke-width="2"><title>'+esc(p.l+': '+p.v+' (rank '+p.r+' of '+pts.length+')')+'</title></circle>'});
    out+='<div class="brow"><span>'+esc(b.bench)+(b.n_shot!=null?' <small class="mut">'+b.n_shot+'-shot</small>':'')+(b.aggregate?'<span class="agg">avg</span>':'')+'<br><span class="mut">'+f1(mn)+' – '+f1(mx)+(b.best.length?' · best '+esc(b.best.slice(0,2).join(', ')):'')+'</span></span>'+g+'</svg></div>'});
  return out+'<p class="tabnote">Each dot is one dataset on one benchmark, plotted on that benchmark\'s own scale (min to max inside this setup). The larger green dot is the best.</p>';
}
function renderOne(el,key){
  css();el.innerHTML='<div class="dc ab"><section class="panel detail"><div class="empty">Loading…</div></section></div>';
  return Promise.all([setups(),Z.data.datasets()]).then(function(r){
    var S=r[0],DS=r[1],s=S.filter(function(x){return x.key===key})[0];
    if(!s){el.innerHTML='<div class="dc ab"><section class="panel detail"><div class="empty">No ablation setup "'+esc(key)+'". <a href="'+Z.link('ablations')+'">All ablations</a></div></section></div>';return}
    var sec=function(t,sub,body,id){return '<section class="panel detail"'+(id?' id="'+id+'"':'')+'><h2 class="sec">'+t+'</h2>'+(sub?'<p class="sec-sub">'+sub+'</p>':'')+'<div class="body">'+body+'</div></section>'};
    var ids=s.datasets.slice(0,6).map(function(d){return d.id!=null&&DS[d.id]?String(d.id):'l:'+d.label}).filter(function(k,i,a){return a.indexOf(k)===i});
    var nlinked=s.datasets.filter(function(d){return d.id!=null&&DS[d.id]}).length;
    var f=[['Paper',(s.url?'<a href="'+esc(s.url)+'" target="_blank" rel="noopener">'+esc(s.paper_short)+' ↗</a>':esc(s.paper_short))],['Table',esc(s.setup)||'—'],['Model size',s.params?num(s.params)+' params':'?'],['Architecture',esc(s.arch)||'—'],['Training tokens',s.tokens?num(s.tokens):'?'],['Harness',esc(s.harness)||'—'],['n-shot',(function(){var u={};s.benches.forEach(function(b){u[b.n_shot==null?'default':b.n_shot+'-shot']=1});return esc(Object.keys(u).join(', '))})()],['Results',s.n_rows+' rows · '+s.n_datasets+' datasets × '+s.n_benchmarks+' benchmarks']];
    el.innerHTML='<div class="dc ab"><section class="panel detail"><p class="mut" style="margin:0"><a href="'+Z.link('ablations')+'">← All ablations</a></p><h2 class="sec" style="font-size:20px">'+esc(title(s))+' <small class="mut">'+esc(size(s))+'</small></h2><p class="sec-sub">Published ablation: the same model trained on each dataset below, same recipe and token budget, scored by one harness.'+(s.datadecide?' DataDecide trains 24 near-identical variants, so differences between neighbours are small.':'')+'</p>'+
      '<div class="facts">'+f.map(function(x){return '<div><small>'+x[0]+'</small>'+x[1]+'</div>'}).join('')+'</div>'+
      '<h3 class="h3">What varied <small>'+s.n_datasets+' datasets'+(nlinked<s.n_datasets?' · '+(s.n_datasets-nlinked)+' not in the registry':'')+'</small></h3><div class="chips">'+s.datasets.map(function(d){return '<span>'+dsName(DS,d)+'</span>'}).join('')+'</div>'+
      '<p style="margin-top:10px"><a href="'+Z.link('dcompare',ids.join(','))+'"><b>Compare '+(ids.length<s.n_datasets?'the top '+ids.length:'these '+ids.length)+' in Compare datasets</b></a> <span class="mut">(head-to-head over every setup they share)</span>'+(s.url?' · <a href="'+esc(s.url)+'" target="_blank" rel="noopener">open the paper ↗</a>':'')+'</p></section>'+
      sec('Results','Rows are datasets, columns are benchmarks; best per column shaded.',tableHtml(s,DS))+
      sec('Ranking','Datasets ordered by '+(s.headline!=null?esc(s.benches[s.headline].bench):'mean rank over the single benchmarks')+'.',rankChart(s,DS))+
      sec('Benchmark by benchmark','',dotPlots(s))+'</div>';
  }).catch(function(e){el.innerHTML='<div class="dc"><section class="panel detail"><div class="empty">Could not load the ablation: '+esc(e.message)+'</div></section></div>'});
}

/* dataset page: list of ablation setups this dataset appears in (fills <div class="ablx" data-id=..>) */
Z.abl.fill=function(root){
  var n=root&&root.querySelector&&root.querySelector('.ablx');if(!n)return;var id=+n.dataset.id;
  setups().then(function(S){var L=S.filter(function(s){return s.datasets.some(function(d){return d.id===id})});
    n.innerHTML=L.length?'<ul>'+L.map(function(s){var d=s.datasets.filter(function(x){return x.id===id})[0];return '<li><a href="'+Z.abl.link(s.key)+'">'+esc(s.paper_short)+' · '+esc(s.setup)+'</a> <span class="mut">'+esc(size(s))+' · '+s.n_datasets+' datasets'+(d.mean_rank01!=null?' · mean rank '+d.mean_rank01.toFixed(2):'')+(d.wins?' · best on '+d.wins:'')+'</span></li>'}).join('')+'</ul>':'<div class="empty">Not in any published ablation setup.</div>'}).catch(function(){n.textContent=''});
};
Z.view('ablations',{title:'Ablations',nav:false,group:'datasets',render:renderIndex});
Z.view('ablation',{title:'Ablation setup',nav:false,group:'datasets',render:function(el,arg){return renderOne(el,arg)}});
})();
