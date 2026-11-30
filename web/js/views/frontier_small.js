/* frontier_small.js: benchmark score vs training compute (6 * N_active * D) for open models up to 2B total parameters.
   Route: #/frontier-small?bench=<name>   FLOPs only where tokens AND parameters are recorded; the rest are counted, never guessed. */
(function(){
var Z=window.Z,esc=Z.esc;
var MAXP=2e9,NS='http://www.w3.org/2000/svg';
/* our two v1 targets (elbowgrease/PLAN_V1_TWO_MODELS.md section 1): N_active x D */
var TARGETS=[{name:'NeuroSlop-Air-dense',kind:'dense',n:150e6,d:25e9,desc:'~150M dense, ~25B tokens'},
             {name:'NeuroSlop-Air-moe',kind:'moe',n:200e6,d:25e9,desc:'~1B total / ~0.2B active MoE, ~25B tokens'}];
var PREF=['OLMES','MMLU','HellaSwag'];
function fully(m){return m.cls==='fully_open'||m.cls==='open_science'}
function isMoe(m){return !!(m.facts&&m.facts.is_moe==1)}
function median(a){var s=a.slice().sort(function(x,y){return x-y}),n=s.length;return n%2?s[(n-1)/2]:(s[n/2-1]+s[n/2])/2}
function sci(x){if(!(x>0))return '—';var e=Math.floor(Math.log10(x)),m=x/Math.pow(10,e);return m.toFixed(1)+'e'+e}
function cnt(x){return Z.fmt.params(x)}

/* training tokens: sum of training stages, else the largest pretrain figure in training_compute */
function tokensOf(m){
  var t=0,i;(m.stages||[]).forEach(function(s){if(s.tokens>0)t+=s.tokens});
  if(t>0)return {d:t,src:'training stages'+((m.stages||[]).length>1?' (sum of '+m.stages.length+')':'')};
  var v=(m.comp||[]).filter(function(c){return c.training_tokens>0});
  if(v.length){var best=v.reduce(function(a,b){return b.training_tokens>a.training_tokens?b:a});
    return {d:best.training_tokens,src:'training_compute'+(v.length>1?' (largest of '+v.length+' figures)':''),url:best.source_url}}
  return null;
}
/* parameters that do the work per token: registry active-parameter figure used for compute, else active, else total for dense models */
function paramsOf(m){
  var c=(m.comp||[]).filter(function(c){return c.params_active_used>0})[0];
  if(c)return {n:c.params_active_used,src:'training_compute params used'};
  if(m.active>0)return {n:m.active,src:'active parameters'};
  if(m.ptot>0&&!isMoe(m))return {n:m.ptot,src:'total parameters (dense)'};
  return null;
}
function evals(m,b){return (m.evals||[]).filter(function(e){return e.bench===b&&e.v!=null&&!isNaN(e.v)&&!e.mir})}
function pick(rs){
  var ind=rs.filter(function(e){return e.kind&&e.kind!=='self_reported'}),pool=ind.length?ind:rs,v=pool.length===1?pool[0].v:median(pool.map(function(e){return e.v}));
  return {v:v,indep:ind.length>0,n:rs.length,src:pool.length===1?(pool[0].src||pool[0].kind||''):'median of '+pool.length+(ind.length?' independent':' self-reported')};
}
function pareto(pts){var s=pts.slice().sort(function(a,b){return a.x-b.x||b.y-a.y}),best=-Infinity,f=[];s.forEach(function(p){if(p.y>best){f.push(p);best=p.y}});return f}
function svg(tag,a,kids){var e=document.createElementNS(NS,tag);Object.keys(a||{}).forEach(function(k){e.setAttribute(k,a[k])});(kids||[]).forEach(function(k){e.appendChild(k)});return e}
function ticksLog(lo,hi){var t=[];for(var e=Math.floor(Math.log10(lo));e<=Math.ceil(Math.log10(hi));e++)t.push(Math.pow(10,e));return t}
function ticksLin(lo,hi){var step=Math.pow(10,Math.floor(Math.log10((hi-lo)/5))),r=(hi-lo)/5/step;step*=r>5?10:r>2?5:r>1?2:1;var t=[];for(var v=Math.ceil(lo/step)*step;v<=hi+1e-9;v+=step)t.push(+v.toFixed(6));return t}

function render(el,arg,Q){
  return Z.data.catalog().then(function(CAT){
    var small=CAT.models.filter(function(m){return m.ptot>0&&m.ptot<=MAXP});
    var noSize=CAT.models.filter(function(m){return !(m.ptot>0)}).length;
    /* compute per model */
    small.forEach(function(m){var t=tokensOf(m),p=paramsOf(m);m._t=t;m._p=p;m._f=t&&p?6*p.n*t.d:null});
    var withF=small.filter(function(m){return m._f>0}),unk=small.filter(function(m){return !(m._f>0)});
    var noTok=unk.filter(function(m){return !m._t}).length,noPar=unk.filter(function(m){return m._t&&!m._p}).length;
    /* benchmarks available among models with FLOPs */
    var B={};withF.forEach(function(m){var seen={};(m.evals||[]).forEach(function(e){if(e.v==null||isNaN(e.v)||e.mir||seen[e.bench])return;seen[e.bench]=1;B[e.bench]=(B[e.bench]||0)+1})});
    var names=Object.keys(B).sort(function(a,b){return B[b]-B[a]||a.localeCompare(b)});
    var h='<style>.fsw{display:flex;flex-wrap:wrap;gap:14px;align-items:flex-end;margin:10px 0}.fsk{display:flex;gap:16px;flex-wrap:wrap;font-size:12px;color:var(--mute);margin:8px 0}.fsk i{display:inline-block;width:11px;height:11px;margin-right:6px;vertical-align:-1px}.fsn{color:var(--mute);font-size:12px;max-width:100ch;margin:6px 0}</style>';
    h+='<section class="panel detail"><h2>Frontier ≤2B: score against training compute</h2><p style="color:var(--mute);max-width:90ch">Open models up to 2B total parameters. X axis = training FLOPs <b>6 · N<sub>active</sub> · D</b>, computed only where both the training tokens D and the parameter count N are recorded in the registry; the others are counted below, not guessed. Our two v1 targets are drawn at their planned compute (no score yet).</p>';
    if(!names.length){el.innerHTML=h+'<div class="empty">No model up to 2B has both a FLOPs estimate and a benchmark result yet.</div></section>';return}
    var bench=names.indexOf(Q.bench)>=0?Q.bench:(function(){for(var i=0;i<PREF.length;i++){var f=names.filter(function(n){return n.indexOf(PREF[i])===0})[0];if(f)return f}return names[0]})();
    var pts=[];withF.forEach(function(m){var rs=evals(m,bench);if(!rs.length)return;var pv=pick(rs);pts.push({m:m,x:m._f,y:pv.v,pv:pv,moe:isMoe(m),full:fully(m)})});
    var noRes=withF.length-pts.length;
    h+='<div class="fsw"><label class="fctl wide" style="display:flex;flex-direction:column;gap:3px;font-size:12px;color:var(--mute);min-width:260px"><span>Benchmark (models with FLOPs and a result)</span><select id="fsb" aria-label="Benchmark">'+names.map(function(n){return '<option value="'+esc(n)+'"'+(n===bench?' selected':'')+'>'+esc(n)+' (n='+B[n]+')</option>'}).join('')+'</select></label></div>';
    h+='<div class="stats"><div class="stat"><b>'+pts.length+'</b><span>models plotted</span></div><div class="stat"><b>'+small.length+'</b><span>open-registry models ≤2B total</span></div><div class="stat"><b>'+unk.length+'</b><span>FLOPs unknown ('+noTok+' no tokens, '+noPar+' no usable N)</span></div><div class="stat"><b>'+noRes+'</b><span>with FLOPs but no '+esc(bench)+' result</span></div></div>';
    h+='<p class="fsn">'+noSize+' further models have no parameter count and cannot be placed in the ≤2B class. Dense vs MoE comes from the registry\'s is_moe flag (unset counts as dense); N is the registry\'s parameters used for compute, else active parameters, else total for dense models, so embeddings may be included. Only '+small.filter(isMoe).length+' MoE model'+(small.filter(isMoe).length===1?'':'s')+' ≤2B is in the registry, and '+withF.filter(isMoe).length+' has FLOPs.</p>';
    h+='<div id="fsc" style="width:100%"></div>';
    h+='<div class="fsk"><span><i style="background:var(--c1);border-radius:50%"></i>dense</span><span><i style="background:var(--c3);border-radius:50%"></i>MoE</span><span><i style="background:var(--ink);border-radius:50%"></i>filled = fully open / open science</span><span><i style="border:2px solid var(--ink);border-radius:50%"></i>ring = open weights only</span><span><i style="background:var(--c5);clip-path:polygon(50% 0,100% 100%,0 100%)"></i>v1 target (dashed line, no score yet)</span><span><svg width="26" height="10" aria-hidden="true" style="vertical-align:-1px;margin-right:6px"><line x1="1" y1="5" x2="25" y2="5" stroke="var(--ink)" stroke-width="2" stroke-opacity=".5"/></svg>best score so far (frontier of all plotted models)</span></div>';
    h+='<div id="fst"></div></section>';
    el.innerHTML=h;
    el.querySelector('#fsb').onchange=function(e){location.hash=Z.link('frontier-small','',{bench:e.target.value})};

    /* chart */
    var host=el.querySelector('#fsc'),W=Math.max(320,host.clientWidth||el.clientWidth||800),H=440,ml=62,mr=18,mt=16,mb=52;
    var xs=pts.map(function(p){return p.x}).concat(TARGETS.map(function(t){return 6*t.n*t.d})),ys=pts.map(function(p){return p.y});
    if(!pts.length){host.innerHTML='<div class="empty">No plotted model has a numeric, non-copied '+esc(bench)+' result.</div>'}
    else{
      var x0=Math.min.apply(null,xs)/1.6,x1=Math.max.apply(null,xs)*1.6,ya=Math.min.apply(null,ys),yb=Math.max.apply(null,ys),pad=(yb-ya||5)*0.1;ya-=pad;yb+=pad;
      var lx0=Math.log10(x0),lx1=Math.log10(x1);
      function X(v){return ml+(Math.log10(v)-lx0)/(lx1-lx0)*(W-ml-mr)}
      function Y(v){return mt+(yb-v)/(yb-ya)*(H-mt-mb)}
      var S=svg('svg',{width:W,height:H,viewBox:'0 0 '+W+' '+H,role:'group','aria-label':'Score against training FLOPs'});
      function T(x,y,s,a){var t=svg('text',Object.assign({x:x,y:y,fill:'var(--mute)','font-size':11,'text-anchor':'middle'},a||{}));t.textContent=s;return t}
      ticksLin(ya,yb).forEach(function(t){S.appendChild(svg('line',{x1:ml,x2:W-mr,y1:Y(t),y2:Y(t),stroke:'var(--line,#8883)','stroke-width':1}));S.appendChild(T(ml-7,Y(t)+4,t.toFixed(0),{'text-anchor':'end'}))});
      ticksLog(x0,x1).forEach(function(t){if(t<x0||t>x1)return;S.appendChild(svg('line',{x1:X(t),x2:X(t),y1:mt,y2:H-mb,stroke:'var(--line,#8883)','stroke-opacity':.5}));S.appendChild(T(X(t),H-mb+16,sci(t).replace('1.0',"1")))});
      S.appendChild(T((ml+W-mr)/2,H-8,'Training compute, FLOPs = 6 · N_active · D (log scale)'));
      S.appendChild(T(14,(mt+H-mb)/2,bench+' (score)',{transform:'rotate(-90 14 '+(mt+H-mb)/2+')'}));
      /* targets */
      TARGETS.forEach(function(t,i){
        var f=6*t.n*t.d,xx=X(f),col='var(--c5)';
        var a=svg('a',{href:Z.link('recipe')});a.setAttribute('aria-label',t.name+': '+t.desc+', '+sci(f)+' FLOPs');
        a.appendChild(svg('title',{},[]));a.firstChild.textContent=t.name+' · '+t.desc+' · 6·'+cnt(t.n)+' active·'+cnt(t.d)+' tokens = '+sci(f)+' FLOPs · no score yet (open the recipe page)';
        a.appendChild(svg('line',{x1:xx,x2:xx,y1:mt,y2:H-mb,stroke:col,'stroke-width':2,'stroke-dasharray':'6 4'}));
        a.appendChild(svg('line',{x1:xx,x2:xx,y1:mt,y2:H-mb,stroke:'transparent','stroke-width':14}));
        a.appendChild(svg('path',{d:'M'+xx+' '+(H-mb-12)+'l9 12h-18z',fill:col,stroke:'var(--bg)','stroke-width':1.5}));
        a.appendChild(T(xx+(i?6:-6),mt+12+i*14,t.name,{fill:'var(--ink)','text-anchor':i?'start':'end'}));
        S.appendChild(a);
      });
      /* frontier */
      var F=pareto(pts);
      if(F.length>1)S.appendChild(svg('path',{d:F.map(function(p,i){return (i?'L':'M')+X(p.x)+' '+Y(p.y)}).join(''),fill:'none',stroke:'var(--ink)','stroke-width':2,'stroke-opacity':.5}));
      pts.slice().sort(function(a,b){return b.m.ptot-a.m.ptot}).forEach(function(p){
        var col=p.moe?'var(--c3)':'var(--c1)',cx=X(p.x),cy=Y(p.y),m=p.m;
        var a=svg('a',{href:Z.link('model',m.slug+'/ov')});
        var tt=svg('title',{},[]);tt.textContent=(m.name||m.slug)+' · '+(p.moe?'MoE':'dense')+' · '+(p.full?'fully open':'open weights')+' · '+bench+' '+Z.f1(p.y)+' ('+(p.pv.indep?'independent':'self-reported')+', '+p.pv.n+' result'+(p.pv.n>1?'s':'')+') · N='+cnt(m._p.n)+' ('+m._p.src+') · D='+cnt(m._t.d)+' tokens ('+m._t.src+') · '+sci(p.x)+' FLOPs';a.appendChild(tt);
        a.appendChild(svg('circle',{cx:cx,cy:cy,r:13,fill:'transparent'}));
        a.appendChild(svg('circle',p.full?{cx:cx,cy:cy,r:6,fill:col,stroke:'var(--bg)','stroke-width':2}:{cx:cx,cy:cy,r:5.5,fill:'var(--bg)',stroke:col,'stroke-width':2.5}));
        S.appendChild(a);
      });
      F.forEach(function(p){var s=p.m.name||p.m.slug;if(s.length>26)s=s.slice(0,25)+'…';S.appendChild(T(X(p.x)+9,Y(p.y)-8,s,{'text-anchor':'start',fill:'var(--ink)'}))});
      host.appendChild(S);
    }

    /* tables */
    var t='<h3 class="h3">Plotted models <small>n='+pts.length+', sorted by FLOPs</small></h3>'+Z.sx('Every row links to the model page. FLOPs = 6 · N · D from the two columns shown; Source says whether the score is independent or self-reported.');
    t+=Z.tbl(['Model','Type','Openness','>N (count)','>D (tokens)','>FLOPs','>'+esc(bench)+' (%)','Source'],pts.slice().sort(function(a,b){return a.x-b.x}).map(function(p){var m=p.m;
      return '<tr><td><a href="'+Z.link('model',m.slug+'/ov')+'">'+esc(m.name||m.slug)+'</a></td><td>'+(p.moe?'MoE':'dense')+'</td><td>'+(p.full?'fully open':'open weights')+'</td><td class="num">'+cnt(m._p.n)+'</td><td class="num">'+cnt(m._t.d)+'</td><td class="num">'+sci(p.x)+'</td><td class="num"><b>'+Z.f1(p.y)+'</b></td><td>'+(p.pv.indep?'independent':'self-reported')+' <small style="color:var(--mute)">'+esc(p.pv.src)+'</small></td></tr>'}));
    t+='<h3 class="h3">FLOPs unknown <small>n='+unk.length+' models ≤2B total</small></h3>'+Z.sx('Missing the training tokens, or missing a usable parameter count for compute (MoE without active parameters). Adding either to the registry puts the model on the chart.');
    t+=Z.tbl(['Model','Openness','>Total params (count)','Missing'],unk.slice().sort(function(a,b){return b.ptot-a.ptot}).map(function(m){
      return '<tr><td><a href="'+Z.link('model',m.slug+'/ov')+'">'+esc(m.name||m.slug)+'</a></td><td>'+(fully(m)?'fully open':m.cls==='proprietary'?'closed':'open weights')+'</td><td class="num">'+cnt(m.ptot)+'</td><td>'+(!m._t?'training tokens':'')+(!m._t&&!m._p?' and ':'')+(!m._p?'active parameters':'')+'</td></tr>'}));
    t+='<h3 class="h3">Our v1 targets</h3>'+Z.tbl(['Target','>N active','>D (tokens)','>FLOPs','Note'],TARGETS.map(function(g){return '<tr><td><a href="'+Z.link('recipe')+'">'+esc(g.name)+'</a></td><td class="num">'+cnt(g.n)+'</td><td class="num">'+cnt(g.d)+'</td><td class="num">'+sci(6*g.n*g.d)+'</td><td>'+esc(g.desc)+' · from elbowgrease/PLAN_V1_TWO_MODELS.md; no score yet</td></tr>'}));
    el.querySelector('#fst').innerHTML=t;
  });
}
Z.view('frontier-small',{title:'Frontier ≤2B',nav:false,group:'models',render:function(el,arg,params){el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';return render(el,arg,params||{})}});
})();
