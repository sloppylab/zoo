//! Sampled weights, pure part: safetensors header parser, the sampling plan, f16/bf16/f32/f64 decoders, the lineage fingerprint
//! from norm gains, sampled weight statistics and the spec rows built from the stored `<repo>#weights.sample` summary.
//! New (issue #1 items 65, 69, 73), no Python original. The network half is `hf/sample.rs` (`zoo fetch-samples`).
//!
//! Everything here takes bytes, floats or JSON and returns JSON or `Out` rows, so it is tested without network (tests/it/derive_sample.rs).

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::{Out, Raw};

/// Header JSON larger than this is skipped (the file is not sampled).
pub const MAX_HEADER: u64 = 64 << 20;
/// Norm tensors may use at most this share (3/4) of the byte budget, so embeddings and matrices still get samples.
const NORM_SHARE: (u64, u64) = (3, 4);
const EMB_ROWS: u64 = 64;
const MAX_MATS: usize = 16;
const MAT_ELEMS: u64 = 4096;
/// A fingerprint keeps at most this many values.
pub const FP_MAX: usize = 8192;
const NAMES_HEAD: usize = 50;
const NAMES_TAIL: usize = 10;
/// Ranges closer than this are fetched as one request.
pub const MERGE_GAP: u64 = 4096;
const PREFERRED_MATS: [&str; 7] = [
    "q_proj",
    "o_proj",
    "down_proj",
    "out_proj",
    "c_proj",
    "w2",
    "dense_4h_to_h",
];
const NORM_WORDS: [&str; 5] = ["norm", "ln_", "layernorm", "layer_norm", "rms"];
const EMB_WORDS: [&str; 5] = [
    "embed_tokens",
    "word_embeddings",
    "tok_embeddings",
    "wte",
    "embed.weight",
];

#[derive(Debug, Clone, PartialEq)]
pub struct TensorInfo {
    pub name: String,
    pub dtype: String,
    pub shape: Vec<u64>,
    /// Data offsets relative to the start of the data section of its file.
    pub start: u64,
    pub end: u64,
    /// Index of the file (0 for a parsed header; set by `merge`).
    pub file: usize,
    /// Absolute offset of the data section in its file (8 + header length).
    pub base: u64,
}

impl TensorInfo {
    fn numel(&self) -> Option<u64> {
        self.shape.iter().try_fold(1u64, |a, d| a.checked_mul(*d))
    }
    fn floating(&self) -> bool {
        Dtype::of(&self.dtype).is_some()
    }
}

/// Parsed safetensors header: tensors sorted by data offset (ties: shorter first), `__metadata__` (Null when absent).
#[derive(Debug, Clone, Default)]
pub struct Header {
    pub tensors: Vec<TensorInfo>,
    pub metadata: Value,
    pub data_start: u64,
}

/// The floating dtypes that are decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dtype {
    F16,
    Bf16,
    F32,
    F64,
}

impl Dtype {
    pub fn of(s: &str) -> Option<Dtype> {
        Some(match s {
            "F16" => Dtype::F16,
            "BF16" => Dtype::Bf16,
            "F32" => Dtype::F32,
            "F64" => Dtype::F64,
            _ => return None,
        })
    }
    pub fn size(self) -> u64 {
        match self {
            Dtype::F16 | Dtype::Bf16 => 2,
            Dtype::F32 => 4,
            Dtype::F64 => 8,
        }
    }
}

/// Bytes per element of any safetensors dtype name, `None` when unknown.
pub fn dtype_size(s: &str) -> Option<u64> {
    Some(match s {
        "F64" | "I64" | "U64" => 8,
        "F32" | "I32" | "U32" => 4,
        "F16" | "BF16" | "I16" | "U16" => 2,
        "I8" | "U8" | "BOOL" | "F8_E4M3" | "F8_E5M2" | "F8_E8M0" => 1,
        _ => return None,
    })
}

