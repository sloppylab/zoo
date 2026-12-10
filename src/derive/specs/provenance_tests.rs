use serde_json::{Value, json};

use super::*;

fn get<'a>(o: &'a [Out], k: &str) -> Option<&'a Value> {
    o.iter().find(|x| x.key == k).map(|x| &x.value)
}

fn state(max_steps: u64, every: u64, lr: impl Fn(f64) -> f64) -> Value {
    let log: Vec<Value> = (1..=max_steps / every)
        .map(|i| {
            let s = i * every;
            json!({"step": s, "loss": (max_steps - s) as f64 / 100.0, "learning_rate": lr(s as f64)})
        })
        .collect();
    json!({"global_step": max_steps, "max_steps": max_steps, "num_train_epochs": 3.0, "train_batch_size": 8, "log_history": log})
}

#[test]
fn warmup_then_cosine_decay_is_classified_with_its_warmup_step() {
    let st = state(1000, 50, |s| {
        if s < 100.0 {
            2e-5 * s / 100.0
        } else {
            2e-5 * 0.5 * (1.0 + (std::f64::consts::PI * (s - 100.0) / 900.0).cos())
        }
    });
    let o = derive(&Prov {
        trainer_state: Some(&st),
        ..Default::default()
    });
    assert_eq!(get(&o, "train_lr_schedule"), Some(&json!("warmup+cosine")));
    assert_eq!(get(&o, "train_warmup_steps"), Some(&json!(100)));
    assert_eq!(get(&o, "train_lr_peak_logged"), Some(&json!(2e-5)));
    assert_eq!(get(&o, "train_global_step"), Some(&json!(1000)));
    assert_eq!(get(&o, "train_log_points"), Some(&json!(20)));
    assert_eq!(get(&o, "train_loss_first"), Some(&json!(9.5)));
    assert_eq!(get(&o, "train_loss_last"), Some(&json!(0.0)));
    assert_eq!(get(&o, "train_epochs"), Some(&json!(3.0)));
    assert_eq!(get(&o, "train_batch_size"), Some(&json!(8)));
}

#[test]
fn plain_linear_decay_has_no_warmup() {
    let st = state(100, 10, |s| 1e-4 * (1.0 - s / 100.0));
    let o = derive(&Prov {
        trainer_state: Some(&st),
        ..Default::default()
    });
    assert_eq!(get(&o, "train_lr_schedule"), Some(&json!("linear")));
    assert_eq!(get(&o, "train_warmup_steps"), None);
}

#[test]
fn constant_and_irregular_schedules() {
    let flat = state(100, 10, |_| 1e-4);
    let o = derive(&Prov {
        trainer_state: Some(&flat),
        ..Default::default()
    });
    assert_eq!(get(&o, "train_lr_schedule"), Some(&json!("constant")));
    let odd = state(100, 10, |s| if s < 50.0 { 1e-4 } else { 1e-5 });
    let o = derive(&Prov {
        trainer_state: Some(&odd),
        ..Default::default()
    });
    assert_eq!(get(&o, "train_lr_schedule"), Some(&json!("other")));
}

#[test]
fn tree_lists_training_artifacts_and_checkpoints() {
    let tree = json!([
        {"path": "trainer_state.json", "type": "file"},
        {"path": "checkpoint-500", "type": "directory"},
        {"path": "checkpoint-1500/optimizer.pt", "type": "file"},
        {"path": "runs/events.out.tfevents.1.host", "type": "file"},
        {"path": "model.safetensors", "type": "file"}
    ]);
    let o = derive(&Prov {
        tree: Some(&tree),
        ..Default::default()
    });
    assert_eq!(
        get(&o, "train_artifacts"),
        Some(&json!("trainer_state.json,optimizer.pt,tensorboard,checkpoints"))
    );
    assert_eq!(get(&o, "train_optimizer_state_shipped"), Some(&json!(true)));
    assert_eq!(get(&o, "train_checkpoints_count"), Some(&json!(2)));
    assert_eq!(get(&o, "train_checkpoint_max_step"), Some(&json!(1500)));
    let bare = json!([{"path": "model.safetensors", "type": "file"}]);
    let o = derive(&Prov {
        tree: Some(&bare),
        ..Default::default()
    });
    assert_eq!(get(&o, "train_artifacts"), None);
    assert_eq!(get(&o, "train_optimizer_state_shipped"), Some(&json!(false)));
}

