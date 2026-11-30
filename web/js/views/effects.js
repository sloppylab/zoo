/* effects.js: "Does it work?" ledger. Routes: #/effects (ideas/changes ranked by measured evidence, conflicts flagged), #/effect/<key> (one change: chart + every result).
   Data: GET /api/effects (ranked), GET /api/effect?key= (rows of one concept). Rows come from ablation tables of every parsed paper (table `effects`, scripts/extract_effects.py).
   Z.effects.chart(box, key) draws the effect chart; ideas.js calls it on idea pages. Every number links to its paper table (#/read/<paper>?a=<anchor>). */
(function(){
'use strict';
var Z=window.Z,esc=Z.esc;
function get(u){return fetch(u).then(function(r){if(!r.ok)throw new Error(u+' '+r.status);return r.json()})}
function n(x){return Number(x||0).toLocaleString('en-US')}
function fnum(x){if(x==null)return '';var a=Math.abs(x);return (x>0?'+':x<0?'−':'')+(a>=100?a.toFixed(0):a>=10?a.toFixed(1):+a.toPrecision(3))}
var COL={better:'var(--c2)',worse:'var(--c4)',same:'var(--mute)'},LAB={better:'helped',worse:'hurt',same:'no change'};
var ICO={
  conflict:['M8 2l6 11H2z M8 6v3 M8 11.5v.01','Papers disagree: it helped in one paper and hurt in another'],
  up:['M8 13V3 M3.5 7.5L8 3l4.5 4.5','Helped'],down:['M8 3v10 M3.5 8.5L8 13l4.5-4.5','Hurt']};
function ico(k,col){var x=ICO[k];return '<span title="'+esc(x[1])+'" style="display:inline-flex;vertical-align:-2px;margin-right:2px;color:'+col+'"><svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" role="img" aria-label="'+esc(x[1])+'"><path d="'+x[0]+'"/></svg></span>'}
function eurl(key){return Z.link('effect',key)}
function rlink(r){return Z.link('read',r.paper,{a:r.anchor})}
function bucket(r){var p=r.params_b;if(p==null)return ['unknown scale',9];return p<1?['under 1B params',0]:p<10?['1B to 10B',1]:['10B and above',2]}

/* share bar: helped / no change / hurt, clickable to the concept */
function bar(s,href){var t=s.n||1,w=function(v){return (100*v/t).toFixed(1)+'%'};
  return '<a href="'+esc(href)+'" title="'+s.better+' helped, '+s.same+' no change, '+s.worse+' hurt" style="display:flex;width:110px;height:10px;border-radius:5px;overflow:hidden;background:var(--line)"><span style="width:'+w(s.better)+';background:var(--c2)"></span><span style="width:'+w(s.same)+';background:var(--mute);opacity:.5"></span><span style="width:'+w(s.worse)+';background:var(--c4)"></span></a>'}

/* strip plot per scale group: one dot per result (x = relative gain %, symmetric-log axis, right = helped), dot links to the table */
var TICKS=[-100,-10,-1,0,1,10,100];
function strip(rs){
  var W=700,H=40,pad=14,CAP=200,L=function(v){var c=Math.max(-CAP,Math.min(CAP,v));return (c<0?-1:1)*Math.log(1+Math.abs(c))/Math.log(1+CAP)},sc=function(v){return W/2+L(v)*(W/2-pad)},z=sc(0);
  var sorted=rs.filter(function(r){return r.fit!=='nofit'}).sort(function(a,b){return (a.gain||0)-(b.gain||0)}),slot={},dots='';
  sorted.forEach(function(r){var x=sc(r.gain==null?0:r.gain),k=Math.round(x/7),c=(slot[k]=(slot[k]||0)+1),y=H/2+((c%2?1:-1)*Math.floor(c/2))*6.5;
    dots+='<a href="'+esc(rlink(r))+'"><circle cx="'+x.toFixed(1)+'" cy="'+Math.max(5,Math.min(H-5,y))+'" r="3.6" fill="'+COL[r.direction]+'" fill-opacity="'+(r.fit==='partial'?'.3':'.85')+'" stroke="var(--bg)" stroke-width=".6"><title>'+esc(LAB[r.direction])+' '+fnum(r.gain)+'% · '+esc(r.benchmark)+' · '+esc(r.a_label)+' vs '+esc(r.b_label)+' · '+esc(r.paper)+' '+esc(r.anchor||'')+'</title></circle></a>'});
  return '<svg width="100%" viewBox="0 0 '+W+' '+(H+14)+'" style="max-width:'+W+'px;display:block" role="img" aria-label="effect per result"><line x1="'+z+'" x2="'+z+'" y1="0" y2="'+H+'" stroke="var(--mute)" stroke-dasharray="2 2"/>'+
    '<line x1="'+pad+'" x2="'+(W-pad)+'" y1="'+H+'" y2="'+H+'" stroke="var(--line)"/>'+dots+TICKS.map(function(t){return '<text x="'+sc(t).toFixed(1)+'" y="'+(H+11)+'" font-size="9" text-anchor="middle" fill="var(--mute)">'+(t>0?'+':t<0?'−':'')+Math.abs(t)+'%</text>'}).join('')+'</svg>'}

function rowsTable(rs){
  return Z.tbl(['Comparison','Benchmark','>A','>B','>Change','Scale','Paper','Counted'],rs.map(function(r){var u=r.unit==='%'?'%':'',L=esc(rlink(r)),fi=r.fit||'fit';
    return '<tr'+(fi==='fit'?'':' style="opacity:.55"')+'><td title="'+esc((r.metric||'')+(r.setting?' · '+r.setting:''))+'">'+esc(r.a_label)+' <span style="color:var(--mute)">vs</span> '+esc(r.b_label)+'</td><td>'+esc(r.benchmark)+'</td>'+
      '<td class="num"><a href="'+L+'" title="'+esc(r.quote)+'">'+esc(String(r.value_a)+u)+'</a></td><td class="num"><a href="'+L+'" title="'+esc(r.quote)+'">'+esc(String(r.value_b)+u)+'</a></td>'+
      '<td class="num"><a href="'+L+'" style="color:'+COL[r.direction]+'">'+(r.gain==null?'':fnum(r.gain)+'%')+'</a></td><td>'+esc(r.scale||'')+'</td><td><a href="'+L+'">'+esc(r.paper)+' '+esc(r.anchor||'')+'</a></td><td title="'+esc(r.fit_reason||'')+'">'+(fi==='fit'?'yes':fi==='partial'?'partial':'no')+'</td></tr>'}),'No results.')}

/* chart(box, key): effect chart for one concept (registry idea slug or c:<name>) */
function chart(box,key,opt){
  opt=opt||{};
  return get('api/effect?key='+encodeURIComponent(key)).then(function(D){
    var R=D.results||[],S=D.summary||{};
    if(!R.length){box.innerHTML+='<p style="color:var(--mute)">No ablation-table results for this '+(opt.idea?'idea':'change')+' yet.</p>';return}
        var G={};R.forEach(function(r){var b=bucket(r);(G[b[1]]=G[b[1]]||{name:b[0],rows:[]}).rows.push(r)});
    var h='<p style="margin:0 0 6px;font-size:14px"><b>'+S.n+'</b> results from <b>'+S.papers+'</b> papers: <b style="color:var(--c2)">'+S.better+' helped</b>, <b style="color:var(--c4)">'+S.worse+' hurt</b>, <b style="color:var(--mute)">'+S.same+' no change</b>'+(S.median_gain==null?'':' · median '+fnum(S.median_gain)+'%')+(S.partial?' · <span style="color:var(--mute)">'+S.partial+' partial (pale dots)</span>':'')+(S.excluded?' · <span style="color:var(--mute)">'+S.excluded+' excluded (table only)</span>':'')+'</p>';
    if(S.conflict){var P=D.papers||{},pl=function(ids,k){return ids.map(function(p){return '<a href="'+esc(Z.link('read',p))+'" title="'+esc((D.titles||{})[p]||p)+'">'+esc(p)+'</a> ('+fnum(P[p].median)+'%)'}).join(', ')};
      h+='<div style="margin:4px 0 8px;padding:6px 10px;border-left:3px solid var(--c4);font-size:13px">'+ico('conflict','var(--c4)')+'<b>Papers disagree.</b> Helped in '+pl(S.paper_up)+'; hurt in '+pl(S.paper_down)+'.</div>'}
    h+='<div style="font-size:12px;color:var(--mute);margin-bottom:6px">One dot per measured result (benchmark column of an ablation table): relative change of baseline+change (A) against the baseline (B), metric direction applied, so right = helped. Axis is logarithmic on both sides (values beyond ±200% pinned to the edge). Only comparisons where A and B differ by this change are counted; partial fits are pale, excluded ones appear in the table below. Click a dot to open the table row.</div>';
    Object.keys(G).sort(function(a,b){return a-b}).forEach(function(k){var x=G[k],b=x.rows.filter(function(r){return r.direction==='better'}).length,w=x.rows.filter(function(r){return r.direction==='worse'}).length;
      h+='<div style="margin:8px 0 2px;font-size:13px"><b>'+esc(x.name)+'</b> <small style="color:var(--mute)">'+x.rows.length+' results · <span style="color:var(--c2)">'+b+' helped</span> · <span style="color:var(--c4)">'+w+' hurt</span></small></div>'+strip(x.rows)});
    h+='<details style="margin-top:10px"><summary style="cursor:pointer;font-size:13px">All '+R.length+' results with numbers</summary>'+rowsTable(R)+'</details>';
    var d=document.createElement('div');d.innerHTML=h;box.appendChild(d);
  }).catch(function(e){box.innerHTML+='<p style="color:var(--mute)">Effects are not available: '+esc(e.message)+'</p>'})}

/* ---- #/effects ---- */
var ST={min:1,only:'',q:'',sort:'evidence',shown:150},ALL=null;
function sortC(a,b){var s=ST.sort;
  if(s==='gain')return (b.median_gain||-1e9)-(a.median_gain||-1e9);
  if(s==='conflict')return (b.conflict-a.conflict)||(b.papers-a.papers);
  if(s==='name')return a.name<b.name?-1:1;
  return (b.papers-a.papers)||(b.n-a.n)}
function index(el,P){
  P=P||{};if(P.min!=null)ST.min=+P.min;else ST.min=1;ST.only=P.only||'';ST.shown=+P.n||ST.shown;ST.q=P.q||'';ST.sort=P.sort||'evidence';
  el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';
  return (ALL?Promise.resolve(ALL):get('api/effects').then(function(d){return ALL=d})).then(function(D){
    var cs=D.concepts,np=cs.reduce(function(s,c){return s+c.papers},0);
    var conf=cs.filter(function(c){return c.conflict}).length,reg=cs.filter(function(c){return c.registry}).length;
    function view(){
      var q=ST.q.toLowerCase(),L=cs.filter(function(c){return c.papers>=ST.min&&(!ST.only||(ST.only==='conflict'?c.conflict:ST.only==='idea'?c.registry:ST.only==='works'?c.pct_better>=75&&c.n>=3:ST.only==='fails'?c.median_gain!=null&&c.median_gain<0:true))&&(!q||c.name.toLowerCase().indexOf(q)>=0)}).sort(sortC);
      var chips=[['min',1,'all'],['min',2,'2+ papers'],['min',3,'3+ papers']].map(function(m){return '<a class="vchip" style="'+(ST.min===m[1]?'font-weight:700;border-color:var(--c1)':'')+'" href="'+esc(Z.link('effects',null,{min:m[1],only:ST.only,q:ST.q,sort:ST.sort}))+'">'+m[2]+'</a>'}).join(' ')+' · '+
        [['','everything'],['conflict','conflicts'],['works','mostly helps'],['fails','median hurts'],['idea','registry ideas']].map(function(m){return '<a class="vchip" style="'+(ST.only===m[0]?'font-weight:700;border-color:var(--c1)':'')+'" href="'+esc(Z.link('effects',null,{min:ST.min,only:m[0],q:ST.q,sort:ST.sort}))+'">'+m[1]+'</a>'}).join(' ');
      var sorts=[['evidence','evidence'],['gain','median gain'],['conflict','conflicts first'],['name','name']].map(function(m){return '<a class="vchip" style="'+(ST.sort===m[0]?'font-weight:700;border-color:var(--c1)':'')+'" href="'+esc(Z.link('effects',null,{min:ST.min,only:ST.only,q:ST.q,sort:m[0]}))+'">'+m[1]+'</a>'}).join(' ');
      var rows=L.slice(0,ST.shown).map(function(c){var u=esc(eurl(c.key)),href=c.registry?Z.link('idea',c.registry,{ev:'1'}):eurl(c.key);
        return '<tr><td><a href="'+u+'">'+esc(c.name)+'</a>'+(c.registry?' <a href="'+esc(Z.link('idea',c.registry))+'" title="registry idea page" style="font-size:11px;color:var(--mute)">idea</a>':'')+'</td>'+
          '<td class="num"><a href="'+u+'">'+c.papers+'</a></td><td class="num"><a href="'+u+'">'+c.n+'</a></td><td>'+bar(c,eurl(c.key))+'</td>'+
          '<td class="num"><a href="'+u+'" style="color:'+(c.median_gain>0?'var(--c2)':c.median_gain<0?'var(--c4)':'var(--mute)')+'">'+fnum(c.median_gain)+(c.median_gain==null?'':'%')+'</a></td>'+
          '<td class="num">'+(c.pct_better==null?'':'<a href="'+u+'">'+Math.round(c.pct_better)+'%</a>')+'</td>'+
          '<td>'+(c.conflict?'<a href="'+u+'">'+ico('conflict','var(--c4)')+'</a><small style="color:var(--mute)">'+c.paper_up.length+' up / '+c.paper_down.length+' down</small>':'')+'</td></tr>'});
      el.querySelector('#efbody').innerHTML='<p style="font-size:13px;margin:6px 0">'+chips+'<br>Sort: '+sorts+'</p>'+
        '<p style="font-size:12px;color:var(--mute);margin:4px 0">'+n(L.length)+' of '+n(cs.length)+' changes shown</p>'+
        Z.tbl(['Change or idea','>Papers','>Results','Helped / same / hurt','>Median gain','>% helped','Conflict'],rows,'Nothing matches.')+
        (L.length>ST.shown?'<p><a href="#" id="efmore">Show '+Math.min(300,L.length-ST.shown)+' more</a></p>':'');
      var m=el.querySelector('#efmore');if(m)m.onclick=function(e){e.preventDefault();ST.shown+=300;view()}}
    el.innerHTML='<div class="dh"><div><h2>Does it work?</h2><div class="sub"><span>'+n(D.total)+' measured results</span><span>'+n(cs.length)+' changes and ideas</span><span>'+reg+' registry ideas</span><span>'+conf+' with conflicting papers</span></div></div></div>'+
      '<section class="panel detail" style="margin-top:10px"><p style="font-size:13px;max-width:100ch;margin:0 0 8px">Every row is a change tested against its baseline in an ablation table of a parsed paper: baseline vs baseline + change on one benchmark. '+
      'Median gain = relative change in %, metric direction applied (positive = the change helped); a conflict means at least one paper where it helped (median ≥ +1%) and one where it hurt (≤ −1%). Open a row for the chart and for the table cells behind every number.</p>'+
      '<input id="efq" type="search" placeholder="Filter changes…" value="'+esc(ST.q)+'" style="padding:4px 8px;width:260px"><div id="efbody"></div></section>';
    el.querySelector('#efq').oninput=function(e){ST.q=e.target.value;ST.shown=150;view()};
    view();
  }).catch(function(e){el.innerHTML='<section class="panel detail"><div class="empty">Effects not available: '+esc(e.message)+'</div></section>'})}

function page(el,key){
  el.innerHTML='<section class="panel detail"><div class="empty">Loading…</div></section>';
  return get('api/effect?key='+encodeURIComponent(key)).then(function(D){
    var h='<div class="dh"><div><p style="margin:0 0 6px"><a href="'+esc(Z.link('effects'))+'">← Does it work?</a></p><h2>'+esc(D.name)+'</h2><div class="sub"><span>'+D.summary.n+' results</span><span>'+D.summary.papers+' papers</span>'+
      (D.registry?'<span><a href="'+esc(Z.link('idea',D.registry))+'">registry idea page</a></span>':'')+'</div></div></div>'+
      '<section class="panel detail" id="efc" style="margin-top:10px"><h3 class="h3">Effect <small>measured in ablation tables</small></h3></section>';
    var other={};(D.results||[]).forEach(function(r){other[r.change]=(other[r.change]||0)+1});
    var names=Object.keys(other);if(names.length>1)h+='<section class="panel detail" style="margin-top:10px"><h3 class="h3">Named in the papers as</h3><div class="chips">'+names.sort(function(a,b){return other[b]-other[a]}).map(function(x){return '<span class="vchip">'+esc(x)+' <small>'+other[x]+'</small></span>'}).join('')+'</div></section>';
    el.innerHTML=h;chart(el.querySelector('#efc'),key);
  }).catch(function(e){el.innerHTML='<section class="panel detail"><div class="empty">Not available: '+esc(e.message)+'</div></section>'})}

Z.effects={chart:chart};
Z.view('effects',{title:'Does it work?',nav:true,render:function(el,arg,P){return index(el,P||{})}});
Z.view('effect',{title:'Effect',nav:false,group:'effects',render:function(el,arg){if(!arg){location.replace(Z.link('effects'));return}return page(el,arg)}});
})();
