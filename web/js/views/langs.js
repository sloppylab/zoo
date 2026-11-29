/* langs.js: natural languages. Three kinds of evidence, never merged (py/import_languages.py, docs/LANGUAGES.md):
     claimed   what the maker says (HF model card, later papers)     trained   languages of the datasets the model used
     measured  results on multilingual benchmarks
   Provides: Z.lang.* helpers, the model page "Languages" tab (Z.langModel), dataset language chips (Z.lang.dsHtml),
   the language filter facet (f.lang=<code>[:claimed|trained|measured]), #/langs (all languages) and #/lang/<code> (one language). */
(function(){
var Z=window.Z,esc=Z.esc,$=Z.$,FA=Z.facet;
var L=Z.lang={};
var META={},DN=null;try{DN=new Intl.DisplayNames(['en'],{type:'language'})}catch(e){}
var EV=['claimed','trained','measured'];
var EVLAB={claimed:'Claimed',trained:'Trained on',measured:'Measured'};
var EVTIP={claimed:'The maker says the model supports these languages (Hugging Face model card; later papers and card text).',
  trained:'Languages of the training datasets the model used. Says what data went in, not what the model can do.',
  measured:'The model has a result on a benchmark in this language. Says what was tested, not what the maker promises.'};
var EVCOL={claimed:'var(--c1)',trained:'var(--c3)',measured:'var(--c2)'};
var CAP=36;

/* ---------- names ---------- */
L.name=function(c){
  if(c==='mul')return 'Multilingual (unspecified)';
  var m=META[c];if(m&&m.name&&m.name!==c)return m.name;
  try{var x=DN&&DN.of(c);if(x&&x!==c)return x}catch(e){}
  return c};
L.link=function(c){return Z.link('lang',c)};
/* a language as a link chip. extra = text after the name (a score, a share) */
L.chip=function(c,title,extra,cls){
  return '<a class="fl vchip lgc'+(cls?' '+cls:'')+'" href="'+esc(L.link(c))+'" title="'+esc((title?title+' · ':'')+L.name(c)+' ('+c+'): open the language page')+'">'+esc(L.name(c))+(extra?' <b>'+extra+'</b>':'')+'</a>'};
L.flag=function(why){return '<span class="lg-flag" tabindex="0" title="'+esc(why)+'" aria-label="'+esc(why)+'">!</span>'};
function f1(x){return x==null?'—':(+x).toFixed(1)}

/* ---------- one model: the evidence, grouped ---------- */
L.model=function(m){
  if(m._lg)return m._lg;
  var d=m.lang||{c:[],t:[],m:[],dt:0,du:0},o={claimed:{},trained:{},measured:{},cmul:[],tmul:[],mmul:[],dt:d.dt||0,du:d.du||0};
  d.c.forEach(function(x){if(x.l==='mul')o.cmul.push(x);else(o.claimed[x.l]=o.claimed[x.l]||[]).push(x)});
  d.t.forEach(function(x){if(x[0]==='mul')o.tmul=x[1];else o.trained[x[0]]=x[1]});
  d.m.forEach(function(x){if(x.l==='mul')o.mmul.push(x);else(o.measured[x.l]=o.measured[x.l]||[]).push(x)});
  /* best score per language */
  Object.keys(o.measured).forEach(function(k){o.measured[k].sort(function(a,b){return b.v-a.v})});
  m._lg=o;return o};
function keys(o){return Object.keys(o)}
/* mismatch notes for language c of model m: [] when none */
L.flags=function(m,c){
  var o=L.model(m),w=[],hasC=keys(o.claimed).length>0,hasT=keys(o.trained).length>0;
  if(hasC&&o.measured[c]&&!o.claimed[c])w.push('Measured on '+o.measured[c].map(function(x){return x.b}).filter(function(x,i,a){return a.indexOf(x)===i}).join(', ')+', but the maker does not list '+L.name(c)+' among the supported languages.');
  if(hasT&&o.claimed[c]&&!o.trained[c])w.push('The maker claims '+L.name(c)+', but none of the training datasets we know lists it'+(o.du?' ('+o.du+' of '+o.dt+' datasets have no language information, so this may be a gap in our data).':'.'));
  return w};
L.hasFlag=function(m){var o=L.model(m),r=false;keys(o.measured).concat(keys(o.claimed)).forEach(function(c){if(!r&&L.flags(m,c).length)r=true});return r};
L.count=function(m){var o=L.model(m);return {c:keys(o.claimed).length,t:keys(o.trained).length,mm:keys(o.measured).length}};

/* ---------- model page tab ---------- */
function dsName(DS,id){var x=DS[id];return x?x.name:'dataset '+id}
function srcLink(x){
  if(x.s==='hf_card')return x.u?'<a href="'+esc(x.u)+'" target="_blank" rel="noopener" title="Hugging Face model card: language field">HF card</a>':'HF card';
  var t=x.s==='paper'?'paper':'model card text';
  return '<span title="'+esc(x.raw||'')+'">'+t+'</span>'}
function chipsMore(h,n){return n>CAP?'<details class="lg-more"><summary>show all '+n+'</summary>'+h.slice(CAP).join('')+'</details>':''}
Z.langModel=function(box,m){
  box.innerHTML='<div class="empty">Loading…</div>';
  return Z.data.datasets().then(function(DS){
    var o=L.model(m),n=L.count(m),cl=keys(o.claimed),tr=keys(o.trained),me=keys(o.measured);
    if(!cl.length&&!tr.length&&!me.length&&!o.cmul.length&&!o.tmul.length&&!o.mmul.length){
      box.innerHTML='<div class="empty">No language information for this model yet: the Hugging Face card has no <code>language</code> field'+(o.dt?', '+o.dt+' linked training datasets list no language':', no training datasets are linked')+', and it has no result on a multilingual benchmark.</div>';return}
    var h='<p class="sx">Three kinds of evidence, kept apart: what the maker <b>claims</b>, what the training datasets <b>contain</b>, and what a benchmark <b>measured</b>. A <span class="lg-flag" style="cursor:default">!</span> marks a disagreement between them; hover it for the reason.</p><div class="lg-cards">';
    /* claimed */
    var cm=cl.map(function(c){var xs=o.claimed[c],fl=L.flags(m,c);return L.chip(c,xs.map(function(x){return x.s==='hf_card'?'HF card '+x.r:x.s}).join(', ')+' says '+(xs[0].raw||c))+(fl.length?L.flag(fl.join(' ')):'')});
    var cstated=o.cmul.filter(function(x){return x.n}).map(function(x){return x.n})[0];
    h+=card('claimed',cl.length?cl.length+' languages':(o.cmul.length?(cstated?'"'+cstated+' languages"':'"multilingual"'):'not stated'),
      cm.length?cm.slice(0,CAP).join('')+chipsMore(cm,cm.length):'<span class="mute">The maker lists no languages'+(o.cmul.length?' (only “multilingual”'+(cstated?', '+cstated+' languages':'')+')':'')+'.</span>',
      'Source: '+(keys(o.claimed).length||o.cmul.length?uniq(cl.reduce(function(a,c){return a.concat(o.claimed[c])},[]).concat(o.cmul).map(srcLink)).join(', '):'none'));
    /* trained */
    var tm=tr.map(function(c){var ids=o.trained[c];return L.chip(c,ids.length+' training dataset'+(ids.length>1?'s':'')+': '+ids.slice(0,3).map(function(i){return dsName(DS,i)}).join(', ')+(ids.length>3?', …':''),ids.length>1?'×'+ids.length:'')});
    h+=card('trained',tr.length?tr.length+' languages':(o.tmul.length?'“multilingual”':'unknown'),
      tm.length?tm.slice(0,CAP).join('')+chipsMore(tm,tm.length):'<span class="mute">No linked dataset lists its languages.</span>',
      o.dt?(o.dt-o.du)+' of '+o.dt+' training datasets list their languages'+(o.du?'; '+o.du+' do not, so this list can be incomplete.':'.'):'No training datasets linked.');
    /* measured */
    var mm=me.map(function(c){var xs=o.measured[c],fl=L.flags(m,c);return L.chip(c,xs.map(function(x){return x.b+' '+f1(x.v)}).join('; '),f1(xs[0].v))+(fl.length?L.flag(fl.join(' ')):'')});
    var nb=uniq(me.reduce(function(a,c){return a.concat(o.measured[c].map(function(x){return x.b}))},[]).concat(o.mmul.map(function(x){return x.b})));
    h+=card('measured',me.length?me.length+' languages':(o.mmul.length?'multilingual only':'none'),
      mm.length?mm.slice(0,CAP).join('')+chipsMore(mm,mm.length):'<span class="mute">'+(o.mmul.length?'Only aggregate scores on multilingual benchmarks, no per-language result.':'No result on a multilingual benchmark.')+'</span>',
      nb.length?'Benchmarks: '+nb.map(function(b){return '<a href="'+esc(Z.link('bench',b))+'">'+esc(b)+'</a>'}).join(', '):'');
    h+='</div>';
    /* aggregate multilingual benchmark scores (no language named) */
    if(o.mmul.length)h+='<h3 class="h3">Multilingual benchmarks without a language breakdown <small>score over all languages of the benchmark</small></h3>'+Z.tbl(['Benchmark','>Score (%)','Languages in benchmark','Source'],o.mmul.map(function(x){return '<tr><td><a href="'+esc(Z.link('bench',x.b))+'">'+esc(x.b)+'</a></td><td class="num">'+scoreCell(x)+'</td><td>'+(x.n?x.n:Z.na())+'</td><td>'+esc(x.raw||'')+(x.u?' · '+Z.ext(x.u,'source'):'')+'</td></tr>'}));
    /* side by side */
    var base={};cl.concat(me).forEach(function(c){base[c]=1});var tonly=tr.filter(function(c){return !base[c]}),all=keys(base);
    var inTable=all.slice(),extra=[];
    if(all.length+tonly.length<=60)inTable=inTable.concat(tonly);else extra=tonly;
    inTable.sort(function(a,b){return rank(m,b)-rank(m,a)||L.name(a).localeCompare(L.name(b))});
    if(inTable.length){
      h+='<h3 class="h3">Side by side <small>'+inTable.length+' languages · a dot means evidence of that kind exists</small></h3>';
      h+='<div class="tw"><table class="lg-tbl"><thead><tr><th>Language</th><th title="'+esc(EVTIP.claimed)+'">Claimed</th><th title="'+esc(EVTIP.trained)+'">Trained on</th><th title="'+esc(EVTIP.measured)+'">Measured (best score, %)</th><th></th></tr></thead><tbody>'+inTable.map(function(c){
        var fl=L.flags(m,c),cx=o.claimed[c],tx=o.trained[c],mx=o.measured[c];
        return '<tr><td><a href="'+esc(L.link(c))+'">'+esc(L.name(c))+'</a> <code class="rk">'+esc(c)+'</code></td>'+
          '<td>'+(cx?'<span class="lg-dot" style="background:'+EVCOL.claimed+'"></span> '+cx.map(srcLink).join(', '):'<span class="mute">—</span>')+'</td>'+
          '<td>'+(tx?'<span class="lg-dot" style="background:'+EVCOL.trained+'"></span> '+tx.slice(0,2).map(function(i){return '<button class="dsbtn" data-ds="'+i+'">'+esc(dsName(DS,i))+'</button>'}).join(', ')+(tx.length>2?' <small class="mute">+'+(tx.length-2)+'</small>':''):'<span class="mute">—</span>')+'</td>'+
          '<td>'+(mx?mx.map(function(x){return scoreBar(x)}).join(''):'<span class="mute">—</span>')+'</td>'+
          '<td>'+(fl.length?L.flag(fl.join(' ')):'')+'</td></tr>'}).join('')+'</tbody></table></div>'}
    if(extra.length)h+='<details class="lg-more" style="margin-top:8px"><summary>'+extra.length+' more languages appear only in the training datasets</summary><div style="margin-top:6px">'+extra.map(function(c){return L.chip(c,'trained on',(o.trained[c].length>1?'×'+o.trained[c].length:''))}).join('')+'</div></details>';
    h+='<p class="sx">“Measured” takes the best published score over reasoning efforts and harnesses; hover a score for the condition, click it for the benchmark. Programming languages are not counted.</p>';
    box.innerHTML=h;
    box.querySelectorAll('[data-ds]').forEach(function(b){b.onclick=function(){Z.go('dataset',b.dataset.ds)}});
  });
};
function uniq(a){var s={},o=[];a.forEach(function(x){if(x!=null&&!s[x]){s[x]=1;o.push(x)}});return o}
function rank(m,c){var o=L.model(m);return (o.claimed[c]?4:0)+(o.measured[c]?2:0)+(o.trained[c]?1:0)}
function card(ev,big,body,foot){
  return '<section class="lg-card" style="--ev:'+EVCOL[ev]+'"><h4 title="'+esc(EVTIP[ev])+'"><span class="lg-dot" style="background:var(--ev)"></span>'+EVLAB[ev]+'</h4><div class="lg-big">'+esc(big)+'</div><p class="lg-tip">'+esc(EVTIP[ev])+'</p><div class="lg-chips">'+body+'</div><div class="lg-foot">'+foot+'</div></section>'}
function scoreCell(x){return '<a href="'+esc(Z.link('bench',x.b))+'" title="'+esc(x.b+' · '+(x.raw||'')+(x.u?' · '+x.u:''))+'">'+f1(x.v)+'</a>'}
function scoreBar(x){return '<div class="lg-sb" title="'+esc(x.b+': '+f1(x.v)+' · '+(x.raw||''))+'"><a href="'+esc(Z.link('bench',x.b))+'"><i style="width:'+Math.max(2,Math.min(100,x.v))+'%"></i></a><span>'+f1(x.v)+' <small>'+esc(x.b.replace(/^facebook\//,''))+'</small></span></div>'}

/* ---------- datasets ---------- */
/* html chips for the languages of a dataset (x.langs from /api/datasets); null when unknown */
L.dsHtml=function(x,max){
  var a=x.langs||[];max=max||24;
  if(!a.length)return x.languages&&!/^\s*code\s*$/i.test(x.languages)?esc(String(x.languages).slice(0,80)):null;
  var named=a.filter(function(l){return l.l!=='mul'}),mul=a.filter(function(l){return l.l==='mul'})[0];
  var chip=function(l){return L.chip(l.l,'published as “'+String(x.languages||'').slice(0,60)+'”',l.s!=null?Math.round(l.s*100)+'%':'')};
  var h=named.slice(0,max).map(chip).join('')+(mul?'<a class="fl vchip lgc" href="'+esc(Z.link('langs'))+'" title="The card says multilingual'+(mul.n?' ('+mul.n+' languages)':'')+' without listing the languages">multilingual'+(mul.n?' ('+mul.n+')':'')+'</a>':'');
  if(named.length>max)h+='<details class="lg-more"><summary>+'+(named.length-max)+' more languages</summary>'+named.slice(max).map(chip).join('')+'</details>';
  return '<span class="lg-ds">'+h+'</span>'};

/* ---------- filter facet: f.lang=<code>[:evidence] ---------- */
FA.fields.lang={k:'lang',label:'Supports language',kind:'cat',
  get:function(m){var o=L.model(m),r=[];EV.forEach(function(e){keys(o[e]).forEach(function(c){r.push(c+':'+e);r.push(c)})});
    o.cmul.length&&r.push('mul:claimed','mul');return r},
  vlabel:function(v){var i=v.indexOf(':'),c=i<0?v:v.slice(0,i),e=i<0?'':v.slice(i+1);return L.name(c)+(e?' ('+e+')':'')}};
/* options for the Models list control: languages with a claim or a measurement, by number of models */
L.options=function(CAT){
  if(CAT._lopt)return CAT._lopt;var c={};
  CAT.models.forEach(function(m){var o=L.model(m),s={};keys(o.claimed).concat(keys(o.measured)).forEach(function(k){s[k]=1});keys(s).forEach(function(k){c[k]=(c[k]||0)+1})});
  return CAT._lopt=keys(c).sort(function(a,b){return c[b]-c[a]||L.name(a).localeCompare(L.name(b))}).map(function(k){return [k,L.name(k)+' ('+c[k]+')']})};

/* ---------- /api/languages cache ---------- */
var API={cat:null,p:null};
L.api=function(){return Z.data.catalog().then(function(cat){
  if(API.cat!==cat||!API.p){API.cat=cat;API.p=fetch('api/languages').then(function(r){if(!r.ok)throw new Error('api/languages: HTTP '+r.status);return r.json()}).then(function(j){j.languages.forEach(function(l){META[l.code]=l});return j})}
  return API.p})};

/* ---------- #/langs ---------- */
function index(el,P){
  el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';
  return Promise.all([Z.data.catalog(),L.api()]).then(function(a){
    var CAT=a[0],J=a[1],all=P.all==='1',q=(P.q||'').toLowerCase(),sort=P.sort||'claimed';
    var rows=J.languages.filter(function(l){return l.code!=='mul'&&(all||l.claimed.length||l.measured.length)}).filter(function(l){return !q||(l.name+' '+l.code+' '+(l.family||'')).toLowerCase().indexOf(q)>=0});
    var mx={claimed:1,trained:1,measured:1};rows.forEach(function(l){EV.forEach(function(e){mx[e]=Math.max(mx[e],l[e].length)})});
    var best=function(l){return l.scores.length?l.scores[0].v:-1};
    var S={claimed:function(l){return l.claimed.length},trained:function(l){return l.trained.length},measured:function(l){return l.measured.length},best:best,name:function(l){return l.name}};
    rows.sort(function(x,y){return sort==='name'?x.name.localeCompare(y.name):S[sort](y)-S[sort](x)||x.name.localeCompare(y.name)});
    var nTot=J.languages.filter(function(l){return l.code!=='mul'}).length;
    var bar=function(e,l){var n=l[e].length;return '<td><div class="lg-n" title="'+n+' models"><i style="width:'+(n?Math.max(3,100*n/mx[e]):0)+'%;background:'+EVCOL[e]+'"></i><span>'+n+'</span></div></td>'};
    var h='<section class="panel detail"><h2>Languages</h2><p class="sx">Which natural languages models support, with the three kinds of evidence kept apart. Counts are models in the registry. Click a language for its page, a count for the list of models.</p>'+
      '<div class="lg-ctl"><input type="search" id="lq" placeholder="Search language, code or family" value="'+esc(P.q||'')+'" aria-label="Search languages"><select id="ls" aria-label="Sort">'+[['claimed','Most claimed'],['measured','Most measured'],['trained','Most trained on'],['best','Best score'],['name','Name']].map(function(s){return '<option value="'+s[0]+'"'+(sort===s[0]?' selected':'')+'>Sort: '+s[1]+'</option>'}).join('')+'</select>'+
      '<label><input type="checkbox" id="lall"'+(all?' checked':'')+'> include the '+(nTot-J.languages.filter(function(l){return l.code!=='mul'&&(l.claimed.length||l.measured.length)}).length)+' languages known only from dataset lists</label></div>'+
      '<div class="tw"><table class="lg-tbl"><thead><tr><th>Language</th><th>Family</th><th title="'+esc(EVTIP.claimed)+'">Claimed by</th><th title="'+esc(EVTIP.trained)+'">Trained on by</th><th title="'+esc(EVTIP.measured)+'">Measured on</th><th class="r" title="best score on any benchmark in this language (percent); the benchmark is named under each score, and differs between languages, so do not compare rows">Best score (benchmark)</th></tr></thead><tbody>'+
      rows.slice(0,400).map(function(l){return '<tr><td><a href="'+esc(L.link(l.code))+'">'+esc(l.name)+'</a> <code class="rk">'+esc(l.code)+'</code></td><td>'+(l.family?esc(l.family):'<span class="mute">—</span>')+'</td>'+bar('claimed',l)+bar('trained',l)+bar('measured',l)+'<td class="num">'+(l.scores.length?'<a href="'+esc(Z.link('model',(modelById(CAT,l.scores[0].m)||{}).slug+'/lang'))+'" title="'+esc(l.scores[0].b)+'">'+f1(l.scores[0].v)+'</a><small class="mute" style="display:block;white-space:normal;max-width:22ch;margin-left:auto">on '+esc(String(l.scores[0].b).replace(/^[^\/]+\//,''))+'</small>':'—')+'</td></tr>'}).join('')+'</tbody></table></div>'+(rows.length>400?'<p class="sx">Showing 400 of '+rows.length+'. Search to narrow.</p>':'')+'</section>';
    el.innerHTML=h;
    $('#lq',el).oninput=function(e){var p=e.target.selectionStart;Z.setParams({q:e.target.value});index(el,Z.params().params).then(function(){var i=$('#lq',el);i.focus();i.setSelectionRange(p,p)})};
    $('#ls',el).onchange=function(e){Z.setParams({sort:e.target.value==='claimed'?'':e.target.value});index(el,Z.params().params)};
    $('#lall',el).onchange=function(e){Z.setParams({all:e.target.checked?'1':''});index(el,Z.params().params)};
  })}
function modelById(CAT,id){CAT._byid=CAT._byid||CAT.models.reduce(function(o,m){o[m.id]=m;return o},{});return CAT._byid[id]}

/* ---------- #/lang/<code> ---------- */
function page(el,code){
  el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';
  return Promise.all([Z.data.catalog(),Z.data.datasets(),L.api()]).then(function(a){
    var CAT=a[0],DS=a[1],J=a[2],l=J.languages.filter(function(x){return x.code===code})[0];
    if(!l){el.innerHTML='<section class="panel detail"><p><a href="'+Z.link('langs')+'">← All languages</a></p><div class="empty">No model, dataset or benchmark in the registry mentions the language “'+esc(code)+'”.</div></section>';return}
    var M=function(id){return modelById(CAT,id)},mlink=function(m,ev){return '<a class="fl vchip lgc" href="'+esc(Z.link('model',m.slug+'/lang'))+'" title="Languages tab of '+esc(m.slug)+'">'+esc(m.slug)+'</a>'};
    var h='<section class="panel detail"><p style="margin:0 0 6px"><a href="'+Z.link('langs')+'">← All languages</a></p><div class="dh"><div><h2>'+esc(l.name)+'</h2><div class="sub"><span class="mono">'+esc(l.code)+'</span>'+(l.iso3&&l.iso3!==l.code?'<span class="mono" title="ISO 639-3">'+esc(l.iso3)+'</span>':'')+(l.family?'<span>'+esc(l.family)+'</span>':'')+(l.script?'<span>'+esc(l.script)+' script</span>':'')+'</div></div></div>';
    h+='<div class="lg-cards">'+EV.map(function(e){var n=l[e].length;return '<section class="lg-card" style="--ev:'+EVCOL[e]+'"><h4 title="'+esc(EVTIP[e])+'"><span class="lg-dot" style="background:var(--ev)"></span>'+EVLAB[e]+' by</h4><div class="lg-big">'+n+' <small>model'+(n===1?'':'s')+'</small></div><p class="lg-tip">'+esc(EVTIP[e])+'</p>'+(n?'<div class="lg-foot"><a href="'+esc(FA.href('lang',code+':'+e,{merge:false}))+'">Open these in the Models list</a></div>':'')+'</section>'}).join('')+'</div>';
    /* measured */
    h+='<h3 class="h3">Measured <small>'+l.scores.length+' results on '+uniq(l.scores.map(function(s){return s.b})).length+' benchmarks</small></h3>';
    if(l.scores.length){
      var byB={};l.scores.forEach(function(s){(byB[s.b]=byB[s.b]||[]).push(s)});
      var rows=Object.keys(byB).sort(function(x,y){return byB[y].length-byB[x].length}).map(function(b){return {label:b.replace(/^facebook\//,''),points:byB[b].map(function(s){var m=M(s.m);return {x:s.v,title:(m?m.slug:s.m)+' · '+b,color:'c2',href:m?Z.link('model',m.slug+'/lang'):null}})}});
      h+='<div id="lgdots"></div>';
      h+=Z.tbl(['Model','Benchmark','>Score (%)','Claimed?'],l.scores.slice(0,25).map(function(s){var m=M(s.m);if(!m)return '';var cl=L.model(m).claimed[code],hasC=keys(L.model(m).claimed).length;
        return '<tr><td><a href="'+esc(Z.link('model',m.slug+'/lang'))+'">'+esc(m.slug)+'</a></td><td><a href="'+esc(Z.link('bench',s.b))+'">'+esc(s.b)+'</a></td><td class="num"><a href="'+esc(Z.link('bench',s.b))+'" title="open the benchmark">'+f1(s.v)+'</a></td><td>'+(cl?'yes':hasC?'no '+L.flag('Measured in '+l.name+', but the maker does not list it among the supported languages.'):'<span class="mute" title="the maker lists no languages">not stated</span>')+'</td></tr>'}));
      if(l.scores.length>25)h+='<p class="sx">Top 25 of '+l.scores.length+' by score.</p>';
    }else h+='<div class="empty">No per-language benchmark result in the registry for '+esc(l.name)+'.'+(l.benches.length?'':' No benchmark that names this language is known.')+'</div>';
    if(l.benches.length)h+='<p class="sx">Benchmarks for this language: '+l.benches.map(function(b){return '<a href="'+esc(Z.link('bench',b.name))+'">'+esc(b.name)+'</a>'}).join(', ')+'</p>';
    /* claimed */
    var cm=l.claimed.map(M).filter(Boolean);
    h+='<h3 class="h3">Claimed <small>'+cm.length+' models list it on their Hugging Face card</small></h3>'+(cm.length?'<div class="lg-chips">'+cm.map(function(m){return mlink(m)}).join('')+'</div>':'<div class="empty">No model in the registry claims '+esc(l.name)+'.</div>');
    /* trained */
    var tm=l.trained.map(M).filter(Boolean),dsl=l.datasets.map(function(d){return {x:DS[d[0]],s:d[1],n:d[2]}}).filter(function(d){return d.x});
    dsl.sort(function(p,q){return (q.x.users||[]).length-(p.x.users||[]).length});
    h+='<h3 class="h3">Trained on <small>'+tm.length+' models used a dataset in this language</small></h3>'+(tm.length?'<div class="lg-chips">'+tm.slice(0,60).map(function(m){return mlink(m)}).join('')+(tm.length>60?' <small class="mute">+'+(tm.length-60)+' more</small>':'')+'</div>':'<div class="empty">No linked training dataset lists '+esc(l.name)+'.</div>');
    if(dsl.length)h+='<h3 class="h3">Datasets in this language <small>'+dsl.length+'</small></h3>'+Z.tbl(['Dataset','>Share','>Models trained on it'],dsl.slice(0,40).map(function(d){return '<tr><td><button class="dsbtn" data-ds="'+d.x.id+'">'+esc(d.x.name)+'</button> <small class="mute">'+esc(d.x.kind||'')+'</small></td><td class="num">'+(d.s!=null?Math.round(d.s*100)+'%':Z.na())+'</td><td class="num">'+(d.x.users||[]).length+'</td></tr>'}))+(dsl.length>40?'<p class="sx">Top 40 of '+dsl.length+' by number of models.</p>':'');
    /* disagreement */
    var mism=l.measured.map(M).filter(function(m){return m&&keys(L.model(m).claimed).length&&!L.model(m).claimed[code]});
    if(mism.length)h+='<h3 class="h3">Tested but not claimed <small>'+mism.length+' models have a result here, but their card does not list '+esc(l.name)+'</small></h3><div class="lg-chips">'+mism.map(function(m){return mlink(m)}).join('')+'</div>';
    h+='</section>';
    el.innerHTML=h;
    el.querySelectorAll('[data-ds]').forEach(function(b){b.onclick=function(){Z.go('dataset',b.dataset.ds)}});
    var dd=$('#lgdots',el);if(dd&&Z.chart&&l.scores.length)Z.chart.dots(dd,{rows:rows,xLabel:'score (%)'});
  })}

/* ---------- style (own, light and dark through the shared variables) ---------- */
var st=document.createElement('style');st.textContent=
'.lg-cards{display:grid;grid-template-columns:repeat(auto-fit,minmax(260px,1fr));gap:10px;margin:10px 0}'+
'.lg-card{background:var(--bg);border:1px solid var(--line);border-top:3px solid var(--ev);border-radius:8px;padding:10px 12px;min-width:0}'+
'.lg-card h4{margin:0;font-size:12px;letter-spacing:.05em;text-transform:uppercase;color:var(--mute);display:flex;gap:6px;align-items:center}'+
'.lg-big{font-family:var(--font-head);font-size:20px;font-weight:600;margin:2px 0}.lg-big small{font-size:12px;color:var(--mute);font-weight:400}'+
'.lg-tip{margin:0 0 6px;color:var(--mute);font-size:12px}.lg-chips{line-height:1.9}.lg-foot{margin-top:8px;color:var(--mute);font-size:12px}'+
'.lg-dot{display:inline-block;width:9px;height:9px;border-radius:50%;flex:none}'+
'a.lgc b{font-weight:600;font-family:var(--font-mono);font-size:11px;margin-left:2px}'+
'.lg-flag{display:inline-flex;align-items:center;justify-content:center;width:15px;height:15px;border-radius:50%;background:var(--part-bg);color:var(--part);border:1px solid var(--part);font-size:10px;font-weight:700;margin:0 4px 0 -2px;cursor:help;vertical-align:1px}'+
'.lg-more summary{cursor:pointer;color:var(--mute);font-size:12px;display:inline-block}.lg-more[open] summary{display:block;margin-bottom:4px}'+
'.lg-tbl td{vertical-align:top}.mute{color:var(--mute)}'+
'.lg-sb{display:flex;align-items:center;gap:8px;min-width:150px}.lg-sb a{flex:1;height:8px;background:var(--soft);border-radius:4px;display:block}.lg-sb i{display:block;height:8px;background:var(--c2);border-radius:4px}.lg-sb span{font-family:var(--font-mono);font-size:12px;white-space:nowrap}.lg-sb small{color:var(--mute);font-family:var(--font-body)}'+
'.lg-n{position:relative;min-width:90px;height:18px;background:var(--soft);border-radius:4px}.lg-n i{position:absolute;left:0;top:0;bottom:0;border-radius:4px;opacity:.55}.lg-n span{position:relative;font-family:var(--font-mono);font-size:12px;padding:0 6px;line-height:18px}'+
'.lg-ctl{display:flex;gap:8px;flex-wrap:wrap;align-items:center;margin:8px 0}.lg-ctl input[type=search],.lg-ctl select{font:inherit;padding:6px 8px;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--ink)}.lg-ctl label{font-size:12px;color:var(--mute)}'+
'.lg-ds{display:inline}';
document.head.appendChild(st);

Z.view('langs',{title:'Languages',nav:true,render:function(el,arg,P){return index(el,P||{})}});
Z.view('lang',{title:'Language',nav:false,group:'langs',render:function(el,arg){if(!arg){location.replace(Z.link('langs'));return}return page(el,arg)}});
})();
