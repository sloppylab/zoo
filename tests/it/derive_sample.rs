//! Pure tests of `derive/specs/sample.rs` (sampled weights): safetensors headers built by hand, plan, decoders, fingerprint,
//! grid and mantissa detection, spec rows. The module is included by path with a minimal `Out`/`Raw` of its own, because the
//! crate is a binary.

use anyhow::{Context, Result};
use serde_json::{Value, json};

#[path = "../../src/derive/specs/sample.rs"]
#[allow(dead_code)]
mod sample;

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Raw {
    Sample,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Out {
    pub key: String,
    pub value: Value,
    pub raw: Option<Value>,
    pub method: &'static str,
    pub source: &'static str,
    pub from: Raw,
    pub conf: f64,
}

impl Out {
    pub fn new(
        key: &str,
        value: Value,
        raw: Option<Value>,
        method: &'static str,
        source: &'static str,
        from: Raw,
        conf: f64,
    ) -> Self {
        Self {
            key: key.into(),
            value,
            raw,
            method,
            source,
            from,
            conf,
        }
    }
}

use sample::{Dtype, FileInfo, Kind};

struct T {
    name: &'static str,
    dtype: &'static str,
    shape: Vec<u64>,
    data: Vec<u8>,
}

fn f32s(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn t32(name: &'static str, shape: &[u64], v: &[f32]) -> T {
    T {
        name,
        dtype: "F32",
        shape: shape.to_vec(),
        data: f32s(v),
    }
}

/// A safetensors file: 8-byte length, header JSON, data of the tensors back to back in the given order.
fn build(ts: &[T], meta: Option<Value>) -> Vec<u8> {
    let mut obj = serde_json::Map::new();
    if let Some(m) = meta {
        obj.insert("__metadata__".into(), m);
    }
    let (mut off, mut data) = (0u64, Vec::<u8>::new());
    for t in ts {
        let end = off + t.data.len() as u64;
        obj.insert(
            t.name.into(),
            json!({"dtype": t.dtype, "shape": t.shape, "data_offsets": [off, end]}),
        );
        off = end;
        data.extend(&t.data);
    }
    let hj = Value::Object(obj).to_string().into_bytes();
    let mut out = (hj.len() as u64).to_le_bytes().to_vec();
    out.extend(hj);
    out.extend(data);
    out
}

fn raw_file(header: &Value, data_len: usize) -> Vec<u8> {
    let hj = header.to_string().into_bytes();
    let mut out = (hj.len() as u64).to_le_bytes().to_vec();
    out.extend(hj);
    out.extend(vec![0u8; data_len]);
    out
}

#[test]
fn parses_names_in_offset_order_metadata_and_sane_offsets() -> Result<()> {
    let bytes = build(
        &[
            t32("b.weight", &[2], &[1.0, 2.0]),
            t32("a.weight", &[2, 2], &[1.0, 2.0, 3.0, 4.0]),
        ],
        Some(json!({"format": "pt"})),
    );
    let h = sample::parse_header(&bytes).map_err(anyhow::Error::msg)?;
    let names: Vec<&str> = h.tensors.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["b.weight", "a.weight"], "file order, not name order");
    assert_eq!(h.metadata, json!({"format": "pt"}));
    assert_eq!((h.tensors[0].start, h.tensors[0].end), (0, 8));
    assert_eq!((h.tensors[1].start, h.tensors[1].end), (8, 24));
    assert!(h.offsets_ok(Some(bytes.len() as u64)));
    assert!(
        !h.offsets_ok(Some(bytes.len() as u64 - 1)),
        "last tensor runs past the file"
    );
    assert!(sample::parse_header(&bytes[..10]).is_err(), "cut header");
    assert!(sample::parse_header(&[1, 2, 3]).is_err());
    let huge = (100u64 << 20).to_le_bytes();
    assert!(sample::parse_header(&huge).is_err(), "over the 64 MiB cap");
    Ok(())
}

#[test]
fn detects_overlapping_and_wrongly_sized_tensors() -> Result<()> {
    let overlap = json!({
        "x": {"dtype": "F32", "shape": [4], "data_offsets": [0, 16]},
        "y": {"dtype": "F32", "shape": [4], "data_offsets": [8, 24]},
    });
    let h = sample::parse_header(&raw_file(&overlap, 24)).map_err(anyhow::Error::msg)?;
    assert!(!h.offsets_ok(None), "[0,16) and [8,24) overlap");
    let wrong = json!({"x": {"dtype": "F32", "shape": [4], "data_offsets": [0, 12]}});
    let h = sample::parse_header(&raw_file(&wrong, 12)).map_err(anyhow::Error::msg)?;
    assert!(!h.offsets_ok(None), "4 floats are 16 bytes, not 12");
    let touching = json!({
        "x": {"dtype": "F32", "shape": [4], "data_offsets": [0, 16]},
        "e": {"dtype": "F32", "shape": [0], "data_offsets": [16, 16]},
        "y": {"dtype": "F32", "shape": [2], "data_offsets": [16, 24]},
    });
    let h = sample::parse_header(&raw_file(&touching, 24)).map_err(anyhow::Error::msg)?;
    assert!(h.offsets_ok(None), "adjacent and empty ranges are fine");
    Ok(())
}

fn model(layers: usize) -> Vec<T> {
    // names are leaked into 'static once per test; fine for a test
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let mut ts = vec![T {
        name: "model.embed_tokens.weight",
        dtype: "BF16",
        shape: vec![100, 8],
        data: vec![0u8; 100 * 8 * 2],
    }];
    for l in 0..layers {
        ts.push(t32(
            leak(format!("model.layers.{l}.input_layernorm.weight")),
            &[8],
            &[1.0; 8],
        ));
        ts.push(t32(
            leak(format!("model.layers.{l}.self_attn.q_proj.weight")),
            &[16, 16],
            &[0.5; 256],
        ));
        ts.push(t32(
            leak(format!("model.layers.{l}.mlp.up_proj.weight")),
            &[16, 16],
            &[0.25; 256],
        ));
    }
    ts
}

#[test]
fn plan_is_deterministic_prioritised_and_within_budget() -> Result<()> {
    let bytes = build(&model(40), None);
    let h = sample::parse_header(&bytes).map_err(anyhow::Error::msg)?;
    let p = sample::plan(&h, 1 << 20);
    assert_eq!(p, sample::plan(&h, 1 << 20), "deterministic");
    assert!(sample::plan_bytes(&p) <= 1 << 20);
    let norms = p.iter().filter(|x| x.kind == Kind::Norm).count();
    assert_eq!(norms, 40, "every norm gain, whole (8 floats = 32 bytes)");
    assert!(p.iter().filter(|x| x.kind == Kind::Norm).all(|x| x.len == 32));
    let emb: Vec<_> = p.iter().filter(|x| matches!(x.kind, Kind::Emb { cols: 8 })).collect();
    assert_eq!(emb[0].len, 64 * 8 * 2, "first 64 rows of bf16 x 8 columns");
    assert_eq!(emb.len(), 1 + 23, "rows k*100/64 for k = 41..63 are past the first 64");
    let mats: Vec<_> = p.iter().filter(|x| x.kind == Kind::Matrix).collect();
    assert_eq!(
        mats.len(),
        16,
        "16 of the 40 preferred (q_proj) matrices; up_proj is not preferred"
    );
    assert_eq!(h.tensors[mats[0].tensor].name, "model.layers.0.self_attn.q_proj.weight");
    assert_eq!(
        h.tensors[mats[15].tensor].name,
        "model.layers.39.self_attn.q_proj.weight"
    );
    assert!(mats.iter().all(|x| x.len == 1024), "256 floats");
    // picks are priority ordered: norms, then embedding, then matrices
    let first_emb = p.iter().position(|x| matches!(x.kind, Kind::Emb { .. }));
    assert_eq!(first_emb, Some(40));

    let small = sample::plan(&h, 100);
    assert!(sample::plan_bytes(&small) <= 100);
    assert_eq!(
        small.iter().filter(|x| x.kind == Kind::Norm).count(),
        2,
        "norms get 3/4 of 100 bytes = 75 -> two 32-byte gains"
    );
    Ok(())
}

#[test]
fn merges_close_ranges_and_slices_them_back() {
    let pick = |offset: u64, len: u64| sample::Pick {
        tensor: 0,
        file: 0,
        offset,
        len,
        kind: Kind::Matrix,
    };
    let picks = [pick(0, 10), pick(12, 8), pick(10_000, 10)];
    let ranges = sample::merge_ranges(&picks, 4096);
    assert_eq!(ranges, [(0, 0, 20), (0, 10_000, 10_010)]);
    let bufs: Vec<Vec<u8>> = vec![(0..20).collect(), (0..10).collect()];
    assert_eq!(sample::slice_for(&ranges, &bufs, &picks[1]), Some(&bufs[0][12..20]));
    assert_eq!(sample::slice_for(&ranges, &bufs, &picks[2]), Some(&bufs[1][..]));
    assert_eq!(sample::slice_for(&ranges, &bufs, &pick(5000, 4)), None);
}

#[test]
fn decodes_half_and_bfloat_and_wide_floats() {
    assert_eq!(sample::f16_to_f32(0x3C00), 1.0);
    assert_eq!(sample::f16_to_f32(0xC000), -2.0);
    assert_eq!(
        sample::f16_to_f32(0x3555),
        (1.0 + 341.0 / 1024.0) * 0.25,
        "exponent 13, fraction 0x155"
    );
    assert_eq!(sample::f16_to_f32(0x7BFF), 65504.0);
    assert_eq!(sample::f16_to_f32(0x0001), 2f32.powi(-24), "smallest subnormal");
    assert_eq!(sample::f16_to_f32(0xFC00), f32::NEG_INFINITY);
    assert!(sample::f16_to_f32(0x7E00).is_nan());
    assert_eq!(sample::bf16_to_f32(0x3F80), 1.0);
    assert_eq!(sample::bf16_to_f32(0x3FC0), 1.5);
    assert_eq!(sample::bf16_to_f32(0xC020), -2.5);
    assert_eq!(
        sample::decode(Dtype::F16, &[0x00, 0x3C, 0x00, 0xC0, 0xFF]),
        [1.0, -2.0],
        "odd trailing byte dropped"
    );
    assert_eq!(sample::decode(Dtype::Bf16, &[0xC0, 0x3F]), [1.5]);
    assert_eq!(sample::decode(Dtype::F32, &0.15625f32.to_le_bytes()), [0.15625]);
    assert_eq!(sample::decode(Dtype::F64, &0.5f64.to_le_bytes()), [0.5]);
}

fn gains(width: usize, n: usize, mut f: impl FnMut(usize, usize) -> f32) -> Vec<(String, Vec<f32>)> {
    (0..n)
        .map(|i| (format!("layers.{i}.norm.weight"), (0..width).map(|j| f(i, j)).collect()))
        .collect()
}

fn base(i: usize, j: usize) -> f32 {
    0.5 + ((i * 13 + j * 7) % 17) as f32 / 10.0
}

#[test]
fn fingerprint_of_a_finetune_correlates_and_other_shapes_do_not_compare() {
    let a = sample::fingerprint(&gains(16, 6, base));
    let b = sample::fingerprint(&gains(16, 6, |i, j| {
        base(i, j) * (1.0 + 0.002 * ((j % 3) as f32 - 1.0))
    }));
    assert_eq!(
        (a["width"].as_u64(), a["n_vectors"].as_u64(), a["n_total"].as_u64()),
        (Some(16), Some(6), Some(96))
    );
    assert_eq!(a["degenerate"], false);
    assert_eq!(a["vec_stats"].as_array().map(Vec::len), Some(6));
    let s = sample::similarity(&a, &b).unwrap_or(0.0);
    assert!(s > 0.99, "finetune-like perturbation, got {s}");
    assert_eq!(sample::similarity(&a, &a).map(|x| (x * 1000.0).round()), Some(1000.0));

    let mut state = 12345u64;
    let c = sample::fingerprint(&gains(16, 6, |_, _| {
        state = (state * 1_103_515_245 + 12345) % (1 << 31);
        0.5 + (state >> 8) as f32 / (1u64 << 23) as f32
    }));
    let s = sample::similarity(&a, &c).unwrap_or(1.0);
    assert!(s.abs() < 0.6, "independent gains, got {s}");

    let narrow = sample::fingerprint(&gains(8, 6, base));
    assert_eq!(sample::similarity(&a, &narrow), None, "width differs");
    let fewer = sample::fingerprint(&gains(16, 5, base));
    assert_eq!(sample::similarity(&a, &fewer), None, "vector count differs");
}

#[test]
fn all_ones_gains_are_degenerate_and_never_similar() {
    let ones = sample::fingerprint(&gains(16, 4, |_, _| 1.0));
    assert_eq!(ones["degenerate"], true);
    assert_eq!(sample::similarity(&ones, &ones), None);
    assert_eq!(sample::fingerprint(&[])["degenerate"], true);
}

#[test]
fn long_fingerprints_are_subsampled_to_at_most_8192_values_with_4_digits() {
    let fp = sample::fingerprint(&gains(4096, 10, |i, j| 1.0 + ((i * 31 + j) % 1000) as f32 / 3000.0));
    assert_eq!(fp["n_total"], 40960);
    let vals = fp["values"].as_array().map(Vec::as_slice).unwrap_or_default();
    assert_eq!(vals.len(), 8192, "stride 5 over 40960 values");
    assert_eq!(vals[0], json!(1.0));
    assert_eq!(
        vals[1].as_f64(),
        Some(1.002),
        "element 5 is 1 + 5/3000 = 1.001667, 4 significant digits"
    );
}

#[test]
fn moments_zero_share_and_distinct_values() {
    let s = sample::stats(&[1.0, -1.0, 1.0, -1.0]).unwrap_or_else(|| unreachable!());
    assert_eq!((s.mean, s.std, s.max_abs, s.zero_share), (0.0, 1.0, 1.0, 0.0));
    assert_eq!(s.kurtosis, -2.0, "two-point distribution: m4/m2^2 - 3 = 1 - 3");
    let z = sample::stats(&[0.0, 0.0, 1.0, 3.0, f32::NAN]).unwrap_or_else(|| unreachable!());
    assert_eq!((z.n, z.zero_share, z.mean), (4, 0.5, 1.0), "NaN ignored");
    assert!(sample::stats(&[]).is_none());

    let grid: Vec<f32> = (0..4096).map(|i| (i % 16) as f32 * 0.01).collect();
    assert_eq!(sample::distinct_per_4096(&grid), 16, "dequantised 4-bit grid");
    let free: Vec<f32> = (0..4096).map(|i| i as f32 * 0.37 - 5.0).collect();
    assert_eq!(sample::distinct_per_4096(&free), 4096);
    assert_eq!(sample::distinct_per_4096(&[0.0, -0.0]), 1);
}

#[test]
fn f32_values_with_empty_low_mantissa_are_counted() -> Result<()> {
    let bytes = build(&[t32("w", &[4], &[0.0; 4])], None);
    let h = sample::parse_header(&bytes).map_err(anyhow::Error::msg)?;
    let pick = |len| sample::Pick {
        tensor: 0,
        file: 0,
        offset: 0,
        len,
        kind: Kind::Matrix,
    };
    // 1.0 = 0x3F800000, 2.5 = 0x40200000, 3.0 = 0x40400000 are bf16-exact; 0.0 is not counted
    let faked = sample::sample_from_bytes(&h, &pick(16), &f32s(&[1.0, 2.5, 3.0, 0.0])).context("sample")?;
    assert_eq!(faked.f32_low16, Some((3, 3)));
    assert_eq!(faked.values, [1.0, 2.5, 3.0, 0.0]);
    // 1.0000001 = 0x3F800001
    let real = sample::sample_from_bytes(&h, &pick(16), &f32s(&[1.0, 1.000_000_1, 2.0, 0.0])).context("sample")?;
    assert_eq!(real.f32_low16, Some((2, 3)));
    assert!(
        sample::sample_from_bytes(&h, &pick(8), &[0u8; 16]).is_none(),
        "length mismatch"
    );
    Ok(())
}

#[test]
fn tensor_order_tells_sorted_module_and_other() {
    assert_eq!(sample::tensor_order(&["a.1", "a.10", "a.2", "b"]), "sorted");
    assert_eq!(sample::tensor_order(&["layers.2.w", "layers.10.w"]), "module");
    assert_eq!(sample::tensor_order(&["lm_head", "embed", "norm"]), "other");
}

#[test]
fn summary_and_rows_from_a_whole_file() -> Result<()> {
    let ts = vec![
        t32("model.layers.0.input_layernorm.weight", &[4], &[1.0, 2.0, 3.0, 4.0]),
        t32("model.layers.0.self_attn.q_proj.weight", &[4, 4], &[0.5; 16]),
        t32("model.layers.1.input_layernorm.weight", &[4], &[1.5, 2.5, 3.5, 4.5]),
    ];
    let bytes = build(&ts, Some(json!({"format": "pt", "extra": "x"})));
    let header = sample::parse_header(&bytes).map_err(anyhow::Error::msg)?;
    let files = [FileInfo {
        path: "model.safetensors".into(),
        size: bytes.len() as u64,
        header,
    }];
    let merged = sample::merge(&files);
    let picks = sample::plan(&merged, 4096);
    let ranges = sample::merge_ranges(&picks, sample::MERGE_GAP);
    let bufs: Vec<Vec<u8>> = ranges
        .iter()
        .map(|(_, s, e)| bytes[*s as usize..*e as usize].to_vec())
        .collect();
    let samples: Vec<_> = picks
        .iter()
        .filter_map(|p| sample::sample_from_bytes(&merged, p, sample::slice_for(&ranges, &bufs, p)?))
        .collect();
    let s = sample::summary(&files, &samples, 123);
    assert_eq!(s["safetensors"]["n_tensors"], 3);
    assert_eq!(s["safetensors"]["offsets_ok"], true);
    assert_eq!(s["safetensors"]["dtypes"], json!({"F32": 3}));
    assert_eq!(s["fingerprint"]["n_vectors"], 2);
    assert_eq!(s["fingerprint"]["n_total"], 8);
    assert_eq!(
        s["fingerprint"]["values"],
        json!([1.0, 2.0, 3.0, 4.0, 1.5, 2.5, 3.5, 4.5])
    );
    assert_eq!(s["weights"]["n_matrices"], 1);
    assert_eq!(
        s["weights"]["distinct_per_4096_min"],
        Value::Null,
        "16 values are fewer than a 4096 slice"
    );

    let rows = sample::derive(&s, &[], "o/m");
    let get = |k: &str| rows.iter().find(|r| r.key == k).map(|r| r.value.clone());
    assert_eq!(get("ws_bytes_sampled"), Some(json!(123)));
    assert_eq!(get("ws_norm_fp_degenerate"), Some(json!(false)));
    assert_eq!(get("st_metadata_format"), Some(json!("pt")));
    assert_eq!(get("st_metadata_keys"), Some(json!("extra,format")));
    assert_eq!(get("st_offsets_ok"), Some(json!(true)));
    assert_eq!(get("st_tensor_order"), Some(json!("sorted")));
    assert_eq!(get("ws_nearest_fp_repo"), None, "nothing known to compare with");
    assert!(
        rows.iter()
            .all(|r| r.method == "file_header" && r.source == "hf_config")
    );
    Ok(())
}

#[test]
fn rows_flag_grid_weights_fake_fp32_and_name_the_nearest_fingerprint() {
    let a = sample::fingerprint(&gains(16, 6, base));
    let b = sample::fingerprint(&gains(16, 6, |i, j| {
        base(i, j) * (1.0 + 0.002 * ((j % 3) as f32 - 1.0))
    }));
    let other = sample::fingerprint(&gains(8, 6, base));
    let known = [
        sample::KnownFp {
            repo: "o/self".into(),
            fp: b.clone(),
        },
        sample::KnownFp {
            repo: "o/base".into(),
            fp: a,
        },
        sample::KnownFp {
            repo: "o/narrow".into(),
            fp: other,
        },
    ];
    let s = json!({
        "bytes_sampled": 10,
        "fingerprint": b,
        "weights": {"distinct_per_4096_min": 16, "low_mantissa_zero_share": 1.0, "kurtosis_max": 3.2},
        "embedding": {"norm_mean": 0.8, "untrained_share": 0.25},
    });
    let rows = sample::derive(&s, &known, "o/self");
    let get = |k: &str| rows.iter().find(|r| r.key == k).map(|r| r.value.clone());
    assert_eq!(
        get("ws_nearest_fp_repo"),
        Some(json!("o/base")),
        "itself and other widths are excluded"
    );
    assert!(
        get("ws_nearest_fp_similarity")
            .and_then(|v| v.as_f64())
            .is_some_and(|x| x > 0.99)
    );
    assert_eq!(get("ws_dequantised_suspect"), Some(json!(true)));
    assert_eq!(get("ws_distinct_per_4096_min"), Some(json!(16)));
    assert_eq!(get("ws_fake_fp32_suspect"), Some(json!(true)));
    assert_eq!(get("ws_weight_kurtosis_max"), Some(json!(3.2)));
    assert_eq!(get("ws_emb_norm_mean"), Some(json!(0.8)));
    assert_eq!(get("ws_emb_untrained_share"), Some(json!(0.25)));

    let honest = json!({"weights": {"distinct_per_4096_min": 4000, "low_mantissa_zero_share": 0.5}});
    let rows = sample::derive(&honest, &[], "o/x");
    let get = |k: &str| rows.iter().find(|r| r.key == k).map(|r| r.value.clone());
    assert_eq!(get("ws_dequantised_suspect"), Some(json!(false)));
    assert_eq!(get("ws_fake_fp32_suspect"), Some(json!(false)));
}
