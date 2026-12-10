//! Minimal GGUF header parser (v2/v3, little endian): metadata key/values and tensor infos from the first bytes of a file.
//! No crate; works on whatever byte range was read. A range that ends inside the metadata gives `Err`; one that ends
//! inside the tensor infos still returns the metadata and the tensors read so far (`complete = false`).

use std::collections::BTreeMap;

use serde_json::{Value, json};

#[derive(Debug, Default)]
pub struct Header {
    pub version: u32,
    pub tensor_count: u64,
    pub kv: BTreeMap<String, Value>,
    /// (name, dims, ggml type id)
    pub tensors: Vec<(String, Vec<u64>, u32)>,
    pub complete: bool,
}

struct Rd<'a> {
    b: &'a [u8],
    p: usize,
}

impl Rd<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self
            .p
            .checked_add(n)
            .filter(|e| *e <= self.b.len())
            .ok_or("header range too short")?;
        let s = &self.b[self.p..end];
        self.p = end;
        Ok(s)
    }
    fn u32(&mut self) -> Result<u32, String> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn u64(&mut self) -> Result<u64, String> {
        let s = self.take(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(s);
        Ok(u64::from_le_bytes(a))
    }
    fn string(&mut self) -> Result<String, String> {
        let n = usize::try_from(self.u64()?).map_err(|e| e.to_string())?;
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
    fn value(&mut self, ty: u32, depth: u8) -> Result<Value, String> {
        Ok(match ty {
            0 => json!(self.take(1)?[0]),
            1 => json!(self.take(1)?[0] as i8),
            2 => {
                let s = self.take(2)?;
                json!(u16::from_le_bytes([s[0], s[1]]))
            }
            3 => {
                let s = self.take(2)?;
                json!(i16::from_le_bytes([s[0], s[1]]))
            }
            4 => json!(self.u32()?),
            5 => json!(self.u32()? as i32),
            6 => json!(f32::from_bits(self.u32()?)),
            7 => json!(self.take(1)?[0] != 0),
            8 => json!(self.string()?),
            9 => {
                if depth > 0 {
                    return Err("nested arrays".into());
                }
                let et = self.u32()?;
                let n = self.u64()?;
                let mut v = Vec::new();
                for _ in 0..n {
                    v.push(self.value(et, depth + 1)?);
                }
                Value::Array(v)
            }
            10 => json!(self.u64()?),
            11 => json!(self.u64()? as i64),
            12 => json!(f64::from_bits(self.u64()?)),
            t => return Err(format!("unknown value type {t}")),
        })
    }
}

pub fn parse(bytes: &[u8]) -> Result<Header, String> {
    let mut r = Rd { b: bytes, p: 0 };
    if r.take(4)? != b"GGUF" {
        return Err("not a GGUF file".into());
    }
    let mut h = Header {
        version: r.u32()?,
        ..Default::default()
    };
    if !(2..=3).contains(&h.version) {
        return Err(format!("unsupported GGUF version {}", h.version));
    }
    h.tensor_count = r.u64()?;
    let n_kv = r.u64()?;
    for _ in 0..n_kv {
        let k = r.string()?;
        let ty = r.u32()?;
        let v = r.value(ty, 0)?;
        h.kv.insert(k, v);
    }
    h.complete = true;
    for _ in 0..h.tensor_count {
        let one = (|| {
            let name = r.string()?;
            let nd = r.u32()?;
            let dims = (0..nd).map(|_| r.u64()).collect::<Result<Vec<_>, _>>()?;
            let ty = r.u32()?;
            r.u64()?; // data offset
            Ok::<_, String>((name, dims, ty))
        })();
        match one {
            Ok(t) => h.tensors.push(t),
            Err(_) => {
                h.complete = false;
                break;
            }
        }
    }
    Ok(h)
}

/// ggml tensor type id to name (the common ones; others `type<N>`).
pub fn type_name(t: u32) -> String {
    let name = match t {
        0 => "F32",
        1 => "F16",
        2 => "Q4_0",
        3 => "Q4_1",
        6 => "Q5_0",
        7 => "Q5_1",
        8 => "Q8_0",
        10 => "Q2_K",
        11 => "Q3_K",
        12 => "Q4_K",
        13 => "Q5_K",
        14 => "Q6_K",
        15 => "Q8_K",
        16..=23 => "IQ",
        24 => "I8",
        25 => "I16",
        26 => "I32",
        27 => "I64",
        28 => "F64",
        30 => "BF16",
        34 | 35 => "TQ",
        39 => "MXFP4",
        _ => return format!("type{t}"),
    };
    name.to_string()
}

/// The small summary stored as `<repo>#gguf.summary`: architecture, file type, tensor type histogram, embedded tokenizer.
pub fn summarize(h: &Header) -> Value {
    let mut hist: BTreeMap<String, u64> = BTreeMap::new();
    for (_, _, t) in &h.tensors {
        *hist.entry(type_name(*t)).or_default() += 1;
    }
    let s = |k: &str| h.kv.get(k).cloned().unwrap_or(Value::Null);
    json!({
        "version": h.version,
        "tensor_count": h.tensor_count,
        "architecture": s("general.architecture"),
        "file_type": s("general.file_type"),
        "quantization_version": s("general.quantization_version"),
        "tokenizer_model": s("tokenizer.ggml.model"),
        "vocab_size": h.kv.get("tokenizer.ggml.tokens").and_then(Value::as_array).map(Vec::len),
        "has_chat_template": h.kv.contains_key("tokenizer.chat_template"),
        "tensor_types": hist,
        "tensors_listed": h.tensors.len(),
        "complete": h.complete,
        "quantized_by": s("general.quantized_by"),
        "base_model_repo": s("general.base_model.0.repo_url"),
        "base_model_name": s("general.base_model.0.name"),
        "imatrix_dataset": s("quantize.imatrix.dataset"),
        "imatrix_chunks": s("quantize.imatrix.chunks_count"),
        "source_url": s("general.source.url"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(out: &mut Vec<u8>, t: &str) {
        out.extend((t.len() as u64).to_le_bytes());
        out.extend(t.as_bytes());
    }

    fn synthetic() -> Vec<u8> {
        let mut b = b"GGUF".to_vec();
        b.extend(3u32.to_le_bytes());
        b.extend(2u64.to_le_bytes()); // tensors
        b.extend(4u64.to_le_bytes()); // kv
        s(&mut b, "general.architecture");
        b.extend(8u32.to_le_bytes());
        s(&mut b, "llama");
        s(&mut b, "general.file_type");
        b.extend(4u32.to_le_bytes());
        b.extend(15u32.to_le_bytes());
        s(&mut b, "tokenizer.ggml.tokens");
        b.extend(9u32.to_le_bytes());
        b.extend(8u32.to_le_bytes());
        b.extend(2u64.to_le_bytes());
        s(&mut b, "<s>");
        s(&mut b, "a");
        s(&mut b, "tokenizer.chat_template");
        b.extend(8u32.to_le_bytes());
        s(&mut b, "{{ x }}");
        for (name, ty) in [("token_embd.weight", 12u32), ("blk.0.attn_q.weight", 14)] {
            s(&mut b, name);
            b.extend(2u32.to_le_bytes());
            b.extend(256u64.to_le_bytes());
            b.extend(32u64.to_le_bytes());
            b.extend(ty.to_le_bytes());
            b.extend(0u64.to_le_bytes());
        }
        b
    }

    #[test]
    fn parses_metadata_and_tensor_infos_from_a_synthetic_header() {
        let b = synthetic();
        let h = parse(&b).unwrap_or_default();
        assert_eq!(h.version, 3);
        assert!(h.complete);
        assert_eq!(h.kv["general.architecture"], json!("llama"));
        assert_eq!(h.tensors.len(), 2);
        assert_eq!(h.tensors[0].1, vec![256, 32]);
        let sm = summarize(&h);
        assert_eq!(sm["tensor_types"], json!({"Q4_K": 1, "Q6_K": 1}));
        assert_eq!(sm["vocab_size"], json!(2));
        assert_eq!(sm["has_chat_template"], json!(true));
        assert_eq!(sm["file_type"], json!(15));
    }

    #[test]
    fn truncated_ranges_degrade_and_garbage_errors() {
        let b = synthetic();
        // cut in the middle of the second tensor info: metadata and the first tensor survive
        let h = parse(&b[..b.len() - 10]).unwrap_or_default();
        assert!(!h.complete);
        assert_eq!(h.tensors.len(), 1);
        assert!(parse(&b[..40]).is_err(), "cut inside the metadata");
        assert!(parse(b"nope").is_err());
        assert!(parse(b"GGUF\x09\0\0\0").is_err(), "version 9");
    }

    #[test]
    fn fixture_file_matches_the_synthetic_buffer() {
        let h = parse(include_bytes!("../../../tests/fixtures/gguf/tiny.gguf")).unwrap_or_default();
        assert_eq!(h.tensors.len(), 2);
        assert_eq!(summarize(&h)["architecture"], json!("llama"));
    }
}