/// `len_and_json` = the 8-byte little-endian header length followed by (at least) that many bytes of JSON.
pub fn parse_header(len_and_json: &[u8]) -> Result<Header, String> {
    let lenb: [u8; 8] = len_and_json
        .get(..8)
        .and_then(|s| s.try_into().ok())
        .ok_or("fewer than 8 bytes")?;
    let n = u64::from_le_bytes(lenb);
    if n > MAX_HEADER {
        return Err(format!("header of {n} bytes is over the {MAX_HEADER} byte cap"));
    }
    let end = usize::try_from(8 + n).map_err(|e| e.to_string())?;
    let json_bytes = len_and_json.get(8..end).ok_or("header JSON cut short")?;
    let v: Value = serde_json::from_slice(json_bytes).map_err(|e| format!("header JSON: {e}"))?;
    let obj = v.as_object().ok_or("header JSON is not an object")?;
    let mut h = Header {
        tensors: Vec::new(),
        metadata: Value::Null,
        data_start: 8 + n,
    };
    for (k, t) in obj {
        if k == "__metadata__" {
            h.metadata = t.clone();
            continue;
        }
        let bad = || format!("tensor {k} is malformed");
        let dtype = t.get("dtype").and_then(Value::as_str).ok_or_else(bad)?;
        let shape: Option<Vec<u64>> = t
            .get("shape")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_u64).collect());
        let offs: Vec<u64> = t
            .get("data_offsets")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_u64).collect())
            .unwrap_or_default();
        let (Some(shape), [start, end]) = (shape, offs.as_slice()) else {
            return Err(bad());
        };
        h.tensors.push(TensorInfo {
            name: k.clone(),
            dtype: dtype.to_string(),
            shape,
            start: *start,
            end: *end,
            file: 0,
            base: h.data_start,
        });
    }
    h.tensors.sort_by_key(|t| (t.start, t.end));
    Ok(h)
}

impl Header {
    /// No two tensors overlap, every range is non-negative and, when `file_size` is known, inside the file; the byte length
    /// matches shape and dtype for known dtypes.
    pub fn offsets_ok(&self, file_size: Option<u64>) -> bool {
        let mut prev_end = 0u64;
        for t in &self.tensors {
            if t.end < t.start || t.start < prev_end {
                return false;
            }
            if file_size.is_some_and(|sz| self.data_start.saturating_add(t.end) > sz) {
                return false;
            }
            if let Some(w) = dtype_size(&t.dtype)
                && t.numel().and_then(|n| n.checked_mul(w)) != Some(t.end - t.start)
            {
                return false;
            }
            prev_end = t.end;
        }
        true
    }
}

/// One parsed safetensors file.
#[derive(Debug, Clone)]
pub struct FileInfo {
    pub path: String,
    pub size: u64,
    pub header: Header,
}

/// All tensors of all files in one header (file order, then offset order); `file` indexes `files`.
pub fn merge(files: &[FileInfo]) -> Header {
    let mut h = Header::default();
    for (i, f) in files.iter().enumerate() {
        if i == 0 {
            h.metadata = f.header.metadata.clone();
        }
        h.tensors
            .extend(f.header.tensors.iter().map(|t| TensorInfo { file: i, ..t.clone() }));
    }
    h
}

#[derive(PartialEq, Eq, PartialOrd, Ord, Clone, Debug)]
enum Part {
    Num(u64),
    Text(String),
}

/// Name split into digit runs (compared as numbers) and text runs: `layers.2` before `layers.10`.
fn natural_key(s: &str) -> Vec<Part> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut digits = false;
    let flush = |cur: &mut String, digits: bool, out: &mut Vec<Part>| {
        if cur.is_empty() {
            return;
        }
        out.push(if digits {
            Part::Num(cur.parse().unwrap_or(u64::MAX))
        } else {
            Part::Text(std::mem::take(cur))
        });
        cur.clear();
    };
    for c in s.chars() {
        if c.is_ascii_digit() != digits {
            flush(&mut cur, digits, &mut out);
            digits = c.is_ascii_digit();
        }
        cur.push(c);
    }
    flush(&mut cur, digits, &mut out);
    out
}

