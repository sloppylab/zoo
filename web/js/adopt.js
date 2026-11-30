/* adopt.js: adoption share per period for every architecture idea. Shared by #/trends, #/feature/<facet>/<value> and #/idea/<slug>.
   Share = % of the registry's open models (those with a config) released in a half-year (or year) that have the idea, among models where that property
   is known, so a detector gap is never read as the idea fading. Rows come from seeds/arch_concepts.csv, detectors from Z.featMatch (same as the feature pages).
   Z.adopt.build(M,rows,by)  -> {P,tot,good,R[]}     R[i] = {r,hit,base,sh,s,t,first,last,peak,key}
   Z.adopt.one(row,by)       -> Promise of the R entry for one concept (feature and idea pages)
   Z.adopt.canon(R)/fading(R)-> lists;  Z.adopt.succession(ctx) -> html of the family charts;  Z.adopt.chart(x,ctx) -> compact per-period bar chart html */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc,A=Z.adopt={};
var START='2023',FEW=8,FEW_KNOWN=5;
A.START=START;A.FEW=FEW;
/* value pairs that only restate another row (complements, duplicates) or are the same for every model */
A.HIDE={'moe/no':1,'engram/no':1,'ffn/dense':1,'ffn/moe':1,'moe/yes':1,'arch/dense':1,'class/transformer':1,'class/hybrid':1,
  'paradigm/decoder_only':1,'paradigm/encoder_decoder':1,'wfmt/safetensors':1,'block/attention':1,'tie/untied':1};
A.TRAJ={rising:['Rising','var(--c2)','Share in the last two periods is well above its earlier share and still growing'],
  standard:['Standard','var(--c1)','In at least half of recent models'],
  fading:['Fading','var(--c4)','Recent share is at most half of its peak'],
  steady:['Steady','var(--mute)','Neither rising nor fading'],
  niche:['Niche','var(--mute)','Never above 15% of models'],
  none:['Not seen','var(--mute)','No model in these periods']};
A.ORDER=['rising','standard','fading','steady','niche','none'];
A.periodOf=function(rel,by){
  if(!rel||!/^\d{4}-\d{2}/.test(rel))return null;
  var y=rel.slice(0,4),m=+rel.slice(5,7);
  return by==='year'?y:y+(m<=6?' H1':' H2')};
A.range=function(p,by){   /* f.rel range for the models list */
  var y=p.slice(0,4);
  if(by==='year')return y+'-01..'+y+'-12';
  return p.slice(5)==='H1'?y+'-01..'+y+'-06':y+'-07..'+y+'-12'};
A.trajectory=function(s){   /* s: shares (0..100) of the periods with enough models, oldest first */
  if(!s.length)return 'none';
  var peak=Math.max.apply(null,s);if(peak<2)return 'none';
  var k=Math.min(2,s.length),last=s.slice(-k).reduce(function(a,b){return a+b},0)/k;
  var early=s.slice(0,-k),prior=early.length?early.reduce(function(a,b){return a+b},0)/early.length:0;
  if(last>=50&&!(peak>=70&&last<=peak*0.6))return 'standard';
  if(peak>=15&&last<=peak*0.5)return 'fading';
  if(last>=5&&last>=prior*1.5+3&&s[s.length-1]>=s[s.length-2||0]-2)return 'rising';
  if(peak<15)return 'niche';
  return 'steady'};
A.spark=function(s,col){
  if(s.length<2)return '';
  var W=70,H=18,n=s.length,pts=s.map(function(v,i){return (i*(W-2)/(n-1)+1).toFixed(1)+','+(H-1-(H-2)*v/100).toFixed(1)}).join(' ');
  return '<svg width="'+W+'" height="'+H+'" viewBox="0 0 '+W+' '+H+'" aria-hidden="true"><polyline points="'+pts+'" fill="none" stroke="'+col+'" stroke-width="1.5"/></svg>'};
A.models=function(cat){return cat.models.filter(function(m){return m.params&&m.params.length})};
var KN={};
function knownFn(M,facet){   /* a category facet with 2+ values counts only models whose value was detected; yes-only facets use all models */
  var k=facet+'|'+M.length;if(k in KN)return KN[k];
  var d=Z.facet.fields[facet],f=null;
  if(d&&d.kind==='cat'){var vs={};M.forEach(function(m){try{d.get(m).forEach(function(v){vs[v]=1})}catch(e){}});
    if(Object.keys(vs).length>=2)f=function(m){try{return d.get(m).length>0}catch(e){return false}}}
  return KN[k]=f}