#[test]
fn results_and_adapter_files_are_read() {
    let res = json!({"train_runtime": 120.5, "train_samples_per_second": 8.0, "train_loss": 1.25, "eval_loss": 1.5});
    let ad = json!({"peft_type": "LORA", "r": 16, "lora_alpha": 32, "target_modules": ["q_proj", "v_proj"], "base_model_name_or_path": "org/base"});
    let o = derive(&Prov {
        all_results: Some(&res),
        adapter_config: Some(&ad),
        ..Default::default()
    });
    assert_eq!(get(&o, "train_runtime_s"), Some(&json!(120.5)));
    assert_eq!(get(&o, "eval_loss_reported"), Some(&json!(1.5)));
    assert_eq!(get(&o, "adapter_type"), Some(&json!("LORA")));
    assert_eq!(get(&o, "adapter_rank"), Some(&json!(16)));
    assert_eq!(get(&o, "adapter_alpha"), Some(&json!(32.0)));
    assert_eq!(get(&o, "adapter_target_modules"), Some(&json!("q_proj,v_proj")));
    assert_eq!(get(&o, "adapter_base_model"), Some(&json!("org/base")));
}

#[test]
fn name_or_path_kinds() {
    let repo = "me/model";
    for (name, kind) in [
        ("meta-llama/Llama-3-8B", "hub_repo"),
        ("me/model", "self"),
        ("/home/u/ckpt", "local_path"),
        ("./out", "local_path"),
        ("~/x", "local_path"),
        ("C:\\runs\\a", "local_path"),
        ("a/b/c", "local_path"),
        ("gpt2", "other"),
    ] {
        assert_eq!(name_kind(name, repo), kind, "{name}");
    }
}

#[test]
fn config_leaks_and_custom_code() {
    let cfg = json!({"_name_or_path": "meta-llama/Llama-3-8B", "transformers_version": "4.40.0", "torch_dtype": "bfloat16",
                     "auto_map": {"AutoConfig": "configuration_x.XConfig", "AutoModel": "modeling_x.XModel"}});
    let o = derive(&Prov {
        repo: "me/model",
        config: Some(&cfg),
        ..Default::default()
    });
    assert_eq!(get(&o, "cfg_name_or_path_kind"), Some(&json!("hub_repo")));
    assert_eq!(get(&o, "cfg_leaked_base_repo"), Some(&json!("meta-llama/Llama-3-8B")));
    assert_eq!(get(&o, "cfg_transformers_version"), Some(&json!("4.40.0")));
    assert_eq!(get(&o, "cfg_torch_dtype"), Some(&json!("bfloat16")));
    assert_eq!(get(&o, "cfg_auto_map"), Some(&json!(true)));
    assert_eq!(get(&o, "cfg_architectures_custom"), Some(&json!(true)));
    assert_eq!(
        get(&o, "cfg_auto_map_classes"),
        Some(&json!("configuration_x.XConfig,modeling_x.XModel"))
    );
    let plain = json!({"_name_or_path": "/tmp/x"});
    let o = derive(&Prov {
        repo: "me/model",
        config: Some(&plain),
        ..Default::default()
    });
    assert_eq!(get(&o, "cfg_name_or_path_kind"), Some(&json!("local_path")));
    assert_eq!(get(&o, "cfg_leaked_base_repo"), None);
    assert_eq!(get(&o, "cfg_auto_map"), Some(&json!(false)));
}

fn claims_of(repo: &str, tpl: &str) -> Vec<Out> {
    derive(&Prov {
        repo,
        chat_template_text: Some(tpl),
        ..Default::default()
    })
}

