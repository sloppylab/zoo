/* read.js: the fine-grained reading view of one paper. Route: #/read/<arxiv>?type=<t>&idea=<slug>&key=1&a=<anchor> (a scrolls to and outlines that chunk)
   Every chunk (paragraph, table, caption) with its label from GET /api/paper-labels?id= (pilot: scripts/pilot/label_paragraphs.py):
   type, plain summary, concepts with relation, claims (v3) or evidence (v1/v2), links to other chunks, citations. Left: minimap coloured by type.
   Right: ideas index (click = filter). Original text one click away. */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
/* type -> [label, colour]; grouped so the minimap reads as: why / how / what was found / boilerplate */
var T={motivation:['Motivation','var(--c3)'],background:['Background','var(--mute)'],related_work:['Related work','var(--mute)'],contribution:['Contribution','var(--c5)'],
  method:['Method','var(--c1)'],design_choice:['Design choice','var(--c1)'],hyperparameter:['Hyperparameter','var(--c6)'],data:['Data','var(--c7)'],infrastructure:['Infrastructure','var(--c6)'],
  experiment_setup:['Setup','var(--c6)'],result:['Result','var(--c2)'],ablation:['Ablation','var(--c2)'],finding:['Finding','var(--c2)'],comparison:['Comparison','var(--c2)'],
  limitation:['Limitation','var(--c4)'],future_work:['Future work','var(--c4)'],safety:['Safety','var(--c8)'],other:['Other','var(--mute)']};