/* periods of a model list: {P all, tot{p:[models]}, good (>=FEW models)} */
A.periods=function(M,by,few){
  var tot={};M.forEach(function(m){var p=A.periodOf(m.rel,by);if(p&&p>=START)(tot[p]=tot[p]||[]).push(m)});
  var P=Object.keys(tot).sort();return {P:P,tot:tot,good:P.filter(function(p){return tot[p].length>=(few||FEW)}),by:by}};
/* series of one matcher over the periods: base = models where known */
A.series=function(PD,known,mt){
  var hit={},base={},sh={};
  PD.P.forEach(function(p){base[p]=known?PD.tot[p].filter(known):PD.tot[p];
    hit[p]=base[p].filter(function(m){try{return mt(m)}catch(e){return false}}).length;sh[p]=base[p].length?hit[p]/base[p].length*100:0});
  var s=PD.good.map(function(p){return sh[p]}),first=null;PD.P.forEach(function(p){if(first==null&&hit[p])first=p});
  return {hit:hit,base:base,sh:sh,s:s,t:A.trajectory(s),first:first,last:s.length?s[s.length-1]:0,peak:s.length?Math.max.apply(null,s):0}};
A.build=function(M,rows,by,opt){
  opt=opt||{};var PD=A.periods(M,by),R=[];
  rows.forEach(function(r){
    var key=r.facet+'/'+r.value;if(!opt.all&&A.HIDE[key])return;if(opt.grp&&r.group!==opt.grp)return;
    var mt=Z.featMatch(r.facet,r.value);if(!mt)return;
    var x=A.series(PD,knownFn(M,r.facet),mt);x.r=r;x.key=key;R.push(x)});
  PD.R=R;return PD};
A.one=function(row,by){
  by=by||'half';
  return Promise.all([Z.data.catalog()]).then(function(a){
    var M=A.models(a[0]),mt=Z.featMatch(row.facet,row.value);if(!mt)return null;
    var PD=A.periods(M,by),x=A.series(PD,knownFn(M,row.facet),mt);x.r=row;x.key=row.facet+'/'+row.value;x.PD=PD;return x})};
/* the modern canon: ideas in at least half of the last full-enough period's models; fading: recent share at most half of the peak */
A.canon=function(PD){
  var lp=PD.good[PD.good.length-1];if(!lp)return [];
  return PD.R.filter(function(x){return x.sh[lp]>=50&&x.base[lp].length>=FEW_KNOWN}).sort(function(a,b){return b.sh[lp]-a.sh[lp]})};
A.fading=function(PD){
  return PD.R.filter(function(x){return x.t==='fading'||(x.peak>=50&&x.last<=x.peak*0.6&&x.t!=='standard')}).sort(function(a,b){return (b.peak-b.last)-(a.peak-a.last)})};
A.link=function(r,PD,p){var o={};o['f.'+r.facet]=Z.facet.raw?Z.facet.raw(r.facet,r.value):r.value;o['f.rel']=A.range(p,PD.by);return Z.link('models','',o)};
A.pct=function(v){return v>=0.5?Math.round(v)+'%':(v>0?'<1%':'0%')};

/* compact bar chart: share per period, bars link to the models of that period */
A.chart=function(x,PD,o){
  o=o||{};var P=PD.P;if(!P.length)return '';
  var W=o.w||420,H=o.h||96,L=26,B=16,T=6,bw=(W-L-2)/P.length,s='<svg viewBox="0 0 '+W+' '+H+'" role="img" aria-label="Share of new open models with this idea per '+(PD.by==='year'?'year':'half-year')+'" style="width:100%;max-width:'+W+'px;height:auto">';
  [0,50,100].forEach(function(v){var y=T+(H-T-B)*(1-v/100);s+='<line x1="'+L+'" x2="'+(W-2)+'" y1="'+y+'" y2="'+y+'" stroke="var(--line)"/><text x="'+(L-3)+'" y="'+(y+3)+'" font-size="9" text-anchor="end" fill="var(--mute)">'+v+'%</text>'});
  P.forEach(function(p,i){
    var n=x.base[p].length,v=x.sh[p],h=(H-T-B)*v/100,xx=L+i*bw,few=PD.tot[p].length<FEW;
    var tip=p+': '+x.hit[p]+' of '+n+' models'+(few?' (few models: noisy)':'');
    if(n)s+='<a href="'+esc(A.link(x.r,PD,p))+'"><rect x="'+(xx+1).toFixed(1)+'" y="'+(H-B-h).toFixed(1)+'" width="'+Math.max(1,bw-2).toFixed(1)+'" height="'+Math.max(h,1).toFixed(1)+'" fill="var(--c1)"'+(few?' opacity=".4"':'')+'><title>'+esc(tip)+'</title></rect></a>';
    if(P.length<=12||i%2===0)s+='<text x="'+(xx+bw/2).toFixed(1)+'" y="'+(H-3)+'" font-size="8" text-anchor="middle" fill="var(--mute)">'+esc(PD.by==='year'?p.slice(2):p.slice(2,4)+(p.slice(5)==='H1'?'a':'b'))+'</text>'});
  return s+'</svg>'};