#[test]
fn identity_claims_find_vendors_and_flag_a_foreign_one() {
    let o = claims_of(
        "meta-llama/Llama-3-8B",
        "You are Qwen, created by Alibaba Cloud. {{ x }}",
    );
    assert_eq!(get(&o, "identity_claims"), Some(&json!("qwen")));
    assert_eq!(get(&o, "identity_mismatch"), Some(&json!(true)));
    let o = claims_of("Qwen/Qwen2.5-7B-Instruct", "You are Qwen, created by Alibaba Cloud.");
    assert_eq!(get(&o, "identity_mismatch"), Some(&json!(false)));
    let o = claims_of("someone/unknown-model", "You are Qwen.");
    assert_eq!(get(&o, "identity_mismatch"), None);
    let o = claims_of("a/b", "You are Phi, a model trained by Microsoft. I am a Gemma.");
    assert_eq!(get(&o, "identity_claims"), Some(&json!("gemma,phi")));
    let o = claims_of(
        "a/b",
        "created by Meta AI. You are Hermes from Nous Research. Developed by Cohere.",
    );
    assert_eq!(get(&o, "identity_claims"), Some(&json!("cohere,hermes,llama")));
}

#[test]
fn identity_claims_ignore_ordinary_words() {
    let o = claims_of(
        "a/b",
        "{{ philosophy }} metadata command yield yin {% set meta = 1 %} the command line, a phi value, Ollama and a gpt-style note",
    );
    assert_eq!(get(&o, "identity_claims"), None);
}

#[test]
fn reserved_tokens_hint_the_parent_family() {
    let tok = json!({"added_tokens_decoder": {
        "1": {"content": "<|reserved_special_token_0|>", "special": true},
        "2": {"content": "<|reserved_special_token_1|>", "special": true},
        "3": {"content": "<|begin_of_text|>", "special": true}}});
    let o = derive(&Prov {
        repo: "x/Qwen-ft",
        tok_cfg: Some(&tok),
        ..Default::default()
    });
    assert_eq!(get(&o, "reserved_tokens_count"), Some(&json!(2)));
    assert_eq!(get(&o, "identity_token_family"), Some(&json!("llama")));
    assert_eq!(get(&o, "identity_mismatch"), Some(&json!(true)));
    let qwen = json!({"added_tokens_decoder": {
        "1": {"content": "<|im_start|>"}, "2": {"content": "<|endoftext|>"}, "3": {"content": "<|fim_prefix|>"}}});
    let o = derive(&Prov {
        repo: "Qwen/Qwen2.5-0.5B",
        tok_cfg: Some(&qwen),
        ..Default::default()
    });
    assert_eq!(get(&o, "identity_token_family"), Some(&json!("qwen")));
    assert_eq!(get(&o, "identity_mismatch"), Some(&json!(false)));
    let gem = json!({"added_tokens_decoder": {"1": {"content": "<unused12>"}, "2": {"content": "[control_3]"}}});
    let o = derive(&Prov {
        tok_cfg: Some(&gem),
        ..Default::default()
    });
    assert_eq!(get(&o, "reserved_tokens_count"), Some(&json!(2)));
}

#[test]
fn template_sanity_flags_python_internals_and_urls() {
    let bad = claims_of("a/b", "{{ ''.__class__.__mro__ }}{{ os.system('x') }}");
    assert_eq!(get(&bad, "template_suspicious"), Some(&json!(true)));
    assert_eq!(
        get(&bad, "template_suspicious_reasons"),
        Some(&json!("__class__,__mro__,os."))
    );
    let attr = claims_of("a/b", "{{ x | attr('y') }} see https://example.com");
    assert_eq!(get(&attr, "template_suspicious_reasons"), Some(&json!("attr,url")));
    let tpl = "{% for m in messages %}{{ m.content }} pos. cos.{% endfor %}";
    let ok = claims_of("a/b", tpl);
    assert_eq!(get(&ok, "template_suspicious"), Some(&json!(false)));
    assert_eq!(get(&ok, "template_suspicious_reasons"), None);
    assert_eq!(get(&ok, "template_bytes"), Some(&json!(tpl.len())));
}

