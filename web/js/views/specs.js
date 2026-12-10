/* specs.js: the spec sheet of a model, grouped as seeds/spec_fields.csv (via /api/specs?model=<slug>, zoo report specs).
   Every value is a link to the models that share it (where a facet exists) and has a "source" chip that opens its provenance:
   selected method and source, raw value, the other recorded values, conflicts, how it can be derived. A missing value says why.
   Other sections hook in with Z.specExtra.push(function(m, box){...}): each box is appended after the groups. */
(function(){
var Z=window.Z,esc=Z.esc,FA=Z.facet;
Z.specExtra=Z.specExtra||[];
var MLAB={file_header:'tensor headers',config:'config files',calc:'calculated',measured:'measured by us',api:'hub / provider API',legacy:'recorded earlier',card:'model card',paper:'paper',manual:'manual entry',table:'registry table',recorded:'recorded'};
var MTIP={file_header:'Counted from the safetensors headers of the released files.',config:'Read from config.json, tokenizer_config.json, generation_config.json or the file listing.',
  calc:'Calculated from other values of this model.',measured:'Measured by Sloppy Lab from the weights (elbowgrease ckpt.py) or a short forward pass (probe.py); device, dtype and sample size are in the raw value.',api:'Reported by the Hugging Face API or the hosting provider (OpenRouter).',
  legacy:'Stored before provenance was recorded: the origin is not logged.',card:'Claimed by the model card.',paper:'Claimed by a paper. Never overrides a file or config value.',
  manual:'Entered by hand from a source the registry cites.',table:'Aggregated from another table of the registry.',recorded:'Recorded in the registry.'};
var FACT={architecture_class:'class',paradigm:'paradigm',model_type:'mtype',is_moe:'moe',is_multimodal:'mm',params_total:'params',params_active:'active',context_length:'ctx',
  release_date:'rel',access_type:'access',openness_class:'cls',license_kind:'lick',license:'lic'};
var WHY={na:'not applicable',pending:'not fetched yet',absent:'not stated',unknown:'unknown'};

function fmtVal(f,v){
  var u=f.unit;
  if(v==null)return null;
  if(f.type==='bool'||typeof v==='boolean'){var b=v===true||v===1;return {html:b?'yes':'no',text:b?'yes':'no'}}
  if(u==='url'&&typeof v==='string')return {html:Z.ext(v),text:v,plain:true};
  if(u==='date'&&typeof v==='string')return {html:esc(Z.fmt.date(v)),text:Z.fmt.date(v)};
  if(u==='flop'&&typeof v==='number')return {html:Z.sci(v,2)+' FLOP',text:Z.sciText(v,2)+' FLOP'};
  if(u==='usd'&&typeof v==='number')return {html:'$'+(+v.toPrecision(4))+' <small class="mute">/ M tokens</small>',text:'$'+(+v.toPrecision(4))};
  if(u==='pct'&&typeof v==='number')return {html:(+v.toPrecision(3))+'%',text:(+v.toPrecision(3))+'%'};
  var r=Z.val(v,f.key,u==='tokens'||u==='bytes'?u:null);
  if(!r)return null;
  if(u==='tokens'&&typeof v==='number')r.html+=' <small class="mute">tokens</small>';
  return r}

/* clickable value: a facet link where one exists */
function linked(f,v,r){
  if(r.plain||(typeof v==='string'&&v.length>60)||(Array.isArray(v)&&v.length>12))return r.html;
  var store=f.store||'';
  var k=store==='param'?'p.'+f.key:FACT[f.key]||(store.indexOf('models:')===0?FACT[store.slice(7)]:null);
  if(!k||!FA)return r.html;
  if(Array.isArray(v))return v.map(function(x){return FA.a(k,x,Z.lab(String(x)))}).join(', ');
  return FA.a(k,v,r.text,{html:true})}

function prov(f,c){
  var h='<div class="pv-box">';
  h+='<div class="pv-h"><b>'+esc(f.label)+'</b> <code class="rk">'+esc(f.key)+'</code>'+(f.description?'<div class="mute">'+esc(f.description)+'</div>':'')+'</div>';
  if(c.status==='value'){
    h+='<div class="kvl"><span>Selected</span><span><b>'+esc(MLAB[c.method]||c.method||'')+'</b>'+(c.source?' · '+esc(Z.srcLab(c.source)):'')+(c.confidence!=null?' · confidence '+(+c.confidence).toFixed(2):'')+(c.fetched_at?' · '+esc(c.fetched_at):'')+'</span></div>';
    h+='<div class="kvl"><span>Value</span><span class="mono">'+esc(typeof c.value==='object'?JSON.stringify(c.value):String(c.value))+'</span></div>'}
  if(c.conflict)h+='<div class="note warn"><b>Sources disagree.</b> The first value is the one shown (rule: files and config beat API, API beats model card, card beats paper; a manual override beats all). '+
    c.conflict.map(function(g){return '<div class="mono">'+esc(typeof g.value==='object'?JSON.stringify(g.value):String(g.value))+' <small>'+esc(g.methods.map(function(m){return MLAB[m]||m}).join(' + '))+'</small></div>'}).join('')+'</div>';
  if(c.alternatives&&c.alternatives.length)h+='<table class="pv-t"><thead><tr><th>Recorded value</th><th>Method</th><th>Source</th><th>Confidence</th><th></th></tr></thead><tbody>'+c.alternatives.map(function(a){
    return '<tr'+(a.selected?' class="sel"':'')+'><td class="mono">'+esc(typeof a.value==='object'?JSON.stringify(a.value):String(a.value))+'</td><td title="'+esc(MTIP[a.method]||'')+'">'+esc(MLAB[a.method]||a.method)+'</td><td>'+esc(a.source?Z.srcLab(a.source):'')+'</td><td class="num">'+(a.confidence!=null?(+a.confidence).toFixed(2):'')+'</td><td>'+(a.selected?'selected':'')+'</td></tr>'}).join('')+'</tbody></table>';
  if(c.status!=='value')h+='<div class="kvl"><span>Why missing</span><span>'+esc(WHY[c.status]||c.status)+': '+esc(c.why||'')+'</span></div>';
  h+='<div class="kvl"><span>How it is derived</span><span>'+esc(f.derivable&&f.derivable!=='no'?f.derivable:'not derivable from files; needs a card, a paper or a manual entry')+'</span></div>';
  h+='<div class="kvl"><span>Source order</span><span>'+esc((f.sources||[]).map(function(m){return MLAB[m]||m}).join(' > '))+'</span></div>';
  return h+'</div>'}

function row(f,c,idx){
  var r=c.status==='value'?fmtVal(f,c.value):null,label='<span class="kn" title="'+esc((f.description||'')+(f.description?' · ':'')+f.key)+'">'+esc(f.label)+'</span>';
  var m=c.method?'<button type="button" class="srcb m-'+esc(c.method)+'" data-pv="'+idx+'" title="'+esc((MTIP[c.method]||'')+' Click for the provenance.')+'">'+esc(MLAB[c.method]||c.method)+(c.conflict?' <b class="cf" title="Sources disagree">!</b>':'')+'</button>'
    :'<button type="button" class="srcb m-none" data-pv="'+idx+'" title="Why this is missing">'+esc(WHY[c.status]||c.status)+'</button>';
  var val=r?linked(f,c.value,r):'<span class="na" title="'+esc(c.why||'')+'">—</span> <small class="mute">'+esc(c.why||'')+'</small>';
  return '<tr data-r="'+idx+'"><td class="k">'+label+'</td><td class="pv">'+val+'</td><td class="sc">'+m+'</td></tr>'}

Z.renderSpecSheet=function(box,m){
  box.innerHTML='<div class="empty">Loading the spec sheet…</div>';
  return fetch('api/specs?model='+encodeURIComponent(m.slug)).then(function(r){if(!r.ok)throw new Error('HTTP '+r.status);return r.json()}).then(function(S){
    var fields=[],h='';
    h+='<div class="sheet-h"><b class="mono">'+S.filled+'</b> of <b class="mono">'+S.applicable+'</b> specs that apply to this model have a value. Click a value to see the models that share it; click its source for the provenance.'+
      ' <label class="ctl"><input type="checkbox" id="sheet-miss"> show missing values with the reason</label></div>';
    S.groups.forEach(function(g){
      var have=g.fields.filter(function(f){return f.status==='value'}),miss=g.fields.filter(function(f){return f.status!=='value'});
      if(!g.fields.length)return;
      h+='<section class="sheet-g" data-g="'+esc(g.group)+'"><h3 class="h3">'+esc(g.title)+' <small>'+have.length+' of '+g.fields.length+' · '+esc(g.description)+'</small></h3>';
      function tb(list,cls){return '<div class="tw"><table class="sheet'+(cls||'')+'"><tbody>'+list.map(function(f){var i=fields.length;fields.push(f);f.store=f.store||(Z.SPEC[f.key]&&Z.SPEC[f.key].store)||'';return row(f,f,i)}).join('')+'</tbody></table></div>'}
      h+=have.length?tb(have):'<div class="mute" style="margin:4px 0 8px">Nothing recorded in this group yet.</div>';
      if(miss.length)h+='<div class="miss" hidden><div class="mute" style="margin:6px 0 2px">'+miss.length+' without a value</div>'+tb(miss,' miss-t')+'</div>';
      h+='<div class="spec-slot" data-after="'+esc(g.group)+'"></div></section>'});
    h+='<div class="spec-extra"></div>';
    box.innerHTML=h;
    var cbx=box.querySelector('#sheet-miss');
    var show=false;try{show=localStorage.getItem('zoo.sheet.miss')==='1'}catch(e){}
    cbx.checked=show;
    function apply(){box.querySelectorAll('.miss').forEach(function(d){d.hidden=!cbx.checked})}
    cbx.onchange=function(){try{localStorage.setItem('zoo.sheet.miss',cbx.checked?'1':'0')}catch(e){}apply()};apply();
    box.addEventListener('click',function(e){
      var b=e.target.closest&&e.target.closest('[data-pv]');if(!b)return;
      var tr=b.closest('tr'),nx=tr.nextElementSibling;
      if(nx&&nx.classList.contains('pv-row')){nx.remove();return}
      var f=fields[+b.dataset.pv],full=Z.SPEC&&Z.SPEC[f.key];
      var d=document.createElement('tr');d.className='pv-row';d.innerHTML='<td colspan="3">'+prov(Object.assign({store:full&&full.store},f),f)+'</td>';tr.parentNode.insertBefore(d,tr.nextSibling)});
    var ex=box.querySelector('.spec-extra');
    Z.specExtra.forEach(function(fn){var d=document.createElement('div');ex.appendChild(d);try{fn(m,d)}catch(e){console.error(e)}})
  }).catch(function(e){box.innerHTML='<div class="empty">The spec sheet could not be loaded: '+esc(e.message)+'</div>'})};
})();
