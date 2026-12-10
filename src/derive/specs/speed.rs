//! Predicted decode speed from memory bandwidth (issue #1, item 72). Pure: numbers in, `Out` rows out.
//!
//! Decoding one token at batch 1 reads every weight that token uses once, so tokens/s <= memory bandwidth / bytes read per
//! token. Bytes read per token = active parameters x bits / 8, plus the KV cache read at a reference context of 4096
//! tokens (attention reads the whole cache every step; `kv_bytes_per_token` x min(4096, max context), bf16 cache, an upper
//! bound for sliding-window layers).
//!
//! Active parameters are what `extras::matmul_params` already counts for FLOPs: dense parts, only the routed experts a
//! token selects (MoE), the unembedding (the separate `lm_head`, or the tied embedding matrix when there is none), and
//! NOT the input embedding table when the head is separate (one row is read). Weights must fit the device memory
//! (weights only, like the `fits_*` flags) or no value is emitted for that device.

use serde_json::json;

use super::{Out, Raw};

/// Bits per weight for the two precisions emitted: bf16, and int4 at 4.5 effective bits (Q4_K_M-like: 4-bit values plus
/// group scales).
pub const BITS: [(&str, f64); 2] = [("bf16", 16.0), ("int4", 4.5)];

/// Fraction of the bandwidth bound real engines reach. PLACEHOLDER, to be calibrated against the measured decode speeds
/// `meas_decode_tok_s` (probe.py output, batch 1, KV cache) once enough models have one.
pub const EFFICIENCY: f64 = 0.6;

/// Reference context at which the KV cache read is added.
pub const REF_CTX: f64 = 4096.0;

const GIB: f64 = 1_073_741_824.0;

struct Device {
    tag: &'static str,
    /// Peak memory bandwidth, bytes per second.
    bandwidth: f64,
    /// Memory the weights must fit in, bytes.
    memory: f64,
    precisions: &'static [&'static str],
}

/// Hardware constants.
/// - 4090: NVIDIA RTX 4090 spec sheet, 384-bit GDDR6X at 21 Gbit/s = 1008 GB/s; 24 GiB (same budget as `extras::VRAM_4090`).
/// - Mac: Apple M2 Max, 32 GB unified memory, 400 GB/s (Apple spec); 32 GiB is the `extras::MEM_MAC` budget of `fits_mac`.
///   An M3/M4 Max (also 300-546 GB/s) is the same class; a Pro is about 200 GB/s and a base chip about 100 GB/s.
/// - DDR5: dual-channel DDR5-5600 desktop, 2 x 8 bytes x 5600 MT/s = 89.6 GB/s peak, rounded down to 80 GB/s as a typical
///   sustained figure; 32 GiB assumed.
const DEVICES: [Device; 3] = [
    Device {
        tag: "4090",
        bandwidth: 1008e9,
        memory: 24.0 * GIB,
        precisions: &["bf16", "int4"],
    },
    Device {
        tag: "mac",
        bandwidth: 400e9,
        memory: 32.0 * GIB,
        precisions: &["bf16", "int4"],
    },
    Device {
        tag: "ddr5",
        bandwidth: 80e9,
        memory: 32.0 * GIB,
        precisions: &["int4"],
    },
];

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Rows `speed_active_bytes_per_token_bf16`, `speed_bound_tps_<device>_<precision>` (confidence 0.5) and
/// `speed_est_tps_<device>_<precision>` (bound x `EFFICIENCY`, confidence 0.3), device in 4090, mac, ddr5.
///
/// `active_params`: parameters read per token (see the module doc); `total_params`: all parameters (for the fit test);
/// `bits_table`: (precision name, bits per weight), normally `BITS`; `kv_bytes_per_token`: bf16 KV bytes per token
/// (`kv_cache_bytes_per_token`); `max_ctx`: the model's maximum context, which caps the reference context.
pub fn derive(
    active_params: f64,
    total_params: f64,
    bits_table: &[(&'static str, f64)],
    kv_bytes_per_token: Option<f64>,
    max_ctx: Option<f64>,
) -> Vec<Out> {
    let mut out = Vec::new();
    if !(active_params > 0.0 && total_params > 0.0) {
        return out;
    }
    let kv = kv_bytes_per_token.map_or(0.0, |b| b * max_ctx.map_or(REF_CTX, |c| c.min(REF_CTX)));
    let mut put = |key: String, v: serde_json::Value, conf: f64| {
        out.push(Out::new(&key, v, None, "calc", "hf_config", Raw::Tensors, conf));
    };
    if let Some((_, bits)) = bits_table.iter().find(|(n, _)| *n == "bf16") {
        put(
            "speed_active_bytes_per_token_bf16".into(),
            json!((active_params * bits / 8.0 + kv).round() as i64),
            0.5,
        );
    }
    for dev in &DEVICES {
        for (name, bits) in bits_table {
            if !dev.precisions.contains(name) || total_params * bits / 8.0 > dev.memory {
                continue;
            }
            let bytes = active_params * bits / 8.0 + kv;
            let bound = dev.bandwidth / bytes;
            put(format!("speed_bound_tps_{}_{name}", dev.tag), json!(round1(bound)), 0.5);
            put(
                format!("speed_est_tps_{}_{name}", dev.tag),
                json!(round1(bound * EFFICIENCY)),
                0.3,
            );
        }
    }
    out
}
