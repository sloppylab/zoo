/* coverage.js: what is collected for the true-OSS models. Route: #/coverage */
(function(){
var Z=window.Z,esc=Z.esc,dash=Z.dash;
function coverage(el,CAT,DS){
  var T=CAT.models.filter(function(m){return m.verdict===1&&m.audited});
  var rowsH=T.map(function(m){var p=0;m.ds.forEach(function(d){var x=DS[d.dataset_id];if(x&&x.pipe.length)p++});var withc=m.ds.filter(function(d){var x=DS[d.dataset_id];return x&&x.comps.length}).length;
    function c(n){return '<td class="num '+(n?'y':'zero')+'">'+n+'</td>'}
    return '<tr><td><a href="'+Z.link('model',m.slug)+'">'+esc(m.slug)+'</a></td>'+c(m.stages.length)+c(m.ds.length)+c(withc)+c(p)+c(m.evals.length)+c(m.code.length)+c(m.ckpt.length)+'</tr>'}).join('');
  var fam=CAT.families.map(function(f){return '<tr><td>'+esc(f.family)+'</td><td>'+esc(f.verdict)+'</td><td class="mono">'+dash(f.last_model_release)+'</td><td class="mono">'+dash(f.last_code_commit)+'</td><td class="mono">'+dash(f.last_data_release)+'</td></tr>'}).join('');
  el.innerHTML='<section class="panel detail"><h2>What is collected for the true-OSS models</h2><p style="color:var(--mute);max-width:80ch">Each cell counts rows in the registry. Red zeros are gaps still to fill. The benchmark column counts published results from all sources (model cards, papers, leaderboards).</p><div class="tw cm"><table><thead><tr><th>True-OSS model</th><th>Stages</th><th>Datasets</th><th>With contents</th><th>With pipeline</th><th>Benchmarks</th><th>Code repos</th><th>Checkpoints</th></tr></thead><tbody>'+rowsH+'</tbody></table></div>'+
  '<h3 class="h3">Is the family alive? <small>last public activity</small></h3><div class="tw"><table><thead><tr><th>Family</th><th>Status</th><th>Last model</th><th>Last code</th><th>Last data</th></tr></thead><tbody>'+fam+'</tbody></table></div>'+
  '<h3 class="h3">External catalogues <small>'+CAT.ext+' entries cross-checked</small></h3><p style="color:var(--mute);max-width:80ch">Model Openness Tool (isitopen.ai, 88 models, 9 Class I), Opening up ChatGPT (46 models, 2022 to 2024) and the OSAI Index (13 families). They are thin and partly stale, so this audit goes further than any of them.</p></section>';
}
Z.view('coverage',{title:'Coverage',nav:false,group:'models',render:function(el){return Promise.all([Z.data.catalog(),Z.data.datasets()]).then(function(a){coverage(el,a[0],a[1])})}});
})();
