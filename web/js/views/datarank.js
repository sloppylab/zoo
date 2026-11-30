/* datarank.js: #/datarank, which corpus should we train on, ranked at equal compute.
   Data: /api/datarank (py/datarank_api.py): DataDecide's 25 corpora x 14 model scales x 3 seeds, decision accuracy small->large scale,
   agreement with the other published ablations, reality checks, and the picker for our 150M run at ~25B tokens.
   URL state: ?bench=<key>&scale=<size>&target=<size>&metric=acc|ll&recipe=<label>&xs=150M|1B  (every link below just changes these). */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc,NS='http://www.w3.org/2000/svg';
var DATA=null;
function load(){return DATA?Promise.resolve(DATA):fetch('api/datarank').then(function(r){return r.json().then(function(j){if(!r.ok)throw new Error(j&&j.error||('HTTP '+r.status));DATA=j;return j})})}
var DEF={bench:'macro',scale:'150M',target:'1B',metric:'acc',xs:'150M',recipe:'',only:''};
var ST={};
function href(patch){var p={},k;for(k in DEF)p[k]=ST[k];for(k in patch)p[k]=patch[k];for(k in DEF)if(p[k]===DEF[k])delete p[k];return Z.link('datarank','',p)}
function f1(v){return v==null?'—':(+v).toFixed(1)}
function f2(v){return v==null?'—':(+v).toFixed(2)}
function pct(v){return v==null?'—':Math.round(v*100)+'%'}
function mean(a){return a.reduce(function(x,y){return x+y},0)/a.length}

/* icons: 14px line icons, currentColor, with a tooltip (owner wants icons, not word chips) */
var IC={ok:'M3 8.5l3 3 7-7',no:'M4 4l8 8M12 4l-8 8',tie:'M3 6h10M3 10h10',warn:'M8 2l6.5 11.5h-13zM8 6.5v3M8 11.5h.01',dl:'M8 2v8m-3.5-3L8 10.5 11.5 7M3 13h10',
  star:'M8 2l1.8 3.7 4 .6-2.9 2.8.7 4L8 11.2 4.4 13.1l.7-4L2.2 6.3l4-.6z',up:'M8 13V3m-4 4l4-4 4 4',down:'M8 3v10m-4-4l4 4 4-4',flat:'M3 8h10',link:'M6.5 9.5l3-3M7 4.5l1-1a2.5 2.5 0 0 1 3.5 3.5l-1 1M9 11.5l-1 1A2.5 2.5 0 0 1 4.5 9l1-1',
  chance:'M2 12h12M2 12c2-8 4-8 6-4s4 4 6-4'};
function ic(k,tip,col){return '<span class="dr-ic" title="'+esc(tip||'')+'" style="color:'+(col||'currentColor')+'"><svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-label="'+esc(tip||k)+'"><path d="'+IC[k]+'"/></svg></span>'}
var OKC='var(--c2)',NOC='var(--c4)',TIEC='var(--mute)',WARNC='var(--c3)';

function css(){if(document.getElementById('dr-css'))return;var st=document.createElement('style');st.id='dr-css';
  st.textContent=['.dr .dr-ic{display:inline-flex;vertical-align:-2px;margin:0 2px}.dr h3.h3{margin:16px 0 4px}.dr .ctl{display:flex;flex-wrap:wrap;gap:6px;align-items:center;margin:6px 0 10px}.dr .ctl .lab{color:var(--mute);font-size:12px;margin-right:2px}',
  '.dr .chip{border:1px solid var(--line);border-radius:99px;padding:1px 10px;font-size:12px;background:var(--bg);color:var(--ink);text-decoration:none;white-space:nowrap}.dr .chip.on{background:var(--c1);border-color:var(--c1);color:var(--panel);font-weight:600}.dr .chip:hover{border-color:var(--c1)}',
  '.dr svg.ch{display:block;width:100%;height:auto;max-width:900px}.dr svg text{font-family:inherit}.dr svg a:hover text{text-decoration:underline}.dr .rt td,.dr .rt th{white-space:nowrap}.dr td.num,.dr th.r{text-align:right;font-family:var(--font-mono);font-size:12px}',
  '.dr .pick td{vertical-align:top}.dr .gl{font-size:11.5px;color:var(--mute);margin-top:2px;white-space:normal;max-width:430px;line-height:1.35}.dr .bar{position:relative;height:14px;background:var(--bg);border-radius:3px;min-width:120px}.dr .bar i{position:absolute;top:0;bottom:0;border-radius:3px;background:var(--c1);opacity:.85}.dr .bar b{position:absolute;top:-2px;bottom:-2px;width:2px;background:var(--ink);opacity:.7}',
  '.dr .box{border:1px solid var(--line);border-left:4px solid var(--c1);border-radius:6px;padding:8px 12px;margin:8px 0;background:var(--bg);font-size:13px;line-height:1.5}.dr .box.warn{border-left-color:var(--c3)}.dr .box.bad{border-left-color:var(--c4)}.dr .box.good{border-left-color:var(--c2)}',
  '.dr .hm td{text-align:center;font-family:var(--font-mono);font-size:11.5px;padding:2px 5px;min-width:44px}.dr .hm th{font-size:11px;font-weight:600;white-space:nowrap}.dr .hm a{color:inherit;text-decoration:none;display:block}.dr .hm a:hover{outline:2px solid var(--c1)}',
  '.dr .ext{display:grid;grid-template-columns:repeat(auto-fill,minmax(330px,1fr));gap:10px}.dr .ext>div{border:1px solid var(--line);border-radius:6px;padding:8px 10px;background:var(--bg)}.dr .ext h4{margin:0 0 4px;font-size:13px}.dr .ext table{width:100%;font-size:12px}',
  '.dr ul.chk{list-style:none;padding:0;margin:0}.dr ul.chk li{padding:4px 0;border-bottom:1px solid var(--line);font-size:13px}.dr .mut2{color:var(--mute);font-size:12px}'].join('\n');document.head.appendChild(st)}