#[test]
fn gguf_quantizer_metadata_is_copied() {
    let g = json!({"quantized_by": "bartowski", "base_model_repo": "https://huggingface.co/org/base", "base_model_name": "Base",
                   "imatrix_dataset": "calibration.txt", "imatrix_chunks": 125, "source_url": "https://x"});
    let o = derive(&Prov {
        gguf_summary: Some(&g),
        ..Default::default()
    });
    assert_eq!(get(&o, "gguf_quantized_by"), Some(&json!("bartowski")));
    assert_eq!(
        get(&o, "gguf_base_model"),
        Some(&json!("https://huggingface.co/org/base"))
    );
    assert_eq!(get(&o, "gguf_imatrix_chunks"), Some(&json!(125)));
    assert_eq!(get(&o, "gguf_imatrix_dataset"), Some(&json!("calibration.txt")));
    assert_eq!(get(&o, "gguf_source_url"), Some(&json!("https://x")));
}

fn lic(text: &str, declared: Option<&str>) -> Vec<Out> {
    derive(&Prov {
        license_text: Some(text),
        declared_license: declared,
        ..Default::default()
    })
}

#[test]
fn license_files_are_classified_by_their_phrases() {
    let apache = "                                 Apache License\n                           Version 2.0, January 2004\n   http://www.apache.org/licenses/";
    let o = lic(apache, Some("apache-2.0"));
    assert_eq!(get(&o, "license_file_kind"), Some(&json!("apache-2.0")));
    assert_eq!(get(&o, "license_file_matches_declared"), Some(&json!(true)));
    let mit = "MIT License\n\nCopyright (c) 2024 X\n\nPermission is hereby granted, free of charge, to any person obtaining a copy of this software";
    let o = lic(mit, Some("apache-2.0"));
    assert_eq!(get(&o, "license_file_kind"), Some(&json!("mit")));
    assert_eq!(get(&o, "license_file_matches_declared"), Some(&json!(false)));
    let nc = "Attribution-NonCommercial 4.0 International\n\nCreative Commons Corporation (\"Creative Commons\") is not a law firm";
    let o = lic(nc, Some("cc-by-nc-4.0"));
    assert_eq!(get(&o, "license_file_kind"), Some(&json!("cc-by-nc-4.0")));
    assert_eq!(get(&o, "license_file_matches_declared"), Some(&json!(true)));
    assert_eq!(get(&o, "license_file_restrictions"), Some(&json!("non-commercial")));
    let llama = "LLAMA 3.1 COMMUNITY LICENSE AGREEMENT\nLlama 3.1 Version Release Date: July 23, 2024\n\
                 i. If you distribute or make available the Llama Materials, you shall display \u{201c}Built with Llama\u{201d} on a related website.\n\
                 Meta Llama 3.1 Acceptable Use Policy";
    let o = lic(llama, Some("llama3.1"));
    assert_eq!(get(&o, "license_file_kind"), Some(&json!("llama3.1")));
    assert_eq!(get(&o, "license_file_matches_declared"), Some(&json!(true)));
    assert_eq!(
        get(&o, "license_file_restrictions"),
        Some(&json!("acceptable-use-policy,attribution-required,naming-requirement"))
    );
}

#[test]
fn license_declared_other_or_unrecognised_gives_no_match_value() {
    let o = lic(
        "Permission is hereby granted, free of charge, to any person obtaining a copy",
        Some("other"),
    );
    assert_eq!(get(&o, "license_file_kind"), Some(&json!("mit")));
    assert_eq!(get(&o, "license_file_matches_declared"), None);
    let o = lic("All rights reserved. Free for research purposes only.", Some("mit"));
    assert_eq!(get(&o, "license_file_kind"), Some(&json!("custom_noncommercial")));
    assert_eq!(get(&o, "license_file_restrictions"), Some(&json!("research-only")));
    let o = lic("Some bespoke terms.", Some("mit"));
    assert_eq!(get(&o, "license_file_kind"), Some(&json!("other")));
    assert_eq!(get(&o, "license_file_matches_declared"), None);
    let tagged = json!({"cardData": {"license": "mit"}});
    let o = derive(&Prov {
        license_text: Some("Permission is hereby granted, free of charge, to any person obtaining a copy"),
        info: Some(&tagged),
        ..Default::default()
    });
    assert_eq!(get(&o, "license_file_matches_declared"), Some(&json!(true)));
}

#[test]
fn license_hash_ignores_whitespace_and_case() {
    let a = lic("Some  Terms\n here", None);
    let b = lic("some terms here", None);
    assert_eq!(get(&a, "license_file_sha256"), get(&b, "license_file_sha256"));
}