/// `sorted` (lexicographic, the safetensors default), `module` (natural order: layer 2 before layer 10), else `other`.
pub fn tensor_order(names: &[&str]) -> &'static str {
    if names.windows(2).all(|w| w[0] <= w[1]) {
        "sorted"
    } else if names.windows(2).all(|w| natural_key(w[0]) <= natural_key(w[1])) {
        "module"
    } else {
        "other"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A whole norm gain vector.
    Norm,
    /// Whole rows of the embedding matrix, `cols` elements per row.
    Emb { cols: usize },
    /// The first `MAT_ELEMS` elements of a 2-D matrix.
    Matrix,
}

/// One byte range to read: `offset` is absolute in file number `file`.
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    pub tensor: usize,
    pub file: usize,
    pub offset: u64,
    pub len: u64,
    pub kind: Kind,
}

fn lower(t: &TensorInfo) -> String {
    t.name.to_lowercase()
}

fn is_norm_gain(t: &TensorInfo) -> bool {
    let n = lower(t);
    t.shape.len() == 1
        && t.floating()
        && !n.ends_with(".bias")
        && (NORM_WORDS.iter().any(|w| n.contains(w))
            || n.ends_with(".scale")
            || n.ends_with(".gamma")
            || n.ends_with(".g"))
}

fn is_embedding(t: &TensorInfo) -> bool {
    let n = lower(t);
    t.shape.len() == 2
        && t.floating()
        && !n.contains("position")
        && !n.contains("pos_emb")
        && EMB_WORDS.iter().any(|w| n.contains(w))
}

struct Budget {
    left: u64,
    picks: Vec<Pick>,
}

impl Budget {
    /// Adds the range `[rel, rel+len)` of tensor `i` when it fits in `min(cap, left)`; true when added.
    fn take(&mut self, h: &Header, i: usize, rel: u64, len: u64, kind: Kind, cap: u64) -> bool {
        let t = &h.tensors[i];
        if len == 0 || len > cap.min(self.left) || t.start + rel + len > t.end {
            return false;
        }
        self.left -= len;
        self.picks.push(Pick {
            tensor: i,
            file: t.file,
            offset: t.base + t.start + rel,
            len,
            kind,
        });
        true
    }
}

/// What to read, within `budget` bytes, in priority order: (1) every norm gain whole (together at most 3/4 of the budget),
/// (2) the first 64 rows of the token embedding and 63 single rows at `i * vocab / 64`, (3) the first 4096 elements of up to 16
/// matrices spread evenly over depth (attention q/o and MLP down/out projections preferred). A range that does not fit the
/// remaining budget is skipped. Deterministic: depends only on the header.
pub fn plan(h: &Header, budget: usize) -> Vec<Pick> {
    let total = budget as u64;
    let mut b = Budget {
        left: total,
        picks: Vec::new(),
    };
    let norm_cap = total * NORM_SHARE.0 / NORM_SHARE.1;
    let mut norm_used = 0u64;
    for (i, t) in h.tensors.iter().enumerate() {
        let (Some(dt), true) = (Dtype::of(&t.dtype), is_norm_gain(t)) else {
            continue;
        };
        let len = t.numel().unwrap_or(0) * dt.size();
        if b.take(h, i, 0, len, Kind::Norm, norm_cap.saturating_sub(norm_used)) {
            norm_used += len;
        }
    }
    let emb = h.tensors.iter().position(is_embedding);
    if let Some(i) = emb {
        let t = &h.tensors[i];
        if let (Some(dt), [rows, cols]) = (Dtype::of(&t.dtype), t.shape.as_slice()) {
            let row_bytes = cols * dt.size();
            let first = (*rows).min(EMB_ROWS);
            let kind = Kind::Emb { cols: *cols as usize };
            if b.take(h, i, 0, first * row_bytes, kind, total) {
                for k in 1..EMB_ROWS {
                    let row = k * rows / EMB_ROWS;
                    if row >= first {
                        b.take(h, i, row * row_bytes, row_bytes, kind, total);
                    }
                }
            }
        }
    }
    let mut mats: Vec<usize> = h
        .tensors
        .iter()
        .enumerate()
        .filter(|(i, t)| t.shape.len() == 2 && t.floating() && Some(*i) != emb && !lower(t).contains("embed"))
        .map(|(i, _)| i)
        .collect();
    let preferred: Vec<usize> = mats
        .iter()
        .copied()
        .filter(|i| PREFERRED_MATS.iter().any(|p| lower(&h.tensors[*i]).contains(p)))
        .collect();
    if !preferred.is_empty() {
        mats = preferred;
    }
    mats.sort_by_cached_key(|i| natural_key(&h.tensors[*i].name));
    let chosen: Vec<usize> = if mats.len() <= MAX_MATS {
        mats
    } else {
        (0..MAX_MATS)
            .map(|k| mats[k * (mats.len() - 1) / (MAX_MATS - 1)])
            .collect()
    };
    for i in chosen {
        let t = &h.tensors[i];
        if let Some(dt) = Dtype::of(&t.dtype) {
            let n = t.numel().unwrap_or(0).min(MAT_ELEMS);
            b.take(h, i, 0, n * dt.size(), Kind::Matrix, total);
        }
    }
    b.picks
}

