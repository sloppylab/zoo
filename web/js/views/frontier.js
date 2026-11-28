/* frontier.js: best model at each size on one benchmark, and who sits above the curve.
   Route: #/frontier?bench=<name>&x=params|active|release&max=<params>&src=all|independent&open=all|open */
(function(){
var Z=window.Z,esc=Z.esc;
var MIN_MODELS=8,MIN_POINTS=5;
var XS=[['params','Total parameters'],['active','Active parameters'],['release','Release date']];
var MAXS=[['','All sizes'],['70e9','≤ 70B'],['10e9','≤ 10B'],['1e9','≤ 1B']];
var OPEN_NAME={open:'open',weights:'open weights',closed:'closed'};

function openClass(m){
  if(m.cls==='fully_open'||m.cls==='open_science')return 'open';
  if(m.cls==='proprietary'||!m.cls)return 'closed';
  return 'weights';
}
function median(a){var s=a.slice().sort(function(x,y){return x-y}),n=s.length;return n%2?s[(n-1)/2]:(s[n/2-1]+s[n/2])/2}
function f1(x){return Z.f1(x)}
function yearFrac(d){var t=Date.parse(d);if(isNaN(t))return null;var y=new Date(t).getUTCFullYear(),a=Date.UTC(y,0,1),b=Date.UTC(y+1,0,1);return y-2000+(t-a)/(b-a)}

/* usable results of a benchmark per model (numeric, not a mirrored copy) */
function results(m,bench){return (m.evals||[]).filter(function(e){return e.bench===bench&&e.v!=null&&!isNaN(e.v)&&!e.mir})}
function isIndep(e){return e.kind&&e.kind!=='self_reported'}

/* benchmark index: name -> {n, cat} counted over models with at least one numeric, non-mirrored result */
function benchIndex(models){
  var B={};
  models.forEach(function(m){
    var seen={};
    (m.evals||[]).forEach(function(e){
      if(e.v==null||isNaN(e.v)||e.mir)return;
      var b=B[e.bench]||(B[e.bench]={name:e.bench,n:0,cats:{}});
      if(!seen[e.bench]){seen[e.bench]=1;b.n++}
      if(e.cat)b.cats[e.cat]=(b.cats[e.cat]||0)+1;
    });
  });
  return Object.keys(B).map(function(k){
    var b=B[k],c=Object.keys(b.cats).sort(function(x,y){return b.cats[y]-b.cats[x]})[0];
    b.cat=c||'uncategorised';return b;
  });
}

/* one point per model */
function pickValue(rs){
  var ind=rs.filter(isIndep),pool=ind.length?ind:rs,vals=pool.map(function(e){return e.v}),all=rs.map(function(e){return e.v});
  var v=pool.length===1?pool[0].v:median(vals);
  return {v:v,indep:ind.length>0,nInd:ind.length,n:rs.length,spread:Math.max.apply(null,all)-Math.min.apply(null,all),
    src:pool.length===1?(pool[0].src||pool[0].kind):'median of '+pool.length+(ind.length?' independent':' self-reported'),pool:pool};
}

function buildPoints(models,P){
  var out=[],drop={noX:0,noSize:0,open:0,src:0,max:0};
  models.forEach(function(m){
    var rs=results(m,P.bench);if(!rs.length)return;
    if(P.src==='independent'&&!rs.some(isIndep)){drop.src++;return}
    if(P.open==='open'&&openClass(m)==='closed'){drop.open++;return}
    if(P.max&&!(m.ptot>0&&m.ptot<=P.max)){if(m.ptot>0)drop.max++;else drop.noSize++;return}
    var x=P.x==='release'?yearFrac(m.rel):P.x==='active'?m.active:m.ptot;
    if(x==null||!(x>0)){drop.noX++;return}
    var size=P.x==='active'?m.active:m.ptot;
    var pv=pickValue(rs);
    out.push({m:m,x:x,size:size>0?size:null,y:pv.v,pv:pv,cls:openClass(m)});
  });
  return {pts:out,drop:drop};
}

/* Pareto set: higher score than every point at a smaller (or equal) x; for release date, "best so far" */
function pareto(pts){
  var s=pts.slice().sort(function(a,b){return a.x-b.x||b.y-a.y}),best=-Infinity,f=[];
  s.forEach(function(p){if(p.y>best){f.push(p);best=p.y}});
  return f;
}
/* OLS of score on log10(size) */
function fit(pts){
  var d=pts.filter(function(p){return p.size>0});if(d.length<MIN_POINTS)return null;
  var xs=d.map(function(p){return Math.log10(p.size)}),ys=d.map(function(p){return p.y}),n=d.length;
  var mx=xs.reduce(function(a,b){return a+b},0)/n,my=ys.reduce(function(a,b){return a+b},0)/n,sxx=0,sxy=0,syy=0;
  for(var i=0;i<n;i++){sxx+=(xs[i]-mx)*(xs[i]-mx);sxy+=(xs[i]-mx)*(ys[i]-my);syy+=(ys[i]-my)*(ys[i]-my)}
  if(sxx<=0||syy<=0)return null;
  var b=sxy/sxx,a=my-b*mx,r2=sxy*sxy/(sxx*syy);
  return {a:a,b:b,r2:r2,n:n,rows:d.map(function(p,i){var pr=a+b*xs[i];return {p:p,pred:pr,res:p.y-pr}})};
}

function tipLabel(p){
  var pv=p.pv,s=p.m.name||p.m.slug;
  s+=pv.n===1?' · 1 result ('+(pv.indep?'independent':'self-reported')+')':' · '+(pv.indep?'independent':'self-reported')+' value, '+pv.n+' results, spread '+f1(pv.spread)+' pts';
  if(pv.indep&&pv.nInd>1)s+=' (median of '+pv.nInd+' independent)';
  else if(!pv.indep&&pv.n>1)s+=' (median)';
  return s+' · '+OPEN_NAME[p.cls];
}

function kindCell(pv){
  return '<span class="pill '+(pv.indep?'p-open':'p-na')+'" title="'+esc(pv.indep?'at least one independent result exists; the independent one is used':'only self-reported results exist')+'">'+(pv.indep?'independent':'self-reported')+'</span> <small style="color:var(--mute)">'+(pv.src.indexOf('median')===0?esc(pv.src):Z.srcHtml(pv.src))+(pv.n>1?' · '+pv.n+' results, spread '+f1(pv.spread)+' pts':'')+'</small>';
}
function sizeCell(m,x){
  var a=Z.fmt.params(m.ptot);
  if(x==='active')return Z.fmt.params(m.active)+' <small style="color:var(--mute)">of '+a+'</small>';
  return a;
}
function modelLink(m){return '<a href="'+Z.link('model',m.slug+'/ov')+'">'+esc(m.name||m.slug)+'</a>'}
function openCell(c,link){var t=dot(c)+OPEN_NAME[c];return c==='open'?'<a href="'+link({open:'open'})+'" title="Plot only fully open and open-science models">'+t+'</a>':t}
function dot(c){return '<i style="display:inline-block;width:9px;height:9px;border-radius:50%;margin-right:6px;background:var(--'+c+')"></i>'}

function render(el,arg,Q){
  return Z.data.catalog().then(function(CAT){
    var models=CAT.models,idx=benchIndex(models).filter(function(b){return b.n>=MIN_MODELS});
    if(!idx.length){el.innerHTML='<section class="panel detail"><h2>Frontier</h2><div class="empty">No benchmark has '+MIN_MODELS+' or more models with a numeric result yet.</div></section>';return}
    idx.sort(function(a,b){return b.n-a.n||a.name.localeCompare(b.name)});
    var cur=idx.filter(function(b){return b.name===Q.bench})[0]||idx[0];
    var P={bench:cur.name,x:XS.some(function(o){return o[0]===Q.x})?Q.x:'params',max:+Q.max>0?+Q.max:0,
      src:Q.src==='independent'?'independent':'all',open:Q.open==='open'?'open':'all'};
    var lens=P.max>0&&P.max<=1e9;
    function link(patch){
      var o={bench:P.bench===idx[0].name?'':P.bench,x:P.x==='params'?'':P.x,max:P.max?String(P.max):'',src:P.src==='all'?'':P.src,open:P.open==='all'?'':P.open};
      Object.keys(patch).forEach(function(k){o[k]=patch[k]});
      /* keep bench explicit when the user picked it, so the link is stable if the leader changes */
      if(patch.bench!==undefined||Q.bench)o.bench=patch.bench!==undefined?patch.bench:Q.bench;
      return Z.link('frontier','',o);
    }
    var R=buildPoints(models,P),pts=R.pts,thin=pts.length<MIN_POINTS;

    /* controls */
    var groups={};idx.forEach(function(b){(groups[b.cat]=groups[b.cat]||[]).push(b)});
    var gk=Object.keys(groups).sort(function(a,b){return a==='uncategorised'?1:b==='uncategorised'?-1:a.localeCompare(b)});
    var benchSel='<select id="fb" aria-label="Benchmark">'+gk.map(function(g){return '<optgroup label="'+esc(g)+'">'+groups[g].map(function(b){return '<option value="'+esc(b.name)+'"'+(b.name===P.bench?' selected':'')+'>'+esc(b.name)+' (n='+b.n+')</option>'}).join('')+'</optgroup>'}).join('')+'</select>';
    function sel(id,label,opts,val){return '<label class="fctl"><span>'+label+'</span><select id="'+id+'" aria-label="'+label+'">'+opts.map(function(o){return '<option value="'+o[0]+'"'+(String(o[0])===String(val)?' selected':'')+'>'+o[1]+'</option>'}).join('')+'</select></label>'}
    var h='<style>.fbar{display:flex;flex-wrap:wrap;gap:10px;align-items:flex-end;margin:10px 0}.fctl{display:flex;flex-direction:column;gap:3px;font-size:12px;color:var(--mute);min-width:150px}.fctl.wide{min-width:260px;flex:1 1 260px}.fctl select{width:100%}.fnote{color:var(--mute);font-size:12px;max-width:95ch;margin:6px 0}.fkey{display:flex;gap:14px;flex-wrap:wrap;font-size:12px;color:var(--mute);margin:6px 0}</style>';
    h+='<section class="panel detail"><h2>Frontier: score against size</h2><p style="color:var(--mute);max-width:85ch">Pick a benchmark to see the best model at each size and which models sit above the curve. One point per model. Where a model has several results, the independent one is used first, otherwise the median; the tooltip says which and how far the results spread. Scores of different harnesses or reasoning effort can be mixed in one benchmark: check the source column.</p>';
    h+='<div class="fbar"><label class="fctl wide"><span>Benchmark (models with a result)</span>'+benchSel+'</label>'+
      sel('fx','Size axis',XS,P.x)+sel('fm','Max size (total params)',MAXS,P.max?String(P.max).replace(/0{9}$/,'e9'):'')+
      sel('fs','Source',[['all','All sources'],['independent','Independent only']],P.src)+
      sel('fo','Openness',[['all','All models'],['open','Open weights and better']],P.open)+
      '<button class="chip" id="lens" aria-pressed="'+lens+'" title="Models up to 1B parameters, with the benchmark\'s random baseline when known">Small-model lens (≤1B)</button></div>';
    h+='<div class="stats"><div class="stat"><b>'+pts.length+'</b><span>models plotted</span></div><div class="stat"><b>'+cur.n+'</b><span>models with any result</span></div><div class="stat"><b>'+pts.filter(function(p){return p.pv.indep}).length+'</b><span>of them with an independent result</span></div></div>';
    var dropped=[];
    if(R.drop.noX)dropped.push(R.drop.noX+' without '+(P.x==='release'?'a release date':P.x==='active'?'active-parameter data':'a parameter count'));
    if(R.drop.noSize)dropped.push(R.drop.noSize+' without a parameter count (cannot apply the size limit)');
    if(R.drop.max)dropped.push(R.drop.max+' above the size limit');
    if(R.drop.src)dropped.push(R.drop.src+' with no independent result');
    if(R.drop.open)dropped.push(R.drop.open+' closed');
    if(dropped.length)h+='<p class="fnote">Not plotted: '+dropped.join('; ')+'. Models with missing data are left out, never set to zero.</p>';
    h+='<div id="fchart"></div>';
    h+='<div class="fkey">'+['open','weights','closed'].map(function(c){return '<span>'+dot(c)+OPEN_NAME[c]+'</span>'}).join('')+'<span>Line = best score so far from small to large'+(P.x==='release'?' (by date)':'')+'. Open = fully open or open science; open weights = weights public; closed = API only.</span></div>';
    if(lens)h+='<p class="fnote"><b>Small-model lens:</b> random baseline for '+esc(P.bench)+': <b>baseline unknown</b> (the registry records no chance level for benchmarks, so none is drawn).</p>';
    h+='<div id="fempty"></div>';
    h+='<div id="ftables"></div></section>';
    el.innerHTML=h;

    /* wiring */
    function nav(patch){location.hash=link(patch)}
    el.querySelector('#fb').onchange=function(e){nav({bench:e.target.value})};
    el.querySelector('#fx').onchange=function(e){nav({x:e.target.value==='params'?'':e.target.value})};
    el.querySelector('#fm').onchange=function(e){nav({max:e.target.value?String(Math.round(+e.target.value)):''})};
    el.querySelector('#fs').onchange=function(e){nav({src:e.target.value==='all'?'':e.target.value})};
    el.querySelector('#fo').onchange=function(e){nav({open:e.target.value==='all'?'':e.target.value})};
    el.querySelector('#lens').onclick=function(){nav({max:lens?'':'1000000000'})};

    var xl={params:'Total parameters (log scale)',active:'Active parameters (log scale)',release:'Release date (years since 2000: 26.5 = mid-2026)'}[P.x];
    var ch=el.querySelector('#fchart');
    if(thin){
      el.querySelector('#fempty').innerHTML='<div class="empty">Only '+pts.length+' point'+(pts.length===1?'':'s')+' after the filters (at least '+MIN_POINTS+' are needed for a frontier and a fit). Loosen a filter: '+
        [P.max?'<a href="'+link({max:''})+'">all sizes</a>':'',P.src==='independent'?'<a href="'+link({src:''})+'">all sources</a>':'',P.open==='open'?'<a href="'+link({open:''})+'">all models</a>':'',P.x!=='params'?'<a href="'+link({x:''})+'">total parameters</a>':'','or pick a benchmark with more models'].filter(Boolean).join(', ')+'.</div>';
    }
    if(!pts.length){ch.innerHTML='<div class="empty">No models to plot: no model has a numeric, non-copied result on '+esc(P.bench)+' that passes the filters above. Loosen the source, openness or size filter.</div>';return}
    Z.chart.scatter(ch,{points:pts.map(function(p){return {x:p.x,y:p.y,label:p.m.name||p.m.slug,title:tipLabel(p),color:p.cls,href:Z.link('model',p.m.slug+'/ov')}}),
      xLog:P.x!=='release',xLabel:xl,yLabel:P.bench+' (score)',frontier:true,height:420});

    /* tables */
    var F=pareto(pts),fr=thin?null:fit(pts),t='';
    t+='<h3 class="h3">Frontier models <small>n='+F.length+' of '+pts.length+': nothing scores higher at a smaller '+(P.x==='release'?'release date':'size')+'</small></h3>'+Z.sx('The Pareto set: a model is listed only if every smaller (or earlier) model scores lower. Score is percent on '+esc(P.bench)+'; Source says whether the number is independent or self-reported.');
    t+=Z.tbl(['Model','Openness','>'+XS.filter(function(o){return o[0]===P.x})[0][1]+(P.x==='release'?'':' (count)'),'>Score (%)','Source'],F.map(function(p){
      return '<tr><td>'+modelLink(p.m)+'</td><td>'+openCell(p.cls,link)+'</td><td class="num">'+(P.x==='release'?esc(Z.fmt.date(p.m.rel)):sizeCell(p.m,P.x))+'</td><td class="num"><b>'+f1(p.y)+'</b></td><td>'+kindCell(p.pv)+'</td></tr>'}));
    t+='<h3 class="h3">Above their size <small>observational: residual against a log-linear fit of score on log10('+(P.x==='active'?'active':'total')+' params)</small></h3>'+Z.sx('Models that beat what their size predicts on this benchmark. Fit predicts and Above fit are in score points; positive means better than the fit for that size.');
    if(!fr)t+='<div class="empty">Needs at least '+MIN_POINTS+' models with a parameter count; have '+pts.filter(function(p){return p.size>0}).length+'.</div>';
    else{
      var top=fr.rows.slice().sort(function(a,b){return b.res-a.res}).slice(0,10);
      t+='<p class="fnote">Fit on this benchmark: score = '+f1(fr.a)+' '+(fr.b<0?'−':'+')+' '+Math.abs(fr.b).toFixed(1)+' × log10(params). <b>n='+fr.n+'</b>, <b>R²='+fr.r2.toFixed(2)+'</b> ('+(fr.r2<0.3?'weak: size explains little, so residuals say little':fr.r2<0.6?'moderate':'strong')+'). This is an observational summary of the models in the registry, not a scaling law: it ignores training data, tokens, harness and reasoning effort, and the results are not all measured the same way.</p>';
      t+=Z.tbl(['Model','>Params (count)','>Score (%)','>Fit predicts (%)','>Above fit (pts)','Source'],top.map(function(r){
        return '<tr><td>'+modelLink(r.p.m)+'</td><td class="num">'+sizeCell(r.p.m,P.x==='active'?'active':'params')+'</td><td class="num"><b>'+f1(r.p.y)+'</b></td><td class="num">'+f1(r.pred)+'</td><td class="num"><b>'+Z.fs(r.res)+'</b></td><td>'+kindCell(r.p.pv)+'</td></tr>'}));
    }
    el.querySelector('#ftables').innerHTML=t;
  });
}

Z.view('frontier',{title:'Frontier',nav:false,group:'models',render:function(el,arg,params){el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';return render(el,arg,params||{})}});
})();
