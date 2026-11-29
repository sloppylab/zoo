/* h2h.js: Compare "Head-to-head" section. Renders /api/compare JSON (docs/rules/compare.md section 6); never recomputes wins.
   API: ZH2H.mount(sectionBodyEl, ms, sentenceEl) where ms[i] = {slug,name,cn}. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
var cache={};

function nm(m){return m.name||m.slug}
function mlink(m){return '<a href="'+Z.link('model',m.slug+'/ov')+'">'+esc(nm(m))+'</a>'}
function dot(m){return '<i class="lg2" style="--mcol:var(--'+m.cn+')"></i>'}
function dotb(m){return '<span class="dd" style="--mcol:var(--'+m.cn+')"></span><b>'+esc(nm(m))+'</b>'}
function f1(v){return v==null||!isFinite(v)?'–':(Math.abs(v)>=100?v.toFixed(0):v.toFixed(1))}
function sg(v,d){return v==null||!isFinite(v)?'–':(v>0?'+':v<0?'−':'')+Math.abs(v).toFixed(d==null?2:d)}

/* ---------- data ---------- */
function load(a,b,self){
  var key=a+'|'+b+'|'+self;
  if(cache[key])return cache[key];
  var url='api/compare?a='+encodeURIComponent(a)+'&b='+encodeURIComponent(b)+'&self='+self;
  return cache[key]=fetch(url).then(function(r){
    if(!r.ok)throw new Error(url+': HTTP '+r.status);
    return r.json();
  }).catch(function(e){delete cache[key];throw e});
}