/* a whole "Adoption per period" panel body for a feature/idea page */
A.panel=function(x,PD){
  var T=A.TRAJ[x.t],last=PD.good[PD.good.length-1],lp=PD.P[PD.P.length-1];
  var h='<p style="margin:0 0 6px"><span style="color:'+T[1]+';font-weight:600" title="'+esc(T[2])+'">'+T[0]+'</span>'+
    (last?' · '+A.pct(x.sh[last])+' of new open models in '+esc(last)+' ('+x.hit[last]+' of '+x.base[last].length+')':'')+
    (x.peak>0?' · peak '+A.pct(x.peak)+(x.first?' · first seen '+esc(x.first):''):'')+'</p>'+A.chart(x,PD)+
    '<div style="font-size:12px;color:var(--mute)">Bars: share of open models released in each half-year (a = H1, b = H2) that have it, among models where the property is known. Faded bars: fewer than '+FEW+' models in that period. '+
    '<a href="'+esc(Z.link('trends'))+'">All ideas on Trends</a></div>';
  return h};

/* ---------- succession families ---------- */
function fm(facet,vals){return function(m){try{return Z.facet.match(m,facet,vals)}catch(e){return false}}}
function stageText(m){return (m.stages||[]).map(function(s){return (s.name||'')+' '+(s.objective||'')})}
function postKind(m){   /* highest post-training method recorded, or null when no post-training stage is recorded */
  var st=m.stages||[],has=function(n){return st.some(function(s){return s.name===n})};
  var rl=st.filter(function(s){return s.name==='rlvr'||/\bRL(VR|HF)?\b/.test(s.objective||'')});
  if(!rl.length&&!has('sft')&&!has('dpo'))return null;
  if(rl.some(function(s){return /GRPO|DAPO|RLOO|CISPO|verifiable|RLVR/i.test((s.objective||'')+' '+s.name)}))return 'grpo';
  if(rl.length||st.some(function(s){return /\bPPO\b|RLHF/.test(s.objective||'')}))return 'ppo';
  if(has('dpo')||st.some(function(s){return /\bDPO\b|preference/i.test(s.objective||'')}))return 'dpo';
  return 'sft'}
function optKind(m){
  var o=(m.stages||[]).map(function(s){return s.optimizer}).filter(Boolean).join(' ');
  if(!o)return null;
  if(/muon/i.test(o))return 'muon';if(/ademamix/i.test(o))return 'ademamix';if(/adamw/i.test(o))return 'adamw';if(/adam/i.test(o))return 'adam';return 'other'}