/// Total bytes of a plan.
#[allow(dead_code)] // the tests check the budget with it
pub fn plan_bytes(p: &[Pick]) -> u64 {
    p.iter().map(|x| x.len).sum()
}

/// Byte ranges `(file, start, end)` to request: the picks sorted by position, ranges at most `gap` bytes apart merged.
pub fn merge_ranges(picks: &[Pick], gap: u64) -> Vec<(usize, u64, u64)> {
    let mut v: Vec<(usize, u64, u64)> = picks.iter().map(|p| (p.file, p.offset, p.offset + p.len)).collect();
    v.sort_unstable();
    let mut out: Vec<(usize, u64, u64)> = Vec::new();
    for (f, s, e) in v {
        match out.last_mut() {
            Some(last) if last.0 == f && s <= last.2 + gap => last.2 = last.2.max(e),
            _ => out.push((f, s, e)),
        }
    }
    out
}

/// The bytes of `pick` inside the fetched `ranges` (as returned by `merge_ranges`) and their `bufs` (same order).
pub fn slice_for<'a>(ranges: &[(usize, u64, u64)], bufs: &'a [Vec<u8>], pick: &Pick) -> Option<&'a [u8]> {
    let (i, r) = ranges
        .iter()
        .enumerate()
        .find(|(_, r)| r.0 == pick.file && r.1 <= pick.offset && pick.offset + pick.len <= r.2)?;
    let from = usize::try_from(pick.offset - r.1).ok()?;
    let to = from.checked_add(usize::try_from(pick.len).ok()?)?;
    bufs.get(i)?.get(from..to)
}

/// IEEE half precision to f32.
pub fn f16_to_f32(h: u16) -> f32 {
    let neg = h >> 15 == 1;
    let e = i32::from((h >> 10) & 0x1f);
    let f = f32::from(h & 0x3ff);
    let v = if e == 0 {
        f * 2f32.powi(-24)
    } else if e == 31 {
        if f == 0.0 { f32::INFINITY } else { f32::NAN }
    } else {
        (1.0 + f / 1024.0) * 2f32.powi(e - 15)
    };
    if neg { -v } else { v }
}

/// bfloat16 (the top half of an f32) to f32.
pub fn bf16_to_f32(h: u16) -> f32 {
    f32::from_bits(u32::from(h) << 16)
}

