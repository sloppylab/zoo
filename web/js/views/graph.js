/* graph.js: interactive graph of ideas, papers, models, datasets and benchmarks. Route: #/graph (?q=search&g=group&from=&to=&mode=timeline).
   Data: GET /api/graph (top ideas, parent links, co-use edges), /api/graph?slug= (papers of one idea with their models/datasets/benchmarks), /api/concepts + the catalog (timeline).
   Own force layout on canvas, no libraries. Click an idea to expand it; click any other node (or double-click an idea) to open its page. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
function get(u){return fetch(u).then(function(r){if(!r.ok)throw new Error(u+' '+r.status);return r.json()})}
var G=null;function load(){return G||(G=get('api/graph'))}
var NB={};function nb(s){return NB[s]||(NB[s]=get('api/graph?slug='+encodeURIComponent(s)))}
function col(el,v){return getComputedStyle(el).getPropertyValue(v).trim()||'#888'}

/* ---------------- force graph ---------------- */
function graph(el,P){
  el.innerHTML='<style>.gr-bar select,.gr-bar input,.gr-bar label{width:auto;display:inline-block;margin:0}.gr-bar select{font:inherit;font-size:12px;padding:4px 6px;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--ink)}</style><div class="gr-bar" style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;margin:0 0 8px"></div>'+
    '<div class="gr-wrap" style="position:relative;border:1px solid var(--line);border-radius:8px;background:var(--panel);overflow:hidden;height:calc(100vh - 210px);min-height:420px"><canvas style="display:block;width:100%;height:100%;touch-action:none"></canvas>'+
    '<div class="gr-info" style="position:absolute;top:8px;right:8px;width:290px;max-width:46%;max-height:calc(100% - 16px);overflow:auto;background:var(--panel);border:1px solid var(--line);border-radius:8px;padding:10px;font-size:12px;display:none"></div>'+
    '<div class="gr-tip" style="position:absolute;pointer-events:none;display:none;background:var(--panel);border:1px solid var(--line);border-radius:6px;padding:4px 8px;font-size:12px;max-width:320px"></div>'+
    '<div class="gr-leg" style="position:absolute;left:8px;bottom:8px;font-size:11px;color:var(--mute);background:var(--panel);border:1px solid var(--line);border-radius:6px;padding:5px 8px;line-height:1.55"></div></div>';
  var bar=el.querySelector('.gr-bar'),wrap=el.querySelector('.gr-wrap'),cv=el.querySelector('canvas'),info=el.querySelector('.gr-info'),tip=el.querySelector('.gr-tip'),leg=el.querySelector('.gr-leg'),ctx=cv.getContext('2d');
  return load().then(function(D){
    var N=[],byS={},E=[],R=D.max||1;
    D.nodes.forEach(function(o,i){var n={k:'idea',id:'i:'+o.s,s:o.s,name:o.n,o:o,r:3+13*Math.sqrt(Math.max(0,o.sc)/R),x:0,y:0,vx:0,vy:0,vis:true,m:true,i:i,link:Z.link('idea',o.s)};
      var rad=Math.sqrt(D.nodes.length)*9,a=i*2.399963,q=rad*Math.sqrt((i+1)/D.nodes.length);n.x=Math.cos(a)*q;n.y=Math.sin(a)*q;N.push(n);byS[o.s]=n});
    /* group = root ancestor of the parent chain */
    function root(n){var s=n,k=0;while(s.o.p&&byS[s.o.p]&&k++<30)s=byS[s.o.p];return s}
    var gsz={};N.forEach(function(n){n.g=root(n).s;gsz[n.g]=(gsz[n.g]||0)+1});
    var groups=Object.keys(gsz).filter(function(g){return gsz[g]>=8}).sort(function(a,b){return gsz[b]-gsz[a]}).slice(0,40);
    N.forEach(function(n){if(n.o.p&&byS[n.o.p])E.push({a:n,b:byS[n.o.p],t:'p',len:34,k:.1})});
    D.co.forEach(function(e){E.push({a:N[e[0]],b:N[e[1]],t:'c',w:e[2],len:60,k:.04})});
    E.forEach(function(e){e.a.deg=(e.a.deg||0)+1;e.b.deg=(e.b.deg||0)+1});
    var years=D.nodes.map(function(o){return o.y}).filter(Boolean),y0=Math.min.apply(null,years),y1=Math.max.apply(null,years);
    bar.innerHTML='<input type="search" placeholder="Search ideas, papers, models" aria-label="Search the graph" style="font:inherit;padding:5px 9px;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--ink);min-width:220px">'+
      '<select aria-label="Group"><option value="">All groups</option>'+groups.map(function(g){return '<option value="'+esc(g)+'">'+esc(byS[g].name)+' ('+gsz[g]+')</option>'}).join('')+'</select>'+
      '<label style="font-size:12px;color:var(--mute)">first paper <select data-y="from">'+opts(y0,y1,y0)+'</select> to <select data-y="to">'+opts(y0,y1,y1)+'</select></label>'+
      '<label style="font-size:12px"><input type="checkbox" data-e="p" checked> parent / child</label><label style="font-size:12px"><input type="checkbox" data-e="c" checked> co-used in a paper</label>'+
      '<button data-a="fit" style="font:inherit;font-size:12px;padding:4px 10px;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--ink);cursor:pointer">Fit</button>'+
      '<span class="gr-n" style="font-size:12px;color:var(--mute)"></span>';
    function opts(a,b,sel){var s='';for(var y=a;y<=b;y++)s+='<option'+(y===sel?' selected':'')+'>'+y+'</option>';return s}
    var q=bar.querySelector('input'),sg=bar.querySelector('select'),sf=bar.querySelector('[data-y=from]'),st=bar.querySelector('[data-y=to]'),cp=bar.querySelector('[data-e=p]'),cc=bar.querySelector('[data-e=c]'),cnt=bar.querySelector('.gr-n');
    if(P.q)q.value=P.q;if(P.g&&byS[P.g])sg.value=P.g;if(P.from)sf.value=P.from;if(P.to)st.value=P.to;
    var T={x:0,y:0,k:1},W=0,H=0,dpr=window.devicePixelRatio||1,alpha=1,sel=null,hov=null,pan=null,dragN=null,moved=0,alive=true,frame=0,C={};
    var X={}; /* expanded nodes by id */
    function size(){var b=wrap.getBoundingClientRect();W=b.width;H=b.height;cv.width=W*dpr;cv.height=H*dpr}
    function fit(){var a=N.filter(function(n){return n.vis}).concat(Object.keys(X).map(function(k){return X[k]})),mn=[1e9,1e9],mx=[-1e9,-1e9];
      if(!a.length)return;a.forEach(function(n){mn[0]=Math.min(mn[0],n.x);mn[1]=Math.min(mn[1],n.y);mx[0]=Math.max(mx[0],n.x);mx[1]=Math.max(mx[1],n.y)});
      var k=Math.min(W/(mx[0]-mn[0]+80),H/(mx[1]-mn[1]+80));k=Math.max(.05,Math.min(k,3));T.k=k;T.x=W/2-(mn[0]+mx[0])/2*k;T.y=H/2-(mn[1]+mx[1])/2*k}
    function filter(){var s=q.value.trim().toLowerCase(),g=sg.value,f=+sf.value,t=+st.value,nv=0;
      N.forEach(function(n){n.vis=(!g||n.g===g)&&(!n.o.y||(n.o.y>=f&&n.o.y<=t))&&(n.o.y||(f<=y0&&t>=y1)||true);n.m=!s||(n.name.toLowerCase().indexOf(s)>=0)||(n.o.def||'').toLowerCase().indexOf(s)>=0;if(n.vis)nv++});
      Object.keys(X).forEach(function(k){var n=X[k];n.m=!s||n.name.toLowerCase().indexOf(s)>=0});
      cnt.textContent=nv+' of '+N.length+' ideas shown (top '+D.nodes.length+' of '+D.total+' by importance)';
      Z.setParams({q:s||null,g:g||null,from:+sf.value>y0?sf.value:null,to:+st.value<y1?st.value:null});alpha=Math.max(alpha,.4)}
    leg.innerHTML=[['--c2','works'],['--c4','does not work'],['--c3','mixed'],['--mute','no outcome yet']].map(function(x){return '<span style="color:var('+x[0]+')">●</span> '+x[1]}).join(' &nbsp; ')+
      '<br>size = importance &nbsp; <span style="color:var(--c1)">■</span> paper &nbsp; <span style="color:var(--c5)">◆</span> model &nbsp; <span style="color:var(--c6)">▲</span> dataset &nbsp; <span style="color:var(--c7)">●</span> benchmark';
    function colour(n){if(n.k==='paper')return C.c1;if(n.k==='model')return C.c5;if(n.k==='data')return C.c6;if(n.k==='bench')return C.c7;
      var d=n.o.d,p=d[0],g=d[1],m=d[2];if(p+g+m===0)return C.mute;if(m>=p&&m>=g)return C.c3;return p>=g?C.c2:C.c4}
    /* ---- simulation: grid repulsion + springs + gravity ---- */
    function tick(){
      var a=N.filter(function(n){return n.vis}).concat(Object.keys(X).map(function(k){return X[k]})),CS=80,grid={};
      a.forEach(function(n){var key=Math.floor(n.x/CS)+','+Math.floor(n.y/CS);(grid[key]||(grid[key]=[])).push(n)});
      a.forEach(function(n){var cx=Math.floor(n.x/CS),cy=Math.floor(n.y/CS);
        for(var i=-1;i<=1;i++)for(var j=-1;j<=1;j++){var c=grid[(cx+i)+','+(cy+j)];if(!c)continue;
          for(var u=0;u<c.length;u++){var o=c[u];if(o===n)continue;var dx=n.x-o.x,dy=n.y-o.y,d2=dx*dx+dy*dy+.01,mn=n.r+o.r+6;if(d2>CS*CS*2.2)continue;var d=Math.sqrt(d2),f=(mn*mn*.7+60)/d2*(d<mn?2:1);n.vx+=dx/d*f;n.vy+=dy/d*f}}
        n.vx-=n.x*.0004;n.vy-=n.y*.0004});
      var ep=cp.checked,ec=cc.checked;
      function spring(e){var a=e.a,b=e.b;if(!a.vis||!b.vis)return;var dx=b.x-a.x,dy=b.y-a.y,d=Math.sqrt(dx*dx+dy*dy)+.01,f=(d-e.len)*e.k*(e.t==='c'?Math.min(3,.6+.4*e.w):1)/Math.max(1,Math.sqrt(Math.max(a.deg||1,b.deg||1)));dx/=d;dy/=d;a.vx+=dx*f;a.vy+=dy*f;b.vx-=dx*f;b.vy-=dy*f}
      E.forEach(function(e){if(e.t==='p'?ep:ec)spring(e)});
      XE.forEach(spring);
      a.forEach(function(n){if(n===dragN||!isFinite(n.vx+n.vy+n.x+n.y)){n.vx=n.vy=0;if(!isFinite(n.x+n.y)){n.x=Math.random()*50;n.y=Math.random()*50}return}n.vx*=.78;n.vy*=.78;var s=Math.min(1,alpha*1.6);n.x+=Math.max(-30,Math.min(30,n.vx))*s;n.y+=Math.max(-30,Math.min(30,n.vy))*s});
      alpha*=.985;if(alpha<.02)alpha=.02}
    var XE=[];
    /* ---- drawing ---- */
    function draw(){
      C={c1:col(el,'--c1'),c2:col(el,'--c2'),c3:col(el,'--c3'),c4:col(el,'--c4'),c5:col(el,'--c5'),c6:col(el,'--c6'),c7:col(el,'--c7'),mute:col(el,'--mute'),line:col(el,'--line'),ink:col(el,'--ink'),bg:col(el,'--panel')};
      ctx.setTransform(dpr,0,0,dpr,0,0);ctx.clearRect(0,0,W,H);ctx.translate(T.x,T.y);ctx.scale(T.k,T.k);
      var dim=q.value.trim()!=='',ep=cp.checked,ec=cc.checked,focus=sel?sel.id:null;
      function ends(e){return e.a.vis&&e.b.vis}
      ctx.lineWidth=1/T.k;
      E.forEach(function(e){if(!ends(e)||(e.t==='p'?!ep:!ec))return;var hi=focus&&(e.a.id===focus||e.b.id===focus);
        ctx.globalAlpha=hi?1:(dim&&!(e.a.m&&e.b.m)?.04:(e.t==='p'?.75:.45));ctx.strokeStyle=hi?C.ink:(e.t==='p'?C.mute:C.line);if(e.t==='c')ctx.lineWidth=Math.min(3,.5+.4*e.w)/T.k;else ctx.lineWidth=1.2/T.k;
        ctx.beginPath();ctx.moveTo(e.a.x,e.a.y);ctx.lineTo(e.b.x,e.b.y);ctx.stroke()});
      ctx.lineWidth=1.3/T.k;ctx.globalAlpha=.8;ctx.strokeStyle=C.mute;XE.forEach(function(e){ctx.beginPath();ctx.moveTo(e.a.x,e.a.y);ctx.lineTo(e.b.x,e.b.y);ctx.stroke()});
      var all=N.concat(Object.keys(X).map(function(k){return X[k]})),lab=[];
      all.forEach(function(n){if(!n.vis&&n.k==='idea')return;
        ctx.globalAlpha=dim&&!n.m?.12:1;ctx.fillStyle=colour(n);ctx.beginPath();var r=n.r;
        if(n.k==='idea'||n.k==='bench'){ctx.arc(n.x,n.y,r,0,6.2832)}
        else if(n.k==='paper'){ctx.rect(n.x-r,n.y-r,2*r,2*r)}
        else if(n.k==='model'){ctx.moveTo(n.x,n.y-r*1.3);ctx.lineTo(n.x+r*1.3,n.y);ctx.lineTo(n.x,n.y+r*1.3);ctx.lineTo(n.x-r*1.3,n.y)}
        else{ctx.moveTo(n.x,n.y-r*1.2);ctx.lineTo(n.x+r*1.1,n.y+r*.9);ctx.lineTo(n.x-r*1.1,n.y+r*.9)}
        ctx.closePath();ctx.fill();
        if(n===sel||n===hov){ctx.lineWidth=2/T.k;ctx.strokeStyle=C.ink;ctx.stroke()}
        else if(n.k==='idea'){ctx.lineWidth=.8/T.k;ctx.strokeStyle=C.bg;ctx.stroke()}
        if(n===sel||n===hov||(dim&&n.m&&n.vis)||(n.k!=='idea')||(n.r*T.k>9)||(T.k>2.2&&n.r*T.k>4))lab.push(n)});
      ctx.globalAlpha=1;ctx.font=(11/T.k)+'px system-ui,sans-serif';ctx.textBaseline='middle';
      lab.slice(0,260).forEach(function(n){var t=n.name.length>34?n.name.slice(0,33)+'…':n.name;ctx.fillStyle=C.bg;ctx.globalAlpha=.75;var w=ctx.measureText(t).width;ctx.fillRect(n.x+n.r+2/T.k,n.y-7/T.k,w+4/T.k,14/T.k);ctx.globalAlpha=1;ctx.fillStyle=C.ink;ctx.fillText(t,n.x+n.r+4/T.k,n.y)})}
    function loop(){if(!alive||!el.isConnected){alive=false;return}
      try{if(alpha>.03||dragN){tick();if(frame<80)tick()}
      if(alpha>.03||dragN||frame%15===0||needDraw){draw();needDraw=false}}catch(e){leg.textContent='graph error: '+e.message;console.error(e)}
      frame++;if(frame%20===0)leg.setAttribute("data-d",[T.x,T.y,T.k,alpha,Object.keys(X).length,N[0].x,N[0].vx].join(" "));requestAnimationFrame(loop)}
    var needDraw=true;
    /* ---- interaction ---- */
    function pos(e){var b=cv.getBoundingClientRect();return [e.clientX-b.left,e.clientY-b.top]}
    function world(p){return [(p[0]-T.x)/T.k,(p[1]-T.y)/T.k]}
    function hit(p){var w=world(p),all=N.concat(Object.keys(X).map(function(k){return X[k]})),best=null,bd=1e9;
      all.forEach(function(n){if(!n.vis&&n.k==='idea')return;var dx=n.x-w[0],dy=n.y-w[1],d=Math.sqrt(dx*dx+dy*dy),rr=Math.max(n.r*1.3,5/T.k);if(d<rr&&d<bd){bd=d;best=n}});return best}
    cv.addEventListener('pointerdown',function(e){cv.setPointerCapture(e.pointerId);var p=pos(e),n=hit(p);moved=0;
      if(n){dragN=n;alpha=Math.max(alpha,.3)}else pan={p:p,x:T.x,y:T.y}});
    cv.addEventListener('pointermove',function(e){var p=pos(e);
      if(dragN){moved++;var w=world(p);dragN.x=w[0];dragN.y=w[1];needDraw=true;return}
      if(pan){moved++;T.x=pan.x+p[0]-pan.p[0];T.y=pan.y+p[1]-pan.p[1];needDraw=true;return}
      var n=hit(p);if(n!==hov){hov=n;needDraw=true;cv.style.cursor=n?'pointer':'default';
        if(n){tip.style.display='block';tip.innerHTML='<b>'+esc(n.name)+'</b><br><span style="color:var(--mute)">'+tipText(n)+'</span>'}else tip.style.display='none'}
      if(n){tip.style.left=Math.min(W-330,p[0]+14)+'px';tip.style.top=(p[1]+14)+'px'}});
    cv.addEventListener('pointerup',function(e){var n=dragN;dragN=null;pan=null;if(n&&moved<4)click(n)});
    cv.addEventListener('dblclick',function(e){var n=hit(pos(e));if(n)location.hash=n.link});
    cv.addEventListener('wheel',function(e){e.preventDefault();var p=pos(e),k=Math.max(.04,Math.min(8,T.k*Math.exp(-e.deltaY*.0015)));T.x=p[0]-(p[0]-T.x)*k/T.k;T.y=p[1]-(p[1]-T.y)*k/T.k;T.k=k;needDraw=true},{passive:false});
    function tipText(n){if(n.k==='idea'){var d=n.o.d;return 'idea · '+n.o.np+' papers · importance '+n.o.sc+' · '+d[0]+' works, '+d[1]+' does not, '+d[2]+' mixed'+(n.o.y?' · first paper '+n.o.y:'')}
      return n.k+(n.sub?' · '+esc(n.sub):'')+' · click to open'}
    function click(n){
      if(n.k!=='idea'){location.hash=n.link;return}
      if(sel===n){collapse(n);sel=null;info.style.display='none';needDraw=true;return}
      sel=n;showInfo(n);expand(n);needDraw=true}
    function collapse(n){Object.keys(X).forEach(function(k){if(X[k].from===n.id)delete X[k]});XE=XE.filter(function(e){return e.a.from!==n.id&&e.b.from!==n.id&&e.a!==n&&e.b!==n||(!X[e.a.id]&&e.a.k!=='idea')?false:true});rebuildXE()}
    function rebuildXE(){XE=XE.filter(function(e){return (e.a.k==='idea'||X[e.a.id])&&(e.b.k==='idea'||X[e.b.id])})}
    function addX(id,k,name,link,from,at,sub,r){var n=X[id];if(!n){n={k:k,id:id,name:name,link:link,from:from.id,x:at.x+(Math.random()-.5)*40,y:at.y+(Math.random()-.5)*40,vx:0,vy:0,r:r,vis:true,m:true,sub:sub};X[id]=n}return n}
    function expand(n){info.querySelector('.gr-x').textContent='loading papers…';
      nb(n.s).then(function(d){if(sel!==n)return;var seen={};
        d.papers.slice(0,30).forEach(function(p){var pn=addX('p:'+p.id,'paper',p.title,Z.link('paper',p.id),n,n,(p.year||'')+(p.c?' · '+p.c+' citations':''),4+Math.min(5,Math.log(1+p.c)/2));XE.push({a:n,b:pn,len:50,k:.05});
          p.models.forEach(function(m){var mn=addX('m:'+m.slug,'model',m.name||m.slug,Z.link('model',m.slug),n,pn,m.rel||'',5);XE.push({a:pn,b:mn,len:34,k:.05})});
          p.datasets.forEach(function(x){var dn=addX('d:'+x.id,'data',x.name,Z.link('dataset',x.id),n,pn,'',5);XE.push({a:pn,b:dn,len:34,k:.05})});
          p.benches.forEach(function(b){var bn=addX('b:'+b,'bench',b,Z.link('bench',b),n,pn,'',4.5);XE.push({a:pn,b:bn,len:34,k:.05})})});
        var c={models:0,datasets:0,benches:0};Object.keys(X).forEach(function(k){if(X[k].from===n.id){var t=X[k].k;if(t==='model')c.models++;if(t==='data')c.datasets++;if(t==='bench')c.benches++}});
        info.querySelector('.gr-x').innerHTML='Expanded: '+Math.min(30,d.papers.length)+' of '+d.npapers+' papers, '+c.models+' models, '+c.datasets+' datasets, '+c.benches+' benchmarks. Click a node to open it, double-click an idea to open its page.';
        alpha=Math.max(alpha,.6);for(var j=0;j<60;j++)tick();T.k=Math.max(T.k,1.1);T.x=W/2-n.x*T.k;T.y=H/2-n.y*T.k;needDraw=true;draw()})}
    function showInfo(n){var o=n.o,d=o.d,kids=N.filter(function(x){return x.o.p===n.s}).length;
      info.style.display='block';info.innerHTML='<div style="font-weight:600;font-size:13px"><a href="'+esc(n.link)+'">'+esc(n.name)+'</a></div>'+
        '<div style="color:var(--mute);margin:3px 0">'+esc(o.def||'no definition yet')+'</div><div>'+o.np+' papers · importance '+o.sc+(o.y?' · first paper '+o.y:'')+(o.p&&byS[o.p]?' · parent <a href="'+esc(byS[o.p].link)+'">'+esc(byS[o.p].name)+'</a>':'')+(kids?' · '+kids+' children':'')+'</div>'+
        '<div style="margin:3px 0"><span style="color:var(--c2)">'+d[0]+' works</span> · <span style="color:var(--c4)">'+d[1]+' does not</span> · <span style="color:var(--c3)">'+d[2]+' mixed</span> · '+d[3]+' neutral</div><div class="gr-x" style="color:var(--mute)"></div>'+
        '<div style="margin-top:6px"><a href="'+esc(n.link)+'">Open the idea page →</a></div>'}
    [q,sg,sf,st,cp,cc].forEach(function(c){c.addEventListener(c===q?'input':'change',function(){filter();needDraw=true})});
    q.addEventListener('keydown',function(e){if(e.key==='Enter'){var m=N.filter(function(n){return n.vis&&n.m}).sort(function(a,b){return b.o.sc-a.o.sc})[0];if(m){sel=m;showInfo(m);expand(m);T.k=Math.max(T.k,1.6);T.x=W/2-m.x*T.k;T.y=H/2-m.y*T.k}}});
    bar.querySelector('[data-a=fit]').addEventListener('click',function(){fit();needDraw=true});
    var ro=window.ResizeObserver?new ResizeObserver(function(){size();draw()}):null;if(ro)ro.observe(wrap);size();filter();
    for(var i=0;i<260;i++)tick();alpha=.5;fit();if(P.sel&&byS[P.sel]){sel=byS[P.sel];showInfo(sel);expand(sel)}requestAnimationFrame(loop);
  })}

