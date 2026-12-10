use crate::db::{Connection, params};
use anyhow::Result;

fn raw(c: &Connection, id: &str, payload: &str) -> Result<()> {
    c.execute(
        "INSERT INTO raw_imports(source_id,external_id,payload,payload_sha256) VALUES ((SELECT id FROM sources WHERE name='hf_config'),?1,?2,?1||?2)",
        params![id, payload],
    )?;
    Ok(())
}

/// One open model whose stored values are wrong in the ways the real data was: HF total unreliable, paradigm from a seed,
/// curated context length different from the config.
fn tiny(path: &crate::Scratch) -> Result<()> {
    let c = path.conn()?;
    c.execute_batch(
        "INSERT INTO models(id,slug,name,access_type,paradigm,params_total,context_length,model_type)
           VALUES (1,'tiny','Tiny','open_weights','encoder_decoder',5,4096,'llama');
         INSERT INTO external_ids(model_id,source_id,external_id) VALUES (1,(SELECT id FROM sources WHERE name='hf_config'),'o/tiny');
         INSERT INTO artifacts(id,model_id,format) VALUES (1,1,'safetensors');
         INSERT INTO tensors(artifact_id,name,dtype,shape,n_params,layer_index,component,bytes,shard,params_logical) VALUES
           (1,'model.embed_tokens.weight','BF16','[100,8]',800,NULL,'embed_in',1600,'a',800),
           (1,'model.layers.0.mlp.experts.down_proj','BF16','[4,10,10]',400,0,'dense_mlp',800,'a',400);",
    )?;
    raw(
        &c,
        "o/tiny#config.json",
        r#"{"model_type":"llama","architectures":["LlamaForCausalLM"],"hidden_size":8,"num_hidden_layers":2,"num_attention_heads":4,"num_key_value_heads":2,"max_position_embeddings":2048,"rms_norm_eps":1e-5,"rope_scaling":{"type":"yarn","factor":4.0}}"#,
    )?;
    raw(
        &c,
        "o/tiny#model_info",
        r#"{"safetensors":{"parameters":{"BF16":1000},"total":5}}"#,
    )?;
    raw(
        &c,
        "o/tiny#tree",
        r#"[{"path":"tokenizer.model","size":10,"type":"file"},{"path":"chat_template.jinja","size":10,"type":"file"},{"path":"tokenizer_config.json","size":99,"type":"file"}]"#,
    )?;
    Ok(())
}

fn param(c: &Connection, key: &str) -> Result<Option<String>> {
    Ok(c.query_row(
        "SELECT coalesce(value_int::text,value_real::text,value_text,value_json::text) FROM model_params WHERE model_id=1 AND key=?1",
        [key],
        |r| r.get::<_, Option<crate::db::Value>>(0),
    )
    .ok()
    .flatten()
    .map(|v| match v {
        crate::db::Value::Integer(i) => i.to_string(),
        crate::db::Value::Real(f) => f.to_string(),
        crate::db::Value::Text(t) => t,
        _ => String::new(),
    }))
}