/// Little-endian values of `dt` from `bytes` (a trailing partial element is dropped).
pub fn decode(dt: Dtype, bytes: &[u8]) -> Vec<f32> {
    match dt {
        Dtype::F16 => bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| f16_to_f32(u16::from_le_bytes(*c)))
            .collect(),
        Dtype::Bf16 => bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| bf16_to_f32(u16::from_le_bytes(*c)))
            .collect(),
        Dtype::F32 => bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect(),
        Dtype::F64 => bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|c| f64::from_le_bytes(*c) as f32)
            .collect(),
    }
}

/// Decoded values of one pick.
#[derive(Debug, Clone)]
pub struct Sample {
    pub tensor: usize,
    pub kind: Kind,
    pub values: Vec<f32>,
    /// F32 only: (non-zero values whose low 16 mantissa bits are zero, non-zero values).
    pub f32_low16: Option<(u64, u64)>,
}

/// Decodes the bytes of `pick`; `None` for a non-floating dtype or a byte count that does not match.
pub fn sample_from_bytes(h: &Header, pick: &Pick, bytes: &[u8]) -> Option<Sample> {
    let dt = Dtype::of(&h.tensors.get(pick.tensor)?.dtype)?;
    if bytes.len() as u64 != pick.len {
        return None;
    }
    let f32_low16 = (dt == Dtype::F32).then(|| {
        let bits = bytes.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c));
        let nonzero: Vec<u32> = bits.filter(|b| b << 1 != 0).collect();
        (
            nonzero.iter().filter(|b| *b & 0xffff == 0).count() as u64,
            nonzero.len() as u64,
        )
    });
    Some(Sample {
        tensor: pick.tensor,
        kind: pick.kind,
        values: decode(dt, bytes),
        f32_low16,
    })
}

/// 4 significant digits as a JSON number (`0.3333`, not `0.33330000000000004`).
fn round4(x: f64) -> Value {
    if !x.is_finite() {
        return json!(0);
    }
    json!(format!("{x:.3e}").parse::<f64>().unwrap_or(0.0))
}

fn mean_std(v: &[f64]) -> (f64, f64) {
    if v.is_empty() {
        return (0.0, 0.0);
    }
    let n = v.len() as f64;
    let m = v.iter().sum::<f64>() / n;
    (m, (v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / n).sqrt())
}

/// The lineage fingerprint from norm gain vectors in layer order: the gains of the most common width concatenated (other
/// widths, e.g. per-head q/k norms, are counted in `n_other_width` and left out), at most `FP_MAX` values (a strided subsample
/// beyond that, step `ceil(n_total / FP_MAX)`) rounded to 4 significant digits, `n_total`, `width`, `n_vectors`, per-vector
/// `[mean, std]` and `degenerate` (std of all gains below 1e-6: untrained all-ones norms, or no norm gains at all).
/// Compare two fingerprints with `similarity`, never by hash: fine-tuning moves gains a little.
pub fn fingerprint(norm_gains: &[(String, Vec<f32>)]) -> Value {
    let mut by_width: BTreeMap<usize, usize> = BTreeMap::new();
    for (_, g) in norm_gains {
        *by_width.entry(g.len()).or_default() += 1;
    }
    let width = by_width
        .iter()
        .max_by_key(|(w, c)| (**c, **w))
        .map(|(w, _)| *w)
        .unwrap_or(0);
    let vecs: Vec<&Vec<f32>> = norm_gains
        .iter()
        .map(|(_, g)| g)
        .filter(|g| g.len() == width && width > 0)
        .collect();
    let all: Vec<f64> = vecs.iter().flat_map(|g| g.iter().map(|x| f64::from(*x))).collect();
    let (_, std_all) = mean_std(&all);
    let step = all.len().div_ceil(FP_MAX).max(1);
    let values: Vec<Value> = all.iter().step_by(step).map(|x| round4(*x)).collect();
    let per_vec: Vec<Value> = vecs
        .iter()
        .map(|g| {
            let f: Vec<f64> = g.iter().map(|x| f64::from(*x)).collect();
            let (m, s) = mean_std(&f);
            json!([round4(m), round4(s)])
        })
        .collect();
    json!({
        "values": values,
        "n_total": all.len(),
        "width": width,
        "n_vectors": vecs.len(),
        "n_other_width": norm_gains.len() - vecs.len(),
        "vec_stats": per_vec,
        "degenerate": all.is_empty() || std_all < 1e-6,
    })
}

