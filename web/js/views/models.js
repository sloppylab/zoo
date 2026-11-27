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
var BENCHN=null;
function freshOk(m,f){if(!f)return true;var a=Z.ageM(m.rel);if(a==null)return false;return f>0?a<=f:a>-f}
function reqComps(){return CAT.components.filter(function(c){return c.req})}
function bar(m){return '<div class="bar" title="11 required components">'+reqComps().map(function(c){var it=m.items[c.name];return '<i class="s-'+(it?it.s:'unknown')+'"></i>'}).join('')+'</div>'}
function orgs(){var s={};CAT.models.forEach(function(m){if(m.org&&m.audited){var k=m.org.split(/[(\/,]/)[0].trim();s[k]=1}});return Object.keys(s).sort()}
/* list filters live in the hash params so a link reproduces the list */
function filt(P){return {q:P.q||'',sort:P.sort||'rel',v:P['f.cls']||'all',org:P['f.org']||'',fresh:+(P['f.fresh']||0),
  size:P['f.size']||'',active:P['f.active']||'',arch:P['f.arch']||'',ctx:P['f.ctx']||'',lic:P['f.lic']||'',indep:P['f.indep']||'',bench:P['f.bench']||'',min:P['f.min']||''}}
function keep(F){return {q:F.q,sort:F.sort==='rel'?'':F.sort,'f.cls':F.v==='all'?'':F.v,'f.org':F.org,'f.fresh':F.fresh||'',
  'f.size':F.size,'f.active':F.active,'f.arch':F.arch,'f.ctx':F.ctx,'f.lic':F.lic,'f.indep':F.indep,'f.bench':F.bench,'f.min':F.bench?F.min:''}}
function set(v){return v?v.split(','):[]}
/* architecture kind from facts; is_moe may be missing, then fall back to active < total params (marked as inferred in the UI hint) */
function archOf(m){var f=m.facts||{};if(f.architecture_class==='hybrid')return 'hybrid';
  if(f.is_moe===1)return 'moe';if(f.is_moe===0)return 'dense';
  if(m.ptot&&m.active)return m.active<m.ptot*0.9?'moe':'dense';return null}
function indepN(m){return m.evals.filter(function(e){return e.kind!=='self_reported'}).length}
function benchBest(m,b){var x=null;m.evals.forEach(function(e){if(e.bench===b&&e.v!=null&&(x==null||e.v>x))x=e.v});return x}
function topBenches(){if(BENCHN)return BENCHN;var c={};CAT.models.forEach(function(m){var s={};m.evals.forEach(function(e){if(e.v!=null)s[e.bench]=1});Object.keys(s).forEach(function(b){c[b]=(c[b]||0)+1})});
  BENCHN=Object.keys(c).sort(function(a,b){return c[b]-c[a]||a.localeCompare(b)}).slice(0,40).map(function(b){return [b,c[b]]});return BENCHN}
function facetOk(m,F){
  if(F.size){var ok=set(F.size).some(function(k){var z=SIZES.filter(function(x){return x[0]===k})[0];return z&&m.ptot!=null&&m.ptot>=z[2]&&m.ptot<z[3]});if(!ok)return false}
  if(F.active){var a=+F.active*1e9;if(!(m.active!=null&&m.active<=a))return false}
  if(F.arch&&set(F.arch).indexOf(archOf(m))<0)return false;
  if(F.ctx&&!(m.ctx!=null&&m.ctx>=+F.ctx))return false;
  if(F.lic&&set(F.lic).indexOf(m.lic_kind)<0)return false;
  if(F.indep&&!indepN(m))return false;
  if(F.bench){var b=benchBest(m,F.bench);if(b==null)return false;if(F.min!==''&&!isNaN(+F.min)&&b<+F.min)return false}
  return true}
var st={F:null,slug:null,tab:'ov',el:null};

function render(el,arg,P,rest){
  CAT=null;
  return Z.data.catalog().then(function(c){
    CAT=c;st.F=filt(P);st.el=el;
    var slug=arg;
    if(!slug){var d=CAT.models.filter(function(m){return m.cls==='fully_open'})[0]||CAT.models[0];slug=d&&d.slug}
    st.slug=slug;st.tab=rest||'ov';
    var first=!el.querySelector('#list');
    if(first)el.innerHTML='<div class="layout"><aside class="panel list" id="list"></aside><section class="panel detail" id="detail"></section></div>';
    if(first||el.dataset.q!==JSON.stringify(st.F)){renderList();el.dataset.q=JSON.stringify(st.F)}
    else markCurrent();
    return Z.renderModel($('#detail',el),slug,st.tab);
  });
}
function renderList(){
  var F=st.F,el=st.el;
  var f='<div class="filters"><input type="search" id="q" placeholder="Search model or organization" value="'+esc(F.q)+'" aria-label="Search models"><div class="chips">'+
  [['all','All']].concat(Object.keys(Z.CLS).map(function(k){return [k,Z.CLS[k][0]]})).map(function(x){var n=x[0]==='all'?CAT.models.length:CAT.models.filter(function(m){return m.cls===x[0]}).length;return '<button class="chip" data-v="'+x[0]+'" title="'+esc(x[0]==='all'?'':Z.CLS[x[0]][2])+'" aria-pressed="'+(F.v===x[0])+'">'+x[1]+' <small>'+n+'</small></button>'}).join('')+'</div>'+
  '<select id="org" aria-label="Organization"><option value="">All organizations</option>'+orgs().map(function(o){return '<option'+(F.org===o?' selected':'')+'>'+esc(o)+'</option>'}).join('')+'</select>'+
  '<div style="display:flex;gap:6px"><select id="fresh" aria-label="Freshness" style="flex:1">'+FRESH.map(function(x){return '<option value="'+x[0]+'"'+(F.fresh==x[0]?' selected':'')+'>'+x[1]+'</option>'}).join('')+'</select>'+
  '<select id="sort" aria-label="Sort" style="flex:1">'+SORTS.map(function(x){return '<option value="'+x[0]+'"'+(F.sort===x[0]?' selected':'')+'>Sort: '+x[1]+'</option>'}).join('')+'</select></div>'+
  '<div class="chips" id="act"></div><details id="more"'+(nFacets(F)?' open':'')+'><summary style="cursor:pointer;color:var(--mute);font-size:12px">More filters <small id="nf"></small></summary><div id="facets" style="max-height:34vh;overflow:auto;display:flex;flex-direction:column;gap:8px;margin-top:8px"></div></details>'+
  '</div><div class="rows" id="rows"></div>';
  $('#list',el).innerHTML=f;
  function chg(k,v,full){F[k]=v;Z.setParams(keep(F));el.dataset.q=JSON.stringify(F);if(full!==false)facets();acts();rows()}
  function tog(k,v){var a=set(F[k]),i=a.indexOf(v);if(i>=0)a.splice(i,1);else a.push(v);chg(k,a.join(','))}
  function lab(t){return '<div style="font-size:11px;color:var(--mute);text-transform:uppercase;letter-spacing:.04em;margin-bottom:3px">'+t+'</div>'}
  function multi(k,opts){var a=set(F[k]);return '<div class="chips">'+opts.map(function(o){return '<button type="button" class="chip" data-tog="'+k+'" data-v="'+o[0]+'" aria-pressed="'+(a.indexOf(o[0])>=0)+'">'+o[1]+'</button>'}).join('')+'</div>'}
  function sel(id,opts,cur){return '<select id="'+id+'">'+opts.map(function(o){return '<option value="'+o[0]+'"'+(String(o[0])===String(cur)?' selected':'')+'>'+esc(o[1])+'</option>'}).join('')+'</select>'}
  function facets(){
    var B=topBenches();if(F.bench&&!B.some(function(b){return b[0]===F.bench}))B=B.concat([[F.bench,0]]);
    $('#facets',el).innerHTML=
      '<div>'+lab('Total parameters')+multi('size',SIZES.map(function(x){return [x[0],x[1]]}))+'</div>'+
      '<div>'+lab('Active parameters at most (MoE)')+sel('fact',[['','Any']].concat(ACTIVE_STEPS.map(function(n){return [n,n+'B']})),F.active)+'</div>'+
      '<div>'+lab('Architecture')+multi('arch',ARCHS)+'</div>'+
      '<div>'+lab('Minimum context')+sel('fctx',[['','Any']].concat(CTXS.map(function(x){return [x[0],x[1]]})),F.ctx)+'</div>'+
      '<div>'+lab('License kind')+multi('lic',LICS)+'</div>'+
      '<label style="display:flex;gap:6px;align-items:center"><input type="checkbox" id="find"'+(F.indep?' checked':'')+'> Has independent results <small style="color:var(--mute)">(not self-reported)</small></label>'+
      '<div>'+lab('Has score on benchmark')+'<div style="display:flex;gap:6px">'+sel('fbench',[['','Any / none']].concat(B.map(function(b){return [b[0],b[0]+(b[1]?' ('+b[1]+')':'')]})),F.bench)+
      '<input type="number" id="fmin" placeholder="min" step="any" value="'+esc(F.min)+'" style="width:72px;font:inherit;padding:7px;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--ink)" aria-label="Minimum score"'+(F.bench?'':' disabled')+'></div>'+(F.bench?'<div style="font-size:11px;color:var(--mute);margin-top:2px">Best reported score; sources and settings can differ.</div>':'')+'</div>';
    var d=$('#facets',el);
    d.querySelectorAll('[data-tog]').forEach(function(b){b.onclick=function(){tog(b.dataset.tog,b.dataset.v)}});
    $('#fact',el).onchange=function(e){chg('active',e.target.value)};
    $('#fctx',el).onchange=function(e){chg('ctx',e.target.value)};
    $('#find',el).onchange=function(e){chg('indep',e.target.checked?'1':'')};
    $('#fbench',el).onchange=function(e){F.min=e.target.value?F.min:'';chg('bench',e.target.value)};
    $('#fmin',el).oninput=function(e){chg('min',e.target.value,false)};
  }
  function acts(){
    var c=[];
    function add(k,t,fn){c.push('<button type="button" class="chip" data-rm="'+k+'" title="Remove filter" aria-pressed="true">'+esc(t)+' ×</button>')}
    set(F.size).forEach(function(v){add('size:'+v,'Size '+SIZES.filter(function(x){return x[0]===v})[0][1])});
    if(F.active)add('active','Active ≤ '+F.active+'B');
    set(F.arch).forEach(function(v){add('arch:'+v,ARCHS.filter(function(x){return x[0]===v})[0][1])});
    if(F.ctx)add('ctx','Context ≥ '+CTXS.filter(function(x){return String(x[0])===F.ctx}).map(function(x){return x[1]})[0]);
    set(F.lic).forEach(function(v){add('lic:'+v,'License '+LICS.filter(function(x){return x[0]===v})[0][1])});
    if(F.indep)add('indep','Independent results');
    if(F.bench)add('bench',F.bench+(F.min!==''?' ≥ '+F.min:''));
    $('#act',el).innerHTML=c.join('');$('#nf',el).textContent=nFacets(F)?'('+nFacets(F)+' active)':'';
    $('#act',el).querySelectorAll('[data-rm]').forEach(function(b){b.onclick=function(){var p=b.dataset.rm.split(':'),k=p[0];
      if(p[1]){var a=set(F[k]);a.splice(a.indexOf(p[1]),1);chg(k,a.join(','))}else if(k==='bench'){F.min='';chg('bench','')}else chg(k,'')}});
  }
  facets();acts();
  $('#q',el).oninput=function(e){chg('q',e.target.value)};
  $('#org',el).onchange=function(e){chg('org',e.target.value)};
  $('#fresh',el).onchange=function(e){chg('fresh',+e.target.value)};
  $('#sort',el).onchange=function(e){chg('sort',e.target.value)};
  el.querySelectorAll('#list .filters > .chips .chip').forEach(function(b){b.onclick=function(){F.v=b.dataset.v;Z.setParams(keep(F));el.dataset.q=JSON.stringify(F);renderList()}});
  rows();
}
function nFacets(F){return set(F.size).length+(F.active?1:0)+set(F.arch).length+(F.ctx?1:0)+set(F.lic).length+(F.indep?1:0)+(F.bench?1:0)}
function markCurrent(){st.el.querySelectorAll('#rows .row').forEach(function(r){r.setAttribute('aria-current',r.dataset.slug===st.slug)})}
function sv(m,k){var v={params:['total',m.ptot,Z.fmt.params],active:['active',m.active,Z.fmt.params],ctx:['ctx',m.ctx,function(x){return x>=1e6?(x/1e6)+'M':Math.round(x/1000)+'k'}],n:['results',m.evals.length,String]}[k];
  return v?'<span class="mono">'+v[0]+' '+(v[1]==null?'<span style="color:var(--na)">?</span>':v[2](v[1]))+'</span>':''}
function rows(){
  var F=st.F,q=F.q.toLowerCase(),el=st.el;
  var L=CAT.models.filter(function(m){
    if(F.v!=='all'&&m.cls!==F.v)return false;
    if(F.org&&!(m.org||'').startsWith(F.org))return false;
    if(!freshOk(m,F.fresh))return false;
    if(!facetOk(m,F))return false;
    if(q&&(m.slug+' '+m.name+' '+(m.org||'')).toLowerCase().indexOf(q)<0)return false;return true});
  var K={rel:function(m){return m.rel||''},upd:function(m){return m.upd||''},ev:function(m){return m.ev_last||''}}[F.sort];
  if(K)L=L.slice().sort(function(a,b){return K(b).localeCompare(K(a))});
  else if(F.sort==='params'||F.sort==='active'||F.sort==='ctx'){var nk={params:'ptot',active:'active',ctx:'ctx'}[F.sort];
    L=L.slice().sort(function(a,b){var x=a[nk],y=b[nk];if(x==null&&y==null)return 0;if(x==null)return 1;if(y==null)return -1;return y-x})}
  else if(F.sort==='n')L=L.slice().sort(function(a,b){return b.evals.length-a.evals.length});
  else if(F.sort==='name')L=L.slice().sort(function(a,b){return a.slug.localeCompare(b.slug)});
  var cnt='<div style="color:var(--mute);font-size:12px;padding:4px 12px">'+L.length+' of '+CAT.models.length+' models'+(nFacets(F)?' <span title="Models missing a field are excluded when a filter needs that field">· filtered</span>':'')+'</div>';
  var P=keep(F);
  $('#rows',el).innerHTML=cnt+(L.length?L.map(function(m){var v=Z.cls(m);
    return '<a class="row" href="'+Z.link('model',m.slug,P)+'" data-slug="'+esc(m.slug)+'" aria-current="'+(m.slug===st.slug)+'"><div class="t"><span class="n">'+esc(m.slug)+'</span><span class="pill '+v.c+'">'+v.t+'</span></div><div class="m"><span>'+esc((m.org||'').split(/[(\/,]/)[0])+'</span><span title="'+(m.rel_approx?'approximate: HF repo creation date':'release date')+(m.upd?' · weights/card last changed '+m.upd:'')+'">'+(m.rel?(m.rel_approx?'~':'')+esc(m.rel)+' · '+Z.fmt.ago(m.rel):'date ?')+'</span>'+sv(m,F.sort)+'</div><div style="margin-top:3px">'+Z.pickBtn(m.slug)+'</div>'+(m.audited&&Z.verdict(m).k!=='api'?bar(m):'')+'</a>'}).join(''):'<div class="empty" style="margin:12px">No models match.</div>');
}
Z.view('models',{title:'Models',nav:true,keep:true,render:render});
Z.view('model',{title:'Model',nav:false,group:'models',keep:true,render:render});
})();
