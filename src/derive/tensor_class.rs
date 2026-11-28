//! Re-derives `tensors.component` / `layer_index` / `expert_index` from tensor names with the current rules.
//!
//! New command; the rules start from `classify()` in py/import_tensors.py and fix what the data showed: fused expert
//! tensors (`mlp.experts.down_proj`, no expert index) were counted as dense MLP (hy4: active = total), and towers named
//! `vit.`, `visual.` or `aligner.` were counted as text parameters. Runs after the tensor importers and before
//! `py/physics.py`, which reads the components.

use std::path::Path;

use anyhow::Result;

use crate::db;

#[derive(Debug, PartialEq, Eq)]
pub struct Class {
    pub component: &'static str,
    pub layer: Option<i64>,
    pub expert: Option<i64>,
}

/// First run of digits after `needle.` in `name` (`layers.12.` -> 12).
fn index_after(name: &str, needle: &str) -> Option<i64> {
    let mut from = 0;
    while let Some(p) = name[from..].find(needle) {
        let start = from + p;
        let before_ok = start == 0 || name.as_bytes()[start - 1] == b'.';
        let rest = name[start + needle.len()..].strip_prefix('.').unwrap_or("");
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if before_ok && !digits.is_empty() && rest[digits.len()..].starts_with('.') {
            return digits.parse().ok();
        }
        from = start + needle.len();
    }
    None
}

fn has_seg(name: &str, seg: &str) -> bool {
    name.split('.').any(|s| s == seg)
}

/// Non-text towers and their glue (images only, audio only): all counted as `vision`, the component `physics.py` and
/// `zoo report fit` already leave out of the per-token weights.
fn is_tower(n: &str) -> bool {
    ["vit.", "visual.", "vision.", "aligner.", "image_", "audio.", "audio_", "speech_", "mm_projector", "projector."]
        .iter()
        .any(|p| n.starts_with(p))
        || n.contains("vision_tower")
        || n.contains("visual_tower")
        || n.contains("multi_modal_projector")
        || n.contains("audio_tower")
        || n.contains("audio_encoder")
        || n.contains(".visual.")
        || n.contains(".vision_model.")
        || n.contains(".vision_tower.")
        || n.contains(".audio_tower.")
        || n.contains(".merger.")
        || has_seg(n, "vision")
        || has_seg(n, "visual")
}

pub fn classify(name: &str) -> Class {
    let layer = index_after(name, "layers");
    let expert = index_after(name, "experts");
    let n = name;
    let component = if ["mtp.", "model.mtp", "mtp_"].iter().any(|p| n.starts_with(p)) || n.contains(".mtp.") {
        "mtp"
    } else if is_tower(n) {
        "vision"
    } else if n.contains("engram.embed") {
        "lookup_table"
    } else if n.contains("engram") {
        "lookup_proj"
    } else if n.contains("shared_expert") {
        "shared_expert"
    } else if expert.is_some() || has_seg(n, "experts") {
        "routed_expert"
    } else if (n.contains(".gate.") || n.contains(".router.")) && (n.ends_with(".weight") || n.ends_with(".bias"))
        || n.contains("gate.bias_vl")
        || n.contains("e_score_correction")
    {
        "router"
    } else if n.contains("linear_attn") {
        "linear_attn"
    } else if n.contains("self_attn") || n.contains(".attn.") {
        "attention"
    } else if n.contains("mlp.") || n.contains("ffn.") {
        "dense_mlp"
    } else if n.contains("embed_tokens") || n.starts_with("embed.") {
        "embed_in"
    } else if n.contains("lm_head") || n.starts_with("head.") {
        "lm_head"
    } else if n.contains("norm") {
        "norm"
    } else {
        "other"
    };
    Class {
        component,
        layer,
        expert,
    }
}

/// `zoo derive tensor-classes`: rewrites the three derived columns where they differ.
pub fn run(db_path: &Path) -> Result<()> {
    let mut conn = db::open(db_path)?;
    let tx = conn.transaction()?;
    let mut changed = 0usize;
    let mut total = 0usize;
    let mut moved: std::collections::BTreeMap<(String, &'static str), usize> = Default::default();
    {
        let mut read = tx.prepare(
            "select rowid, name, component, layer_index, expert_index from tensors",
        )?;
        let mut upd = tx.prepare("update tensors set component=?2, layer_index=?3, expert_index=?4 where rowid=?1")?;
        let mut pending = Vec::new();
        let mut rows = read.query([])?;
        while let Some(r) = rows.next()? {
            total += 1;
            let (id, name): (i64, String) = (r.get(0)?, r.get(1)?);
            let (comp, layer, expert): (Option<String>, Option<i64>, Option<i64>) = (r.get(2)?, r.get(3)?, r.get(4)?);
            let c = classify(&name);
            if comp.as_deref() != Some(c.component) || layer != c.layer || expert != c.expert {
                *moved.entry((comp.unwrap_or_default(), c.component)).or_default() += 1;
                pending.push((id, c));
            }
        }
        drop(rows);
        for (id, c) in pending {
            upd.execute(rusqlite::params![id, c.component, c.layer, c.expert])?;
            changed += 1;
        }
    }
    tx.commit()?;
    for ((from, to), n) in moved {
        eprintln!("  {from:>14} -> {to:<14} {n}");
    }
    eprintln!("tensor-classes: {changed} of {total} tensors re-classified");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fused_expert_tensors_are_routed_experts() {
        let c = classify("model.layers.5.mlp.experts.down_proj");
        assert_eq!((c.component, c.layer, c.expert), ("routed_expert", Some(5), None));
    }

    #[test]
    fn per_expert_tensors_keep_their_index() {
        let c = classify("model.language_model.layers.0.mlp.experts.17.down_proj.weight");
        assert_eq!((c.component, c.layer, c.expert), ("routed_expert", Some(0), Some(17)));
    }

    #[test]
    fn vit_and_visual_towers_are_not_text_layers() {
        assert_eq!(classify("vit.layers.5.mlp.dense_h_to_4h.weight").component, "vision");
        assert_eq!(classify("model.visual.blocks.0.attn.proj.bias").component, "vision");
        assert_eq!(classify("aligner.proj.weight").component, "vision");
    }

    #[test]
    fn shared_experts_router_and_attention_are_told_apart() {
        assert_eq!(classify("model.layers.5.mlp.shared_experts.down_proj.weight").component, "shared_expert");
        assert_eq!(classify("model.layers.5.mlp.gate.weight").component, "router");
        assert_eq!(classify("model.layers.5.mlp.gate.e_score_correction_bias").component, "router");
        assert_eq!(classify("model.layers.5.self_attn.q_b_proj.weight").component, "attention");
        assert_eq!(classify("model.layers.0.linear_attn.A_log").component, "linear_attn");
        assert_eq!(classify("model.embed_tokens.weight").component, "embed_in");
        assert_eq!(classify("lm_head.weight").component, "lm_head");
    }

    #[test]
    fn layer_index_needs_a_whole_segment() {
        assert_eq!(index_after("blocks.xlayers.3.a", "layers"), None);
        assert_eq!(index_after("a.layers.12.b", "layers"), Some(12));
    }
}