/* ---------- pieces ---------- */
function ciBar(o,A,B){
  var s=o.score,lo=o.ci95[0],hi=o.ci95[1],L=Math.max(Math.abs(lo),Math.abs(hi),Math.abs(s),.1)*1.15;
  function x(v){return 50-v/L*50}
  var col=s>=0?A.cn:B.cn;
  return '<div class="h2-ci" role="img" aria-label="overall score '+sg(s)+', 95% interval '+sg(lo)+' to '+sg(hi)+'">'+
    '<span class="h2-lbl-l">'+esc(nm(A))+' ahead</span><span class="h2-lbl-r">'+esc(nm(B))+' ahead</span>'+
    '<div class="h2-cit"><u class="h2-zero"></u><span class="h2-cir" style="left:'+x(hi).toFixed(2)+'%;width:'+(x(lo)-x(hi)).toFixed(2)+'%" title="95% CI '+sg(lo)+' to '+sg(hi)+'"></span>'+
    '<i class="h2-pt" style="left:'+x(s).toFixed(2)+'%;background:var(--'+col+')" title="score '+sg(s)+'"></i></div></div>';
}
function col(m){return 'var(--'+m.cn+')'}
function pretty(c){return String(c||'').replace(/_/g,' ')}
function overallHtml(j,A,B){
  var o=j.overall,w=o.wins,win=o.winner===A.slug?A:o.winner===B.slug?B:null;
  var L=win===B?[w.b,w.a]:[w.a,w.b],n=o.n_comparable;
  var ex=o.n_excluded?', +'+o.n_excluded+' effort-mismatched, not counted':'';
  var MINN=3,few=n<MINN;
  var big=few?'<span class="h2-big">Not enough overlap (n='+n+')</span> <span class="h2-bigs">'+w.a+'–'+w.b+'–'+w.tie+' over '+n+' benchmark famil'+(n===1?'y':'ies')+ex+'; at least '+MINN+' comparable families are needed for a verdict</span>'
    :win?'<span class="h2-big">'+dot(win)+mlink(win)+' leads</span> <span class="h2-bigs">'+L[0]+'–'+L[1]+'–'+w.tie+' over '+n+' benchmark famil'+(n===1?'y':'ies')+ex+'</span>'
    :'<span class="h2-big">No clear winner</span> <span class="h2-bigs">'+w.a+'–'+w.b+'–'+w.tie+' over '+n+' benchmark famil'+(n===1?'y':'ies')+ex+', the 95% interval includes 0</span>';
  return '<div class="h2-over"><div class="h2-verdict">'+big+'</div>'+
    '<div class="h2-split"><div class="h2-sn"><span>'+dot(A)+esc(nm(A))+' wins</span><span>'+esc(nm(B))+' wins'+dot(B)+'</span></div><div id="h2-sp"></div>'+
    '</div>'+
    '<div class="h2-sc">'+(few?'<b>No verdict</b> <small>(too few comparable families; raw scores are in the table below)</small>':win?'<b>'+esc(nm(win))+' ahead by '+Math.abs(o.score).toFixed(2)+' SD</b> <small>(95% CI '+Math.min(Math.abs(o.ci95[0]),Math.abs(o.ci95[1])).toFixed(2)+'–'+Math.max(Math.abs(o.ci95[0]),Math.abs(o.ci95[1])).toFixed(2)+')</small>':'<b>No clear leader</b> <small>(score '+sg(o.score)+' SD, 95% CI '+sg(o.ci95[0])+' to '+sg(o.ci95[1])+' includes 0)</small>')+'</div>'+
    ciBar(o,A,B)+
    '<p class="rs">Score = mean over categories of the mean z-score of the benchmark families (each category counts once; z = point lead / spread of all models on that benchmark).</p></div>';
}
function drawSplit(el,j,A,B){
  var w=j.overall.wins,t=el.querySelector('#h2-sp');if(!t)return;
  Z.chart.splitBar(t,{aria:nm(A)+' '+w.a+' wins, '+w.tie+' ties, '+nm(B)+' '+w.b+' wins',parts:[
    {n:w.a,color:col(A),title:nm(A)+' wins '+w.a},{n:w.tie,color:'var(--line)',cls:'t',title:w.tie+' tied',label:w.tie},{n:w.b,color:col(B),title:nm(B)+' wins '+w.b}]});
}
function wl(w,A,B){return '<span style="color:'+col(A)+'">'+w.a+'</span> · '+w.tie+' · <span style="color:'+col(B)+'">'+w.b+'</span>'}
function exNote(c){return c.n_excluded?' <small title="'+esc('families whose two scores were measured at different reasoning effort are listed below but do not count toward wins, ties or the category score')+'">+'+c.n_excluded+' effort-mismatched, not counted</small>':''}
function catOrder(j){return j.categories.slice().sort(function(p,q){return Math.abs(q.score)-Math.abs(p.score)})}
function drawCats(el,j,A,B){
  var t=el.querySelector('#h2-catc');if(!t)return;
  var cs=catOrder(j);
  Z.chart.diverging(t,{pos:{name:nm(B),color:col(B)},neg:{name:nm(A),color:col(A)},rows:cs.map(function(c){
    var lo=c.ci95?-c.ci95[1]:null,hi=c.ci95?-c.ci95[0]:null;
    return {label:esc(pretty(c.category))+exNote(c),v:c.score==null?0:-c.score,lo:lo,hi:hi,left:null,right:null,note:'n='+c.n+' · '+wl(c.wins,A,B),
      title:pretty(c.category)+': score '+sg(c.score)+' over '+c.n+' families; '+nm(A)+' '+c.wins.a+' / '+nm(B)+' '+c.wins.b+' / tie '+c.wins.tie}}),
    max:Math.max.apply(null,cs.map(function(c){return Math.abs(c.score)}).concat([.3]))*1.1});
}
function catHtml(j){
  if(!j.categories.length)return '';
  return '<h3 class="h3">By category <small>bar = mean z of the category’s families, toward the model that leads; label = n families and wins as first model · ties · second model, in the model colours</small></h3><div id="h2-catc"></div>';
}
function effTxt(e){return !e||e==='default'?'unspecified':e}
function flagChips(f,A,B){
  var c='',ea=effTxt(f.effort_a),eb=effTxt(f.effort_b),tip=nm(A)+': '+ea+' · '+nm(B)+': '+eb;
  if(f.counted===false)
    c+='<span class="zd-chip warn" title="'+esc('Reasoning effort differs ('+tip+'), so this pair is not counted toward wins, ties or the category score.')+'">effort differs: '+esc(ea+' vs '+eb)+'</span>';
  else if(f.matched&&f.matched!=='exact')
    c+='<span class="zd-chip warn" title="'+esc('Same reasoning effort ('+ea+'), but another setting differs (matched by '+f.matched.replace(/_/g,' ')+')')+'">other settings differ</span>';
  if(f.source_a==='self_reported'||f.source_b==='self_reported')c+='<span class="zd-chip warn" title="'+esc('self-reported by the model vendor: '+nm(A)+' '+(f.source_a||'?')+', '+nm(B)+' '+(f.source_b||'?'))+'">self-reported</span>';
  return c;
}
function drawFams(el,j,A,B,st){
  var t=el.querySelector('#h2-famc');if(!t)return;
  var raw=st.unit==='raw',order={};catOrder(j).forEach(function(c,i){order[c.category]=i});
  var F=j.families.slice().sort(function(p,q){return (order[p.category]-order[q.category])||((p.counted===false)-(q.counted===false))||(Math.abs(raw?q.diff:(q.z||0))-Math.abs(raw?p.diff:(p.z||0)))});
  var cat={};j.categories.forEach(function(c){cat[c.category]=c});
  var val=function(f){return raw?-f.diff:(f.z==null?null:-f.z)};
  var rows=F.map(function(f){
    var v=val(f),n=f.subsets&&f.subsets.length>1?' <small>'+f.subsets.length+' subsets</small>':'',c=cat[f.category];
    return {off:f.counted===false,group:esc(pretty(f.category)),groupNote:c?(c.score==null?'':'z '+sg(-c.score)+' · ')+wl(c.wins,A,B)+(c.n_excluded?' · +'+c.n_excluded+' effort-mismatched, not counted':''):'',
      label:benchLink(f.name)+(f.version?' <small>v'+esc(f.version)+'</small>':'')+n,chip:flagChips(f,A,B),v:f.counted===false||v==null?0:v,
      left:f1(f.a),right:f1(f.b),note:raw?(f.z==null?'':'z '+sg(-f.z,1)):'Δ '+sg(-f.diff,1),
      title:f.name+': '+nm(A)+' '+f1(f.a)+' vs '+nm(B)+' '+f1(f.b)+' (Δ '+sg(f.diff,1)+(f.z==null?'':', z '+sg(f.z,2))+')'+(f.counted===false?' - effort differs ('+effTxt(f.effort_a)+' vs '+effTxt(f.effort_b)+'), not counted':'')}});
  var mx=Math.max.apply(null,rows.map(function(r){return Math.abs(r.v)}).concat([.1]))*1.08;
  Z.chart.diverging(t,{pos:{name:nm(B),color:col(B)},neg:{name:nm(A),color:col(A)},rows:rows,max:mx});
}
function badge(f){
  if(f.matched==='exact'||!f.matched)return '';
  var t=effTxt(f.effort_a)+' vs '+effTxt(f.effort_b);
  if(f.counted===false)return '<span class="h2-bd warn" tabindex="0" title="'+esc('effort differs: '+t+'; not counted toward wins, ties or the category score')+'">effort differs <small>'+esc(t)+'</small></span>';
  return '<span class="h2-bd" tabindex="0" title="'+esc('matched by '+f.matched.replace(/_/g,' ')+': '+t)+'">'+esc(f.matched==='best_vs_best'?'best vs best':f.matched)+' <small>'+esc(t)+'</small></span>';
}
function benchLink(name){return '<a href="'+Z.link('bench',name)+'">'+esc(name)+'</a>'}
function row(f,A,B,opt){
  var win=f.counted===false?null:f.diff>0?A:f.diff<0?B:null;
  return '<span class="h2-nm">'+(opt.sub?'<span class="h2-sub">':'')+opt.name+(opt.sub?'</span>':'')+'</span>'+
    '<span class="mono h2-v'+(win===A?' h2-w':'')+'" title="'+esc(nm(A))+'">'+dot(A)+f1(f.a)+'</span>'+
    '<span class="mono h2-v'+(win===B?' h2-w':'')+'" title="'+esc(nm(B))+'">'+dot(B)+f1(f.b)+'</span>'+
    '<span class="mono h2-d" style="color:'+(win?'var(--'+win.cn+')':'var(--mute)')+'">'+sg(f.diff,1)+'</span>'+
    '<span class="mono h2-z" title="z-score: lead relative to the spread of all models">'+(f.z==null?'–':'z '+sg(f.z,1))+'</span>'+
    '<span class="h2-b">'+(opt.badge?badge(f):'')+'</span>';
}
function catLbl(f){return '<small class="h2-cat2">'+esc(String(f.category||'').replace(/_/g,' '))+'</small>'}
function famHtml(j,A,B,view){
  var F=j.families.slice();
  var head='<div class="h2-fh"><span>Benchmark</span><span>'+esc(nm(A))+'</span><span>'+esc(nm(B))+'</span><span>diff</span><span>z</span><span>condition</span></div>';
  var out=[];
  if(view==='family'){
    F.sort(function(p,q){return (q.z==null?-1:Math.abs(q.z))-(p.z==null?-1:Math.abs(p.z))||Math.abs(q.diff)-Math.abs(p.diff)});
    F.forEach(function(f){
      var r=row(f,A,B,{name:benchLink(f.name)+(f.version?' <small>v'+esc(f.version)+'</small>':'')+catLbl(f),badge:1});
      if(f.subsets&&f.subsets.length>1)
        out.push('<details class="h2-f"><summary class="h2-r'+(f.counted===false?' h2-off':'')+'">'+r+'</summary><div class="h2-subs">'+f.subsets.map(function(s){
          return '<div class="h2-r h2-rs">'+row({a:s.a,b:s.b,diff:s.a-s.b,z:null},A,B,{name:esc(s.subset),sub:1})+'</div>'}).join('')+'<div class="h2-note">'+f.subsets.length+' subsets, one family: the family value is their mean</div></div></details>');
      else out.push('<div class="h2-r'+(f.counted===false?' h2-off':'')+'">'+r+'</div>');
    });
  }else{
    var L=[];
    F.forEach(function(f){
      if(f.subsets&&f.subsets.length>1)f.subsets.forEach(function(s){L.push({f:f,row:{a:s.a,b:s.b,diff:s.a-s.b,z:null},name:benchLink(f.name)+(f.version?' <small>v'+esc(f.version)+'</small>':'')+'<small class="h2-cat2">'+esc(s.subset)+'</small>'})});
      else L.push({f:f,row:f,name:benchLink(f.name)+(f.version?' <small>v'+esc(f.version)+'</small>':'')+catLbl(f)});
    });
    L.sort(function(p,q){return Math.abs(q.row.diff)-Math.abs(p.row.diff)});
    L.forEach(function(x){var r=Object.assign({},x.row,{matched:x.f.matched,effort_a:x.f.effort_a,effort_b:x.f.effort_b,counted:x.f.counted});out.push('<div class="h2-r'+(x.f.counted===false?' h2-off':'')+'">'+row(r,A,B,{name:x.name,badge:1})+'</div>')});
  }
  return '<div class="h2-fam">'+head+out.join('')+'</div>';
}

