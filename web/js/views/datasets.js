/* datasets.js: dataset list + detail. Routes: #/datasets?q=&kind=&use=&sort=&fresh=  and  #/dataset/<id>. */
(function(){
var Z=window.Z,esc=Z.esc,$=Z.$,num=Z.fmt.params,link=Z.ext,dash=Z.dash,ago=Z.fmt.ago,pipeHtml=Z.pipeHtml,ageM=Z.ageM,CLS=Z.CLS;
var DS={};
var state={dsq:'',dskind:'train',dsuse:'',dssort:'use',dsfresh:0,ds:null};
function keep(){return {q:state.dsq,kind:state.dskind==='train'?'':(state.dskind||'all'),use:state.dsuse,sort:state.dssort==='use'?'':state.dssort,fresh:state.dsfresh||''}}
var DSKIND=[['train','Training data (not eval)'],['','All kinds incl. eval'],['pretrain','Pretraining'],['midtrain','Mid-training'],['sft','SFT'],['preference','Preference'],['rl','RL'],['eval','Eval'],['tokenizer','Tokenizer']];
function dsAgeOk(x,f){if(!f)return true;if(f===-1)return !x.data_to;var a=ageM((x.data_to||'').slice(0,10));return a!=null&&a<=f}
function dsPeriod(x){if(!x.data_to&&!x.data_from)return null;var a=(x.data_from||'').slice(0,10),b=(x.data_to||'').slice(0,10);return a&&b&&a!==b?a+' – '+b:(b||a)}
function dsPeriodHtml(x){var p=dsPeriod(x);return p?'<span title="'+esc(x.data_dates_how||'when the data was collected')+'"><b>'+esc(p)+'</b></span>':'<span class="mut" title="no data date recorded yet">data date unknown</span>'}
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
    var dme=Z.dm&&Z.dm.entry(x.id);if(state.dsuse==='synth'&&!(dme&&(dme.syn==='partly'||dme.syn==='fully')))return false;if(state.dsuse==='synth_restricted'&&!(dme&&(dme.flag==='restricted'||dme.flag==='conditional')))return false;if(state.dsuse==='repro3'&&!(dme&&dme.rep&&dme.rep.score>=3))return false;
    if(state.dsuse==='quality'&&!x.quality.length)return false;
    if(state.dsuse==='pipe'&&!x.pipe.length)return false;
    if(state.dsuse==='usable'&&!(Z.dcInfo&&Z.dcInfo(x.id)&&Z.dcInfo(x.id).usable))return false;
    if(!dsAgeOk(x,state.dsfresh))return false;
    if(q&&[x.name,x.hf_id,x.org,x.description,(x.tags||[]).join(' '),x.languages,x.lic,x.license_raw,x.domain,x.modality,(x.pipe||[]).map(function(p){return (p.t||'')+' '+(p.tool||'')}).join(' ')].join(' ').toLowerCase().indexOf(q)<0)return false;
    return true});
  var S={use:function(x){return dsUsers(x).length},data:function(x){return x.data_to||''},new:function(x){return x.modified||x.created||''},size:function(x){return x.size_tokens||0},dl:function(x){return x.downloads||0},q:function(x){return x.quality.length},c:function(x){return x.comps.length}}[state.dssort];
  var ev=function(x){return x.quality.length},mu=function(x){return dsUsers(x).length},dl=function(x){return x.downloads||0};
  L.sort(function(a,b){var A=S(a),B=S(b);var c=typeof A==='string'?B.localeCompare(A):B-A;return c||(state.dssort==='data'||state.dssort==='use'?ev(b)-ev(a)||mu(b)-mu(a)||dl(b)-dl(a):0)});
  var sel=state.ds&&DS[state.ds]?state.ds:(L.length?L[0].id:null);
  var f='<div class="filters"><input type="search" id="dsq" placeholder="Search name, HF id, org, tags, language" value="'+esc(state.dsq)+'" aria-label="Search datasets">'+
   '<div style="display:flex;gap:6px"><select id="dskind" style="flex:1" aria-label="Kind">'+DSKIND.map(function(k){return '<option value="'+k[0]+'"'+(state.dskind===k[0]?' selected':'')+'>'+k[1]+'</option>'}).join('')+'</select>'+
   '<select id="dsuse" style="flex:1" aria-label="Filter">'+[['','Any dataset'],['fully_open','Used by fully open models'],['any','Used by any model'],['unused','Not linked to a model'],['comps','Contents known'],['synth','Synthetic or partly synthetic'],['synth_restricted','Generator licence restricts training'],['repro3','Reproducible (score 3-4 of 4)'],['pipe','Pipeline known'],['usable','Usable for NeuroSlop (true-OSS audit)'],['quality','Has quality evidence']].map(function(k){return '<option value="'+k[0]+'"'+(state.dsuse===k[0]?' selected':'')+'>'+k[1]+'</option>'}).join('')+'</select></div>'+
   '<div style="display:flex;gap:6px"><select id="dsfresh" style="flex:1" aria-label="Freshness">'+[[0,'Any data date'],[3,'Data newer than 3 months'],[6,'Data newer than 6 months'],[12,'Data newer than 12 months'],[24,'Data newer than 24 months'],[-1,'Data date unknown']].map(function(k){return '<option value="'+k[0]+'"'+(state.dsfresh==k[0]?' selected':'')+'>'+k[1]+'</option>'}).join('')+'</select>'+
   '<select id="dssort" style="flex:1" aria-label="Sort">'+[['use','Most used by models (default)'],['data','Newest data'],['new','Recently updated (repo)'],['size','Largest (tokens)'],['dl','Most downloaded'],['c','Most known contents'],['q','Most quality evidence']].map(function(k){return '<option value="'+k[0]+'"'+(state.dssort===k[0]?' selected':'')+'>Sort: '+k[1]+'</option>'}).join('')+'</select></div></div>'+
   '<div style="color:var(--mute);font-size:12px;padding:4px 12px" title="tok = tokens in the dataset; rows = examples; models = registry models trained on it; ✓ = the registry records that evidence">'+L.length+' datasets · tok = tokens, ✓ = evidence recorded</div><div class="rows">'+
   L.map(function(x){var U=dsUsers(x),fo=U.filter(function(u){return u.cls==='fully_open'}).length;
     return '<a class="row" tabindex="0" role="button" href="'+Z.link('dataset',x.id,keep())+'" aria-current="'+(x.id===sel)+'"><div class="t"><span class="n">'+esc(x.name)+'</span><span class="pill p-na" title="dataset kind">'+esc(x.kind||'?')+'</span>'+(Z.dcBadge?Z.dcBadge(x.id):'')+(Z.dm?' '+Z.dm.badges(x,1)+' '+Z.dm.rep(x):'')+(x.quality.length?Z.dpickBtn(x.id):'')+'</div>'+(x.size_tokens?'<div class="share" title="'+num(x.size_tokens)+' tokens, log scale" style="margin-top:4px"><i style="width:'+Math.max(2,Math.min(100,Math.round((Math.log10(x.size_tokens)-6)/7*100)))+'%"></i></div>':'')+'<div class="m"><span>'+dsPeriodHtml(x)+' · '+(x.size_tokens?num(x.size_tokens)+' tok':x.num_rows?num(x.num_rows)+' rows':'')+(U.length?' · '+U.length+' models'+(fo?' ('+fo+' fully open)':''):'')+'</span><span>'+(x.comps.length?'<span title="contents (source mix) recorded">contents ✓</span> ':'')+(x.quality.length?'<span title="published ablations recorded">quality ✓</span> ':'')+(x.pipe.length?'<span title="processing pipeline recorded">pipeline ✓</span>':'')+'</span></div></a>'}).join('')+'</div>';
  el.innerHTML='<div class="layout"><aside class="panel list" id="list">'+f+'</aside><section class="panel detail" id="detail">'+dsDetail(DS[sel])+'</section></div>';if(Z.abl)Z.abl.fill(el);
  var upd=function(){Z.setParams(keep());dsView(el,arg,Z.params().params)};
  $('#dsq',el).oninput=function(e){state.dsq=e.target.value;var p=e.target.selectionStart;upd();var i=$('#dsq',el);i.focus();i.setSelectionRange(p,p)};
  [['dskind','dskind'],['dsuse','dsuse'],['dssort','dssort'],['dsfresh','dsfresh']].forEach(function(k){$('#'+k[0],el).onchange=function(e){state[k[1]]=k[1]==='dsfresh'?+e.target.value:e.target.value;if(arg)Z.go('datasets','',keep());else upd()}});
  el.querySelectorAll('#detail [data-ds]').forEach(function(b){b.onclick=function(){Z.go('dataset',b.dataset.ds,keep())}});
}
var PAL=['var(--c1)','var(--c2)','var(--c3)','var(--c4)','var(--c5)','var(--c6)','var(--c7)','var(--c8)','var(--c1)','var(--c2)'];
function dsDetail(x){
  if(!x)return '<div class="empty">No dataset matches these filters. The default view hides eval sets; widen Kind to "All kinds", set the update date to "Any", or clear the search. <a href="'+Z.link('datasets')+'">Reset</a></div>';
  var U=dsUsers(x);
  var h='<div class="dh"><div><h2>'+esc(x.name)+'</h2><div class="sub">'+(x.hf_id?'<span>'+link('https://huggingface.co/datasets/'+x.hf_id,x.hf_id)+'</span>':'')+(x.org?'<span><a href="'+Z.link('datasets','',{q:x.org,kind:'all'})+'" title="Datasets mentioning this organization">'+esc(x.org)+'</a></span>':'')+'<span><a href="'+Z.link('datasets','',{kind:x.kind&&x.kind!=='?'?x.kind.replace('?',''):'all'})+'" title="All datasets of this kind">'+esc(x.kind||'kind ?')+'</a></span>'+(x.url&&!x.hf_id?'<span>'+link(x.url,'homepage')+'</span>':'')+'</div></div>'+(x.gated?'<span class="pill p-na">gated</span>':'')+(x.quality.length?Z.dpickBtn(x.id)+' <a href="'+Z.link('dcompare',x.id)+'">compare datasets</a>':'')+'</div>';
  h+='<div class="kv">'+[['License',x.lic||x.license_raw?'<a href="'+Z.link('datasets','',{q:x.lic||x.license_raw,kind:'all'})+'" title="Datasets with this license">'+esc(x.lic||x.license_raw)+'</a>':null],['Tokens',x.size_tokens!=null?num(x.size_tokens):null],['Rows / examples',x.num_rows!=null?num(x.num_rows):x.size_samples!=null?num(x.size_samples):(x.splits&&x.splits.rows?num(x.splits.rows):null)],['Size on disk',x.num_bytes?Z.fmt.bytes(x.num_bytes):(x.splits&&x.splits.bytes?Z.fmt.bytes(x.splits.bytes):null)],
     ['Languages',Z.lang?Z.lang.dsHtml(x):(x.languages?String(x.languages).slice(0,80):null)],['Domain / modality',[x.domain,x.modality].filter(Boolean).join(' · ')||null],['Task categories',x.task_categories?String(x.task_categories).slice(0,80):null],['Size bucket',x.size_category],
     ['Data period',dsPeriodHtml(x)+(x.data_dates_how?' <small class="mut">'+esc(x.data_dates_how)+'</small>':'')],['Repo created',x.created?x.created.slice(0,10)+' · '+ago(x.created.slice(0,10)):null],['Repo updated',x.modified?x.modified.slice(0,10)+' · '+ago(x.modified.slice(0,10)):null],['Downloads',x.downloads!=null?Z.bigHtml(x.downloads):null],['Likes',x.likes!=null?Z.group(x.likes):null]].map(function(k){return '<div><small>'+k[0]+'</small>'+(typeof k[1]==='string'&&k[1].charAt(0)==='<'?k[1]:dash(k[1]))+'</div>'}).join('')+'</div>';
  if(x.description)h+='<p>'+esc(x.description)+'</p>';
  if(Z.dm)h+='<p>'+Z.dm.badges(x)+'</p>';
  if(Z.dm)h+=Z.dm.ledger(x);
  h+='<h3 class="h3">Ablation setups <small>where this dataset is one of the variants</small></h3><div class="ablx" data-id="'+x.id+'"><span class="mut">Loading…</span></div>';
  // quality
  h+='<h3 class="h3">Quality <small>published data ablations: same model size and token budget, trained on different datasets</small></h3>'+Z.sx('Each block is one paper table. Compare scores only within a block; rank 1 means this dataset gave the best model among those compared.');
  if(x.quality.length){var G={};x.quality.forEach(function(r){var k=(r.paper||'')+' · '+(r.ref||'')+' · '+(r.mp?num(r.mp)+' params':'')+(r.tt?' / '+num(r.tt)+' tokens':'');(G[k]=G[k]||[]).push(r)});
    Object.keys(G).forEach(function(k){h+='<p style="margin:8px 0 4px;font-size:12px;color:var(--mute)">'+esc(k)+'</p><div class="tw"><table><thead><tr><th>Benchmark</th><th>Variant</th><th class="r">Score</th><th>Metric</th><th class="r" title="rank among the datasets compared in the same paper table at this model size and token budget">Rank (of n)</th></tr></thead><tbody>'+G[k].map(function(r){return '<tr><td>'+esc(r.benchmark)+(r.n_shot!=null?' <small>'+r.n_shot+'-shot</small>':'')+'</td><td>'+dash(r.variant)+'</td><td class="num" title="'+esc(String(r.value))+'">'+(Math.abs(r.value)<=1.5?(+r.value).toFixed(3):(+r.value).toFixed(1))+'</td><td class="ev">'+dash(r.metric)+'</td><td class="num">'+(r.rk?'<b>'+r.rk+'</b> of '+r.n+(r.rk===1?' · best':''):'—')+'</td></tr>'}).join('')+'</tbody></table></div>'})}
  else h+='<div class="empty">No published ablation found for this dataset yet: no paper table in the registry trains the same model on this data and on alternatives. See <a href="'+Z.link('ablations')+'">all ablation setups</a> or <a href="'+Z.link('dcompare')+'">compare datasets</a>.</div>';
  // contents
  h+='<h3 class="h3">What is inside <small>'+x.comps.length+' sources</small></h3>'+Z.sx('Mix of sub-datasets by share of tokens, as published. Names that are datasets here are clickable.');
  if(x.comps.length){var P=x.comps.filter(function(c){return c.share_pct!=null}),tot=P.reduce(function(a,c){return a+c.share_pct},0);
    if(P.length)h+='<div style="display:flex;height:22px;border-radius:6px;overflow:hidden;margin:6px 0 10px;border:1px solid var(--line)" role="img" aria-label="share of sources">'+P.map(function(c,i){return '<div title="'+esc(c.name)+': '+c.share_pct+'%" style="width:'+(c.share_pct/Math.max(100,tot)*100)+'%;background:'+PAL[i%PAL.length]+'"></div>'}).join('')+'</div>';
    var withS=x.comps.filter(function(c){return c.share_pct!=null||c.tokens!=null}),noS=x.comps.filter(function(c){return c.share_pct==null&&c.tokens==null});
    var rowH=function(c){var pi=P.indexOf(c);return '<tr><td style="width:14px">'+(pi>=0?'<span style="display:inline-block;width:10px;height:10px;border-radius:2px;background:'+PAL[pi%PAL.length]+'"></span>':'')+'</td><td>'+(c.child_id&&DS[c.child_id]?'<button class="dsbtn" data-ds="'+c.child_id+'">'+esc(c.name)+'</button>':esc(c.name))+'</td><td class="num">'+(c.share_pct!=null?(+c.share_pct).toFixed(c.share_pct<1?2:1):'—')+'</td><td class="num">'+num(c.tokens)+'</td><td class="ev">'+dash(c.note)+'</td></tr>'};
    var tblH=function(L){return '<div class="tw"><table><thead><tr><th></th><th>Source</th><th class="r" title="share of the mix, percent">Share (%)</th><th class="r">Tokens</th><th>Note</th></tr></thead><tbody>'+L.map(rowH).join('')+'</tbody></table></div>'};
    if(withS.length)h+=tblH(withS);
    else h+='<div class="empty">No source has a published share or token count; only descriptive fragments were captured (collapsed below). See <a href="'+Z.link('ablations')+'">ablation setups</a> or <a href="'+Z.link('dcompare')+'">compare datasets</a> for measured differences.</div>';
    if(noS.length)h+='<details style="margin-top:8px"><summary style="cursor:pointer;color:var(--mute);font-size:12px">'+noS.length+' text fragment'+(noS.length===1?'':'s')+' without share or tokens</summary>'+tblH(noS)+'</details>';
    h+=(P.length&&Math.abs(tot-100)>2?'<p style="font-size:12px;color:var(--mute)">Shares sum to '+tot.toFixed(1)+'% (source table is partial or uses another unit; see notes).</p>':'')}
  else h+='<div class="empty">Contents not recorded yet: the registry has no paper or card that lists this dataset\'s sources and their shares. <a href="'+Z.link('dcompare')+'">Compare datasets</a> or see the <a href="'+Z.link('ablations')+'">ablation setups</a>.</div>';
  if(x.part_of.length)h+='<p style="font-size:13px">Part of: '+x.part_of.map(function(p){return '<button class="dsbtn" data-ds="'+p.id+'">'+esc(p.name)+'</button>'+(p.share_pct!=null?' ('+p.share_pct+'%)':'')}).join(', ')+'</p>';
  h+=simHtml(x);
  // users
  h+='<h3 class="h3">Models trained on it <small>'+U.length+' · '+(U.length?Z.facet.a('dataset',x.id,'open these in the Models list',{raw:x.id+':any'}):'')+'</small></h3>'+Z.sx('Registry models whose training stages use this dataset, with the stage, tokens consumed and mixture weight.')+(U.length?'<div class="tw"><table><thead><tr><th>Model</th><th>Openness</th><th>Stage</th><th class="r">Tokens used</th><th class="r" title="share of the stage mixture">Mix weight</th><th class="r" title="passes over this data">Epochs</th></tr></thead><tbody>'+U.map(function(u){var c=CLS[u.cls]||['?','p-na'];return '<tr><td><a href="'+Z.link('model',u.slug+'/data')+'">'+esc(u.slug)+'</a></td><td><span class="pill '+c[1]+'">'+c[0]+'</span></td><td>'+Z.labHtml(u.role)+'</td><td class="num">'+num(u.tokens)+'</td><td class="num">'+(u.weight!=null?u.weight:'—')+'</td><td class="num">'+(u.epochs!=null?u.epochs:'—')+'</td></tr>'}).join('')+'</tbody></table></div>':'<div class="empty">No model in the registry is linked to it: none of the tracked models documents training on this dataset.</div>');
  h+='<h3 class="h3">How it was built <small>'+x.pipe.length+' steps</small></h3>'+Z.sx('Processing steps in order, with document and token counts before → after where published.')+(x.pipe.length?pipeHtml(x):'<div class="empty">No pipeline recorded yet: the filtering and dedup steps for this dataset are not documented in a source we hold.</div>');
  if(x.splits)h+='<h3 class="h3">Structure</h3><p class="mono" style="font-size:12px">'+x.splits.configs+' configs · '+x.splits.splits+' splits · '+num(x.splits.rows)+' rows'+(x.splits.bytes?' · '+Z.fmt.bytes(x.splits.bytes):'')+'</p>';
  if(x.feat.length)h+='<p class="mono" style="color:var(--mute);font-size:12px">columns: '+x.feat.map(esc).join(', ')+'</p>';
  if(x.bench.length)h+='<p>Used as benchmark: '+x.bench.map(function(b){return esc(b.name)}).join(', ')+'</p>';
  if(x.papers.length)h+='<h3 class="h3">Papers</h3><ul>'+x.papers.map(function(p){return '<li>'+link(p.url,p.title)+'</li>'}).join('')+'</ul>';
  if(x.tags.length)h+='<p style="font-size:12px;color:var(--mute)">tags: '+x.tags.map(esc).join(' · ')+'</p>';
  return h;
}
/* Similar datasets: lineage (dataset_relations), shared components, same paper, then same domain + kind ranked by closeness of size and date. Computed here from Z.data.datasets. */
var RELW={filtered_from:'filtered from',derived_from:'derived from',translation_of:'translation of',subset_of:'subset of',synthetic_from:'synthetic data made from'};
/* domain is empty in the registry for most datasets: fall back to modality, then to keywords in name, HF id and languages (not the description: general corpora mention code there) */
var DOMKEY=[['code',/\b(code|coder|stack|programming|github|software|swe)\b|starcoder/i],['math',/\bmath|\bgsm|proof|theorem/i],['science',/\bpeS2o|arxiv|scientific|academic|papers\b/i],['web',/\bweb\b|common ?crawl|fineweb|dclm|\bcc\b|crawl/i],['books',/\bbooks?\b|gutenberg/i]];
function dsDomain(x){if(x.domain)return x.domain;if(x.modality&&x.modality!=='text')return x.modality;var t=[x.name,x.hf_id,x.languages].join(' ');for(var i=0;i<DOMKEY.length;i++)if(DOMKEY[i][1].test(t))return DOMKEY[i][0];return null}
function dsSize(x){return x.size_tokens||x.num_bytes||x.num_rows||x.size_samples||null}
function dsTime(x){var t=Date.parse((x.created||x.modified||'').slice(0,10));return isNaN(t)?null:t}
function simList(x){
  var S={},ORD={rel:0,comp:1,paper:2,dom:3};
  function add(id,tier,why,w){var o=DS[id];if(!o||o.id===x.id)return;var e=S[id]=S[id]||{x:o,tier:tier,why:[],w:0};if(tier<e.tier)e.tier=tier;if(e.why.indexOf(why)<0)e.why.push(why);e.w+=w}
  var kids={};
  (x.rel||[]).forEach(function(r){var nm=RELW[r.relation]||r.relation;
    if(r.dir==='parent'){add(r.id,0,'source: '+x.name+' is '+nm+' it',10);
      Object.keys(DS).forEach(function(k){var o=DS[k];(o.rel||[]).forEach(function(q){if(q.dir==='parent'&&q.id===r.id&&o.id!==x.id)add(o.id,0,'sibling: also '+(RELW[q.relation]||q.relation)+' '+DS[r.id].name,6)})})}
    else add(r.id,0,'derived from this: it is '+nm+' '+x.name,9)});
  (x.part_of||[]).forEach(function(p){add(p.id,1,'its mix contains '+x.name+(p.share_pct!=null?' ('+p.share_pct+'%)':''),5);
    var P=DS[p.id];if(P)P.comps.forEach(function(c){if(c.child_id)add(c.child_id,4,'in the same mix: '+P.name,3)})});
  x.comps.forEach(function(c){if(c.child_id)add(c.child_id,1,'component of '+x.name,5)});
  var cs={};x.comps.forEach(function(c){if(c.child_id)cs[c.child_id]=1});
  Object.keys(DS).forEach(function(k){var o=DS[k];if(o.id===x.id)return;
    var sh=o.comps.filter(function(c){return c.child_id&&cs[c.child_id]});if(sh.length)add(o.id,1,'shares '+sh.length+' component'+(sh.length>1?'s':'')+' ('+sh.slice(0,2).map(function(c){return c.name}).join(', ')+')',2+sh.length);
    if(x.papers.length&&o.papers.some(function(p){return x.papers.some(function(q){return q.arxiv_id&&q.arxiv_id===p.arxiv_id})}))add(o.id,2,'described in the same paper',4)});
  var sz=dsSize(x),tm=dsTime(x),dom=[];
  var xd=dsDomain(x);if(xd&&x.kind)Object.keys(DS).forEach(function(k){var o=DS[k];if(o.id===x.id||S[o.id]||dsDomain(o)!==xd||(o.kind||'').replace('?','')!==(x.kind||'').replace('?',''))return;
    var os=dsSize(o),ot=dsTime(o),d=0;d+=sz&&os?Math.abs(Math.log10(sz/os)):2;d+=tm&&ot?Math.abs(tm-ot)/3.15e10:2;dom.push([d,o])});
  dom.sort(function(a,b){return a[0]-b[0]}).slice(0,8).forEach(function(p){add(p[1].id,3,'same domain ('+xd+') and kind ('+x.kind.replace('?','')+'), similar size and date',0)});
  var n4=0;return Object.keys(S).map(function(k){return S[k]}).sort(function(a,b){return a.tier-b.tier||b.w-a.w||(b.x.downloads||0)-(a.x.downloads||0)}).filter(function(e){return e.tier<4||++n4<=3}).slice(0,16);
}
function simHtml(x){
  var L=simList(x);
  var h='<h3 class="h3">Similar datasets <small>'+L.length+'</small></h3>'+Z.sx('Lineage first (what it was filtered or derived from, siblings with the same source), then datasets sharing components or a paper, then the same domain and kind closest in size and date.');
  if(!L.length)return h+'<div class="empty">No related dataset found: no lineage or shared component is recorded, and no dataset has the same domain and kind.</div>';
  return h+'<div class="tw"><table><thead><tr><th>Dataset</th><th>Why</th><th class="r">Tokens</th><th>Data to</th></tr></thead><tbody>'+L.map(function(e){var o=e.x;
    return '<tr><td><button class="dsbtn" data-ds="'+o.id+'">'+esc(o.name)+'</button></td><td>'+e.why.slice(0,3).map(esc).join('; ')+'</td><td class="r">'+(o.size_tokens!=null?num(o.size_tokens):'<span class="mut">-</span>')+'</td><td'+(o.data_to?' title="data date"':' title="repo created (data date unknown)"')+'>'+esc((o.data_to||o.created||'').slice(0,10))+'</td></tr>'}).join('')+'</tbody></table></div>';
}
function render(el,arg,P){return Promise.all([Z.data.datasets(),Z.dcIndex?Z.dcIndex():null,Z.dm?Z.dm.load():0]).then(function(r){DS=r[0];dsView(el,arg,P)})}
Z.view('datasets',{title:'Datasets',nav:true,keep:true,render:render});
Z.view('dataset',{title:'Dataset',nav:false,group:'datasets',keep:true,render:render});
})();