/* kind 'stack': exclusive items, the remainder is "other"; 'lines': items may overlap */
A.FAMILIES=[
 {id:'act',title:'Activation',kind:'stack',facet:'act',note:'SiLU in a gated MLP is SwiGLU, the usual modern choice; GELU is the GPT-2 and BERT era default.',
  items:[{l:'GELU',f:'act',v:'gelu,gelu_pytorch_tanh,gelu_new,gelu_fast'},{l:'SiLU (SwiGLU)',f:'act',v:'silu,swigluoai,situ'},{l:'ReLU family',f:'act',v:'relu,relu2'},{l:'xIELU',f:'act',v:'xielu'}]},
 {id:'attn',title:'Attention',kind:'stack',facet:'attn',note:'Multi-head to grouped-query to latent attention. Sliding-window, linear and state-space layers are mixed in by hybrids and shown on their own rows in the table.',
  items:[{l:'MHA',f:'attn',v:'MHA'},{l:'MQA',f:'attn',v:'MQA'},{l:'GQA',f:'attn',v:'GQA'},{l:'MLA',f:'attn',v:'MLA'}]},
 {id:'norm',title:'Normalisation',kind:'stack',facet:'norm',note:'LayerNorm to RMSNorm.',
  items:[{l:'LayerNorm',f:'norm',v:'LayerNorm'},{l:'RMSNorm',f:'norm',v:'RMSNorm'}]},
 {id:'pos',title:'Position encoding',kind:'lines',facet:'pos',note:'Rotary embeddings took over; a model can show several (RoPE plus a context-extension scheme), so lines do not add up to 100%.',
  items:[{l:'RoPE',f:'pos',v:'RoPE'},{l:'partial RoPE',f:'pos',v:'partial RoPE'},{l:'M-RoPE',f:'pos',v:'M-RoPE'},{l:'YaRN / LongRoPE / Llama3 scaling',f:'pos',v:'YaRN,LongRoPE,Llama3 scaling'},{l:'NoPE',f:'pos',v:'NoPE'},{l:'ALiBi',f:'pos',v:'ALiBi'}]},
 {id:'moe',title:'Dense or mixture of experts',kind:'stack',facet:'ffn',note:'Dense to MoE.',
  items:[{l:'Dense',f:'ffn',v:'dense'},{l:'MoE',f:'ffn',v:'moe'}]},
 {id:'moed',title:'MoE routing',kind:'stack',facet:'router',note:'Among MoE models whose router scoring is recorded. Softmax is the original; sigmoid and sqrt-softplus came with DeepSeek-V3 style routers.',
  known:function(m){try{return Z.facet.fields.router.get(m).length>0}catch(e){return false}},
  items:[{l:'Sigmoid',f:'router',v:'sigmoid'},{l:'sqrt-softplus',f:'router',v:'sqrtsoftplus'}]},
 {id:'opt',title:'Optimizer (where known)',kind:'stack',few:FEW_KNOWN,note:'From the training stages recorded in the registry (about 90 models); AdamW is most of it, so read small shares with care.',
  known:function(m){return optKind(m)!=null},
  items:[{l:'AdamW',fn:function(m){return optKind(m)==='adamw'}},{l:'Adam',fn:function(m){return optKind(m)==='adam'}},{l:'Muon',fn:function(m){return optKind(m)==='muon'}},{l:'AdEMAMix',fn:function(m){return optKind(m)==='ademamix'}}]},
 {id:'post',title:'Post-training objective (where known)',kind:'stack',few:FEW_KNOWN,note:'Highest method recorded among models with a documented post-training stage: SFT only, then preference (DPO), then RL (PPO / RLHF style), then GRPO-style RL with verifiable rewards. Few models document this, so periods are noisy.',
  known:function(m){return postKind(m)!=null},
  items:[{l:'SFT only',fn:function(m){return postKind(m)==='sft'}},{l:'DPO',fn:function(m){return postKind(m)==='dpo'}},{l:'PPO / RLHF',fn:function(m){return postKind(m)==='ppo'}},{l:'GRPO / RLVR',fn:function(m){return postKind(m)==='grpo'}}]}];
var COL=['var(--c1)','var(--c2)','var(--c3)','var(--c4)','var(--c5)','var(--c6)'],OTHER='var(--line)';
function famData(M,fam,by){
  var PD=A.periods(M,by,fam.few),known=fam.known||knownFn(M,fam.facet),items=fam.items.map(function(it,i){
    var mt=it.fn||fm(it.f,it.v),x=A.series(PD,known,mt);x.it=it;x.col=COL[i%COL.length];return x});
  var other={};PD.P.forEach(function(p){var sum=0;items.forEach(function(x){sum+=x.sh[p]});other[p]=fam.kind==='stack'?Math.max(0,100-sum):0});
  return {PD:PD,items:items,other:other,fam:fam,known:known}}
