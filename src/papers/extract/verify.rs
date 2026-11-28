//! Mechanical quote checks for extracted items. A quote is verbatim text of the chunk its anchor names; for a table the
//! quote must sit inside the caption or inside ONE row (rows are the lines of the rendering).

use serde_json::{Value, json};

use crate::papers::latex::{self, Chunk};

#[derive(Default, Debug, PartialEq, Clone, Copy)]
pub struct Stats {
    pub items: usize,
    pub verified: usize,
    pub fixed: usize,
}

impl Stats {
    pub fn add(&mut self, o: Stats) {
        self.items += o.items;
        self.verified += o.verified;
        self.fixed += o.fixed;
    }
}

/// Is `quote` in the chunk? Tables: in the caption or in one row. Other chunks: anywhere in the text.
pub fn chunk_has_quote(c: &Chunk, quote: &str) -> bool {
    match &c.table {
        Some(t) => {
            c.caption.as_deref().is_some_and(|cap| latex::verify_quote(cap, quote))
                || t.row_texts().iter().any(|r| latex::verify_quote(r, quote))
        }
        None => latex::verify_quote(&c.text, quote),
    }
}

/// Checks every item of the arrays named in `keys`: quote in the chunk of its anchor, else in any sent chunk (the
/// anchor is then corrected and the original kept as `anchor_fixed`). Sets `verified` on each item.
pub fn verify(reply: &mut Value, keys: &[&str], chunks: &[&Chunk]) -> Stats {
    let mut st = Stats::default();
    for key in keys {
        let Some(items) = reply.get_mut(*key).and_then(Value::as_array_mut) else {
            continue;
        };
        for it in items {
            let Some(obj) = it.as_object_mut() else { continue };
            st.items += 1;
            // The prompt shows anchors as "[s1p1]"; models sometimes echo the brackets.
            let anchor = obj
                .get("anchor")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .trim_matches(['[', ']'])
                .to_string();
            obj.insert("anchor".into(), json!(anchor));
            let quote = obj.get("quote").and_then(Value::as_str).unwrap_or("").to_string();
            let at_anchor = chunks
                .iter()
                .find(|c| c.anchor == anchor)
                .is_some_and(|c| chunk_has_quote(c, &quote));
            let ok = if at_anchor {
                true
            } else if let Some(c) = chunks.iter().find(|c| chunk_has_quote(c, &quote)) {
                obj.insert("anchor_fixed".into(), json!(anchor));
                obj.insert("anchor".into(), json!(c.anchor));
                st.fixed += 1;
                true
            } else {
                false
            };
            obj.insert("verified".into(), json!(ok));
            st.verified += usize::from(ok);
        }
    }
    st
}