/* ---------------- timeline: successions ---------------- */
/* Chains are a UI choice; every value is resolved from the data: concept rows (/api/concepts) with adoption from the catalog's configs, ideas found by name in /api/graph. */
var CHAINS=[
  {t:'Activation',c:['act/gelu','act/silu'],note:'GELU to SwiGLU (SiLU gate)'},
  {t:'Attention',c:['attn/MHA','attn/MQA','attn/GQA','attn/MLA'],note:'MHA to MQA to GQA to MLA'},
  {t:'Feed-forward',c:['ffn/dense','ffn/moe'],note:'dense to mixture of experts'},
  {t:'Alignment',i:[/^proximal policy optimi[sz]ation|^PPO\b/i,/^direct preference optimi[sz]ation|^DPO\b/i,/^group relative policy optimi[sz]ation|^GRPO\b/i],note:'PPO to DPO to GRPO (papers per year that mention the idea)'}];
function timeline(el){
  var tot;
  el.innerHTML='<div class="empty">Loading…</div>';
  return Promise.all([load(),get('api/concepts').catch(function(){return []}),Z.data.catalog()]).then(function(a){
    var D=a[0],rows=a[1],M=a[2].models.filter(function(m){return m.params&&m.params.length}),FA=Z.facet;
    tot={};M.forEach(function(m){var y=+(m.rel||'').slice(0,4);if(y)tot[y]=(tot[y]||0)+1});
    var jobs=CHAINS.map(function(ch){
      if(ch.c)return Promise.resolve({ch:ch,items:ch.c.map(function(ref){var i=ref.indexOf('/'),f=ref.slice(0,i),v=ref.slice(i+1),r=rows.filter(function(x){return x.facet===f&&x.value.toLowerCase()===v.toLowerCase()})[0],by={},first=null;
        M.forEach(function(m){var ok=false;try{ok=FA.known(f)&&FA.match(m,f,v)}catch(e){}if(ok){var y=+(m.rel||'').slice(0,4);if(y){by[y]=(by[y]||0)+1;if(!first||y<first)first=y}}});
        return {name:r?r.title:v,link:Z.featLink(f,v),year:(r&&+r.year)||first,first:first,by:by,share:true,sub:r&&r.paper_title}})});
      return Promise.all(ch.i.map(function(re){var c=D.nodes.filter(function(n){return re.test(n.n)||re.test((n.def||'').slice(0,0))}).sort(function(x,y){return y.sc-x.sc})[0];
        if(!c)return {name:'(not in the graph yet)',missing:true,by:{}};
        return nb(c.s).then(function(d){var by={};d.papers.forEach(function(p){if(p.year)by[p.year]=(by[p.year]||0)+1});return {name:c.n,link:Z.link('idea',c.s),year:c.y,by:by,share:false,sub:d.npapers+' papers'}})})).then(function(items){return {ch:ch,items:items}})});
    return Promise.all(jobs)}).then(function(R){
    var all=[];R.forEach(function(r){r.items.forEach(function(i){if(i.year)all.push(i.year);Object.keys(i.by).forEach(function(y){all.push(+y)})})});
    var y0=Math.max(2012,Math.min.apply(null,all)),y1=Math.max.apply(null,all),n=y1-y0+1,L=250,Wd=Math.max(560,Math.min(1100,el.clientWidth-40)),cw=(Wd-L)/n,RH=46;
    var h='<p style="color:var(--mute);margin:0 0 8px;font-size:13px">Each row is one idea or architecture feature, in order of succession. The dot is the year it first appears (concept year, or first paper in the data); bars show how widely it is used each year: share of catalog models with a config for features, papers that mention it for ideas. Arrows read "replaced by" where the order is known.</p>';
    R.forEach(function(r){var H=r.items.length*RH+26,s='<svg viewBox="0 0 '+Wd+' '+H+'" style="width:100%;max-width:'+Wd+'px;height:auto" role="img" aria-label="'+esc(r.ch.t)+' succession timeline">';
      for(var y=y0;y<=y1;y++){var x=L+(y-y0)*cw;s+='<line x1="'+x+'" x2="'+x+'" y1="14" y2="'+(H-4)+'" stroke="var(--line)"/><text x="'+(x+2)+'" y="10" font-size="10" fill="var(--mute)">'+y+'</text>'}
      r.items.forEach(function(it,k){var y=18+k*RH,mx=1;Object.keys(it.by).forEach(function(yy){var v=it.share?(tot[yy]?it.by[yy]/tot[yy]:0):it.by[yy];if(v>mx&&!it.share)mx=v});if(it.share)mx=1;
        s+='<text x="0" y="'+(y+14)+'" font-size="12" fill="var(--ink)">'+(it.link?'<a href="'+esc(it.link)+'" style="fill:var(--accent,var(--c1))">'+esc(it.name.length>34?it.name.slice(0,33)+'…':it.name)+'</a>':esc(it.name))+'</text>'+
          '<text x="0" y="'+(y+28)+'" font-size="10" fill="var(--mute)">'+esc((it.sub||'').slice(0,40))+'</text>';
        Object.keys(it.by).forEach(function(yy){var v=it.share?(tot[yy]?it.by[yy]/tot[yy]:0):it.by[yy]/mx,x=L+(yy-y0)*cw,bh=Math.max(1,v*(RH-14));
          s+='<rect x="'+(x+2)+'" y="'+(y+RH-12-bh)+'" width="'+Math.max(2,cw-4)+'" height="'+bh+'" fill="var(--c1)" opacity=".75"><title>'+yy+': '+(it.share?it.by[yy]+' of '+(tot[yy]||0)+' models ('+Math.round(v*100)+'%)':it.by[yy]+' papers')+'</title></rect>'});
        if(it.year){var x=L+(it.year-y0+.5)*cw;s+='<circle cx="'+x+'" cy="'+(y+8)+'" r="5" fill="var(--c3)"><title>first seen '+it.year+'</title></circle><text x="'+(x+8)+'" y="'+(y+12)+'" font-size="10" fill="var(--ink)">'+it.year+'</text>'}
        if(k<r.items.length-1)s+='<text x="'+(L-14)+'" y="'+(y+RH+6)+'" font-size="12" fill="var(--mute)" text-anchor="end">↓ replaced by</text>'});
      h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">'+esc(r.ch.t)+' <small>'+esc(r.ch.note)+'</small></h3>'+s+'</svg></section>'});
    el.innerHTML=h});
}

Z.view('graph',{title:'Graph',nav:true,render:function(el,arg,P){P=P||{};var tl=P.mode==='timeline';
  var tab=function(m,t){return '<a href="'+esc(Z.link('graph','',m?{mode:m}:{}))+'" style="font:inherit;font-size:13px;padding:4px 12px;border:1px solid var(--line);border-radius:6px;text-decoration:none;color:var(--ink);'+((m==='timeline')===tl?'background:var(--panel);font-weight:600':'')+'">'+t+'</a>'};
  el.innerHTML='<div class="dh"><div><h2>Graph of ideas</h2><div class="sub"><span>ideas, papers, models, datasets and benchmarks; ideas are sized by importance and coloured by what the papers found</span></div></div></div><div style="display:flex;gap:6px;margin:8px 0">'+tab('','Network')+tab('timeline','Timeline')+'</div><div class="gr-body"></div>';
  var b=el.querySelector('.gr-body');return (tl?timeline(b):graph(b,P)).catch(function(e){b.innerHTML='<div class="empty">Could not load the graph: '+esc(e.message)+'</div>'})}});
})();
