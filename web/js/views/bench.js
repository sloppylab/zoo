/* bench.js: benchmark index + correlation, and one benchmark page. Routes: #/benches?cat=&min=&q=&sort=&dir=  and  #/bench/<name>?size=. */
(function(){
var Z=window.Z,esc=Z.esc,f1=Z.f1;
var B=null,CORR={};
var MINCORR=8;
function enc(s){return encodeURIComponent(s)}
function benchLink(n){return Z.link('bench',n)}
function isMain(e){return !e.subset||e.subset==='overall'||e.subset==='normalized'}
function mode(a){var c={},b=null;a.forEach(function(x){if(x==null||x==='')return;c[x]=(c[x]||0)+1;if(b==null||c[x]>c[b])b=x});return b}
function median(a){if(!a.length)return null;var s=a.slice().sort(function(x,y){return x-y}),k=s.length>>1;return s.length%2?s[k]:(s[k-1]+s[k])/2}
function sd(a){if(a.length<3)return null;var m=a.reduce(function(x,y){return x+y},0)/a.length;return Math.sqrt(a.reduce(function(x,y){return x+(y-m)*(y-m)},0)/(a.length-1))}
function opn(m){var c=m.cls;return c==='fully_open'||c==='open_science'?'open':c==='proprietary'?'closed':c?'weights':'na'}

/* quality cards from /api/report/bench (zoo report bench --json), keyed by benchmark name; empty when the endpoint is unavailable */
var Q=null;
function quality(){return Q||(Q=fetch('api/report/bench').then(function(r){if(!r.ok)throw new Error('HTTP '+r.status);return r.json()}).then(function(a){var m={};a.forEach(function(c){m[c.name]=c});return m}).catch(function(){return {}}))}
var VCLS={useful:'p-open',saturated:'p-partial',noisy:'p-closed',redundant:'p-unknown','too few models':'p-unknown'};
var VICON={useful:'\u2713 ',saturated:'\u25A0 ',noisy:'\u007E ',redundant:'\u2261 ','too few models':'? '};
function vlabel(q){if(q.verdict==='redundant'){var c=(q.correlated||[])[0];return 'redundant'+(c?' with '+c.name:'')}return q.verdict}
/* one plain sentence for researchers; thresholds are the ones in src/report/bench.rs */
function vwhy(q){
  var t=function(v){return v==null?'?':(+v).toFixed(1)};
  if(q.verdict==='too few models')return 'Only '+q.n_models+' models have a score, too few to judge.';
  if(q.verdict==='saturated')return 'The five best models average '+t(q.top5_mean)+' out of 100'+(q.top10_std!=null&&q.top5_mean<92?' and the top ten differ by only '+t(q.top10_std)+' pts (std)':'')+', so there is little room left to tell strong models apart.';
  if(q.verdict==='noisy'){if(q.snr!=null&&q.snr<1.5)return 'Recent models differ by '+t(q.recent_iqr)+' pts (IQR), barely more than the '+t(q.noise)+' pts different sources disagree on the same model, so rankings are partly measurement noise.';return 'Different sources disagree by '+t(q.noise)+' pts (median) on the same model, so a single published number is hard to trust.'}
  if(q.verdict==='redundant'){var c=(q.correlated||[])[0];return c?'Scores rank models almost exactly like '+c.name+' (rank correlation '+c.rho.toFixed(2)+' over '+c.n+' shared models), so it adds little new information.':q.reason}
  return 'Scores are spread out (recent models differ by '+t(q.recent_iqr)+' pts IQR), the best models average '+t(q.top5_mean)+' so there is headroom'+(q.snr!=null?', and the spread is '+t(q.snr)+'x the source noise':'')+'.';
}
var USEFORM='Usefulness 0-100 (a sort key, not a grade): geometric mean of four factors, each capped to 0..1 - coverage (log of models scored: 8 models = 0, 80 = 1), headroom ((100 - top-5 mean) / 50), signal-to-noise (recent-model IQR / source disagreement / 5; 0.5 if unknown) and recent spread (IQR of models released in the last 12 months / 10; 0.3 if unknown) - then times a redundancy penalty that falls to 0.5 as rank correlation with another benchmark goes from 0.8 to 1.';
function vpill(q){return '<span class="pill '+(VCLS[q.verdict]||'p-unknown')+'" title="'+esc(vwhy(q))+'">'+(VICON[q.verdict]||'')+esc(vlabel(q))+'</span>'}

/* one pass over the catalogue: per benchmark, the best comparable-scale score per model (percent scale only: ratings have v=null and are left out) */
function build(CAT){
  if(B&&B.cat===CAT)return B.b;
  var b={};
  CAT.models.forEach(function(m){(m.evals||[]).forEach(function(e){
    if(e.v==null||isNaN(e.v))return;
    var x=b[e.bench]||(b[e.bench]={name:e.bench,evs:[],sub:0,byModel:{}});
    if(!isMain(e)){x.sub++;return}
    x.evs.push({m:m,e:e});
    var c=x.byModel[m.slug];
    if(!c)c=x.byModel[m.slug]={m:m,v:e.v,ev:e,k:0,lo:e.v,hi:e.v};
    c.k++;if(e.v<c.lo)c.lo=e.v;if(e.v>c.hi)c.hi=e.v;
    if(e.v>c.v){c.v=e.v;c.ev=e}
  })});
  Object.keys(b).forEach(function(k){
    var x=b[k],L=Object.keys(x.byModel).map(function(s){return x.byModel[s]});
    x.list=L;x.n=L.length;
    x.cat=mode(x.evs.map(function(r){return r.e.cat}));x.metric=mode(x.evs.map(function(r){return r.e.metric}));
    var ind=x.evs.filter(function(r){return !r.e.mir});
    x.nres=ind.length;x.self=ind.filter(function(r){return r.e.kind==='self_reported'}).length;
    var sc={};ind.forEach(function(r){var s=r.e.src||'?',q=sc[s]||(sc[s]={src:s,n:0,self:0,models:{}});q.n++;if(r.e.kind==='self_reported')q.self++;q.models[r.m.slug]=1});
    x.srcs=Object.keys(sc).map(function(s){return sc[s]}).sort(function(p,q){return q.n-p.n});
    var vs=L.map(function(c){return c.v});
    x.top=vs.length?Math.max.apply(null,vs):null;x.med=median(vs);
    x.small=L.filter(function(c){return c.m.ptot&&c.m.ptot<=1e9}).map(function(c){return c.v});
    x.smallSd=sd(x.small);
  });
  B={cat:CAT,b:b};CORR={};return b;
}
function corr(a,c){
  var k=a.name<c.name?a.name+'\u0001'+c.name:c.name+'\u0001'+a.name;if(k in CORR)return CORR[k];
  var s=a.n<=c.n?a:c,t=s===a?c:a,xs=[],ys=[];
  Object.keys(s.byModel).forEach(function(m){var o=t.byModel[m];if(o){xs.push(s.byModel[m].v);ys.push(o.v)}});
  var n=xs.length,r=null;
  if(n>=MINCORR){var mx=xs.reduce(function(p,q){return p+q},0)/n,my=ys.reduce(function(p,q){return p+q},0)/n,sxy=0,sxx=0,syy=0;
    for(var i=0;i<n;i++){sxy+=(xs[i]-mx)*(ys[i]-my);sxx+=(xs[i]-mx)*(xs[i]-mx);syy+=(ys[i]-my)*(ys[i]-my)}
    if(sxx>0&&syy>0)r=sxy/Math.sqrt(sxx*syy)}
  return CORR[k]={r:r,n:n};
}
/* average-linkage clustering on 1-r (unknown pairs count as 1); returns the leaf order */
function order(items){
  var cl=items.map(function(x,i){return [i]});
  var D=items.map(function(a){return items.map(function(c){if(a===c)return 0;var q=corr(a,c);return q.r==null?1:1-q.r})});
  while(cl.length>1){
    var bi=0,bj=1,bd=Infinity;
    for(var i=0;i<cl.length;i++)for(var j=i+1;j<cl.length;j++){var s=0;cl[i].forEach(function(p){cl[j].forEach(function(q){s+=D[p][q]})});s/=cl[i].length*cl[j].length;if(s<bd){bd=s;bi=i;bj=j}}
    cl[bi]=cl[bi].concat(cl[bj]);cl.splice(bj,1);
  }
  return cl[0].map(function(i){return items[i]});
}
/* greedy minimal suite */
function suite(b){
  var C=Object.keys(b).map(function(k){return b[k]}).filter(function(x){return x.n>=15&&x.cat!=='aggregate'&&x.name!=='Average'});
  if(!C.length)return [];
  C.sort(function(p,q){return q.n-p.n});
  var picked=[{x:C[0],why:'Most models of any benchmark here ('+C[0].n+'), so the best anchor for comparisons.'}];
  while(picked.length<7){
    var best=null;
    C.forEach(function(c){
      if(picked.some(function(p){return p.x===c}))return;
      var mx=0,who=null,ok=true;
      picked.forEach(function(p){var q=corr(c,p.x);if(q.r==null||q.n<15){ok=false;return}if(Math.abs(q.r)>mx){mx=Math.abs(q.r);who=p.x}});
      if(!ok)return;
      if(!best||mx<best.mx-1e-9||(Math.abs(mx-best.mx)<=1e-9&&c.n>best.c.n))best={c:c,mx:mx,who:who};
    });
    if(!best)break;
    picked.push({x:best.c,why:'Least redundant with the picks so far: strongest correlation is r = '+best.mx.toFixed(2)+' with '+best.who.name+' (n = '+corr(best.c,best.who).n+' shared models); '+best.c.n+' models in total.'});
  }
  picked.forEach(function(p,i){var set=picked.slice(0,i+1).map(function(q){return q.x}),c=set[0].list.filter(function(m){return set.every(function(s){return s.byModel[m.m.slug]})}).length;p.all=c});
  return picked;
}

/* ---------------- index ---------------- */
var COLS=[['name','Benchmark','l'],['cat','Category','l'],['n','Models'],['nsrc','Sources'],['top','Top (%)'],['med','Median (%)'],['self','Self-reported (%)'],['sat','Saturated'],['smallSd','Small-model spread (pts)'],['verdict','Verdict','l'],['use','Usefulness']];
var COLTIP={name:'Benchmark name; click a row to open it',cat:'Task category the benchmark is filed under',n:'Models with a percent-scale result (each model counted once)',nsrc:'Distinct sources that report results (model cards, papers, leaderboards)',top:'Best score of any model, percent',med:'Median of every model\'s best score, percent',self:'Share of results (excluding aggregator copies) that vendors reported themselves',sat:'Top score is 90 or higher on a percent scale',verdict:'Quality verdict from the benchmark quality report: useful, saturated, noisy, redundant with another benchmark, or too few models. Hover a pill for the reason.',use:USEFORM,smallSd:'Standard deviation of scores of models with at most 1B parameters (needs 3+ such models). Low = the benchmark does not separate small models.'};
function rowsFor(b,F,QM){
  var q=F.q.toLowerCase();
  return Object.keys(b).map(function(k){var x=b[k];return {x:x,name:x.name,cat:x.cat||'',n:x.n,nsrc:x.srcs.length,top:x.top,med:x.med,self:x.nres?x.self/x.nres:null,sat:x.top!=null&&x.top>=90?1:0,smallSd:x.smallSd,q:QM[k],verdict:QM[k]?QM[k].verdict:null,use:QM[k]?QM[k].score:null}})
   .filter(function(r){return !F.hide||!r.q||(r.q.verdict!=='saturated'&&r.q.verdict!=='noisy')})
   .filter(function(r){return r.n>=F.min&&(!F.cat||(F.cat==='-'?!r.cat:r.cat===F.cat))&&(!q||r.name.toLowerCase().indexOf(q)>=0)});
}
function tableHtml(rows,F){
  var k=F.sort,d=F.dir==='asc'?1:-1;
  rows.sort(function(a,c){var x=a[k],y=c[k];if(x==null&&y==null)return a.name.localeCompare(c.name);if(x==null)return 1;if(y==null)return -1;return (typeof x==='string'?x.localeCompare(y):x-y)*d||a.name.localeCompare(c.name)});
  var h='<div class="tw bt"><table><thead><tr>'+COLS.map(function(c){var on=F.sort===c[0];return '<th'+(c[2]==='l'?'':' style="text-align:right"')+' aria-sort="'+(on?(F.dir==='asc'?'ascending':'descending'):'none')+'"><button type="button" class="thb" data-s="'+c[0]+'" title="'+esc(COLTIP[c[0]]+' (click to sort)')+'">'+c[1]+(on?(F.dir==='asc'?' ▲':' ▼'):'')+'</button></th>'}).join('')+'</tr></thead><tbody>'+
  rows.map(function(r){var x=r.x;return '<tr><td><a href="'+benchLink(r.name)+'">'+esc(r.name)+'</a></td><td>'+(r.cat?'<a href="'+Z.link('benches','',{cat:r.cat})+'" title="Only benchmarks in this category">'+esc(Z.lab(r.cat))+'</a>':Z.na())+'</td><td class="num">'+r.n+'</td><td class="num" title="'+r.nsrc+' distinct sources">'+r.nsrc+'</td><td class="num">'+f1(r.top)+'</td><td class="num">'+f1(r.med)+'</td><td class="num">'+(r.self==null?'—':Math.round(r.self*100)+'%')+'</td><td class="num">'+(r.sat?'<span class="pill p-partial" title="top score '+f1(r.top)+'">saturated</span>':'')+'</td><td class="num" title="'+(r.smallSd==null?'fewer than 3 models of 1B parameters or less have a score':x.small.length+' models of 1B or less')+'">'+(r.smallSd==null?'<span style="color:var(--na)">n/a</span>':r.smallSd.toFixed(1)+' <small style="color:var(--mute)">n='+x.small.length+'</small>')+'</td><td>'+(r.q?vpill(r.q):'<span style="color:var(--na)">n/a</span>')+'</td><td class="num"'+(r.q?' title="'+esc(USEFORM)+'"':'')+'>'+(r.use==null?'<span style="color:var(--na)">n/a</span>':Math.round(r.use))+'</td></tr>'}).join('')+'</tbody></table></div>'+(rows.length?'':'<div class="empty">No benchmark matches these filters. Lower the minimum number of models, pick another category or clear the search.</div>');
  return h;
}
function indexView(el,P){
  var QM={};return quality().then(function(q){QM=q;return Z.data.catalog()}).then(function(CAT){
  var b=build(CAT),all=Object.keys(b).map(function(k){return b[k]});
  var F={cat:P.cat||'',min:P.min!=null&&P.min!==''&&!isNaN(+P.min)?+P.min:10,q:P.q||'',sort:P.sort||'n',dir:P.dir||'desc',hide:P.hide==='1'};
  var cats=Object.keys(all.reduce(function(a,x){a[x.cat||'-']=1;return a},{})).sort();
  var top=all.filter(function(x){return x.n>=MINCORR*2||true}).sort(function(p,q){return q.n-p.n}).slice(0,25);
  var ord=order(top);
  var S=suite(b);
  el.innerHTML='<section class="panel detail"><h2>Benchmarks</h2><p style="color:var(--mute);max-width:90ch">Which evals are worth running? Every benchmark in the catalogue with how many models have a score, how many sources report it, and whether it still separates models. Scores are percent-scale results only (arena ratings are left out). Each model counts once per benchmark, with its best result on the main (or overall) split; protocols differ between results, so see the benchmark page for variants. Small-model spread needs at least 3 scored models of 1B parameters or fewer; the catalogue holds only '+CAT.models.filter(function(m){return m.ptot&&m.ptot<=1e9}).length+' such models, so it is mostly n/a.</p>'+
  '<div class="stats" id="bstats"></div>'+
  '<div style="display:flex;gap:8px;flex-wrap:wrap;margin:8px 0"><input type="search" id="bq" placeholder="Search benchmark" value="'+esc(F.q)+'" aria-label="Search benchmarks" style="flex:1;min-width:180px;width:auto"><select id="bcat" aria-label="Category" style="width:auto"><option value="">All categories</option>'+cats.map(function(c){return '<option value="'+esc(c)+'"'+(F.cat===c?' selected':'')+'>'+esc(c==='-'?'uncategorized':c.replace(/_/g,' '))+'</option>'}).join('')+'</select><label style="display:flex;align-items:center;gap:6px;color:var(--mute)">min models <input type="number" id="bmin" min="1" value="'+F.min+'" style="width:70px;font:inherit;padding:6px;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--ink)"></label><label style="display:flex;align-items:center;gap:6px;color:var(--mute)" title="Hide benchmarks the quality report calls saturated or noisy"><input type="checkbox" id="bhide"'+(F.hide?' checked':'')+'> hide saturated / noisy</label></div>'+
  '<div id="btab"></div>'+Z.sx('Columns: Top and Median are percent scores over each model\'s best result; Self-reported is the share of results the vendor published itself; Saturated = top score ≥ 90, so the benchmark no longer separates strong models. Verdict and Usefulness come from <code>zoo report bench</code>: a benchmark is saturated when the five best models average 92+ (or 85+ with a top-ten spread inside the noise), noisy when recent models differ by less than 1.5x the disagreement between sources, redundant when it ranks models almost exactly like another benchmark (rho 0.95+). Usefulness: hover its header for the formula.')+
  '<h3 class="h3">Which benchmarks measure the same thing? <small>Pearson r between scores, top 25 benchmarks by models; dashed = fewer than '+MINCORR+' models in common</small></h3><div id="bheat"></div><p style="color:var(--mute);font-size:12px;max-width:90ch">Correlation is computed over models that have both scores, mixing protocols and sources, so treat it as a rough guide. Rows are ordered by average-linkage clustering on 1 − r, so similar benchmarks sit together. Click a cell to open that benchmark.</p>'+
  '<h3 class="h3">Minimal eval suite <small>heuristic, not a recommendation of record</small></h3><p style="color:var(--mute);max-width:90ch">Start with the benchmark that has the most models, then keep adding the one least correlated with those already picked (only benchmarks with 15+ models, 15+ of them shared with every earlier pick, excluding aggregates). It favours low redundancy on this catalogue&rsquo;s models, not what matters for your task. The last column shows how many models have every pick so far, which is what limits how many models you could actually rank.</p><div id="bsuite"></div></section>';
  var nsat=all.filter(function(x){return x.n>=10&&x.top>=90}).length,n10=all.filter(function(x){return x.n>=10}).length;
  el.querySelector('#bstats').innerHTML=[[all.length,'benchmarks with percent scores'],[n10,'with 10+ models'],[nsat,'of those saturated (top ≥ 90)'],[all.filter(function(x){return x.n>=10&&x.smallSd!=null}).length,'with a small-model spread']].map(function(x){return '<div class="stat"><b>'+x[0]+'</b><span>'+x[1]+'</span></div>'}).join('');
  function draw(){var tb=el.querySelector('#btab');tb.innerHTML=tableHtml(rowsFor(b,F,QM),F);var n=tb.querySelectorAll('tbody tr').length;
    tb.querySelectorAll('.thb').forEach(function(bt){bt.onclick=function(){var s=bt.dataset.s;if(F.sort===s)F.dir=F.dir==='asc'?'desc':'asc';else{F.sort=s;F.dir=(s==='name'||s==='cat')?'asc':'desc'}save();draw()}});
    tb.insertAdjacentHTML('afterbegin','<div style="color:var(--mute);font-size:12px;margin-bottom:4px">'+n+' benchmark'+(n===1?'':'s')+' shown</div>')}
  function save(){Z.setParams({cat:F.cat,min:F.min===10?'':F.min,q:F.q,sort:F.sort==='n'?'':F.sort,dir:F.dir==='desc'?'':F.dir,hide:F.hide?'1':''})}
  el.querySelector('#bq').oninput=function(e){F.q=e.target.value;save();draw()};
  el.querySelector('#bcat').onchange=function(e){F.cat=e.target.value;save();draw()};
  el.querySelector('#bhide').onchange=function(e){F.hide=e.target.checked;save();draw()};
  el.querySelector('#bmin').oninput=function(e){F.min=Math.max(1,+e.target.value||1);save();draw()};
  draw();
  var byName={};top.forEach(function(x){byName[x.name]=x});
  Z.chart.heatmap(el.querySelector('#bheat'),{rows:ord.map(function(x){return x.name}),cols:ord.map(function(x){return x.name}),legendLabel:'Pearson r',
    value:function(r,c){if(r===c)return 1;return corr(byName[r],byName[c]).r},href:function(r,c){return benchLink(r)}});
  el.querySelector('#bsuite').innerHTML=Z.tbl(['>#','Benchmark','Why','>Models','>Models with all picks so far'],S.map(function(p,i){return '<tr><td class="num">'+(i+1)+'</td><td><a href="'+benchLink(p.x.name)+'">'+esc(p.x.name)+'</a> <small style="color:var(--mute)">'+esc((p.x.cat||'').replace(/_/g,' '))+'</small></td><td>'+esc(p.why)+'</td><td class="num">'+p.x.n+'</td><td class="num">'+p.all+'</td></tr>'}),'Not enough benchmarks with 15+ models.');
  });
}

/* ---------------- quality card ---------------- */
function tile(label,val,sub,tip){return '<div class="bq-tile" title="'+esc(tip)+'"><span class="bq-l">'+label+'</span><b>'+val+'</b><small>'+sub+'</small></div>'}
function cardHtml(q,x){
  var t=function(v,d){return v==null?'—':(+v).toFixed(d==null?1:d)};
  var self=x.nres?Math.round(100*x.self/x.nres)+'%':'—';
  var cm=q.contamination||{},ct;
  if(cm.status==='known')ct=tile('Training-data overlap',cm.overlap+' of '+cm.with_training_data,'models with listed training data trained on a dataset this benchmark is drawn from'+(cm.overlap?' (possible contamination)':''),'Contamination flag from benchmark-to-dataset links and each model\'s listed training data; '+cm.scored+' models are scored, '+cm.with_training_data+' of them list training data. Overlap means the test questions may have been seen in training.');
  else ct=tile('Training-data overlap','unknown',esc(cm.why||'no link data'),'Contamination cannot be checked: '+(cm.why||'no link between this benchmark and a dataset'));
  var cor=(q.correlated||[]).length?q.correlated.map(function(c){return '<a href="'+benchLink(c.name)+'" title="rank correlation '+c.rho.toFixed(2)+' over '+c.n+' shared models">'+esc(c.name)+'</a> <small>'+c.rho.toFixed(2)+'</small>'}).join('<br>'):'none (fewer than 8 shared models)';
  var h='<div class="bq"><div class="bq-hd"><span class="pill bq-v '+(VCLS[q.verdict]||'p-unknown')+'">'+(VICON[q.verdict]||'')+esc(vlabel(q))+'</span><span class="bq-u" title="'+esc(USEFORM)+'">usefulness <b>'+Math.round(q.score)+'</b>/100</span></div><p class="bq-why">'+esc(vwhy(q))+'</p><div class="bq-g">'+
  tile('Best score',t(q.top1),'top-5 mean '+t(q.top5_mean)+', headroom '+t(100-q.top5_mean)+' pts','How close the best models are to the 100% ceiling (saturation). The top-5 mean above about 92 means the benchmark no longer separates strong models.')+
  tile('Source disagreement',q.noise==null?'—':t(q.noise)+' pts','median gap between sources for one model'+(q.noise==null?' (needs 5+ models with 2+ sources)':' ('+q.n_noise+' models)'),'Noise: for models reported by two or more sources, the median difference between the highest and lowest number. Differences between models smaller than this are not trustworthy.')+
  tile('Spread of recent models',t(q.recent_iqr)+(q.recent_iqr==null?'':' pts'),q.n_recent+' models from the last 12 months, interquartile range'+(q.snr!=null?'; '+t(q.snr)+'x the noise':''),'Signal: how far apart the middle half of recently released models are. It should be several times the source disagreement for rankings to mean anything.')+
  tile('Best score, last 12 months',q.top_moved==null?'—':(q.top_moved>=0?'+':'')+t(q.top_moved)+' pts','change of the state of the art vs. models released a year ago','Whether the benchmark still moves: best score now minus the best among models released more than a year ago.')+
  tile('Models · sources',q.n_models+' · '+q.n_sources,'models scored · distinct sources','Coverage: models with a clean, overall percent score and the number of different sources reporting them.')+
  tile('Newest model',q.last_date||'—',q.first_date?'oldest '+q.first_date:'no release dates','Release date of the newest scored model; an old date can mean the benchmark has been abandoned.')+
  tile('Self-reported',self,x.nres?x.self+' of '+x.nres+' results published by the vendor':'no results','Share of results published by the model vendor itself rather than reproduced by a third party; vendor numbers tend to run higher.')+
  ct+tile('Closest benchmarks',cor,'rank correlation with this one','Spearman rank correlation over models scored on both. Above about 0.95 the other benchmark ranks models the same way, so running both adds little.')+
  '</div><div class="bq-ch"><figure><figcaption>Best score over time <small>each dot is a new record, by model release date</small></figcaption><div id="bq-sota"></div></figure><figure><figcaption>Score distribution <small>models per 5-point bin (best score each); line = median, ring = top-5 mean</small></figcaption><div id="bq-strip"></div></figure></div>'+
  '<details class="bq-m"><summary>How the verdict is decided</summary><p>Saturated: top-5 mean of 92 or more, or 85 or more with the top ten spread (std) below the noise. Noisy: recent-model IQR under 1.5x the source disagreement, or sources disagree by 10+ pts. Redundant: rank correlation of 0.95 or more with a benchmark that covers at least as many models. Otherwise useful. Fewer than 8 scored models: too few. Source: <code>zoo report bench</code> (<code>src/report/bench.rs</code>); scores are the best clean value per model, arena ratings and sub-splits excluded.</p><p>'+esc(USEFORM)+'</p></details></div>';
  return h;
}
function svgEl(w,h,aria,body){return '<svg viewBox="0 0 '+w+' '+h+'" width="100%" role="img" aria-label="'+esc(aria)+'" class="bq-svg">'+body+'</svg>'}
function sotaChart(el,recs){
  recs=(recs||[]).filter(function(r){return r.date&&!isNaN(Date.parse(r.date))});
  if(recs.length<2){el.innerHTML='<div class="empty">Needs at least two dated record scores.</div>';return}
  var W=640,H=230,L=40,R=16,T=12,Bm=28,t0=Date.parse(recs[0].date),t1=Math.max(Date.parse(recs[recs.length-1].date),Date.now());
  var lo=recs[0].value,hi=recs[recs.length-1].value,pad=Math.max(2,(hi-lo)*0.1),y0=Math.max(0,Math.floor((lo-pad)/10)*10),y1=Math.min(100,Math.ceil((hi+pad)/10)*10);if(y1<=y0)y1=y0+10;
  function X(t){return L+(t-t0)/Math.max(1,t1-t0)*(W-L-R)}function Y(v){return T+(1-(v-y0)/(y1-y0))*(H-T-Bm)}
  var g='',i,step=(y1-y0)>40?20:(y1-y0)>20?10:5;
  for(var v=y0;v<=y1;v+=step)g+='<line x1="'+L+'" x2="'+(W-R)+'" y1="'+Y(v)+'" y2="'+Y(v)+'" class="bq-grid"/><text x="'+(L-6)+'" y="'+(Y(v)+4)+'" text-anchor="end" class="bq-ax">'+v+'</text>';
  var y=new Date(t0).getUTCFullYear()+1;for(;Date.UTC(y,0,1)<t1;y++){var tx=X(Date.UTC(y,0,1));g+='<line x1="'+tx+'" x2="'+tx+'" y1="'+T+'" y2="'+(H-Bm)+'" class="bq-grid"/><text x="'+tx+'" y="'+(H-10)+'" text-anchor="middle" class="bq-ax">'+y+'</text>'}
  var d='M'+X(t0)+' '+Y(recs[0].value);
  for(i=1;i<recs.length;i++)d+=' H'+X(Date.parse(recs[i].date))+' V'+Y(recs[i].value);
  d+=' H'+X(t1);
  g+='<path d="'+d+'" class="bq-line"/>';
  recs.forEach(function(r,i){var cx=X(Date.parse(r.date)),cy=Y(r.value);g+='<g><title>'+esc(r.model+' · '+r.date+' · '+r.value.toFixed(1))+'</title><circle cx="'+cx+'" cy="'+cy+'" r="10" fill="transparent"/><circle cx="'+cx+'" cy="'+cy+'" r="4" class="bq-dot"/></g>'});
  var last=recs[recs.length-1];g+='<text x="'+(X(Date.parse(last.date))-6)+'" y="'+(Y(last.value)-9)+'" text-anchor="end" class="bq-lb">'+esc(last.model)+' '+last.value.toFixed(1)+'</text>';
  el.innerHTML=svgEl(W,H,'State of the art over time: '+recs.length+' records from '+recs[0].date+' ('+recs[0].value.toFixed(1)+') to '+last.date+' ('+last.value.toFixed(1)+')',g)+'<details class="bq-m"><summary>table</summary>'+Z.tbl(['Date','Model','>Score (%)'],recs.map(function(r){return '<tr><td>'+esc(r.date)+'</td><td>'+esc(r.model)+'</td><td class="num">'+r.value.toFixed(1)+'</td></tr>'}))+'</details>';
}
function stripChart(el,pts,q){
  var W=640,H=230,L=40,R=16,T=12,Bm=28,NB=20,bw=100/NB,cnt=[],i;for(i=0;i<NB;i++)cnt.push({n:0,names:[]});
  pts.forEach(function(p){var k=Math.min(NB-1,Math.max(0,Math.floor(p.v/bw)));cnt[k].n++;if(cnt[k].names.length<4)cnt[k].names.push(p.n)});
  var mx=Math.max.apply(null,cnt.map(function(c){return c.n}).concat([1])),top=Math.ceil(mx/5)*5||5;
  function X(v){return L+v/100*(W-L-R)}function Y(n){return T+(1-n/top)*(H-T-Bm)}
  var g='',v;for(v=0;v<=100;v+=20)g+='<text x="'+X(v)+'" y="'+(H-10)+'" text-anchor="middle" class="bq-ax">'+v+'</text>';
  var ts=top>=20?top/4:top>=10?top/2:1;for(v=0;v<=top;v+=ts)g+='<line x1="'+L+'" x2="'+(W-R)+'" y1="'+Y(v)+'" y2="'+Y(v)+'" class="bq-grid"/><text x="'+(L-6)+'" y="'+(Y(v)+4)+'" text-anchor="end" class="bq-ax">'+Math.round(v)+'</text>';
  cnt.forEach(function(c,k){if(!c.n)return;var x=X(k*bw)+1,w=X(bw)-X(0)-2,y=Y(c.n);g+='<g><title>'+esc((k*bw)+'-'+((k+1)*bw)+': '+c.n+' models'+(c.names.length?' (e.g. '+c.names.join(', ')+')':''))+'</title><rect x="'+x+'" y="'+y+'" width="'+w+'" height="'+(H-Bm-y)+'" rx="2" class="bq-bar"/></g>'});
  var m=median(pts.map(function(p){return p.v}));
  g+='<line x1="'+X(m)+'" x2="'+X(m)+'" y1="'+T+'" y2="'+(H-Bm)+'" class="bq-med"><title>median '+m.toFixed(1)+'</title></line><text x="'+(X(m)+4)+'" y="'+(T+8)+'" class="bq-ax">median '+m.toFixed(1)+'</text>';
  g+='<circle cx="'+X(q.top5_mean)+'" cy="'+(H-Bm-6)+'" r="5" class="bq-ring"><title>top-5 mean '+q.top5_mean.toFixed(1)+'</title></circle>';
  el.innerHTML=svgEl(W,H,'Histogram of '+pts.length+' model scores in 5-point bins, median '+m.toFixed(1)+', top-5 mean '+q.top5_mean.toFixed(1),g);
}

/* ---------------- one benchmark ---------------- */
var SIZES=[['all','All',0,Infinity],['s','≤ 1B',0,1e9],['m','1–10B',1e9,1e10],['l','10–100B',1e10,1e11],['x','> 100B',1e11,Infinity]];
function inSize(c,k){var s=SIZES.filter(function(x){return x[0]===k})[0];if(!s||k==='all')return true;var p=c.m.ptot;if(!p)return false;return k==='s'?p<=1e9:p>s[2]&&p<=s[3]}
function benchView(el,name,P){
  return quality().then(function(QM){return Z.data.catalog().then(function(CAT){return Z.data.divergence().then(function(DIV){
  var b=build(CAT),x=b[name],qc=QM[name];
  if(!x){el.innerHTML='<section class="panel detail"><div class="empty">No percent-scale results for “'+esc(name)+'”. It may only have arena ratings or be named differently. <a href="'+Z.link('benches')+'">All benchmarks</a></div></section>';return}
  var size=P.size||'all',L=x.list;
  var dv=(DIV.bench||[]).filter(function(d){return d.bench===name})[0];
  var h='<section class="panel detail"><p style="margin:0 0 6px"><a href="'+Z.link('benches')+'">← All benchmarks</a></p><h2>'+esc(name)+'</h2><p style="margin:0 0 6px">'+Z.facet.a('bench',name,x.n+' models with a result · open in the Models list')+'</p>';
  if(qc)h+=cardHtml(qc,x);
  h+='<div class="stats" style="margin:8px 0">'+[[x.n,'models'],[x.srcs.length,'sources'],[f1(x.top),'top score'],[f1(x.med),'median'],[x.nres?Math.round(100*x.self/x.nres)+'%':'—','self-reported ('+x.self+' of '+x.nres+')']].map(function(s){return '<div class="stat"><b>'+s[0]+'</b><span>'+s[1]+'</span></div>'}).join('')+'</div>';
  h+='<p style="color:var(--mute)">Category: <b style="color:var(--ink)">'+esc(x.cat?x.cat.replace(/_/g,' '):'uncategorized')+'</b> · Metric: <b style="color:var(--ink)">'+esc(x.metric||'—')+'</b>'+(x.top>=90?' · <span class="pill p-partial">saturated</span>':'')+(x.sub?' · '+x.sub+' sub-split results (subjects, languages) not counted here':'')+'</p>';
  h+='<h3 class="h3">Sources <small>results per source, excluding aggregator copies</small></h3>'+Z.sx('Self-reported = the model vendor published it; independent = a third party ran or reproduced it.')+Z.tbl(['Source','>Results','>Models','>Self-reported','>Independent'],x.srcs.map(function(s){return '<tr><td>'+Z.srcHtml(s.src)+'</td><td class="num">'+s.n+'</td><td class="num">'+Object.keys(s.models).length+'</td><td class="num">'+s.self+'</td><td class="num">'+(s.n-s.self)+'</td></tr>'}));
  h+='<h3 class="h3">Do sources agree? <small><a href="'+Z.link('divergence')+'">divergence</a></small></h3><p style="margin:0;color:var(--mute)">'+(dv?'On <b style="color:var(--ink)">'+dv.n+'</b> models with 2+ independent numbers, the median spread is <b style="color:var(--ink)">'+f1(dv.med)+'</b> points and the largest <b style="color:var(--ink)">'+f1(dv.mx)+'</b>'+(dv.gap!=null?'; vendor numbers run '+(dv.gap>0?'+':'')+f1(dv.gap)+' points versus independent ones':'')+'.':'No model has two independent sources for this benchmark in the divergence data, so agreement cannot be judged.')+'</p>';
  /* leaderboard */
  var shown=L.filter(function(c){return inSize(c,size)}).sort(function(p,q){return q.v-p.v});
  h+='<h3 class="h3">Leaderboard <small>best result per model; hover a score for its source and protocol</small></h3><div class="tabs" id="bsz">'+SIZES.map(function(s){var n=L.filter(function(c){return inSize(c,s[0])}).length;return '<button type="button" data-k="'+s[0]+'" aria-pressed="'+(size===s[0])+'">'+s[1]+' <small>'+n+'</small></button>'}).join('')+'</div>';
  h+=Z.tbl(['>#','Model','>Params','Openness','>Score (%)','Kind','Source','>Results <small title="number of results for this model, and their range in percent">(n, range %)</small>'],shown.map(function(c,i){var m=c.m,k=Z.cls(m),e=c.ev;
    return '<tr><td class="num">'+(i+1)+'</td><td><a href="'+Z.link('model',m.slug+'/ov')+'">'+esc(m.name||m.slug)+'</a></td><td class="num">'+(m.ptot?Z.fmt.params(m.ptot):'—')+'</td><td><a class="fl" href="'+esc(Z.facet.href('cls',m.cls))+'" title="'+esc(k.d+' (click: all '+k.t+' models)')+'"><span class="pill '+k.c+'">'+esc(k.t)+'</span></a></td><td class="num"><b>'+Z.prov(e)+'</b></td><td>'+esc(Z.lab(e.kind||''))+'</td><td>'+Z.srcHtml(e.src||null)+'</td><td class="num"'+(c.k>1?' title="'+c.k+' results, '+Z.range(c.lo,c.hi).replace('–',' to ')+'"':'')+'>'+c.k+(c.k>1?' <small style="color:var(--mute)">'+Z.range(c.lo,c.hi)+'</small>':'')+'</td></tr>'}),'No models in this size class.');
  /* scatter */
  var pts=L.filter(function(c){return c.m.ptot}).map(function(c){return {x:c.m.ptot,y:c.v,label:(c.m.name||c.m.slug),color:opn(c.m)==='open'?'open':opn(c.m)==='closed'?'closed':'weights',href:Z.link('model',c.m.slug+'/ov')}});
  h+='<h3 class="h3">Score vs size <small>'+pts.length+' of '+x.n+' models have a known parameter count · <a href="'+Z.link('frontier',null,{bench:name})+'">open the frontier view</a></small></h3><div id="bsc"></div>';
  /* correlated */
  var rel=Object.keys(b).filter(function(k){return k!==name}).map(function(k){var q=corr(x,b[k]);return {x:b[k],r:q.r,n:q.n}}).filter(function(q){return q.r!=null&&q.n>=10}).sort(function(p,q){return q.r-p.r}).slice(0,8);
  h+='<h3 class="h3">Correlated benchmarks <small>Pearson r over models with both (10+ shared); mixes protocols</small></h3>'+Z.tbl(['Benchmark','>r','>Shared models'],rel.map(function(q){return '<tr><td><a href="'+benchLink(q.x.name)+'">'+esc(q.x.name)+'</a></td><td class="num"><b>'+q.r.toFixed(2)+'</b></td><td class="num">'+q.n+'</td></tr>'}),'No other benchmark shares 10 or more models with this one.');
  /* protocols */
  var pv={};x.evs.forEach(function(r){var e=r.e,k=[e.harness||'',e.shot==null?'':e.shot,e.eff||''].join('\u0001'),q=pv[k]||(pv[k]={h:e.harness,s:e.shot,f:e.eff,n:0,self:0,v:[]});q.n++;if(e.kind==='self_reported')q.self++;q.v.push(e.v)});
  var PV=Object.keys(pv).map(function(k){return pv[k]}).sort(function(p,q){return q.n-p.n});
  h+='<h3 class="h3">Protocol variants seen <small>results differ by harness, shots and reasoning effort; compare only like with like</small></h3>'+Z.tbl(['Harness','>Shots','Effort','>Results','>Self-reported','>Median (%)','>Range (%)'],PV.map(function(q){var d='<span style="color:var(--na)">not stated</span>';return '<tr><td>'+(q.h?esc(q.h):d)+'</td><td class="num">'+(q.s==null||q.s===''?d:q.s)+'</td><td>'+(q.f?esc(q.f):d)+'</td><td class="num">'+q.n+'</td><td class="num">'+q.self+'</td><td class="num">'+f1(median(q.v))+'</td><td class="num">'+Z.range(Math.min.apply(null,q.v),Math.max.apply(null,q.v))+'</td></tr>'}));
  h+='</section>';
  el.innerHTML=h;
  el.querySelectorAll('#bsz button').forEach(function(bt){bt.onclick=function(){Z.setParams({size:bt.dataset.k==='all'?'':bt.dataset.k});Z.refresh()}});
  if(qc){var sc_=el.querySelector('#bq-sota');if(sc_)sotaChart(sc_,qc.sota);var st_=el.querySelector('#bq-strip');if(st_)stripChart(st_,L.map(function(c){return {v:c.v,n:c.m.name||c.m.slug,href:Z.link('model',c.m.slug+'/ov')}}),qc)}
  Z.chart.scatter(el.querySelector('#bsc'),{points:pts,xLog:true,xLabel:'parameters',yLabel:name+' (score)',frontier:true,
    legend:[{label:'open',color:'open'},{label:'open weights',color:'weights'},{label:'proprietary',color:'closed'}]});
  })})});
}

Z.view('benches',{title:'Benchmarks',nav:true,render:function(el,arg,P){el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';return indexView(el,P||{})}});
Z.view('bench',{title:'Benchmark',nav:false,group:'benches',render:function(el,arg,P){if(!arg){location.replace(Z.link('benches'));return}el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';return benchView(el,arg,P||{})}});
if(!document.getElementById('bench-css')){var st=document.createElement('style');st.id='bench-css';st.textContent='.thb{font:inherit;color:inherit;letter-spacing:inherit;text-transform:inherit;background:none;border:0;padding:0;cursor:pointer;white-space:nowrap}.bq{background:var(--panel);border:1px solid var(--line);border-radius:8px;padding:12px 14px;margin:8px 0 14px}.bq-hd{display:flex;gap:12px;align-items:center;flex-wrap:wrap}.bq-v{font-size:15px;padding:3px 14px}.bq-u{color:var(--mute)}.bq-u b{color:var(--ink);font-family:var(--font-mono);font-size:18px;font-weight:500}.bq-why{margin:8px 0 12px;max-width:90ch}.bq-g{display:grid;grid-template-columns:repeat(auto-fill,minmax(210px,1fr));gap:8px}.bq-tile{background:var(--bg);border:1px solid var(--line);border-radius:6px;padding:8px 10px;display:flex;flex-direction:column;gap:2px}.bq-l{font-size:11px;letter-spacing:.05em;text-transform:uppercase;color:var(--mute)}.bq-tile b{font-family:var(--font-mono);font-size:19px;font-weight:500;overflow-wrap:anywhere}.bq-tile b a{font-size:13px;font-family:var(--font-body)}.bq-tile small{color:var(--mute);font-size:12px;line-height:1.3}.bq-ch{display:grid;grid-template-columns:repeat(auto-fit,minmax(300px,1fr));gap:14px;margin-top:14px}.bq-ch figure{margin:0;min-width:0}.bq-ch figcaption{font-weight:600;font-size:13px;margin-bottom:4px}.bq-ch figcaption small{font-weight:400;color:var(--mute)}.bq-svg{display:block;height:auto;overflow:visible}.bq-grid{stroke:var(--line);stroke-width:1}.bq-ax{fill:var(--mute);font-size:11px}.bq-lb{fill:var(--ink);font-size:11px}.bq-line{fill:none;stroke:var(--accent);stroke-width:2}.bq-dot{fill:var(--accent);stroke:var(--panel);stroke-width:2}.bq-bar{fill:var(--accent);fill-opacity:.7}.bq-med{stroke:var(--ink);stroke-width:1.5;stroke-dasharray:4 3}.bq-ring{fill:var(--panel);stroke:var(--ink);stroke-width:2}.bq-m{margin-top:10px;color:var(--mute);font-size:13px;max-width:100ch}.bq-m summary{cursor:pointer}@media(max-width:600px){.bq-g{grid-template-columns:1fr 1fr}}.thb:hover{color:var(--ink)}.bt{max-height:560px;overflow:auto}.bt th{position:sticky;top:0;z-index:1}';document.head.appendChild(st)}
})();
