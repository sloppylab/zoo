"""Re-grade agent-assigned openness statuses under the revised bar (2026-11-26, user: "your bar is wrong, SmolLM3 has problems?").
Bar v2: license gate only for software/weights; data = publicly accessible + named sources (per-source licenses informational);
blog/engineering report counts as tech report; tokenizer = files public; 'na' = not applicable. Run AFTER load_oss.py. Idempotent.
Each decision keeps the original status in notes. Only items listed here change; everything else stays as the agent graded it."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pgdb, sys
db = pgdb.connect(sys.argv[1], timeout=900)
R = "all sources public / documented; per-source license informational under bar v2"
D = [  # slug, component, new_status, osi_ok(None=keep), reason
 ("smollm3-3b-base","post_train_data","na",None,"base model: no post-training"),
 ("smollm3-3b-base","pretrain_data","open",None,R),
 ("smollm3-3b-base","tokenizer","open",None,"tokenizer files public; Llama-origin vocab license informational"),
 ("smollm3-3b-base","tech_report","open",None,"detailed HF blog + engineering blueprint + configs"),
 ("smollm3-3b","pretrain_data","open",None,R), ("smollm3-3b","tokenizer","open",None,"files public; vocab license informational"),
 ("smollm3-3b","tech_report","open",None,"detailed HF blog"), ("smollm3-3b","post_train_data","open",None,"SmolTalk2 public; "+R),
 ("smollm3-3b","data_recipe","open",None,"stage mix, split sizes and merge weights published"),
 ("pythia-12b","post_train_data","na",None,"base model"),("pythia-12b","pretrain_data","open",None,"The Pile: component list + tokenised copies public; legal status of some components contested (informational)"),
 ("pythia-12b","data_pipeline_code","open",1,"Pile builders + dedup + pythia utils public (Apache-2.0)"),
 ("instella-moe-16b-a3b-base","pretrain_data","open",None,R),("instella-moe-16b-a3b-think","pretrain_data","open",None,R),
 ("instella-moe-16b-a3b-base","tokenizer","open",None,"DeepSeek-V3 tokenizer files shipped"),("instella-moe-16b-a3b-think","tokenizer","open",None,"DeepSeek-V3 tokenizer files shipped"),
 ("instella-moe-16b-a3b-think","post_train_data","open",None,"public HF sets; "+R),("instella-moe-16b-a3b-base","post_train_data","na",None,"base checkpoint: post-training is a separate model"),
 ("olmo-3-7b-instruct","data_pipeline_code","open",1,"tools (datamap-rs, dedupe, dolma3 reconstruction code) public Apache-2.0; internal S3 paths in configs only; inputs are public CommonCrawl and output corpus is public"),
 ("olmo-3.1-32b-instruct","data_pipeline_code","open",1,"same as olmo-3-7b-instruct"),("olmo-3.1-32b-think","data_pipeline_code","open",1,"same as olmo-3-7b-instruct"),("olmo-hybrid-7b","data_pipeline_code","open",1,"same as olmo-3-7b-instruct"),
 ("olmo-hybrid-7b","post_train_data","na",None,"this slug is the base model"),
 ("olmo-3.1-32b-instruct","hyperparams","open",None,"lr/epochs pinned in public open-instruct launch scripts"),
 ("owsm_v4_medium_1b","hyperparams","open",None,"config.yaml shipped with checkpoint (public); numbers not extracted into DB"),
 ("owsm_v4_medium_1b","data_pipeline_code","unknown",None,"agent did not verify v4 curation script -> needs check"),
 ("openvision-vit-large-patch14-224","data_pipeline_code","unknown",None,"agent unverified whether recaption pipeline code is released -> needs check"),
 ("openvision2-vit-large-patch14-224-vision-only","data_pipeline_code","unknown",None,"as OpenVision 1 -> needs check"),
 ("openvision2-vit-large-patch14-224-vision-only","tech_report","unknown",None,"paper arXiv id from memory -> needs check"),
 ("nanochat-d32","tech_report","open",None,"walkthrough docs/discussions count as detailed blog under bar v2"),
 ("open_llama_7b_v2","tech_report","open",None,"README is the report (bar v2)"),("open_llama_3b_v2","tech_report","open",None,"README is the report (bar v2)"),
 ("open_llama_7b_v2","data_pipeline_code","open",1,"uses public datasets as-is; tokenization in public EasyLM"),("open_llama_3b_v2","data_pipeline_code","open",1,"as 7b"),
 ("neo_7b","license","open",1,"weights Apache-2.0 on HF (the GitHub LICENSE file is irrelevant to the weights license)"),("neo_7b_instruct_v0.1","license","open",1,"as neo_7b"),
 ("tinyllama_v1.1","data_pipeline_code","open",1,"prepare_slimpajama.py/prepare_starcoder.py + SlimPajama builder in Cerebras modelzoo (Apache-2.0)"),
 ("tinyllama-1.1b-chat-v1.0","data_pipeline_code","open",1,"as tinyllama v1.1"),("tinyllama-1.1b-chat-v1.0","hyperparams","open",None,"v1.0 hyperparameters fully published (paper/README)"),
 ("tinyllama-1.1b-chat-v1.0","data_recipe","open",None,"SlimPajama:Starcoderdata ~7:3 for 3T tokens (paper)"),
 ("pythia-1b","pretrain_data","open",None,"same as pythia-12b"),("pythia-160m","pretrain_data","open",None,"same as pythia-12b"),("pythia-70m","pretrain_data","open",None,"same as pythia-12b"),("pythia-160m-deduped","pretrain_data","open",None,"same as pythia-12b"),("pythia-410m","pretrain_data","open",None,"same as pythia-12b"),("pythia-1.4b","pretrain_data","open",None,"same as pythia-12b"),("pythia-1.4b-deduped","pretrain_data","open",None,"same as pythia-12b"),("pythia-6.9b","pretrain_data","open",None,"same as pythia-12b"),
 ("yulan-mini","train_code","open",None,"training code released; authors caveat it may need adaptation (not a closure)"),("yulan-mini","eval_code","open",None,"eval code released; same caveat"),
 ("k2-v2","data_pipeline_code","unknown",None,"LLM360/TxT360 repo declares no license -> needs check"),("k2-v2-instruct","data_pipeline_code","unknown",None,"as k2-v2"),
 # smollm3-3b keeps hyperparams + train_code partial: post-training lr/batch/steps and SFT/APO scripts genuinely not published
 ("marin-8b-base","post_train_data","na",None,"base model: no post-training"),
 ("marin-8b-base","pretrain_data","open",None,R), ("marin-8b-base","tokenizer","open",None,"files public; Llama-3 vocab license informational"),
 ("marin-8b-base","tech_report","open",None,"Marin 8B Retrospective + docs"),
 ("marin-8b-base","hyperparams","open",None,"hyperparameters pinned in public experiment code (exp600_tootsie.py)"),
 ("marin-8b-base","eval_code","open",1,"lm-eval-harness (MIT) + AlpacaEval (Apache) + scripts in Apache-2.0 monorepo"),
 ("marin-8b-instruct","pretrain_data","open",None,R), ("marin-8b-instruct","tokenizer","open",None,"files public; vocab license informational"),
 ("marin-8b-instruct","tech_report","open",None,"Marin 8B Retrospective + docs"),
 ("marin-8b-instruct","hyperparams","open",None,"hyperparameters pinned in public experiment code"),
 ("marin-8b-instruct","eval_code","open",1,"lm-eval-harness (MIT) + AlpacaEval (Apache)"),
 # marin-8b-instruct keeps post_train_data partial: SFT mix weights not published
 ("apertus-v1.5-8b","post_train_data","open",None,"SFT/preference data released; "+R), ("apertus-v1.5-70b","post_train_data","open",None,"SFT/preference data released; "+R),
]
n = 0
for slug, comp, st, osi, why in D:
    r = db.execute("select i.status,i.notes from model_openness_items i join models m on m.id=i.model_id where m.slug=? and i.component=?", (slug, comp)).fetchone()
    if not r:
        mid = db.execute("select id from models where slug=?", (slug,)).fetchone()
        if not mid: continue
        db.execute("insert into model_openness_items(model_id,component,status,evidence,checked_at,notes) values(?,?,?,?,date('now'),?)", (mid[0], comp, st, why, "[bar v2] added")); n += 1; continue
    if r[0] == st and (r[1] or "").startswith("[bar v2]"): continue
    note = f"[bar v2] was {r[0]} under strict bar; {why}" if not (r[1] or "").startswith("[bar v2]") else r[1]
    db.execute("update model_openness_items set status=?,osi_ok=coalesce(?,osi_ok),notes=? where model_id=(select id from models where slug=?) and component=?", (st, osi, note, slug, comp)); n += 1
db.commit(); print("regraded", n)