/* ---------- section ---------- */
function body(j,A,B,st,ms){
  var n=j.families.length,flag=j.families.filter(function(f){return f.matched&&f.matched!=='exact'}).length;
  var pairSel=ms.length>2?'<div class="h2-pair">Pair: '+ms.slice(1).map(function(m,i){return '<button type="button" class="chip'+(st.k===i+1?' on':'')+'" data-k="'+(i+1)+'" aria-pressed="'+(st.k===i+1)+'">'+dot(ms[0])+esc(nm(ms[0]))+' vs '+dot(m)+esc(nm(m))+'</button>'}).join(' ')+'</div>':'';
  return pairSel+
    '<div class="ctl h2-ctl"><label><input type="checkbox" id="h2-self"'+(st.self?' checked':'')+'> include self-reported (tier C)</label>'+
    '<label><input type="radio" name="h2-view" value="chart"'+(st.view==='chart'?' checked':'')+'> chart</label><label><input type="radio" name="h2-view" value="family"'+(st.view==='family'?' checked':'')+'> table per family</label>'+
    '<label><input type="radio" name="h2-view" value="subset"'+(st.view==='subset'?' checked':'')+'> table per subset</label>'+
    '<span class="h2-pol" title="docs/rules/compare.md section 2">effort matching: same condition if both have it, else same effort; a pair whose efforts still differ is shown greyed and not counted'+(flag?' · <b>'+flag+' of '+n+'</b> flagged':'')+(j.overall.n_excluded?' · <b>'+j.overall.n_excluded+'</b> with different effort listed but not counted':'')+'</span>'+
    (j.preview?'<span class="h2-prev" title="/api/compare is not available on this server; showing bundled sample numbers ('+esc(j.mock_of.join(' vs '))+'), not real data">preview data</span>':'')+'</div>'+
    overallHtml(j,A,B)+catHtml(j)+
    (st.view==='chart'?'<h3 class="h3">Benchmark families <small>grouped by category, biggest lead first; the two raw scores sit at the ends ('+esc(nm(A))+' left, '+esc(nm(B))+' right); Δ = '+esc(nm(B))+' minus '+esc(nm(A))+'; hatched rows have a different reasoning effort on each side and are not counted; chips mark them or a self-reported score</small></h3>'+
      '<div class="ctl"><label><input type="radio" name="h2-unit" value="z"'+(st.unit==='z'?' checked':'')+'> bar = z</label><label><input type="radio" name="h2-unit" value="raw"'+(st.unit==='raw'?' checked':'')+'> bar = raw Δ points</label></div><div id="h2-famc"></div>'
    :'<h3 class="h3">Benchmarks <small>'+(st.view==='family'?'sorted by |z|, biggest separation first; click a row with subsets to expand':'one row per subset, sorted by |diff|')+'; a badge marks a pair that was not measured under the identical condition (hover for the efforts)</small></h3>'+famHtml(j,A,B,st.view));
}
function sentence(js,ms){
  var parts=js.map(function(j,i){
    var A=ms[0],B=ms[i+1],o=j.overall,w=o.wins;
    if(!o.n_comparable)return 'no comparable benchmark between '+dotb(A)+' and '+dotb(B);
    if(o.n_comparable<3)return dotb(A)+' vs '+dotb(B)+': not enough overlap (n='+o.n_comparable+' benchmark famil'+(o.n_comparable===1?'y':'ies')+', at least 3 needed for a verdict)';
    var lo=Math.min(Math.abs(o.ci95[0]),Math.abs(o.ci95[1])).toFixed(2),hi=Math.max(Math.abs(o.ci95[0]),Math.abs(o.ci95[1])).toFixed(2);
    var aw=o.winner===A.slug,bw=o.winner===B.slug,W=aw?A:B,L=aw?B:A,ww=aw?w.a:w.b,lw=aw?w.b:w.a;
    if(!aw&&!bw)return dotb(A)+' vs '+dotb(B)+': no clear leader (95% CI includes 0), wins '+w.a+'–'+w.b+(w.tie?' with '+w.tie+' tied':'')+' over '+o.n_comparable+' benchmark families'+(o.n_excluded?' (+'+o.n_excluded+' effort-mismatched, not counted)':'')+(j.preview?' [preview data]':'');
    return dotb(W)+' leads '+dotb(L)+' by '+Math.abs(o.score).toFixed(2)+' SD (95% CI '+lo+'–'+hi+'), winning '+ww+' of '+o.n_comparable+' benchmark families'+(o.n_excluded?' (+'+o.n_excluded+' effort-mismatched, not counted)':'')+(lw?' and losing '+lw:'')+(w.tie?' ('+w.tie+' tied)':'')+(j.preview?' [preview data]':'');
  });
  return 'On benchmarks (<a href="#cmp-h2h">head-to-head</a>): '+parts.join('; ');
}