var REL={proposes:'proposes',uses:'uses',adopts_from:'adopts',compares:'compares',evidence_for:'evidence for',evidence_against:'evidence against',replaces:'replaces',motivates:'motivates',mentions:'mentions',details:'details'};
var DIR={positive:['works','var(--c2)'],negative:['does not work','var(--c4)'],neutral:['no clear effect','var(--mute)'],mixed:['mixed','var(--c3)']};
function ty(t){return T[t]||[t||'?','var(--mute)']}
function render(el,ax,P){
  P=P||{};var ftype=P.type||'',fidea=P.idea||'',key=P.key==='1',V=(P.v==='v1'||P.v==='v2')?P.v:'';
  el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';
  return Promise.all([fetch('api/paper-labels?id='+encodeURIComponent(ax)+(V?'&v='+V:'')).then(function(r){return r.ok?r.json():null}),
    fetch('api/paper?id='+encodeURIComponent(ax)).then(function(r){return r.ok?r.json():null})]).then(function(a){
    var D=a[0],meta=a[1];
    if(!D){el.innerHTML='<section class="panel detail"><div class="empty">No paragraph labels for '+esc(ax)+' yet. The pilot has labelled only arXiv 2401.02954 (DeepSeek LLM). <a href="'+esc(Z.link('read','2401.02954'))+'">Open it</a></div></section>';return}
    var C=D.chunks;
    function q(o){var p={type:ftype,idea:fidea,key:key?'1':'',v:V};for(var k in o)p[k]=o[k];for(var k2 in p)if(!p[k2])delete p[k2];return Z.link('read',ax,p)}
    /* ideas index */
    var II={};C.forEach(function(c){(c.label&&c.label.ideas||[]).forEach(function(i){var x=II[i.slug]||(II[i.slug]={slug:i.slug,name:i.name||i.slug,n:0,rels:{}});x.n++;x.rels[i.rel]=(x.rels[i.rel]||0)+1})});
    var ideas=Object.keys(II).map(function(k){return II[k]}).sort(function(x,y){return y.n-x.n});
    var tc={};C.forEach(function(c){var t=c.label&&c.label.type;tc[t]=(tc[t]||0)+1});
    function show(c){var l=c.label||{};if(key&&(l.weight||0)<3)return false;if(ftype&&l.type!==ftype)return false;if(fidea&&!(l.ideas||[]).some(function(i){return i.slug===fidea})&&!(l.claims||[]).some(function(k){return k.about_slug===fidea||k.vs_slug===fidea}))return false;return true}
    var shown=C.filter(show);
    /* header */
    var h='<div class="dh"><div><p style="margin:0 0 6px"><a href="'+esc(Z.link('paper',ax))+'">← Paper page</a> · <a href="'+Z.link('papers')+'">All papers</a></p><h2>'+esc(D.title)+'</h2>'+
      '<div class="sub"><span>'+C.length+' chunks</span><span>'+ideas.length+' ideas</span><span>'+C.reduce(function(s,c){return s+((c.label&&(c.label.claims||c.label.evidence))||[]).length},0)+(D.version==='v3'?' claims':' evidence items')+'</span>'+
      '<span>'+C.reduce(function(s,c){return s+((c.label&&c.label.links)||[]).length},0)+' links</span><span style="color:var(--c3)">pilot labels '+esc(D.version||'v1')+', not reviewed</span>'+(D.stats?'<span title="first words echoed correctly / summary quote found verbatim in the chunk">'+D.stats.aligned+' aligned · '+D.stats.summary_quote_ok+' quotes verified</span>':'')+
      (meta?'<a href="api/paper-pdf?id='+encodeURIComponent(ax)+'" target="_blank" rel="noopener">PDF</a>':'')+'</div></div></div>';
    function chip(on,href,t,col){return '<a class="chip" href="'+esc(href)+'" aria-pressed="'+on+'" style="text-decoration:none'+(col&&!on?';border-left:4px solid '+col:'')+'">'+t+'</a>'}
    h+='<section class="panel" style="margin-top:10px;display:flex;flex-direction:column;gap:8px"><div class="chips"><span style="font-size:12px;align-self:center">Labels:</span>'+chip(!V,q({v:''}),'v3 (concepts + claims)')+chip(V==='v2',q({v:'v2'}),'v2 (grounded)')+chip(V==='v1',q({v:'v1'}),'v1 (first pilot)')+'</div><div class="chips">'+chip(key,q({key:key?'':'1'}),'★ Key points only')+
      chip(!ftype,q({type:''}),'All types')+Object.keys(T).filter(function(t){return tc[t]}).map(function(t){return chip(ftype===t,q({type:ftype===t?'':t}),esc(T[t][0])+' <small>'+tc[t]+'</small>',T[t][1])}).join('')+'</div>'+
      (fidea?'<div class="chips"><span style="font-size:12px;align-self:center">Idea:</span>'+chip(true,q({idea:''}),'💡 '+esc((II[fidea]||{}).name||fidea)+' ×')+'</div>':'')+'</section>';
    /* minimap */
    var mm='<div style="position:sticky;top:70px;display:flex;flex-direction:column;gap:1px;width:18px">'+C.map(function(c){var l=c.label||{},t=ty(l.type),on=show(c);
      return '<a href="#'+esc('c-'+c.anchor)+'" data-jump="'+esc(c.anchor)+'" title="'+esc(c.anchor+' · '+t[0]+(l.summary?': '+l.summary:''))+'" style="display:block;height:'+(3+(l.weight||0)*2)+'px;background:'+t[1]+';opacity:'+(on?1:.18)+';border-radius:1px"></a>'}).join('')+'</div>';
    /* chunks */
    var sec=null,body='';
    shown.forEach(function(c){
      var l=c.label||{},t=ty(l.type);
      if(c.section!==sec){sec=c.section;body+='<h3 class="h3" style="margin:18px 0 6px">'+esc(sec||'Front matter')+'</h3>'}
      var ideasH=(l.ideas||[]).map(function(i){return '<a class="vchip" href="'+esc(q({idea:i.slug}))+'" title="'+esc((REL[i.rel]||i.rel)+(i.how?' · resolved: '+i.how:'')+(i.quote?' · “'+i.quote+'”':''))+'" style="text-decoration:none">💡 '+esc(i.name||i.slug)+' <small style="color:var(--mute)">'+esc(REL[i.rel]||i.rel)+'</small></a>'}).join('');
      var evH=(l.evidence||[]).map(function(e){return '<div style="font-size:12px;margin-top:4px">📏 '+esc(e.claim||'')+': <b>'+esc(String(e.value))+'</b>'+(e.metric?' '+esc(e.metric):'')+(e.baseline?' <span style="color:var(--mute)">vs '+esc(e.baseline)+'</span>':'')+(e.delta!=null?' <b style="color:'+(e.delta>=0?'var(--c2)':'var(--c4)')+'">'+(e.delta>=0?'+':'')+esc(String(e.delta))+'</b>':'')+(e.scale?' <span style="color:var(--mute)">at '+esc(e.scale)+'</span>':'')+'</div>'}).join('');
      var clH=(l.claims||[]).map(function(k){var d=DIR[k.direction]||DIR.neutral;
        return '<div style="font-size:12px;margin-top:4px;padding-left:6px;border-left:3px solid '+d[1]+'" title="'+esc('quote: “'+(k.quote||'')+'”')+'"><b style="color:'+d[1]+'">'+d[0]+'</b> '+
          (k.about_slug?'<a href="'+esc(Z.link('idea',k.about_slug))+'">'+esc(k.about)+'</a>':esc(k.about||''))+(k.vs?' <span style="color:var(--mute)">vs</span> '+(k.vs_slug?'<a href="'+esc(Z.link('idea',k.vs_slug))+'">'+esc(k.vs)+'</a>':esc(k.vs)):'')+
          (k.outcome?' <span style="color:var(--mute)">on '+esc(k.outcome)+'</span>':'')+': '+esc(k.claim||'')+
          ' <small style="color:var(--mute)">'+esc(k.basis||'')+(k.conditions?' · '+esc(k.conditions):'')+'</small>'+
          ((k.numbers||[]).length?' <small class="mono">'+(k.numbers||[]).map(function(x){return esc((x.metric||'')+' '+x.value+(x.baseline!=null?' vs '+x.baseline:''))}).join('; ')+'</small>':'')+'</div>'}).join('');
      var lnH=(l.links||[]).map(function(k){return '<a href="#'+esc('c-'+k.to)+'" data-jump="'+esc(k.to)+'" style="font-size:12px;margin-right:8px">↪ '+esc(k.rel.replace(/_/g,' '))+' '+esc(k.to)+'</a>'}).join('');
      var ciH=(c.cites||[]).map(function(x){return x.arxiv?'<a href="'+esc(Z.link('paper',x.arxiv))+'" style="font-size:12px;margin-right:8px" title="'+esc(x.title||x.key)+'">📄 '+esc((x.title||x.key).slice(0,50))+'</a>':'<span style="font-size:12px;margin-right:8px;color:var(--mute)" title="'+esc(x.title||'')+'">📄 '+esc(x.key)+'</span>'}).join('');
      body+='<div id="'+esc('c-'+c.anchor)+'" style="border-left:4px solid '+t[1]+';padding:6px 10px;margin:6px 0;background:var(--soft);border-radius:4px;opacity:'+((l.weight||0)===0?.6:1)+'">'+
        '<div style="display:flex;gap:8px;align-items:baseline;flex-wrap:wrap"><span style="font-size:11px;font-weight:700;color:'+t[1]+';text-transform:uppercase">'+esc(t[0])+'</span>'+
        '<span style="font-size:11px;color:var(--mute)" class="mono">'+esc(c.anchor)+' · '+esc(c.kind)+'</span>'+((l.weight||0)>=3?'<span title="key point of the paper">★</span>':'')+'</div>'+
        '<div style="font-weight:600;margin:3px 0"'+(l.quote?' title="'+esc('quote: “'+l.quote+'”'+(l.quote_ok===false?' (NOT found in the text)':''))+'"':'')+'>'+esc(l.summary||'')+(l.quote_ok===false?' <small style="color:var(--c4)" title="the supporting quote was not found in the text">unverified</small>':'')+'</div>'+
        (ideasH?'<div class="chips" style="margin:4px 0">'+ideasH+'</div>':'')+clH+evH+(lnH||ciH?'<div style="margin-top:4px">'+lnH+ciH+'</div>':'')+
        '<details style="margin-top:4px"><summary style="font-size:12px;color:var(--mute);cursor:pointer">original text</summary><div style="font-size:13px;line-height:1.5;white-space:pre-wrap;max-width:90ch">'+esc(c.text)+'</div></details></div>'});
    if(!shown.length)body='<div class="empty">No chunk matches these filters.</div>';
    /* ideas index */
    var side='<div style="position:sticky;top:70px;max-height:80vh;overflow:auto"><h3 class="h3">Ideas in this paper</h3>'+ideas.map(function(i){
      var main=Object.keys(i.rels).sort(function(a,b){return i.rels[b]-i.rels[a]})[0];
      return '<div style="font-size:13px;margin:3px 0"><a href="'+esc(q({idea:fidea===i.slug?'':i.slug}))+'"'+(fidea===i.slug?' style="font-weight:700"':'')+'>'+esc(i.name)+'</a> <small style="color:var(--mute)">'+i.n+' · '+esc(REL[main]||main)+'</small></div>'}).join('')+'</div>';
    h+='<div style="display:grid;grid-template-columns:18px minmax(0,1fr) 260px;gap:16px;margin-top:10px">'+mm+'<section>'+body+'</section>'+side+'</div>';
    el.innerHTML=h;Z.readBtn&&Z.readBtn(el,ax);
    if(P.a){var ta=document.getElementById('c-'+P.a);if(ta)setTimeout(function(){ta.scrollIntoView({block:'center'});ta.style.outline='2px solid var(--accent)'},50)}
    el.querySelectorAll('[data-jump]').forEach(function(a){a.onclick=function(e){e.preventDefault();var t=document.getElementById('c-'+a.dataset.jump);if(t){t.scrollIntoView({behavior:'smooth',block:'center'});t.style.outline='2px solid var(--accent)';setTimeout(function(){t.style.outline=''},1500)}}});
  })}
Z.view('read',{title:'Read paper',nav:false,group:'papers',render:function(el,arg,P){if(!arg){location.replace(Z.link('read','2401.02954'));return}return render(el,arg,P)}});
})();