/// Pearson correlation of the values of two fingerprints. `None` when width, vector count, total length or stored length
/// differ, when either is `degenerate` (all-ones gains carry no signal) or constant. A fine-tune of the same base gives a value
/// near 1; two models trained from scratch independently give a value near 0 (shared structure of norm gains over depth can lift
/// it a little).
pub fn similarity(a: &Value, b: &Value) -> Option<f64> {
    let same = |k: &str| {
        let (x, y) = (a.get(k)?.as_u64()?, b.get(k)?.as_u64()?);
        (x == y).then_some(x)
    };
    same("width").filter(|w| *w > 0)?;
    same("n_vectors")?;
    same("n_total")?;
    let degenerate = |v: &Value| v.get("degenerate").and_then(Value::as_bool).unwrap_or(true);
    if degenerate(a) || degenerate(b) {
        return None;
    }
    let nums = |v: &Value| -> Option<Vec<f64>> { v.get("values")?.as_array()?.iter().map(Value::as_f64).collect() };
    let (x, y) = (nums(a)?, nums(b)?);
    if x.len() != y.len() || x.len() < 2 {
        return None;
    }
    let n = x.len() as f64;
    let (mx, my) = (x.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (p, q) in x.iter().zip(&y) {
        sxy += (p - mx) * (q - my);
        sxx += (p - mx) * (p - mx);
        syy += (q - my) * (q - my);
    }
    (sxx > 0.0 && syy > 0.0).then(|| sxy / (sxx * syy).sqrt())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stats {
    pub n: usize,
    pub mean: f64,
    pub std: f64,
    /// Excess kurtosis (0 for a normal distribution).
    pub kurtosis: f64,
    pub max_abs: f64,
    /// Share of exact zeros.
    pub zero_share: f64,
}

/// Moments of the finite values; `None` when there are none.
pub fn stats(v: &[f32]) -> Option<Stats> {
    let x: Vec<f64> = v.iter().filter(|x| x.is_finite()).map(|x| f64::from(*x)).collect();
    if x.is_empty() {
        return None;
    }
    let n = x.len() as f64;
    let mean = x.iter().sum::<f64>() / n;
    let m2 = x.iter().map(|a| (a - mean).powi(2)).sum::<f64>() / n;
    let m4 = x.iter().map(|a| (a - mean).powi(4)).sum::<f64>() / n;
    Some(Stats {
        n: x.len(),
        mean,
        std: m2.sqrt(),
        kurtosis: if m2 > 0.0 { m4 / (m2 * m2) - 3.0 } else { 0.0 },
        max_abs: x.iter().fold(0.0, |m, a| a.abs().max(m)),
        zero_share: x.iter().filter(|a| **a == 0.0).count() as f64 / n,
    })
}

/// Number of distinct values among the first 4096 elements (`-0.0` equals `0.0`). A few hundred or fewer in a float tensor
/// means the weights sit on a grid, i.e. they were quantised and dequantised.
pub fn distinct_per_4096(v: &[f32]) -> usize {
    let mut bits: Vec<u32> = v
        .iter()
        .take(MAT_ELEMS as usize)
        .map(|x| if *x == 0.0 { 0 } else { x.to_bits() })
        .collect();
    bits.sort_unstable();
    bits.dedup();
    bits.len()
}

fn trunc_names(names: &[&str]) -> (Vec<String>, Vec<String>) {
    let head = names.iter().take(NAMES_HEAD).map(|s| s.to_string()).collect();
    let from = names.len().saturating_sub(NAMES_TAIL).max(NAMES_HEAD.min(names.len()));
    (head, names[from..].iter().map(|s| s.to_string()).collect())
}

fn embedding_summary(h: &Header, samples: &[Sample]) -> Option<Value> {
    let mut norms: Vec<f64> = Vec::new();
    let mut name = "";
    let mut dtype = "";
    for s in samples {
        if let Kind::Emb { cols } = s.kind
            && cols > 0
        {
            let t = &h.tensors[s.tensor];
            name = &t.name;
            dtype = &t.dtype;
            norms.extend(
                s.values
                    .chunks_exact(cols)
                    .map(|r| r.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>().sqrt()),
            );
        }
    }
    norms.retain(|x| x.is_finite());
    if norms.len() < 2 {
        return None;
    }
    let (mean, std) = mean_std(&norms);
    let min = norms.iter().copied().fold(f64::INFINITY, f64::min);
    let near = norms.iter().filter(|x| **x <= min * 1.01).count();
    Some(json!({
        "tensor": name, "dtype": dtype, "rows": norms.len(),
        "norm_mean": round4(mean), "norm_std": round4(std), "norm_min": round4(min),
        "untrained_share": round4(near as f64 / norms.len() as f64),
    }))
}

/// The stored `<repo>#weights.sample` payload (without the `pickle` key, which the caller adds): header facts, the fingerprint
/// and the sampled statistics. `bytes_sampled` = bytes requested for weights (headers included).
pub fn summary(files: &[FileInfo], samples: &[Sample], bytes_sampled: u64) -> Value {
    let mut out = Map::new();
    out.insert("version".into(), json!(1));
    out.insert("bytes_sampled".into(), json!(bytes_sampled));
    if files.is_empty() {
        return Value::Object(out);
    }
    let h = merge(files);
    let names: Vec<&str> = h.tensors.iter().map(|t| t.name.as_str()).collect();
    let (head, tail) = trunc_names(&names);
    let mut dtypes: BTreeMap<&str, u64> = BTreeMap::new();
    for t in &h.tensors {
        *dtypes.entry(&t.dtype).or_default() += 1;
    }
    let first: Vec<&str> = files[0].header.tensors.iter().map(|t| t.name.as_str()).collect();
    let meta = match &h.metadata {
        Value::Object(m) if Value::Object(m.clone()).to_string().len() > 16384 => {
            json!({"keys": m.keys().collect::<Vec<_>>(), "truncated": true})
        }
        m => m.clone(),
    };
    out.insert(
        "safetensors".into(),
        json!({
            "n_files": files.len(), "n_tensors": h.tensors.len(), "metadata": meta,
            "names_head": head, "names_tail": tail, "order": tensor_order(&first),
            "offsets_ok": files.iter().all(|f| f.header.offsets_ok(Some(f.size))),
            "dtypes": dtypes,
        }),
    );
    let mut norms: Vec<(String, Vec<f32>)> = samples
        .iter()
        .filter(|s| s.kind == Kind::Norm)
        .map(|s| (h.tensors[s.tensor].name.clone(), s.values.clone()))
        .collect();
    norms.sort_by_cached_key(|(n, _)| natural_key(n));
    if !norms.is_empty() {
        out.insert("fingerprint".into(), fingerprint(&norms));
    }
    let mut mats = Vec::new();
    let (mut kurt_max, mut distinct_min): (Option<f64>, Option<usize>) = (None, None);
    let (mut low, mut low_total) = (0u64, 0u64);
    for s in samples.iter().filter(|s| s.kind == Kind::Matrix) {
        let t = &h.tensors[s.tensor];
        let Some(st) = stats(&s.values) else { continue };
        let distinct =
            (s.values.len() >= MAT_ELEMS as usize && st.zero_share < 0.99).then(|| distinct_per_4096(&s.values));
        kurt_max = Some(kurt_max.map_or(st.kurtosis, |k| k.max(st.kurtosis)));
        distinct_min = match (distinct_min, distinct) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        if let Some((z, n)) = s.f32_low16 {
            low += z;
            low_total += n;
        }
        mats.push(json!({
            "tensor": t.name, "dtype": t.dtype, "n": st.n, "mean": round4(st.mean), "std": round4(st.std),
            "kurtosis": round4(st.kurtosis), "max_abs": round4(st.max_abs), "zero_share": round4(st.zero_share),
            "distinct_per_4096": distinct,
        }));
    }
    let low_share = (low_total >= 1000).then(|| low as f64 / low_total as f64);
    out.insert(
        "weights".into(),
        json!({
            "n_matrices": mats.len(), "kurtosis_max": kurt_max.map(round4), "distinct_per_4096_min": distinct_min,
            "low_mantissa_zero_share": low_share.map(round4), "matrices": mats,
        }),
    );
    if let Some(e) = embedding_summary(&h, samples) {
        out.insert("embedding".into(), e);
    }
    Value::Object(out)
}

/// A stored fingerprint of another repository (`files::Known` for weights).
#[derive(Debug, Clone)]
pub struct KnownFp {
    pub repo: String,
    pub fp: Value,
}

/// Spec rows (`ws_*`, `st_*`) from one stored `#weights.sample` summary; `known` = fingerprints of all stored repositories.
pub fn derive(sample: &Value, known: &[KnownFp], repo: &str) -> Vec<Out> {
    let mut out = Vec::new();
    let mut push = |k: &str, v: Value| out.push(Out::new(k, v, None, "file_header", "hf_config", Raw::Sample, 0.9));
    if let Some(b) = sample.get("bytes_sampled").and_then(Value::as_u64) {
        push("ws_bytes_sampled", json!(b));
    }
    if let Some(fp) = sample.get("fingerprint") {
        let degenerate = fp.get("degenerate").and_then(Value::as_bool).unwrap_or(true);
        push("ws_norm_fp_degenerate", json!(degenerate));
        let best = known
            .iter()
            .filter(|k| k.repo != repo)
            .filter_map(|k| Some((similarity(fp, &k.fp)?, &k.repo)))
            .max_by(|a, b| a.0.total_cmp(&b.0).then_with(|| b.1.cmp(a.1)));
        if let Some((s, r)) = best {
            push("ws_nearest_fp_repo", json!(r));
            push("ws_nearest_fp_similarity", round4(s));
        }
    }
    let w = sample.get("weights");
    let wnum = |k: &str| w.and_then(|w| w.get(k)).filter(|v| v.is_number()).cloned();
    if let Some(d) = wnum("distinct_per_4096_min") {
        let n = d.as_u64().unwrap_or(u64::MAX);
        push("ws_distinct_per_4096_min", d);
        push("ws_dequantised_suspect", json!(n <= 256));
    }
    if let Some(s) = wnum("low_mantissa_zero_share") {
        let share = s.as_f64().unwrap_or(0.0);
        push("ws_low_mantissa_zero_share", s);
        push("ws_fake_fp32_suspect", json!(share > 0.99));
    }
    if let Some(k) = wnum("kurtosis_max") {
        push("ws_weight_kurtosis_max", k);
    }
    if let Some(e) = sample.get("embedding") {
        for (src, key) in [
            ("norm_mean", "ws_emb_norm_mean"),
            ("untrained_share", "ws_emb_untrained_share"),
        ] {
            if let Some(v) = e.get(src).filter(|v| v.is_number()) {
                push(key, v.clone());
            }
        }
    }
    if let Some(st) = sample.get("safetensors") {
        let meta = st.get("metadata").and_then(Value::as_object);
        if let Some(f) = meta.and_then(|m| m.get("format")).and_then(Value::as_str) {
            push("st_metadata_format", json!(f));
        }
        if let Some(m) = meta {
            let mut keys: Vec<&str> = m.keys().map(String::as_str).collect();
            keys.sort_unstable();
            push("st_metadata_keys", json!(keys.join(",")));
        }
        if let Some(o) = st.get("order").and_then(Value::as_str) {
            push("st_tensor_order", json!(o));
        }
        if let Some(b) = st.get("offsets_ok").and_then(Value::as_bool) {
            push("st_offsets_ok", json!(b));
        }
    }
    out
}