function famSvg(d,by){
  var PD=d.PD,P=PD.P,fam=d.fam,W=560,H=170,L=30,B=18,T=8,bw=(W-L-2)/Math.max(1,P.length),iw=W-L-2,ih=H-T-B;
  var s='<svg viewBox="0 0 '+W+' '+H+'" role="img" aria-label="'+esc(fam.title)+' by '+(by==='year'?'year':'half-year')+'" style="width:100%;max-width:'+W+'px;height:auto">';
  [0,50,100].forEach(function(v){var y=T+ih*(1-v/100);s+='<line x1="'+L+'" x2="'+(W-2)+'" y1="'+y+'" y2="'+y+'" stroke="var(--line)"/><text x="'+(L-3)+'" y="'+(y+3)+'" font-size="9" text-anchor="end" fill="var(--mute)">'+v+'%</text>'});
  if(fam.kind==='stack'){
    P.forEach(function(p,i){
      var n=d.items[0].base[p].length,few=PD.tot[p].length<(fam.few||FEW),x0=L+i*bw,y=T+ih;if(!n)return;
      var segs=d.items.map(function(x){return {v:x.sh[p],c:x.col,t:x.it.l,x:x}}).concat([{v:d.other[p],c:OTHER,t:'other / not listed'}]);
      segs.forEach(function(g){
        if(g.v<=0)return;var h=ih*g.v/100;y-=h;
        var tip=p+' · '+g.t+': '+Math.round(g.v)+'% of '+n+' models'+(few?' (few models: noisy)':''),href=g.x&&g.x.it.f?A.link({facet:g.x.it.f,value:g.x.it.v},PD,p):Z.link('models','',{'f.rel':A.range(p,by)});
        s+='<a href="'+esc(href)+'"><rect x="'+(x0+1).toFixed(1)+'" y="'+y.toFixed(1)+'" width="'+Math.max(1,bw-2).toFixed(1)+'" height="'+h.toFixed(1)+'" fill="'+g.c+'"'+(few?' opacity=".4"':'')+'><title>'+esc(tip)+'</title></rect></a>'})})}
  else{
    d.items.forEach(function(x){
      var pts=P.filter(function(p){return x.base[p].length}).map(function(p){var i=P.indexOf(p);return {x:L+i*bw+bw/2,y:T+ih*(1-x.sh[p]/100),p:p}});
      if(pts.length>1)s+='<polyline points="'+pts.map(function(q){return q.x.toFixed(1)+','+q.y.toFixed(1)}).join(' ')+'" fill="none" stroke="'+x.col+'" stroke-width="1.8"/>';
      pts.forEach(function(q){var few=PD.tot[q.p].length<FEW;s+='<a href="'+esc(A.link({facet:x.it.f,value:x.it.v},PD,q.p))+'"><circle cx="'+q.x.toFixed(1)+'" cy="'+q.y.toFixed(1)+'" r="3.2" fill="'+x.col+'"'+(few?' opacity=".4"':'')+'><title>'+esc(q.p+' · '+x.it.l+': '+Math.round(x.sh[q.p])+'% ('+x.hit[q.p]+' of '+x.base[q.p].length+')')+'</title></circle></a>'})})}
  P.forEach(function(p,i){if(P.length<=12||i%2===0)s+='<text x="'+(L+i*bw+bw/2).toFixed(1)+'" y="'+(H-4)+'" font-size="9" text-anchor="middle" fill="var(--mute)">'+esc(by==='year'?p.slice(2):p.slice(2,4)+(p.slice(5)==='H1'?'a':'b'))+'</text>'});
  return s+'</svg>'}
function famCard(d,by){
  var fam=d.fam,PD=d.PD,lastP=PD.good[PD.good.length-1];
  var leg=d.items.map(function(x){
    var pk=null;PD.good.forEach(function(p){if(pk==null||x.sh[p]>x.sh[pk])pk=p});
    var name=x.it.f?'<a href="'+esc(Z.featLink(x.it.f,x.it.v.split(',')[0]))+'">'+esc(x.it.l)+'</a>':esc(x.it.l);
    return '<tr><td><span style="display:inline-block;width:10px;height:10px;border-radius:2px;background:'+x.col+'"></span> '+name+'</td>'+
      '<td class="r">'+(pk&&x.sh[pk]>0?A.pct(x.sh[pk])+' <small style="color:var(--mute)">'+esc(pk)+'</small>':'·')+'</td>'+
      '<td class="r">'+(lastP?A.pct(x.sh[lastP]):'·')+'</td></tr>'}).join('');
  var n=lastP?d.items[0].base[lastP].length:0;
  return '<section class="panel detail" style="margin-top:10px"><h3 class="h3">'+esc(fam.title)+' <small>'+(fam.kind==='stack'?'share of new open models, stacked':'share of new open models per idea')+
    (lastP?' · latest '+esc(lastP)+', '+n+' models where known':'')+'</small></h3>'+
    '<div style="display:flex;flex-wrap:wrap;gap:16px;align-items:flex-start"><div style="flex:1 1 380px;min-width:0">'+famSvg(d,by)+'</div>'+
    '<div class="tw" style="flex:0 0 auto;max-width:100%"><table><thead><tr><th>Idea</th><th class="r">Peak</th><th class="r">Latest</th></tr></thead><tbody>'+leg+
    (fam.kind==='stack'?'<tr><td><span style="display:inline-block;width:10px;height:10px;border-radius:2px;background:'+OTHER+'"></span> other</td><td></td><td class="r">'+(lastP?A.pct(d.other[lastP]):'·')+'</td></tr>':'')+'</tbody></table></div></div>'+
    '<p style="font-size:12px;color:var(--mute);margin:6px 0 0;max-width:110ch">'+esc(fam.note)+'</p></section>'}
A.succession=function(M,by){return A.FAMILIES.map(function(f){return famCard(famData(M,f,by),by)}).join('')};
A.famData=function(M,id,by){var f=A.FAMILIES.filter(function(x){return x.id===id})[0];return f?famData(M,f,by):null};
})();