function mount(el,ms,sentEl){
  var st={k:1,self:0,view:'chart',unit:'z'},cur={};
  function draw(){
    var j=cur[st.k];if(!j)return;
    el.innerHTML=body(j,ms[0],ms[st.k],st,ms);
    drawSplit(el,j,ms[0],ms[st.k]);drawCats(el,j,ms[0],ms[st.k]);drawFams(el,j,ms[0],ms[st.k],st);
    el.querySelectorAll('input[name="h2-unit"]').forEach(function(r){r.onchange=function(){st.unit=r.value;drawFams(el,j,ms[0],ms[st.k],st);}});
    var s=el.querySelector('#h2-self');if(s)s.onchange=function(){st.self=s.checked?1:0;go()};
    el.querySelectorAll('input[name="h2-view"]').forEach(function(r){r.onchange=function(){st.view=r.value;draw()}});
    el.querySelectorAll('[data-k]').forEach(function(b){b.onclick=function(){st.k=+b.dataset.k;draw()}});
  }
  function go(){
    el.innerHTML='<div class="empty">Loading head-to-head…</div>';
    Promise.all(ms.slice(1).map(function(m,i){return load(ms[0].slug,m.slug,st.self).then(function(j){cur[i+1]=j})})).then(function(){
      draw();
      if(sentEl)sentEl.innerHTML=sentence(ms.slice(1).map(function(m,i){return cur[i+1]}),ms);
    }).catch(function(e){el.innerHTML='<div class="empty">Head-to-head unavailable: '+esc(e.message)+'</div>';if(sentEl)sentEl.textContent='No head-to-head result is available for these models.'});
  }
  go();
}

