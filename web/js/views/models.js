/* models.js: model list + detail split pane. Routes: #/models?q=&sort=&f.cls=&f.org=&f.fresh=  and  #/model/<slug>/<tab>. Detail rendering lives in model.js (Z.renderModel). */
(function(){
var Z=window.Z,esc=Z.esc,$=Z.$,CAT=null;
var FRESH=[[0,'Any release date'],[3,'Released ≤ 3 months'],[6,'≤ 6 months'],[12,'≤ 1 year'],[24,'≤ 2 years'],[-24,'Older than 2 years']];
var SORTS=[['rel','Newest release'],['upd','Recently updated'],['ev','Newest results'],['n','Most benchmark results'],['params','Total params'],['active','Active params'],['ctx','Context length'],['name','Name']];
var SIZES=[['lt1b','<1B',0,1e9],['1-10b','1-10B',1e9,1e10],['10-40b','10-40B',1e10,4e10],['40-150b','40-150B',4e10,1.5e11],['gt150b','>150B',1.5e11,1e99]];
var ARCHS=[['moe','MoE'],['dense','Dense'],['hybrid','Hybrid']];
var CTXS=[[8000,'8k'],[32000,'32k'],[128000,'128k'],[1000000,'1M']];
var LICS=[['osi','OSI license'],['restricted','Restricted / custom'],['noncommercial','Non-commercial']];
var ACTIVE_STEPS=[1,3,8,20,40,100];
var BENCHN=null,FA=Z.facet;
function freshOk(m,f){if(!f)return true;var a=Z.ageM(m.rel);if(a==null)return false;return f>0?a<=f:a>-f}
function reqComps(){return CAT.components.filter(function(c){return c.req})}
function bar(m){return '<div class="bar" title="11 required components">'+reqComps().map(function(c){var it=m.items[c.name];return '<i class="s-'+(it?it.s:'unknown')+'"></i>'}).join('')+'</div>'}
function orgs(){var s={};CAT.models.forEach(function(m){if(m.org&&m.audited){var k=m.org.split(/[(\/,]/)[0].trim();s[k]=1}});return Object.keys(s).sort()}
/* list filters live in the hash params so a link reproduces the list. F.f holds every f.<field> (grammar: see facets.js) */
function filt(P){return {q:P.q||'',sort:P.sort||'rel',fresh:+(P['f.fresh']||0),min:P['f.min']||'',f:FA.fromParams(P)}}
function keep(F){var o={q:F.q,sort:F.sort==='rel'?'':F.sort,'f.fresh':F.fresh||'','f.min':F.f.bench?F.min:''};Object.keys(F.f).forEach(function(k){o['f.'+k]=F.f[k]});return o}
function set(v){return v?v.split(','):[]}
function indepN(m){return m.evals.filter(function(e){return e.kind!=='self_reported'}).length}
function topBenches(){if(BENCHN)return BENCHN;var c={};CAT.models.forEach(function(m){var s={};m.evals.forEach(function(e){if(e.v!=null)s[e.bench]=1});Object.keys(s).forEach(function(b){c[b]=(c[b]||0)+1})});
  BENCHN=Object.keys(c).sort(function(a,b){return c[b]-c[a]||a.localeCompare(b)}).slice(0,40).map(function(b){return [b,c[b]]});return BENCHN}
function facetOk(m,F){var ok=true;Object.keys(F.f).forEach(function(k){if(ok&&!FA.match(m,k,F.f[k],{min:F.min}))ok=false});return ok}
function filtered(F){
  var q=F.q.toLowerCase();
  var L=CAT.models.filter(function(m){return freshOk(m,F.fresh)&&facetOk(m,F)&&(!q||(m.slug+' '+m.name+' '+(m.org||'')).toLowerCase().indexOf(q)>=0)});
  var K={rel:function(m){return m.rel||''},upd:function(m){return m.upd||''},ev:function(m){return m.ev_last||''}}[F.sort];
  if(K)L=L.slice().sort(function(a,b){return K(b).localeCompare(K(a))});
  else if(F.sort==='params'||F.sort==='active'||F.sort==='ctx'){var nk={params:'ptot',active:'active',ctx:'ctx'}[F.sort];
    L=L.slice().sort(function(a,b){var x=a[nk],y=b[nk];if(x==null&&y==null)return 0;if(x==null)return 1;if(y==null)return -1;return y-x})}
  else if(F.sort==='n')L=L.slice().sort(function(a,b){return b.evals.length-a.evals.length});
  else if(F.sort==='name')L=L.slice().sort(function(a,b){return a.slug.localeCompare(b.slug)});
  return L}
var st={F:null,slug:null,tab:'ov',el:null};

function render(el,arg,P,rest){
  CAT=null;
  /* path-style filters (#/models/f.arch=moe/f.ctx=128000) are an alias of the query style */
  var segs=[arg].concat(rest?rest.split('/'):[]).filter(Boolean),pathF=segs.filter(function(x){return /^(f\.|q=|sort=)/.test(x)});
  if(pathF.length){P=Object.assign({},P);pathF.forEach(function(x){var i=x.indexOf('=');P[x.slice(0,i)]=x.slice(i+1)});arg='';rest=segs.filter(function(x){return pathF.indexOf(x)<0}).join('/')}
  return Promise.all([Z.data.catalog(),Z.data.datasets()]).then(function(r){
    CAT=r[0];FA.setDatasets(r[1]);st.F=filt(P);st.el=el;
    var slug=arg;
    if(!slug){var L=filtered(st.F),d=L.filter(function(m){return m.audited&&m.evals.length})[0]||L.filter(function(m){return m.evals.length})[0]||L[0]||CAT.models[0];slug=d&&d.slug}   // the top of the list as shown, so the detail always belongs to the filtered set
    st.slug=slug;st.tab=rest||'ov';
    var first=!el.querySelector('#list');
    if(first)el.innerHTML='<div class="layout"><aside class="panel list" id="list"></aside><section class="panel detail" id="detail"></section></div>';
    if(first||el.dataset.q!==JSON.stringify(st.F)){renderList();el.dataset.q=JSON.stringify(st.F)}
    else markCurrent();
    return Z.renderModel($('#detail',el),slug,st.tab);
  });
}
function chipText(k,raw,F){
  if(k==='bench')return 'Result on '+raw+(F.min!==''?' ≥ '+F.min:'');
  if(k==='indep')return 'Independent results';
  if(k==='dataset')return 'Trained on '+FA.valueLabel(k,raw);
  if(k.indexOf('p.')===0)return FA.label(k)+' = '+raw+' · '+CAT.models.filter(function(m){return FA.match(m,k,raw)}).length+' models';
  return FA.label(k)+': '+FA.valueLabel(k,raw)}
function renderList(){
  var F=st.F,el=st.el;
  var f='<div class="filters"><div class="chips" id="act" aria-label="Active filters"></div><div class="cnt" id="cnt"></div><input type="search" id="q" placeholder="Search model or organization" value="'+esc(F.q)+'" aria-label="Search models"><div class="chips" id="clsrow">'+
  [['all','All']].concat(Object.keys(Z.CLS).map(function(k){return [k,Z.CLS[k][0]]})).map(function(x){var n=x[0]==='all'?CAT.models.length:CAT.models.filter(function(m){return m.cls===x[0]}).length;return '<button class="chip" data-v="'+x[0]+'" title="'+esc(x[0]==='all'?'':Z.CLS[x[0]][2])+'" aria-pressed="'+((F.f.cls||'all')===x[0])+'">'+x[1]+' <small>'+n+'</small></button>'}).join('')+'</div>'+
  '<select id="org" aria-label="Organization"><option value="">All organizations</option>'+orgs().map(function(o){return '<option'+(F.f.org===o?' selected':'')+'>'+esc(o)+'</option>'}).join('')+'</select>'+
  '<div style="display:flex;gap:6px"><select id="fresh" aria-label="Freshness" style="flex:1">'+FRESH.map(function(x){return '<option value="'+x[0]+'"'+(F.fresh==x[0]?' selected':'')+'>'+x[1]+'</option>'}).join('')+'</select>'+
  '<select id="sort" aria-label="Sort" style="flex:1">'+SORTS.map(function(x){return '<option value="'+x[0]+'"'+(F.sort===x[0]?' selected':'')+'>Sort: '+x[1]+'</option>'}).join('')+'</select></div>'+
  '<details id="more"><summary style="cursor:pointer;color:var(--mute);font-size:12px">More filters <small id="nf"></small></summary><div id="facets" style="max-height:34vh;overflow:auto;display:flex;flex-direction:column;gap:8px;margin-top:8px"></div></details>'+
  '</div><div class="rows" id="rows"></div>';
  $('#list',el).innerHTML=f;
  function sync(){Z.setParams(keep(F));el.dataset.q=JSON.stringify(F)}
  function chg(k,v,full){if(v===''||v==null)delete F.f[k];else F.f[k]=v;if(k!=='bench'&&!F.f.bench)F.min='';sync();if(full!==false)facets();acts();rows()}
  function tog(k,v){var a=set(F.f[k]),i=a.indexOf(v);if(i>=0)a.splice(i,1);else a.push(v);chg(k,a.join(','))}
  function lab(t){return '<div style="font-size:11px;color:var(--mute);text-transform:uppercase;letter-spacing:.04em;margin-bottom:3px">'+t+'</div>'}
  function multi(k,opts){var a=set(F.f[k]);return '<div class="chips">'+opts.map(function(o){return '<button type="button" class="chip" data-tog="'+k+'" data-v="'+o[0]+'" aria-pressed="'+(a.indexOf(o[0])>=0)+'">'+o[1]+'</button>'}).join('')+'</div>'}
  function sel(id,opts,cur){return '<select id="'+id+'">'+opts.map(function(o){return '<option value="'+o[0]+'"'+(String(o[0])===String(cur)?' selected':'')+'>'+esc(o[1])+'</option>'}).join('')+'</select>'}
  function facets(){
    var B=topBenches();if(F.f.bench&&!B.some(function(b){return b[0]===F.f.bench}))B=B.concat([[F.f.bench,0]]);
    var ctxv=F.f.ctx&&/^\d+$/.test(F.f.ctx)?F.f.ctx:'',actv=F.f.active&&/^\d+$/.test(F.f.active)?F.f.active:'';
    var fk=Object.keys(FA.fields).filter(function(k){var d=FA.fields[k];return d.kind==='cat'||d.kind==='num'||d.kind==='date'||k==='dataset'});
    $('#facets',el).innerHTML=
      '<div>'+lab('Any field')+'<div style="display:flex;gap:6px"><select id="afk" aria-label="Field" style="flex:1">'+fk.map(function(k){return '<option value="'+k+'">'+esc(FA.label(k))+'</option>'}).join('')+'</select><input id="afv" placeholder="value, 5B..13B, 128K.." style="flex:1;min-width:0;font:inherit;padding:7px;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--ink)" aria-label="Value"><button type="button" class="chip" id="afa">Add</button></div></div>'+
      '<div>'+lab('Total parameters')+multi('size',FA.SIZES.map(function(x){return [x[0],x[1]]}))+'</div>'+
      '<div>'+lab('Active parameters at most (MoE)')+sel('fact',[['','Any']].concat(ACTIVE_STEPS.map(function(n){return [n,n+'B']})),actv)+'</div>'+
      '<div>'+lab('Architecture')+multi('arch',ARCHS)+'</div>'+
      '<div>'+lab('Feature pages')+'<div class="chips">'+[['attn','MLA'],['attn','GQA'],['attn','sparse attention'],['attn','linear hybrid'],['pos','YaRN'],['p.load_balancing','noaux_tc'],['engram','yes'],['mtp','yes'],['prec','fp8']].map(function(x){return '<a class="fl vchip" href="'+esc(Z.featLink(x[0],x[1]))+'">'+esc(x[1]==='yes'?x[0]:x[1])+'</a>'}).join('')+'</div></div>'+
      '<div>'+lab('Engram (n-gram lookup memory)')+multi('engram',[['yes','Has Engram'],['no','No Engram']])+'</div>'+
      '<div>'+lab('Supports language')+langCtl(F.f.lang||'')+'</div>'+
      '<div>'+lab('Minimum context')+sel('fctx',[['','Any']].concat(CTXS.map(function(x){return [x[0],x[1]]})),ctxv)+'</div>'+
      '<div>'+lab('License kind')+multi('lic',LICS)+'</div>'+
      '<label style="display:flex;gap:6px;align-items:center"><input type="checkbox" id="find"'+(F.f.indep?' checked':'')+'> Has independent results <small style="color:var(--mute)">(not self-reported)</small></label>'+
      '<div>'+lab('Has score on benchmark')+'<div style="display:flex;gap:6px">'+sel('fbench',[['','Any / none']].concat(B.map(function(b){return [b[0],b[0]+(b[1]?' ('+b[1]+')':'')]})),F.f.bench||'')+
      '<input type="number" id="fmin" placeholder="min" step="any" value="'+esc(F.min)+'" style="width:72px;font:inherit;padding:7px;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--ink)" aria-label="Minimum score"'+(F.f.bench?'':' disabled')+'></div>'+(F.f.bench?'<div style="font-size:11px;color:var(--mute);margin-top:2px">Best reported score; sources and settings can differ.</div>':'')+'</div>';
    var d=$('#facets',el);
    d.querySelectorAll('[data-tog]').forEach(function(b){b.onclick=function(){tog(b.dataset.tog,b.dataset.v)}});
    langBind(d,function(v){chg('lang',v)});
    $('#fact',el).onchange=function(e){chg('active',e.target.value)};
    $('#fctx',el).onchange=function(e){chg('ctx',e.target.value)};
    $('#find',el).onchange=function(e){chg('indep',e.target.checked?'1':'')};
    $('#fbench',el).onchange=function(e){F.min=e.target.value?F.min:'';chg('bench',e.target.value)};
    $('#fmin',el).oninput=function(e){F.min=e.target.value;sync();acts();rows()};
    $('#afa',el).onclick=function(){var v=$('#afv',el).value.trim();if(v)chg($('#afk',el).value,v)};
    $('#afv',el).onkeydown=function(e){if(e.key==='Enter')$('#afa',el).click()};
  }
  function acts(){
    var ks=Object.keys(F.f).filter(function(k){return k!=='cls'||true});
    $('#act',el).innerHTML=ks.map(function(k){return '<button type="button" class="chip" data-rm="'+esc(k)+'" title="Remove filter" aria-pressed="true">'+esc(chipText(k,F.f[k],F))+' ×</button>'+(FA.featOk&&FA.featOk(k,F.f[k])?' <a class="fl ff" href="'+esc(Z.featLink(k,F.f[k]))+'" title="About this feature: paper, code, adoption">about</a>':'')}).join('')+(ks.length>1?'<button type="button" class="chip" data-rm="*" title="Remove all filters">clear all</button>':'');
    $('#nf',el).textContent=nFacets(F)?'('+nFacets(F)+' active)':'';
    $('#act',el).querySelectorAll('[data-rm]').forEach(function(b){b.onclick=function(){if(b.dataset.rm==='*'){F.f={};F.min='';sync();renderList()}else{F.min=b.dataset.rm==='bench'?'':F.min;chg(b.dataset.rm,'');$('#clsrow',el).querySelectorAll('.chip').forEach(function(c){c.setAttribute('aria-pressed',(F.f.cls||'all')===c.dataset.v)})}}});
  }
  facets();acts();
  $('#q',el).oninput=function(e){F.q=e.target.value;sync();rows()};
  $('#org',el).onchange=function(e){chg('org',e.target.value)};
  $('#fresh',el).onchange=function(e){F.fresh=+e.target.value;sync();rows()};
  $('#sort',el).onchange=function(e){F.sort=e.target.value;sync();rows()};
  $('#clsrow',el).querySelectorAll('.chip').forEach(function(b){b.onclick=function(){chg('cls',b.dataset.v==='all'?'':b.dataset.v,false);renderList()}});
  rows();
}
/* language filter: f.lang=<code>[:claimed|trained|measured]; the evidence kinds are explained in views/langs.js */
function langCtl(cur){var i=cur.indexOf(':'),code=i<0?cur:cur.slice(0,i),ev=i<0?'':cur.slice(i+1).split(',')[0],o=Z.lang?Z.lang.options(CAT):[];
  if(code&&!o.some(function(x){return x[0]===code}))o=[[code,Z.lang.name(code)]].concat(o);
  return '<div style="display:flex;gap:6px"><select id="flang" aria-label="Language" style="flex:1;min-width:0"><option value="">Any language</option>'+o.map(function(x){return '<option value="'+esc(x[0])+'"'+(x[0]===code?' selected':'')+'>'+esc(x[1])+'</option>'}).join('')+'</select>'+
    '<select id="flev" aria-label="Kind of evidence" title="claimed: the maker says so. trained on: a training dataset has it. measured: a multilingual benchmark result." style="flex:1;min-width:0">'+[['','any evidence'],['claimed','claimed'],['trained','trained on'],['measured','measured']].map(function(x){return '<option value="'+x[0]+'"'+(ev===x[0]?' selected':'')+'>'+x[1]+'</option>'}).join('')+'</select></div>'}
function langBind(d,cb){var a=$('#flang',d),b=$('#flev',d);if(!a)return;var f=function(){cb(a.value?a.value+(b.value?':'+b.value:''):'')};a.onchange=f;b.onchange=f}
function nFacets(F){return Object.keys(F.f).filter(function(k){return k!=='cls'&&k!=='org'}).length}
function markCurrent(){st.el.querySelectorAll('#rows .row').forEach(function(r){r.setAttribute('aria-current',r.dataset.slug===st.slug)})}
function sv(m,k){var v={params:['total',m.ptot,Z.fmt.params],active:['active',m.active,Z.fmt.params],ctx:['ctx',m.ctx,function(x){return x>=1e6?(x/1e6)+'M':Math.round(x/1000)+'k'}],n:['results',m.evals.length,String]}[k];
  return v?'<span class="mono">'+v[0]+' '+(v[1]==null?'<span style="color:var(--na)">?</span>':v[2](v[1]))+'</span>':''}
function rows(){
  var F=st.F,el=st.el,L=filtered(F);
  var ks=Object.keys(F.f),desc=ks.map(function(k){return chipText(k,F.f[k],F)}).join(' · ');
  $('#cnt',el).innerHTML='<b>'+L.length+'</b> of '+CAT.models.length+' models'+(F.q?' matching “'+esc(F.q)+'”':'')+'';
  var cnt=ks.length?'<div style="color:var(--mute);font-size:11px;padding:4px 12px" title="Models missing a field are excluded when a filter needs that field">Models missing a filtered field are excluded.</div>':'';
  var P=keep(F);
  $('#rows',el).innerHTML=cnt+(L.length?L.map(function(m){var v=Z.cls(m);
    return '<a class="row" href="'+Z.link('model',m.slug,P)+'" data-slug="'+esc(m.slug)+'" aria-current="'+(m.slug===st.slug)+'"><div class="t"><span class="n">'+esc(m.slug)+'</span><span class="pill '+v.c+'">'+v.t+'</span></div><div class="m"><span>'+esc((m.org||'').split(/[(\/,]/)[0])+'</span><span title="'+(m.rel_approx?'approximate: HF repo creation date or the YYMM stamp in the name':'release date')+(m.seen?' · first seen in the registry '+m.seen:'')+(m.upd?' · weights/card last changed '+m.upd:'')+'">'+(m.rel?(m.rel_approx?'~':'')+esc(m.rel)+' · '+Z.fmt.ago(m.rel):'date ?')+'</span>'+sv(m,F.sort)+'</div><div style="margin-top:3px">'+Z.pickBtn(m.slug)+'</div>'+(m.audited&&Z.verdict(m).k!=='api'?bar(m):'')+'</a>'}).join(''):'<div class="empty" style="margin:12px">No models match.</div>');
}
Z.view('models',{title:'Models',nav:true,keep:true,render:render});
Z.view('model',{title:'Model',nav:false,group:'models',keep:true,render:render});
})();