/* ---------- helpers on the data ---------- */
var SZ,SIZE,BN,RC;
function prep(D){SZ=D.sizes;SIZE={};SZ.forEach(function(s){SIZE[s.size]=s});BN={};D.benches.forEach(function(b){BN[b.key]=b});RC=D.recipes}
function ridx(label){for(var i=0;i<RC.length;i++)if(RC[i].label===label)return i;return -1}
function recLink(r,txt){return '<a href="'+href({recipe:r.label})+'" title="open the full card of '+esc(r.label)+'">'+esc(txt||r.label)+'</a>'}
function dsLink(r){return r.dataset_id!=null?' <a href="'+Z.link('dataset',r.dataset_id)+'" title="registry page of the dataset">'+ic('link','registry dataset page',OKC)+'</a>':''}
function val(D,sz,b,k){var x=D.scores[sz][b][k];return ST.metric==='ll'?x[x.length-1]:x[0]}
function ranksOf(D,sz,b){var v=RC.map(function(_,k){return val(D,sz,b,k)}),o=v.map(function(_,i){return i}).sort(function(a,c){return v[c]-v[a]}),r=[];o.forEach(function(i,j){r[i]=j+1});return r}
function tied(D,sz,b,k,lead){var x=D.scores[sz][b][k],y=D.scores[sz][b][lead];return Math.abs(x[0]-y[0])<2*Math.sqrt((x[1]*x[1]+y[1]*y[1])/3)}
function fam(label){return /^DCLM-Baseline \(QC/.test(label)?'dclm':/^DCLM-Baseline \d/.test(label)?'mix':/^DCLM-Baseline$/.test(label)?'dclm0':/^Falcon/.test(label)?'falcon':/^Dolma/.test(label)?'dolma':/^FineWeb/.test(label)?'fw':/^C4/.test(label)?'c4':'o'}
var FC={dclm:'var(--c1)',dclm0:'var(--c6)',falcon:'var(--c3)',dolma:'var(--c4)',fw:'var(--c8)',mix:'var(--c5)',c4:'var(--c7)',o:'var(--mute)'};
var FN={dclm:'DCLM-Baseline filter variants',dclm0:'DCLM-Baseline (as released)',falcon:'Falcon / RefinedWeb (+CommonCrawl)',dolma:'Dolma',fw:'FineWeb-Edu / -Pro',mix:'DCLM + Dolma mixes',c4:'C4'};
function chips(label,items,key,cur,tipf){return '<div class="ctl"><span class="lab">'+label+'</span>'+items.map(function(it){var p={};p[key]=it[0];return '<a class="chip'+(String(cur)===String(it[0])?' on':'')+'" href="'+href(p)+'"'+(tipf?' title="'+esc(tipf(it))+'"':'')+'>'+it[1]+'</a>'}).join('')+'</div>'}
function sec(t,sub,body,id){return '<section class="panel detail"'+(id?' id="'+id+'"':'')+'><h2 class="sec">'+t+'</h2>'+(sub?'<p class="sec-sub">'+sub+'</p>':'')+'<div class="body">'+body+'</div></section>'}
function paperLink(file,url){var m=/^(\d{4}\.\d{4,5})/.exec(file||'');return m?Z.link('paper',m[1]):(url||'')}
function sizeTxt(p,t){return Z.fmt.params(p)+' params · '+(t?Z.fmt.params(t)+' tokens':'? tokens')}

/* ---------- 1. pick a mix ---------- */
function pickHtml(D){
  var P=D.pick,C=P.candidates,top=C.slice(0,10);
  var s150=SIZE['150M'],ratio=P.tokens_ratio;
  var mx150=Math.max.apply(null,C.map(function(c){return c.m150})),mn150=Math.min.apply(null,C.map(function(c){return c.m150}));
  var mx1=Math.max.apply(null,C.map(function(c){return c.m1b})),mn1=Math.min.apply(null,C.map(function(c){return c.m1b}));
  function bar(v,sd,mn,mx,tie){var w=function(x){return ((x-mn)/(mx-mn)*100).toFixed(1)};return '<div class="bar" title="'+f2(v)+' ± '+f2(sd)+' (1 s.d. over 3 seeds)"><i style="left:0;width:'+w(v)+'%;background:'+(tie?'var(--c2)':'var(--c1)')+'"></i><b style="left:'+w(Math.max(mn,v-sd))+'%;width:0;border-left:2px solid var(--ink)"></b><b style="left:'+w(Math.min(mx,v+sd))+'%;width:0;border-left:2px solid var(--ink)"></b></div>'}
  var rows=top.map(function(c,i){
    var d=c.r1b-c.r150,mv=d<-1?ic('up','ranks '+(-d)+' places higher at 1B than at 150M: gains with scale',OKC):d>1?ic('down','ranks '+d+' places lower at 1B than at 150M: does not hold up with scale',NOC):ic('flat','same rank at 150M and 1B (±1)',TIEC);
    var xs=c.xs_agree+c.xs_dis+c.xs_tie?'<a href="#dr-xs" data-jump title="other papers that trained this corpus next to others (10-task aggregate): agree / disagree with DataDecide at 150M">'+ic('ok','agree',OKC)+c.xs_agree+' '+ic('no','disagree',NOC)+c.xs_dis+' '+ic('tie','tie / within noise',TIEC)+c.xs_tie+'</a>':'<span class="mut2" title="no other paper compares this exact corpus">no other source</span>';
    var gl=c.gaps.length?'<div class="gl">'+c.gaps.map(function(g){return ic('warn','gap',WARNC)+esc(g)}).join('<br>')+'</div>':'';
    var r=RC[c.k];
    return '<tr><td class="num">'+(i+1)+'</td><td style="white-space:normal;min-width:220px"><b>'+recLink(r)+'</b>'+dsLink(r)+(c.actionable?ic('dl','downloadable today: '+c.hf_id,OKC):ic('dl','no public dataset: needs the filter re-created','var(--line)'))+(c.license?'<div class="mut2">'+esc(String(c.license).slice(0,50))+'</div>':'')+gl+'</td>'+
      '<td><a href="'+href({scale:'150M',bench:'macro'})+'" style="text-decoration:none;color:inherit"><div style="display:flex;gap:8px;align-items:center">'+bar(c.m150,c.sd150,mn150,mx150,c.tie150)+'<span class="num">'+f1(c.m150)+' <small class="mut2">#'+c.r150+'</small>'+(c.tie150?ic('star','statistically tied with the best recipe at 150M (within 2 s.e.)',OKC):'')+'</span></div></a></td>'+
      '<td><a href="'+href({scale:'1B',bench:'macro'})+'" style="text-decoration:none;color:inherit"><div style="display:flex;gap:8px;align-items:center">'+bar(c.m1b,c.sd1b,mn1,mx1,c.tie1b)+'<span class="num">'+f1(c.m1b)+' <small class="mut2">#'+c.r1b+'</small>'+(c.tie1b?ic('star','statistically tied with the best recipe at 1B (within 2 s.e.)',OKC):'')+'</span></div></a></td>'+
      '<td>'+mv+'</td><td>'+xs+'</td></tr>'});
  var act=C.filter(function(c){return c.actionable}),best=C[0],bestAct=act[0];
  var verdict='<div class="box good"><b>What the evidence supports.</b> Of the '+C.length+' corpora trained at equal compute, <b>'+recLink(RC[best.k])+'</b> holds up best across scales (rank '+best.r150+' at 150M, '+best.r1b+' at 1B), but it is a filter variant built inside DataDecide that is <b>not released</b>: it has to be re-created ('+(best.tie1b?'it is statistically tied with the best at 1B':'')+'). '+
    (bestAct?'The best one we can <b>download today</b> is <b>'+recLink(RC[bestAct.k])+'</b> (rank '+bestAct.r150+' at 150M, '+bestAct.r1b+' at 1B, '+f1(bestAct.m1b)+' macro at 1B vs '+f1(best.m1b)+' for the top).':'')+'</div>';
  var mix=P.dclm_dolma_mix,mixT='<h3 class="h3">Does mixing a general corpus into the quality-filtered web hurt?</h3><p class="mut2" style="margin:0 0 4px">DataDecide trained DCLM-Baseline mixed with Dolma 1.7 at four weights, same budget (10-task macro average, mean of 3 seeds). Dolma carries the code, books and Reddit we would otherwise add; the benchmarks here score none of them.</p>'+
    Z.tbl(['DCLM share','Corpus','>150M','>1B'],mix.slice().reverse().map(function(m){return '<tr><td class="num">'+m.w+'%</td><td>'+recLink(RC[ridx(m.label)],m.label)+'</td><td class="num">'+f1(m.m150)+'</td><td class="num">'+f1(m.m1b)+'</td></tr>'}));
  var gaps=[
    'DataDecide trained its 150M models on '+Z.fmt.params(s150.tokens)+' tokens ('+s150.pct+'% of the paper budget); our run is planned at '+Z.fmt.params(D.ours.tokens)+' ('+ratio+'x more). How rankings move at '+ratio+'x more tokens per parameter is measured by nobody here: DCLM compares 1x with 2x only for DCLM-Baseline and FineWeb-Edu (7B).',
    'The ten OLMES tasks score neither code, math nor long documents. The v0 mix adds Stack-Edu and FineMath for exactly those: evidence for them sits in other papers (below), at other sizes, never against the same web corpora.',
    'MMLU at 150M is within 5 points of chance for every corpus (best '+f1(Math.max.apply(null,C.map(function(c){return D.scores['150M'].mmlu[c.k][0]})))+', chance 25). Use the 10-task average or ARC-Easy at this size, not MMLU.',
    ''];
  var flip=RC.map(function(r,k){return [r.label,D.rank_macro['150M'][k],D.rank_macro['1B'][k]]}).sort(function(a,b){return (b[2]-b[1])-(a[2]-a[1])})[0];
  gaps[3]='Filter strength does not transfer across scale: '+flip[0]+' is #'+flip[1]+' at 150M and #'+flip[2]+' at 1B. Our 150M run sits between the two, so the safe choices are the corpora that rank high at both.';
  gaps.push('All 25 recipes use the OLMo tokenizer and the OLMo model ladder (Table 2 of the paper). The arena needs the same tokenizer to stay comparable; a different tokenizer for the main run is untested against these ranks.');
  var gl='<h3 class="h3">Gaps</h3><ul class="chk">'+gaps.map(function(g){return '<li>'+ic('warn','gap',WARNC)+esc(g)+'</li>'}).join('')+'</ul>';
  return sec('Pick a mix for our 150M at 25B tokens','Top '+top.length+' of '+C.length+' corpora trained at equal compute, ordered by the worse of their 10-task rank at 150M and at 1B: a mix has to hold up when the run gets longer. Bars are mean ± 1 s.d. of 3 seeds; the star marks a recipe statistically tied with the best.',
    verdict+Z.tbl(['#','Corpus','150M macro avg ('+Z.fmt.params(SIZE['150M'].tokens)+' tokens)','1B macro avg ('+Z.fmt.params(SIZE['1B'].tokens)+' tokens)','Holds up','Other papers'],rows,'No candidates')+
    '<details style="margin:6px 0"><summary class="tabnote">all '+C.length+' candidates</summary>'+Z.tbl(['#','Corpus','150M','1B'],C.map(function(c,i){return '<tr><td class="num">'+(i+1)+'</td><td>'+recLink(RC[c.k])+dsLink(RC[c.k])+'</td><td class="num">'+f1(c.m150)+' <small class="mut2">#'+c.r150+'</small></td><td class="num">'+f1(c.m1b)+' <small class="mut2">#'+c.r1b+'</small></td></tr>'}))+'</details>'+mixT+gl,'dr-pick');
}

/* ---------- 2. ranking at one scale ---------- */
function rankChart(D,sz,b){
  var ll=ST.metric==='ll',R=ranksOf(D,sz,b),order=RC.map(function(_,k){return k}).sort(function(x,y){return R[x]-R[y]}),lead=order[0];
  var all=[];order.forEach(function(k){var x=D.scores[sz][b][k];if(ll){all.push(val(D,sz,b,k))}else{all.push(x[0]-x[1]-.2);all.push(x[0]+x[1]+.2);x.slice(2,5).forEach(function(s){all.push(s)})}});
  var ch=BN[b].chance,lo=Math.min.apply(null,all),hi=Math.max.apply(null,all);if(ch!=null&&!ll&&ch>lo-3&&ch<hi)lo=Math.min(lo,ch-.3);
  var W=860,LW=230,RW=80,RH=19,H=order.length*RH+34,X=function(v){return LW+(v-lo)/((hi-lo)||1)*(W-LW-RW)};
  var g='<svg class="ch" viewBox="0 0 '+W+' '+H+'" role="img" aria-label="Corpora ranked on '+esc(BN[b].name)+' at '+sz+'">';
  var ticks=5;for(var i=0;i<=ticks;i++){var v=lo+(hi-lo)*i/ticks;g+='<line x1="'+X(v)+'" y1="4" x2="'+X(v)+'" y2="'+(H-24)+'" stroke="var(--line)" stroke-width="0.6"/><text x="'+X(v)+'" y="'+(H-10)+'" font-size="10.5" text-anchor="middle" fill="var(--mute)">'+(ll?v.toFixed(3):v.toFixed(1))+'</text>'}
  if(ch!=null&&!ll&&ch>=lo&&ch<=hi)g+='<line x1="'+X(ch)+'" y1="4" x2="'+X(ch)+'" y2="'+(H-24)+'" stroke="var(--c4)" stroke-dasharray="4 3"/><text x="'+(X(ch)+4)+'" y="14" font-size="10.5" fill="var(--c4)">chance '+ch+'</text>';
  order.forEach(function(k,i){var y=6+i*RH+RH/2,x=D.scores[sz][b][k],r=RC[k],t=!ll&&tied(D,sz,b,k,lead),c=t?'var(--c2)':FC[fam(r.label)]||'var(--c1)',m=val(D,sz,b,k),sel=ST.recipe===r.label;
    var lbl=r.label.length>34?r.label.slice(0,33)+'…':r.label;
    g+=(sel?'<rect x="0" y="'+(y-RH/2)+'" width="'+W+'" height="'+RH+'" fill="var(--bg)"/>':'')+'<a href="'+href({recipe:r.label})+'"><text x="'+(LW-8)+'" y="'+(y+4)+'" text-anchor="end" font-size="11.5" fill="var(--ink)" font-weight="'+(sel?700:400)+'">'+(i+1)+'. '+esc(lbl)+'</text></a>';
    if(!ll){g+='<line x1="'+X(x[0]-x[1])+'" y1="'+y+'" x2="'+X(x[0]+x[1])+'" y2="'+y+'" stroke="'+c+'" stroke-width="2.4" opacity=".55"/>';
      x.slice(2,5).forEach(function(s){g+='<circle cx="'+X(s)+'" cy="'+y+'" r="2" fill="none" stroke="'+c+'" stroke-width="1"><title>seed value '+f2(s)+'</title></circle>'})}
    g+='<circle cx="'+X(m)+'" cy="'+y+'" r="'+(i===0?5.5:4.2)+'" fill="'+c+'" stroke="var(--panel)" stroke-width="1.5"><title>'+esc(r.label+': '+(ll?m.toFixed(4):f2(m)+' ± '+f2(x[1])+' (3 seeds: '+x.slice(2,5).map(f2).join(', ')+')')+' · rank '+R[k])+'</title></circle>'+
      '<text x="'+(W-RW+6)+'" y="'+(y+4)+'" font-size="11" fill="var(--mute)">'+(ll?m.toFixed(3):f1(m)+' ± '+f1(x[1]))+(t&&i>0?' ★':'')+'</text>'});
  g+='</svg>';
  var used={};order.forEach(function(k){used[fam(RC[k].label)]=1});
  var leg='<div class="ctl">'+Object.keys(FN).filter(function(f){return used[f]}).map(function(f){return '<span class="mut2"><svg width="10" height="10"><circle cx="5" cy="5" r="4.2" fill="'+FC[f]+'"/></svg> '+FN[f]+'</span>'}).join(' &nbsp; ')+'<span class="mut2"><svg width="10" height="10"><circle cx="5" cy="5" r="4.2" fill="var(--c2)"/></svg> statistically tied with #1 (green)</span></div>';
  return g+leg;
}
function rankSection(D){
  var sz=ST.scale,b=ST.bench,s=SIZE[sz],ll=ST.metric==='ll';
  var ctl=chips('Benchmark',D.benches.map(function(x){return [x.key,esc(x.name)+(x.aggregate?' (avg)':'')]}),'bench',b)+chips('Model scale',SZ.map(function(x){return [x.size,x.size+(x.partial?' ⚠':'')]}),'scale',sz,function(it){var x=SIZE[it[0]];return Z.fmt.params(x.params)+' non-embedding params, '+Z.fmt.params(x.tokens)+' tokens ('+x.pct+'% of the paper budget)'})+
    chips('Metric',[['acc','accuracy'],['ll','likelihood margin']],'metric',ST.metric,function(it){return it[0]==='acc'?'primary metric accuracy, mean and s.d. over 3 seeds':'margin_per_char: P(correct) minus the best wrong answer, per character; smoother than accuracy, mean of 3 seeds, no seed spread released'});
  var warn=s.partial?'<div class="box '+(s.unusable?'bad':'warn')+'">'+ic('warn','')+' '+sz+' stopped at step '+s.steps+' of '+s.steps_paper+' in the released evaluation: '+Z.fmt.params(s.tokens)+' of '+Z.fmt.params(s.tokens_paper)+' tokens ('+s.pct+'%). '+(s.unusable?'It is shown but never used as a prediction target.':'Treat its ranks as slightly early.')+'</div>':'';
  var facts='<p class="mut2" style="margin:0 0 6px">'+sz+': '+Z.fmt.params(s.params)+' non-embedding params, '+s.layers+' layers, d='+s.hidden+', batch '+s.batch+' seqs, peak LR '+s.lr+', '+Z.fmt.params(s.tokens)+' tokens ('+(s.tokens/s.params).toFixed(0)+' per parameter). Benchmark: <a href="'+Z.link('bench',BN[b].name)+'">'+esc(BN[b].name)+'</a>'+(BN[b].chance!=null?', chance '+BN[b].chance+'%':'')+'.</p>';
  return sec('Ranking at one scale, with error bars','Each dot is the mean of 3 seeds (hollow dots are the single seeds, the line is ±1 s.d.). Green dots cannot be told apart from #1. Click a corpus for its full card.',ctl+warn+facts+rankChart(D,sz,b)+(ll?'<p class="tabnote">Likelihood margin is a mean over 3 seeds; the paper release has no per-seed values for it, so no error bars.</p>':''),'dr-rank');
}

/* ---------- 3. rank across scales ---------- */
function ladderSection(D){
  var b=ST.bench,sizes=SZ.map(function(s){return s.size}),R={};sizes.forEach(function(s){R[s]=ranksOf(D,s,b)});
  var order=RC.map(function(_,k){return k}).sort(function(x,y){return R['1B'][x]-R['1B'][y]}),N=RC.length;
  var head='<tr><th class="first" style="text-align:left">Corpus ('+esc(BN[b].name)+')</th>'+sizes.map(function(s){return '<th><a href="'+href({scale:s})+'" title="rank at '+s+'">'+s+(SIZE[s].partial?'⚠':'')+'</a></th>'}).join('')+'</tr>';
  var rows=order.map(function(k){var r=RC[k];return '<tr><td style="text-align:left;white-space:nowrap">'+recLink(r)+'</td>'+sizes.map(function(s){var v=R[s][k],p=1-(v-1)/(N-1);return '<td style="background:color-mix(in srgb,var(--c1) '+Math.round(p*55)+'%,var(--panel))"><a href="'+href({scale:s,recipe:r.label})+'" title="'+esc(r.label+' at '+s+': rank '+v+' of '+N+', '+f2(val(D,s,b,k)))+'">'+v+'</a></td>'}).join('')+'</tr>'}).join('');
  return sec('How the ranking moves with scale','Rank of each corpus on '+esc(BN[b].name)+' from 4M to 1B parameters (1 = best of '+N+'; darker = better), ordered by the 1B rank. A corpus whose row stays dark from left to right is a safe pick; rows that fade out go with the filter being too strict for a longer run. Warning marks: the scale was cut short in the release (750M stopped at '+SIZE['750M'].pct+'% of its budget).',
    '<div class="tw"><table class="hm">'+head+rows+'</table></div>'+chips('Benchmark',D.benches.map(function(x){return [x.key,esc(x.name)]}),'bench',b),'dr-ladder');
}

/* ---------- 4. decision accuracy ---------- */
function daSection(D){
  var T=ST.target,ll=ST.metric==='ll',smalls=SZ.filter(function(s){return D.da[T]&&D.da[T][s.size]}).map(function(s){return s.size}),B=D.benches;
  var head='<tr><th style="text-align:left">Predict '+T+' from</th>'+B.map(function(b){return '<th><a href="'+href({bench:b.key})+'" title="'+esc(b.name)+'">'+esc(b.name.replace('OLMES-10 macro avg','macro avg').replace('Commonsense','CSense').replace('Challenge','Chall.').replace('OpenBookQA','OBQA'))+'</a></th>'}).join('')+'</tr>';
  var rows=smalls.map(function(s){return '<tr><th style="text-align:left"><a href="'+href({scale:s})+'">'+s+'</a></th>'+B.map(function(b){var x=D.da[T][s][b.key],v=ll?x.ll:x.da,r=ll?x.ll_res:x.da_res;
      if(v==null)return '<td>—</td>';
      return '<td style="background:'+Z.dviz.heat(Math.max(0,Math.min(1,(v-.5)+.5)))+'"><a href="'+href({scale:s,bench:b.key,target:T})+'" title="'+esc(s+' vs '+T+', '+b.name+': '+pct(v)+' of 300 corpus pairs ordered the same way'+(r!=null?'; '+pct(r)+' of the '+x.n_res+' pairs that '+T+' resolves beyond seed noise':'')+'. The '+s+' winner finishes #'+x.winner_rank_at_target+' of 25 at '+T+'; the '+T+' winner is #'+x.target_winner_rank_at_small+' at '+s+'; '+x.top5+' of the top 5 agree.')+'">'+Math.round(v*100)+'</a></td>'}).join('')+'</tr>'}).join('');
  var ceil='<tr><th style="text-align:left" title="one seed of the '+T+' run vs the mean of the other two seeds of the same '+T+' run: no small model can beat this">seed ceiling</th>'+B.map(function(b){return '<td style="font-weight:700">'+Math.round(D.ceiling[T][b.key]*100)+'</td>'}).join('')+'</tr>';
  var x=D.da[T]['150M'][ST.bench],bn=BN[ST.bench].name;
  var sentence='<div class="box"><b>For our size.</b> On '+esc(bn)+', ranking the 25 corpora at 150M orders '+pct(ll?x.ll:x.da)+' of all pairs the way '+T+' does (seed noise alone gives '+pct(D.ceiling[T][ST.bench])+'; chance is 50%). The corpus that wins at 150M ends #'+x.winner_rank_at_target+' of 25 at '+T+'; the '+T+' winner is #'+x.target_winner_rank_at_small+' at 150M; '+x.top5+' of the top 5 agree.</div>';
  return sec('Does the small-scale ranking predict the large one? (decision accuracy)','Share of the 300 corpus pairs that a small model orders the same way as the '+T+' model (mean of 3 seeds on both sides), as in the DataDecide paper. 50 = coin flip, the last row is what a re-run of '+T+' itself achieves. Click a cell to plot it.',
    chips('Predict',TARGETS(D).map(function(t){return [t,t]}),'target',T)+chips('Metric',[['acc','accuracy'],['ll','likelihood margin']],'metric',ST.metric)+sentence+'<div class="tw"><table class="hm">'+head+rows+ceil+'</table></div>'+scatter(D),'dr-da');
}
function TARGETS(D){return Object.keys(D.da)}
function scatter(D){
  var T=ST.target,s=ST.scale,b=ST.bench;if(s===T||!D.scores[s]||!SIZE[s]||SIZE[s].params>=SIZE[T].params)return '<p class="mut2">Pick a model scale smaller than '+T+' in the ranking section to see its scatter.</p>';
  var xs=RC.map(function(_,k){return val(D,s,b,k)}),ys=RC.map(function(_,k){return val(D,T,b,k)}),xl=Math.min.apply(null,xs),xh=Math.max.apply(null,xs),yl=Math.min.apply(null,ys),yh=Math.max.apply(null,ys);
  var W=620,H=380,L=52,B=38,X=function(v){return L+(v-xl)/((xh-xl)||1)*(W-L-14)},Y=function(v){return H-B-(v-yl)/((yh-yl)||1)*(H-B-12)};
  var g='<svg class="ch" style="max-width:640px" viewBox="0 0 '+W+' '+H+'" role="img" aria-label="'+s+' score against '+T+' score for each corpus">';
  for(var i=0;i<=4;i++){var vx=xl+(xh-xl)*i/4,vy=yl+(yh-yl)*i/4;g+='<line x1="'+X(vx)+'" y1="10" x2="'+X(vx)+'" y2="'+(H-B)+'" stroke="var(--line)" stroke-width=".5"/><text x="'+X(vx)+'" y="'+(H-B+14)+'" font-size="10" text-anchor="middle" fill="var(--mute)">'+(ST.metric==='ll'?vx.toFixed(3):vx.toFixed(1))+'</text><line x1="'+L+'" y1="'+Y(vy)+'" x2="'+(W-14)+'" y2="'+Y(vy)+'" stroke="var(--line)" stroke-width=".5"/><text x="'+(L-4)+'" y="'+(Y(vy)+3)+'" font-size="10" text-anchor="end" fill="var(--mute)">'+(ST.metric==='ll'?vy.toFixed(3):vy.toFixed(1))+'</text>'}
  g+='<text x="'+((W+L)/2)+'" y="'+(H-6)+'" font-size="11" text-anchor="middle" fill="var(--mute)">'+s+' score ('+esc(BN[b].name)+')</text><text x="12" y="'+(H/2)+'" font-size="11" text-anchor="middle" fill="var(--mute)" transform="rotate(-90 12 '+(H/2)+')">'+T+' score</text>';
  var ry=ranksOf(D,T,b),rx=ranksOf(D,s,b);
  RC.forEach(function(r,k){var sel=ST.recipe===r.label,top=ry[k]<=3||rx[k]<=3||sel;g+='<a href="'+href({recipe:r.label})+'"><circle cx="'+X(xs[k])+'" cy="'+Y(ys[k])+'" r="'+(sel?7:4.5)+'" fill="'+(FC[fam(r.label)]||'var(--c1)')+'" opacity=".85" stroke="var(--panel)" stroke-width="1.2"><title>'+esc(r.label+': '+s+' #'+rx[k]+' ('+f2(xs[k])+') → '+T+' #'+ry[k]+' ('+f2(ys[k])+')')+'</title></circle>'+(top?'<text x="'+(X(xs[k])+7)+'" y="'+(Y(ys[k])+3)+'" font-size="9.5" fill="var(--ink)">'+esc(r.label.replace('DCLM-Baseline','DCLM').replace('Falcon+CC','F+CC'))+'</text>':'')+'</a>'});
  return '<h3 class="h3">'+s+' vs '+T+' on '+esc(BN[b].name)+'</h3>'+g+'</svg><p class="tabnote">One dot per corpus. A tight upward line means the small run ranks corpora as the large run does. Labelled: the top 3 at either scale and the selected corpus.</p>';
}

/* ---------- 5. other sources ---------- */
function xsSection(D){
  var X=D.xsource,b=ST.bench,sz=ST.xs;
  var avail={};X.forEach(function(x){avail[x.bench]=1});var bb=avail[b]?b:'macro',note=avail[b]?'':'<p class="mut2">No other paper reports '+esc(BN[b].name)+' for two corpora DataDecide also trained; showing the 10-task aggregate.</p>';
  var L=X.filter(function(x){return x.bench===bb}),cnt={agree:0,disagree:0,tie:0};L.forEach(function(x){cnt[x.dd[sz].verdict]++});
  var FNAME={c4:'C4',dolma:'Dolma','dclm-baseline':'DCLM-Baseline','fineweb-edu':'FineWeb-Edu',refinedweb:'RefinedWeb','fineweb-pro':'FineWeb-Pro'};
  var VI={agree:ic('ok','agree',OKC),disagree:ic('no','disagree',NOC),tie:ic('tie','tie within noise',TIEC)};
  var pairs={};L.forEach(function(x){var k=x.a+'|'+x.b;(pairs[k]=pairs[k]||[]).push(x)});
  var keys=Object.keys(pairs).sort(function(a,c){var f=function(k){return pairs[k].filter(function(x){return x.dd[sz].verdict==='disagree'}).length};return f(c)-f(a)||(a<c?-1:1)});
  var rows=keys.map(function(k){var xs=pairs[k],a=xs[0].a,c=xs[0].b,dis=xs.filter(function(x){return x.dd[sz].verdict==='disagree'}).length;
    return '<tr><td style="text-align:left">'+(dis?ic('warn',dis+' source(s) order this pair the other way',NOC):'')+'<b>'+FNAME[a]+'</b> vs <b>'+FNAME[c]+'</b></td><td class="num" title="DataDecide '+sz+' macro difference, mean of 3 seeds">'+(xs[0].dd[sz].d>0?'+':'')+f1(xs[0].dd[sz].d)+(xs[0].dd[sz].tie?' '+ic('tie','within seed noise',TIEC):'')+'</td><td style="white-space:normal">'+xs.map(function(x){return '<a href="'+paperLink(x.file,x.url)+'" title="'+esc(x.paper+' · '+x.setup+' · '+sizeTxt(x.params,x.tokens)+': '+FNAME[a]+' '+x.va+' vs '+FNAME[c]+' '+x.vb+' (difference '+(x.ext>0?'+':'')+x.ext+')')+'" style="text-decoration:none">'+VI[x.dd[sz].verdict]+'<small class="mut2">'+esc(Z.fmt.params(x.params))+'</small></a> '}).join('')+'</td></tr>'}).join('');
  var dis=L.filter(function(x){return x.dd[sz].verdict==='disagree'});
  var disTxt=dis.length?'<div class="box warn"><b>'+dis.length+' pair readings disagree</b> with DataDecide at '+sz+' (beyond seed noise on both sides): '+(function(){var u={};dis.forEach(function(x){u[FNAME[x.a]+' vs '+FNAME[x.b]]=(u[FNAME[x.a]+' vs '+FNAME[x.b]]||0)+1});return Object.keys(u).map(function(k){return esc(k)+' ('+u[k]+'x)'}).join(', ')})()+'. '+(bb==='macro'&&dis.some(function(x){return x.a==='c4'&&x.b==='dolma'})?'The persistent one is C4 vs Dolma: the DCLM paper ranks Dolma above C4 at every size, DataDecide ranks C4 above Dolma 1.7. Dolma 1.7 differs from the Dolma v1 DCLM trained, so the labels may hide a real corpus difference.':(bb==='macro'?'':'Single-benchmark readings at or near chance (MMLU below 7B) are noise: do not read them as disagreement.'))+'</div>':'';
  var ext=D.ext_rank.filter(function(e){return e.params<=3e9}).map(function(e){return '<div><h4><a href="'+paperLink(e.file,e.url)+'">'+esc((e.paper||'').slice(0,60))+'</a> · '+esc(e.setup.replace(/ \(.*$/,''))+'</h4><div class="mut2">'+esc(sizeTxt(e.params,e.tokens))+' · '+esc(e.measure)+(e.n_bench>1?' ('+e.n_bench+')':'')+'</div><table>'+e.rows.slice(0,6).map(function(r,i){return '<tr><td>'+(i+1)+'</td><td style="white-space:normal">'+(r.dataset_id!=null?'<a href="'+Z.link('dataset',r.dataset_id)+'">'+esc(r.label)+'</a>':esc(r.label))+(r.variant?' <span class="mut2">'+esc(r.variant.slice(0,40))+'</span>':'')+'</td><td class="num">'+r.value+'</td></tr>'}).join('')+'</table>'+(e.rows.length>6?'<div class="mut2">+'+(e.rows.length-6)+' more</div>':'')+'</div>'}).join('');
  var ctl=chips('DataDecide scale',[['150M','150M (our size)'],['1B','1B']],'xs',sz);
  return sec('Do other papers agree?','Every other equal-budget setup in the catalogue that trained at least two corpora DataDecide also trained, compared pair by pair on '+esc(BN[bb].name)+'. Each mark is one paper at one model size (hover: the numbers; click: the paper). Differences under '+(bb==='macro'?'0.3':'0.5')+' points in the other paper, or within 2 s.e. across the three DataDecide seeds, count as ties.',
    ctl+note+'<p>'+VI.agree+' '+cnt.agree+' agree &nbsp; '+VI.disagree+' '+cnt.disagree+' disagree &nbsp; '+VI.tie+' '+cnt.tie+' tie</p>'+disTxt+'<div class="tw"><table class="rt"><thead><tr><th>Pair (corpus A vs B)</th><th class="r">A−B in DataDecide '+sz+'</th><th>Other papers (model size)</th></tr></thead><tbody>'+rows+'</tbody></table></div>'+
    '<h3 class="h3">The same budgets as stand-alone rankings (≤3B parameters)</h3><p class="mut2" style="margin:0 0 6px">Scores are comparable only inside one card.</p><div class="ext">'+ext+'</div>','dr-xs');
}

/* ---------- 6. reality checks ---------- */
function checkSection(D){
  var ok=D.checks.filter(function(c){return c.ok}).length;
  return sec('Reality checks','Statements known from the DCLM, FineWeb and Dolma papers, tested against the DataDecide numbers on this page ('+ok+' of '+D.checks.length+' hold). A failing check is not hidden: it is either a real disagreement or a wrong assumption about a benchmark.',
    '<ul class="chk">'+D.checks.map(function(c){return '<li>'+(c.ok?ic('ok','holds',OKC):ic('no','does not hold',NOC))+esc(c.text)+' <span class="mut2">('+esc(c.detail)+') · '+esc(c.source)+'</span></li>'}).join('')+'</ul>','dr-checks');
}

/* ---------- 7. one corpus ---------- */
function cardSection(D){
  var l=ST.recipe,k=ridx(l);if(k<0)return '';var r=RC[k],sizes=SZ.map(function(s){return s.size});
  var head='<tr><th style="text-align:left">Benchmark</th>'+sizes.map(function(s){return '<th><a href="'+href({scale:s})+'">'+s+'</a></th>'}).join('')+'</tr>';
  var rows=D.benches.map(function(b){var rk={};return '<tr><th style="text-align:left"><a href="'+href({bench:b.key})+'">'+esc(b.name)+'</a></th>'+sizes.map(function(s){var x=D.scores[s][b.key][k],R=ranksOf(D,s,b.key)[k],p=1-(R-1)/(RC.length-1);return '<td style="background:color-mix(in srgb,var(--c1) '+Math.round(p*50)+'%,var(--panel))" title="'+esc(r.label+' · '+b.name+' · '+s+': '+f2(x[0])+' ± '+f2(x[1])+' (seeds '+x.slice(2,5).map(f2).join(', ')+'), rank '+R+' of '+RC.length)+'"><a href="'+href({scale:s,bench:b.key})+'">'+f1(x[0])+'<br><small>#'+R+'</small></a></td>'}).join('')+'</tr>'}).join('');
  return sec('Corpus card: '+esc(r.label),(r.variant?'Variant: '+esc(r.variant)+'. ':'')+(r.hf_id?'Dataset <code>'+esc(r.hf_id)+'</code>'+dsLink(r)+'. ':'Not a released dataset: a recipe inside the DataDecide suite. ')+'Mean of 3 seeds, rank among '+RC.length+' in small print; every cell opens that scale and benchmark in the ranking.'+(r.dataset_id==null?'':' <a href="'+Z.link('dcompare',r.dataset_id)+'">Compare in Compare datasets</a>.'),
    '<div class="tw"><table class="hm">'+head+rows+'</table></div><p><a href="'+href({recipe:''})+'">close card</a></p>','dr-card');
}

function render(el){
  css();el.innerHTML='<div class="dc dr"><section class="panel detail"><div class="empty">Loading…</div></section></div>';
  var P=Z.params().params;ST={};Object.keys(DEF).forEach(function(k){ST[k]=P[k]||DEF[k]});
  return load().then(function(D){prep(D);
    if(!BN[ST.bench])ST.bench='macro';if(!SIZE[ST.scale])ST.scale='150M';if(!D.da[ST.target])ST.target='1B';if(ST.metric!=='ll')ST.metric='acc';if(ST.xs!=='1B')ST.xs='150M';
    var intro='<section class="panel detail"><h2 class="sec" style="font-size:20px">Which corpus, at equal compute?</h2><p class="sec-sub">Same model, same training recipe and budget, only the data differs. '+RC.length+' corpora × '+SZ.length+' model scales (4M to 1B parameters) × 3 seeds from <a href="'+esc(D.paper.url||'#')+'" target="_blank" rel="noopener">DataDecide</a> ('+D.n_rows+' scores), the other published ablations next to them, and what it means for the v1 training mix (150M dense, ~25B tokens, <a href="'+Z.link('ablations')+'">all ablation setups</a> · <a href="'+Z.link('data')+'">Ablation ranking</a> · <a href="'+Z.link('recipe')+'">Recipe compare</a>). Jump to: <a href="#dr-pick" data-jump>pick a mix</a> · <a href="#dr-rank" data-jump>ranking</a> · <a href="#dr-ladder" data-jump>across scales</a> · <a href="#dr-da" data-jump>decision accuracy</a> · <a href="#dr-xs" data-jump>other papers</a> · <a href="#dr-checks" data-jump>reality checks</a></p></section>';
    var S={card:cardSection,pick:pickHtml,rank:rankSection,ladder:ladderSection,da:daSection,xs:xsSection,checks:checkSection},all=['card','pick','rank','ladder','da','xs','checks'];
    el.innerHTML='<div class="dc dr">'+intro+all.filter(function(k){return !ST.only||ST.only===k}).map(function(k){return S[k](D)}).join('')+'</div>';
    el.querySelectorAll('a[data-jump]').forEach(function(a){a.onclick=function(e){e.preventDefault();var t=el.querySelector(a.getAttribute('href'));if(t)t.scrollIntoView({behavior:'smooth'})}});
  }).catch(function(e){el.innerHTML='<div class="dc"><section class="panel detail"><div class="empty">Could not load the dataset ranking: '+esc(e.message)+'</div></section></div>'});
}
Z.view('datarank',{title:'Data at equal compute',nav:false,group:'datasets',render:render});
})();