#[test]
fn files_beat_wrong_totals_and_seeds_and_curated_context_is_kept() -> Result<()> {
    let db = crate::Scratch::new()?;
    tiny(&db)?;
    crate::zoo(&db, &["derive", "tensor-classes"])?;
    crate::zoo(&db, &["derive", "specs"])?;
    let c = db.conn()?;
    let (total, paradigm, ctx): (i64, String, i64) = c.query_row(
        "SELECT params_total, paradigm, context_length FROM models WHERE id=1",
        (),
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    assert_eq!(
        total, 1200,
        "tensor sum beats the HF total (5) and the dtype sum (1000)"
    );
    assert_eq!(paradigm, "decoder_only", "class names beat the seeded encoder_decoder");
    assert_eq!(
        ctx, 4096,
        "curated context stays; config max_position_embeddings is its own field"
    );
    assert_eq!(param(&c, "max_position_embeddings")?.as_deref(), Some("2048"));
    assert_eq!(param(&c, "attention_type")?.as_deref(), Some("GQA"));
    assert_eq!(param(&c, "rope_type")?.as_deref(), Some("yarn"));
    assert_eq!(
        param(&c, "num_experts")?.as_deref(),
        Some("4"),
        "fused expert tensor reclassified, count from its leading dim"
    );
    assert_eq!(param(&c, "tokenizer_type")?.as_deref(), Some("SentencePiece"));
    assert_eq!(param(&c, "has_chat_template")?.as_deref(), Some("1"));
    // provenance: every candidate is kept, exactly one is selected
    let rows: Vec<(String, i64)> = c
        .prepare("SELECT method, is_selected FROM field_provenance WHERE entity='models' AND entity_id=1 AND field='params_total' ORDER BY method")?
        .query_map((), |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<crate::db::Result<_>>()?;
    assert_eq!(rows.iter().map(|r| r.1).sum::<i64>(), 1);
    assert!(rows.iter().any(|r| r.0 == "file_header" && r.1 == 1));
    assert!(rows.iter().any(|r| r.0 == "api"), "HF dtype sum kept as an alternative");
    assert!(rows.iter().any(|r| r.0 == "legacy"), "the old value keeps a row");
    Ok(())
}

#[test]
fn second_run_changes_nothing_and_sheet_and_coverage_render() -> Result<()> {
    let db = crate::Scratch::new()?;
    tiny(&db)?;
    crate::zoo(&db, &["derive", "specs"])?;
    let count =
        |c: &Connection| -> Result<i64> { Ok(c.query_row("SELECT count(*) FROM field_provenance", (), |r| r.get(0))?) };
    let n1 = count(&db.conn()?)?;
    crate::zoo(&db, &["derive", "specs"])?;
    let c2 = db.conn()?;
    let fresh: Vec<String> = c2
        .prepare("SELECT entity||'.'||field||' '||method FROM field_provenance ORDER BY id DESC LIMIT ?1")?
        .query_map([count(&c2)? - n1], |r| r.get(0))?
        .collect::<crate::db::Result<_>>()?;
    assert_eq!(
        n1,
        count(&c2)?,
        "provenance rows are upserted, not duplicated; new: {fresh:?}"
    );
    let sheet: serde_json::Value = serde_json::from_str(&crate::zoo(&db, &["report", "specs", "--model", "tiny"])?)?;
    let groups = sheet["groups"].as_array().map_or(0, Vec::len);
    assert_eq!(groups, 12);
    let cov = crate::zoo(&db, &["report", "specs", "--coverage"])?;
    assert!(cov.contains("Spec coverage: ") && cov.contains("== Conflicts"));
    // a missing value says why
    let all: Vec<&serde_json::Value> = sheet["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|g| g["fields"].as_array().into_iter().flatten())
        .collect();
    let tok = all
        .iter()
        .find(|f| f["key"] == "bos_token")
        .map(|f| f["status"].clone());
    assert_eq!(
        tok,
        Some(serde_json::json!("pending")),
        "tokenizer_config.json was never fetched"
    );
    Ok(())
}

/// A small gated GQA model: activation, head dim, KV cache, memory flags and their provenance rows.
#[test]
fn architecture_and_memory_budget_fields_are_derived_with_provenance() -> Result<()> {
    let db = crate::Scratch::new()?;
    let c = db.conn()?;
    c.execute_batch(
        "INSERT INTO models(id,slug,name,access_type) VALUES (1,'gqa','Gqa','open_weights');
         INSERT INTO external_ids(model_id,source_id,external_id) VALUES (1,(SELECT id FROM sources WHERE name='hf_config'),'o/gqa');
         INSERT INTO artifacts(id,model_id,format) VALUES (1,1,'safetensors');
         INSERT INTO tensors(artifact_id,name,dtype,shape,n_params,layer_index,component,bytes,shard,params_logical) VALUES
           (1,'model.embed_tokens.weight','BF16','[100,8]',800,NULL,'embed_in',1600,'a',800),
           (1,'lm_head.weight','BF16','[100,8]',800,NULL,'lm_head',1600,'a',800),
           (1,'model.layers.0.self_attn.q_proj.weight','BF16','[8,8]',64,0,'attention',128,'a',64),
           (1,'model.layers.0.mlp.gate_proj.weight','BF16','[16,8]',128,0,'dense_mlp',256,'a',128),
           (1,'model.layers.1.self_attn.q_proj.weight','BF16','[8,8]',64,1,'attention',128,'a',64),
           (1,'model.layers.1.mlp.gate_proj.weight','BF16','[16,8]',128,1,'dense_mlp',256,'a',128);",
    )?;
    raw(
        &c,
        "o/gqa#config.json",
        r#"{"model_type":"llama","architectures":["LlamaForCausalLM"],"hidden_size":8,"num_hidden_layers":2,"num_attention_heads":4,"num_key_value_heads":2,"max_position_embeddings":100,"hidden_act":"silu","rope_theta":10000.0,"attention_bias":false}"#,
    )?;
    drop(c);
    crate::zoo(&db, &["derive", "tensor-classes"])?;
    crate::zoo(&db, &["derive", "specs"])?;
    let c = db.conn()?;
    assert_eq!(param(&c, "head_dim")?.as_deref(), Some("2"));
    assert_eq!(param(&c, "activation_variant")?.as_deref(), Some("SwiGLU"));
    // 2 layers * 2 (k and v) * 2 kv heads * head_dim 2 = 16 elements, bf16 = 32 bytes
    assert_eq!(param(&c, "kv_cache_bytes_per_token")?.as_deref(), Some("32"));
    assert_eq!(param(&c, "kv_cache_bytes_full_context_bf16")?.as_deref(), Some("3200"));
    assert_eq!(param(&c, "rotary_dim")?.as_deref(), Some("2"));
    assert_eq!(param(&c, "fits_24gb")?.as_deref(), Some("1"));
    assert_eq!(param(&c, "linear_bias")?.as_deref(), Some("0"));
    assert!(param(&c, "min_vram_bf16_bytes")?.is_some());
    assert!(param(&c, "params_per_layer")?.is_some());
    let n: i64 = c.query_row(
        "SELECT count(*) FROM field_provenance WHERE entity='model_params' AND entity_id=1 AND field='kv_cache_bytes_per_token' AND method='calc'",
        (),
        |r| r.get(0),
    )?;
    assert_eq!(n, 1, "the KV cache size is a calc row");
    Ok(())
}

#[test]
fn tokenizer_template_quant_and_hash_specs_come_from_stored_files() -> Result<()> {
    let db = crate::Scratch::new()?;
    tiny(&db)?;
    let c = db.conn()?;
    raw(
        &c,
        "o/tiny#config.json",
        r#"{"model_type":"llama","architectures":["LlamaForCausalLM"],"hidden_size":8,"num_hidden_layers":2,"num_attention_heads":4,"quantization_config":{"quant_method":"awq","w_bit":4,"q_group_size":128}}"#,
    )?;
    raw(
        &c,
        "o/tiny#tree",
        r#"[{"path":"model.safetensors","size":10,"type":"file","oid":"g1","lfs":{"oid":"aa11","size":10}},{"path":"tokenizer.json","size":9,"type":"file","oid":"g2"}]"#,
    )?;
    raw(
        &c,
        "o/tiny#chat_template.jinja",
        &serde_json::to_string("{% if tools %}{{ tools }}{% endif %}<tool_call>{{ m.tool_calls }}<think> system")?,
    )?;
    raw(
        &c,
        "o/tiny#tokenizer.json.summary",
        r#"{"model_type":"BPE","byte_level":true,"byte_fallback":false,"summary_version":2,
            "pretok":{"regex":["(?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\\r\\n\\p{L}\\p{N}]?\\p{L}+|\\p{N}{1,3}"],"byte_level":true,"byte_level_use_regex":false},
            "vocab_stats":{"n":10,"scripts":{"latin":0.9,"digit":0.1},"code_like":1,"digit_tokens":1,"max_digit_len":3,"whitespace_tokens":0,"indent_tokens":0},
            "tokens_per_word":{"en":1.5,"de":2.5}}"#,
    )?;
    drop(c);
    crate::zoo(&db, &["derive", "specs"])?;
    let c = db.conn()?;
    assert_eq!(param(&c, "pretokenizer_style")?.as_deref(), Some("llama3"));
    assert_eq!(param(&c, "digit_splitting")?.as_deref(), Some("groups of up to 3"));
    assert_eq!(param(&c, "tokens_per_word_en")?.as_deref(), Some("1.5"));
    assert_eq!(param(&c, "vocab_code_share")?.as_deref(), Some("0.1"));
    assert_eq!(
        param(&c, "chat_tool_format")?.as_deref(),
        Some("<tool_call> JSON tags (Hermes/Qwen)")
    );
    assert_eq!(param(&c, "chat_reasoning_markers")?.as_deref(), Some("<think>"));
    assert_eq!(param(&c, "chat_system_prompt")?.as_deref(), Some("native"));
    assert_eq!(param(&c, "quant_bits")?.as_deref(), Some("4"));
    assert_eq!(param(&c, "quant_group_size")?.as_deref(), Some("128"));
    assert_eq!(param(&c, "quant_scheme")?.as_deref(), Some("awq 4-bit group 128"));
    assert_eq!(param(&c, "weights_fingerprint")?.map(|f| f.len()), Some(64));
    assert!(
        param(&c, "tokenizer_closest_repo")?.is_none(),
        "no other stored vocabulary signature"
    );
    Ok(())
}

/// A stored `#gguf.summary` (what `zoo fetch-files` writes from a Range-read header) fills the per-tensor GGUF fields.
#[test]
fn gguf_header_summary_fills_tensor_types_tokenizer_and_template() -> Result<()> {
    let db = crate::Scratch::new()?;
    tiny(&db)?;
    let c = db.conn()?;
    raw(
        &c,
        "o/tiny#gguf.summary",
        r#"{"version":3,"tensor_count":2,"architecture":"llama","file_type":15,"quantization_version":2,
            "tokenizer_model":"llama","vocab_size":2,"has_chat_template":true,"tensor_types":{"Q4_K":1,"Q6_K":1},
            "tensors_listed":2,"complete":true,"files":[{"file":"t-Q4_K_M.gguf","quant":"Q4_K_M","size":9,"summary":{}}]}"#,
    )?;
    drop(c);
    crate::zoo(&db, &["derive", "tensor-classes"])?;
    crate::zoo(&db, &["derive", "specs"])?;
    let c = db.conn()?;
    assert_eq!(param(&c, "gguf_architecture")?.as_deref(), Some("llama"));
    assert_eq!(param(&c, "gguf_tokenizer_model")?.as_deref(), Some("llama"));
    assert_eq!(param(&c, "gguf_embedded_template")?.as_deref(), Some("true"));
    assert_eq!(param(&c, "gguf_file_type")?.as_deref(), Some("15"));
    let types = param(&c, "gguf_tensor_types")?.unwrap_or_default();
    assert!(types.contains("Q4_K") && types.contains("Q6_K"), "{types}");
    Ok(())
}