var css=[
'.h2-off,.h2-off a{color:var(--mute)}.h2-off .h2-v,.h2-off .h2-d,.h2-off .h2-z{opacity:.6}.h2-off{background:repeating-linear-gradient(135deg,transparent 0 6px,var(--soft) 6px 8px)}',
'.h2-bd.warn{border-color:var(--part);color:var(--part)}',
'.h2-big{font-size:22px;font-weight:700;font-family:var(--font-head)}.h2-big .lg2{width:13px;height:13px;margin-right:8px}.h2-bigs{font-size:15px;color:var(--mute);margin-left:6px}.h2-verdict{margin-bottom:10px!important}',
'.h2-split{max-width:760px;margin:4px 0 8px}.h2-sn{display:flex;justify-content:space-between;font-size:12px;margin-bottom:3px}.h2-sn .lg2{width:9px;height:9px;margin:0 5px}.h2-sl{font-size:11px;color:var(--mute);margin-top:3px}',
'.h2-sc small{color:var(--mute)}#h2-catc,#h2-famc{max-width:1000px}',
'.h2-ctl{align-items:center}.h2-pol{color:var(--mute);font-size:12px}.h2-prev{background:var(--soft);border:1px dashed var(--mute);border-radius:10px;padding:1px 8px;font-size:11px;color:var(--mute)}',
'.h2-pair{margin-bottom:8px;display:flex;flex-wrap:wrap;gap:6px;align-items:center}.h2-pair .chip{display:inline-flex;align-items:center;gap:5px;cursor:pointer}.h2-pair .chip.on{outline:2px solid var(--ink)}',
'.h2-verdict{font-size:15px;margin-bottom:8px}.h2-verdict .lg2,.h2-wins .lg2{margin-right:5px;vertical-align:-1px}.h2-sc{margin-left:8px;color:var(--mute)}',
'.h2-ci{position:relative;max-width:720px;margin:6px 0 4px;padding-top:16px}.h2-lbl-l,.h2-lbl-r{position:absolute;top:0;font-size:11px;color:var(--mute)}.h2-lbl-l{left:0}.h2-lbl-r{right:0}',
'.h2-cit{position:relative;height:22px;background:var(--soft);border-radius:4px}',
'.h2-zero{position:absolute;left:50%;top:-2px;bottom:-2px;width:0;border-left:1px solid var(--ink);opacity:.6}',
'.h2-cir{position:absolute;top:8px;height:6px;background:var(--mute);opacity:.45;border-radius:3px}',
'.h2-pt{position:absolute;top:4px;width:14px;height:14px;margin-left:-7px;border-radius:50%;border:2px solid var(--panel);box-sizing:border-box}',
'.h2-wins{margin:8px 0;font-size:13px}.h2-wins b{margin:0 2px}.h2-sep{color:var(--mute);margin:0 6px}',
'.h2-cats{display:grid;grid-template-columns:minmax(90px,170px) minmax(160px,520px) 52px 40px;gap:6px 10px;align-items:center;font-size:13px}.h2-cat{display:contents}',
'.h2-cn{text-transform:capitalize}.h2-cbar{position:relative;height:14px;background:var(--soft);border-radius:3px}.h2-cbar i{position:absolute;top:0;bottom:0;border-radius:2px}.h2-cbar .h2-zero{top:-1px;bottom:-1px}',
'.h2-cv{text-align:right}.h2-cnn{color:var(--mute);font-size:11px}',
'.h2-fam{font-size:13px;overflow-x:auto}.h2-fh,.h2-r{display:grid;grid-template-columns:minmax(190px,1fr) 72px 72px 56px 56px minmax(120px,210px);gap:4px 10px;align-items:center;padding:4px 6px;min-width:640px}',
'.h2-fh{color:var(--mute);font-size:11px;border-bottom:1px solid var(--line)}.h2-r{border-bottom:1px solid var(--line)}',
'details.h2-f>summary{list-style:none;cursor:pointer}details.h2-f>summary::-webkit-details-marker{display:none}details.h2-f>summary .h2-nm:before{content:"▸ ";color:var(--mute)}details.h2-f[open]>summary .h2-nm:before{content:"▾ "}',
'.h2-cat2{display:block;color:var(--mute);font-size:11px;text-transform:capitalize}.h2-v .lg2{width:7px;height:7px;margin-right:4px}.h2-w{font-weight:700}',
'.h2-rs{background:var(--soft)}.h2-sub{padding-left:16px;display:inline-block}.h2-note{font-size:11px;color:var(--mute);padding:3px 22px}',
'.h2-bd{background:var(--soft);border:1px solid var(--line);border-radius:10px;padding:0 7px;font-size:11px;white-space:nowrap;cursor:help}.h2-bd small{color:var(--mute);font-size:10px}'
].join('\n');
var stl=document.createElement('style');stl.id='h2-css';stl.textContent=css;document.head.appendChild(stl);

window.ZH2H={mount:mount};
})();
