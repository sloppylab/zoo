/* datasets.js: dataset list + detail. Routes: #/datasets?q=&kind=&use=&sort=&fresh=  and  #/dataset/<id>. */
(function(){
var Z=window.Z,esc=Z.esc,$=Z.$,num=Z.fmt.params,link=Z.ext,dash=Z.dash,ago=Z.fmt.ago,pipeHtml=Z.pipeHtml,ageM=Z.ageM,CLS=Z.CLS;
var DS={};
var state={dsq:'',dskind:'train',dsuse:'',dssort:'use',dsfresh:0,ds:null};
function keep(){return {q:state.dsq,kind:state.dskind==='train'?'':(state.dskind||'all'),use:state.dsuse,sort:state.dssort==='use'?'':state.dssort,fresh:state.dsfresh||''}}
var DSKIND=[['train','Training data (not eval)'],['','All kinds incl. eval'],['pretrain','Pretraining'],['midtrain','Mid-training'],['sft','SFT'],['preference','Preference'],['rl','RL'],['eval','Eval'],['tokenizer','Tokenizer']];
function dsAgeOk(x,f){if(!f)return true;var a=ageM((x.modified||x.created||'').slice(0,10));return a!=null&&a<=f}
function dsUsers(x){return x.users||[]}
function dsView(el,arg,P){
  state.dsq=P.q||'';state.dskind=P.kind==null?'train':(P.kind==='all'?'':P.kind);state.dsuse=P.use||'';state.dssort=P.sort||'use';state.dsfresh=+(P.fresh||0);state.ds=arg?+arg:null;
  var L=Object.keys(DS).map(function(k){return DS[k]});
  var q=state.dsq.toLowerCase();
  L=L.filter(function(x){
    if(state.dskind==='train'){if((x.kind||'').indexOf('eval')===0)return false}else if(state.dskind&&(x.kind||'').replace('?','')!==state.dskind)return false;
    var U=dsUsers(x);
    if(state.dsuse==='fully_open'&&!U.some(function(u){return u.cls==='fully_open'}))return false;
    if(state.dsuse==='any'&&!U.length)return false;
    if(state.dsuse==='unused'&&U.length)return false;
    if(state.dsuse==='comps'&&!x.comps.length)return false;
    if(state.dsuse==='quality'&&!x.quality.length)return false;
    if(state.dsuse==='pipe'&&!x.pipe.length)return false;
    if(!dsAgeOk(x,state.dsfresh))return false;
    if(q&&[x.name,x.hf_id,x.org,x.description,(x.tags||[]).join(' '),x.languages,x.lic,x.license_raw,x.domain,x.modality,(x.pipe||[]).map(function(p){return (p.t||'')+' '+(p.tool||'')}).join(' ')].join(' ').toLowerCase().indexOf(q)<0)return false;
    return true});
  var S={use:function(x){return dsUsers(x).length},new:function(x){return x.modified||x.created||''},size:function(x){return x.size_tokens||0},dl:function(x){return x.downloads||0},q:function(x){return x.quality.length},c:function(x){return x.comps.length}}[state.dssort];
  L.sort(function(a,b){var A=S(a),B=S(b);return typeof A==='string'?B.localeCompare(A):B-A});
  var sel=state.ds&&DS[state.ds]?state.ds:(L.length?L[0].id:null);
  var f='<div class="filters"><input type="search" id="dsq" placeholder="Search name, HF id, org, tags, language" value="'+esc(state.dsq)+'" aria-label="Search datasets">'+
   '<div style="display:flex;gap:6px"><select id="dskind" style="flex:1" aria-label="Kind">'+DSKIND.map(function(k){return '<option value="'+k[0]+'"'+(state.dskind===k[0]?' selected':'')+'>'+k[1]+'</option>'}).join('')+'</select>'+
   '<select id="dsuse" style="flex:1" aria-label="Filter">'+[['','Any dataset'],['fully_open','Used by fully open models'],['any','Used by any model'],['unused','Not linked to a model'],['comps','Contents known'],['pipe','Pipeline known'],['quality','Has quality evidence']].map(function(k){return '<option value="'+k[0]+'"'+(state.dsuse===k[0]?' selected':'')+'>'+k[1]+'</option>'}).join('')+'</select></div>'+
   '<div style="display:flex;gap:6px"><select id="dsfresh" style="flex:1" aria-label="Freshness">'+[[0,'Any update date'],[3,'Updated ≤ 3 months'],[6,'≤ 6 months'],[12,'≤ 1 year'],[24,'≤ 2 years']].map(function(k){return '<option value="'+k[0]+'"'+(state.dsfresh==k[0]?' selected':'')+'>'+k[1]+'</option>'}).join('')+'</select>'+
   '<select id="dssort" style="flex:1" aria-label="Sort">'+[['use','Most used by models'],['new','Recently updated'],['size','Largest (tokens)'],['dl','Most downloaded'],['c','Most known contents'],['q','Most quality evidence']].map(function(k){return '<option value="'+k[0]+'"'+(state.dssort===k[0]?' selected':'')+'>Sort: '+k[1]+'</option>'}).join('')+'</select></div></div>'+
   '<div style="color:var(--mute);font-size:12px;padding:4px 12px">'+L.length+' datasets</div><div class="rows">'+
   L.map(function(x){var U=dsUsers(x),fo=U.filter(function(u){return u.cls==='fully_open'}).length;
     return '<a class="row" tabindex="0" role="button" href="'+Z.link('dataset',x.id,keep())+'" aria-current="'+(x.id===sel)+'"><div class="t"><span class="n">'+esc(x.name)+'</span><span class="pill p-na">'+esc(x.kind||'?')+'</span>'+(x.quality.length?Z.dpickBtn(x.id):'')+'</div><div class="m"><span>'+(x.size_tokens?num(x.size_tokens)+' tok':x.num_rows?num(x.num_rows)+' rows':'')+(U.length?' · '+U.length+' models'+(fo?' ('+fo+' fully open)':''):'')+'</span><span>'+(x.comps.length?'contents ✓ ':'')+(x.quality.length?'quality ✓ ':'')+(x.pipe.length?'pipeline ✓':'')+'</span></div></a>'}).join('')+'</div>';
  el.innerHTML='<div class="layout"><aside class="panel list" id="list">'+f+'</aside><section class="panel detail" id="detail">'+dsDetail(DS[sel])+'</section></div>';
  var upd=function(){Z.setParams(keep());dsView(el,arg,Z.params().params)};
  $('#dsq',el).oninput=function(e){state.dsq=e.target.value;var p=e.target.selectionStart;upd();var i=$('#dsq',el);i.focus();i.setSelectionRange(p,p)};
  [['dskind','dskind'],['dsuse','dsuse'],['dssort','dssort'],['dsfresh','dsfresh']].forEach(function(k){$('#'+k[0],el).onchange=function(e){state[k[1]]=k[1]==='dsfresh'?+e.target.value:e.target.value;if(arg)Z.go('datasets','',keep());else upd()}});
  el.querySelectorAll('#detail [data-ds]').forEach(function(b){b.onclick=function(){Z.go('dataset',b.dataset.ds,keep())}});
}
var PAL=['var(--c1)','var(--c2)','var(--c3)','var(--c4)','var(--c5)','var(--c6)','var(--c7)','var(--c8)','var(--c1)','var(--c2)'];
function dsDetail(x){
  if(!x)return '<div class="empty">No dataset matches.</div>';
  var U=dsUsers(x);
  var h='<div class="dh"><div><h2>'+esc(x.name)+'</h2><div class="sub">'+(x.hf_id?'<span>'+link('https://huggingface.co/datasets/'+x.hf_id,x.hf_id)+'</span>':'')+(x.org?'<span>'+esc(x.org)+'</span>':'')+'<span>'+esc(x.kind||'kind ?')+'</span>'+(x.url&&!x.hf_id?'<span>'+link(x.url,'homepage')+'</span>':'')+'</div></div>'+(x.gated?'<span class="pill p-na">gated</span>':'')+(x.quality.length?Z.dpickBtn(x.id)+' <a href="'+Z.link('dcompare',x.id)+'">compare datasets</a>':'')+'</div>';
  h+='<div class="kv">'+[['License',x.lic||x.license_raw],['Tokens',x.size_tokens!=null?num(x.size_tokens):null],['Rows / examples',x.num_rows!=null?num(x.num_rows):x.size_samples!=null?num(x.size_samples):(x.splits&&x.splits.rows?num(x.splits.rows):null)],['Size on disk',x.num_bytes?num(x.num_bytes)+'B':(x.splits&&x.splits.bytes?num(x.splits.bytes)+'B':null)],
     ['Languages',x.languages?String(x.languages).slice(0,80):null],['Domain / modality',[x.domain,x.modality].filter(Boolean).join(' · ')||null],['Task categories',x.task_categories?String(x.task_categories).slice(0,80):null],['Size bucket',x.size_category],
     ['Created',x.created?x.created.slice(0,10)+' · '+ago(x.created.slice(0,10)):null],['Last updated',x.modified?x.modified.slice(0,10)+' · '+ago(x.modified.slice(0,10)):null],['Downloads',x.downloads!=null?num(x.downloads):null],['Likes',x.likes]].map(function(k){return '<div><small>'+k[0]+'</small>'+dash(k[1])+'</div>'}).join('')+'</div>';
  if(x.description)h+='<p>'+esc(x.description)+'</p>';
  // quality
  h+='<h3 class="h3">Quality <small>published data ablations: same model size and token budget, trained on different datasets</small></h3>';
  if(x.quality.length){var G={};x.quality.forEach(function(r){var k=(r.paper||'')+' · '+(r.ref||'')+' · '+(r.mp?num(r.mp)+' params':'')+(r.tt?' / '+num(r.tt)+' tokens':'');(G[k]=G[k]||[]).push(r)});
    Object.keys(G).forEach(function(k){h+='<p style="margin:8px 0 4px;font-size:12px;color:var(--mute)">'+esc(k)+'</p><div class="tw"><table><thead><tr><th>Benchmark</th><th>Variant</th><th>Score</th><th>Rank in this comparison</th></tr></thead><tbody>'+G[k].map(function(r){return '<tr><td>'+esc(r.benchmark)+(r.n_shot!=null?' <small>'+r.n_shot+'-shot</small>':'')+'</td><td>'+dash(r.variant)+'</td><td class="num">'+(+r.value).toFixed(1)+' <small>'+esc(r.metric||'')+'</small></td><td>'+(r.rk?'<b>'+r.rk+'</b> of '+r.n+(r.rk===1?' · best':''):'—')+'</td></tr>'}).join('')+'</tbody></table></div>'})}
  else h+='<div class="empty">No published ablation found for this dataset yet.</div>';
  // contents
  h+='<h3 class="h3">What is inside <small>'+x.comps.length+' sources</small></h3>';
  if(x.comps.length){var P=x.comps.filter(function(c){return c.share_pct!=null}),tot=P.reduce(function(a,c){return a+c.share_pct},0);
    if(P.length)h+='<div style="display:flex;height:22px;border-radius:6px;overflow:hidden;margin:6px 0 10px;border:1px solid var(--line)" role="img" aria-label="share of sources">'+P.map(function(c,i){return '<div title="'+esc(c.name)+': '+c.share_pct+'%" style="width:'+(c.share_pct/Math.max(100,tot)*100)+'%;background:'+PAL[i%PAL.length]+'"></div>'}).join('')+'</div>';
    h+='<div class="tw"><table><thead><tr><th></th><th>Source</th><th>Share</th><th>Tokens</th><th>Note</th></tr></thead><tbody>'+x.comps.map(function(c,i){var pi=P.indexOf(c);return '<tr><td style="width:14px">'+(pi>=0?'<span style="display:inline-block;width:10px;height:10px;border-radius:2px;background:'+PAL[pi%PAL.length]+'"></span>':'')+'</td><td>'+(c.child_id&&DS[c.child_id]?'<button class="dsbtn" data-ds="'+c.child_id+'">'+esc(c.name)+'</button>':esc(c.name))+'</td><td class="num">'+(c.share_pct!=null?(+c.share_pct).toFixed(c.share_pct<1?2:1)+'%':'—')+'</td><td class="num">'+num(c.tokens)+'</td><td class="ev">'+dash(c.note)+'</td></tr>'}).join('')+'</tbody></table></div>'+(P.length&&Math.abs(tot-100)>2?'<p style="font-size:12px;color:var(--mute)">Shares sum to '+tot.toFixed(1)+'% (source table is partial or uses another unit; see notes).</p>':'')}
  else h+='<div class="empty">Contents not recorded yet.</div>';
  if(x.part_of.length)h+='<p style="font-size:13px">Part of: '+x.part_of.map(function(p){return '<button class="dsbtn" data-ds="'+p.id+'">'+esc(p.name)+'</button>'+(p.share_pct!=null?' ('+p.share_pct+'%)':'')}).join(', ')+'</p>';
  // users
  h+='<h3 class="h3">Models trained on it <small>'+U.length+' · '+(U.length?Z.facet.a('dataset',x.id,'open these in the Models list',{raw:x.id+':any'}):'')+'</small></h3>'+(U.length?'<div class="tw"><table><thead><tr><th>Model</th><th>Type</th><th>Stage</th><th>Tokens used</th><th>Mix weight</th><th>Epochs</th></tr></thead><tbody>'+U.map(function(u){var c=CLS[u.cls]||['?','p-na'];return '<tr><td><a href="'+Z.link('model',u.slug+'/data')+'">'+esc(u.slug)+'</a></td><td><span class="pill '+c[1]+'">'+c[0]+'</span></td><td>'+esc(u.role)+'</td><td class="num">'+num(u.tokens)+'</td><td class="num">'+(u.weight!=null?u.weight:'—')+'</td><td class="num">'+(u.epochs!=null?u.epochs:'—')+'</td></tr>'}).join('')+'</tbody></table></div>':'<div class="empty">No model in the registry is linked to it.</div>');
  h+='<h3 class="h3">How it was built <small>'+x.pipe.length+' steps</small></h3>'+(x.pipe.length?pipeHtml(x):'<div class="empty">No pipeline recorded yet.</div>');
  if(x.splits)h+='<h3 class="h3">Structure</h3><p class="mono" style="font-size:12px">'+x.splits.configs+' configs · '+x.splits.splits+' splits · '+num(x.splits.rows)+' rows'+(x.splits.bytes?' · '+num(x.splits.bytes)+'B':'')+'</p>';
  if(x.feat.length)h+='<p class="mono" style="color:var(--mute);font-size:12px">columns: '+x.feat.map(esc).join(', ')+'</p>';
  if(x.bench.length)h+='<p>Used as benchmark: '+x.bench.map(function(b){return esc(b.name)}).join(', ')+'</p>';
  if(x.papers.length)h+='<h3 class="h3">Papers</h3><ul>'+x.papers.map(function(p){return '<li>'+link(p.url,p.title)+'</li>'}).join('')+'</ul>';
  if(x.tags.length)h+='<p style="font-size:12px;color:var(--mute)">tags: '+x.tags.map(esc).join(' · ')+'</p>';
  return h;
}
function render(el,arg,P){return Z.data.datasets().then(function(d){DS=d;dsView(el,arg,P)})}
Z.view('datasets',{title:'Datasets',nav:true,keep:true,render:render});
Z.view('dataset',{title:'Dataset',nav:false,group:'datasets',keep:true,render:render});
})();
