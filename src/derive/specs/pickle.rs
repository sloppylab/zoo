//! Safety scan of PyTorch pickles (issue #1 item 69, pickle half): walks the opcodes of the first bytes of a `.bin` / `.pt`
//! file (zip archive with `data.pkl`, or a legacy raw pickle) and lists every imported global, without executing anything.
//! Pure: bytes in, JSON out; `derive` turns that JSON (stored as `<repo>#weights.sample`) into spec rows.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

use flate2::read::DeflateDecoder;
use serde_json::{Value, json};

use super::{Out, Raw};

#[cfg(test)]
#[path = "pickle_tests.rs"]
mod tests;

const MAX_GLOBALS: usize = 200;
const MAX_INFLATED: u64 = 8 << 20;
/// Strings longer than this are skipped, not kept (only module and attribute names matter).
const MAX_STR: usize = 256;
/// Legacy torch files hold at most this many consecutive pickles before the raw tensor data.
const MAX_PICKLES: usize = 5;

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum End {
    Stop,
    Truncated,
    Unknown,
}

enum Step {
    Go,
    Stop,
    Unknown,
}

struct Rd<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let e = self.p.checked_add(n).filter(|e| *e <= self.d.len())?;
        let s = &self.d[self.p..e];
        self.p = e;
        Some(s)
    }
    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|s| s[0])
    }
    /// Little-endian unsigned integer of `n <= 8` bytes.
    fn le(&mut self, n: usize) -> Option<u64> {
        let s = self.take(n)?;
        Some(s.iter().rev().fold(0u64, |a, b| (a << 8) | u64::from(*b)))
    }
    fn line(&mut self) -> Option<&'a [u8]> {
        let rest = &self.d[self.p..];
        let i = rest.iter().position(|b| *b == b'\n')?;
        self.p += i + 1;
        Some(&rest[..i])
    }
    /// Length prefix of `w` bytes, then that many data bytes.
    fn sized(&mut self, w: usize) -> Option<&'a [u8]> {
        let n = usize::try_from(self.le(w)?).ok()?;
        self.take(n)
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).trim().to_string()
}

#[derive(Default)]
struct Walk {
    globals: BTreeSet<(String, String)>,
    n_ops: u64,
    protocol: Option<u64>,
    memo: BTreeMap<u64, String>,
    memo_n: u64,
    /// The last two strings pushed (for STACK_GLOBAL).
    strs: Vec<String>,
    /// The string pushed by the opcode just executed, for the MEMOIZE / PUT that follows.
    last: Option<String>,
}

impl Walk {
    fn push_str(&mut self, s: String) {
        self.strs.push(s.clone());
        if self.strs.len() > 2 {
            self.strs.remove(0);
        }
        self.last = Some(s);
    }

    fn push_data(&mut self, b: &[u8]) {
        self.push_str(if b.len() <= MAX_STR { text(b) } else { String::new() });
    }

    fn store(&mut self, idx: u64, prev: Option<String>) {
        if let Some(s) = prev {
            self.memo.insert(idx, s);
        }
    }

    fn recall(&mut self, idx: u64) {
        if let Some(s) = self.memo.get(&idx).cloned() {
            self.push_str(s);
        }
    }

    fn run(&mut self, rd: &mut Rd) -> End {
        loop {
            let Some(op) = rd.byte() else { return End::Truncated };
            self.n_ops += 1;
            let prev = self.last.take();
            match self.step(op, rd, prev) {
                Some(Step::Go) => {}
                Some(Step::Stop) => return End::Stop,
                Some(Step::Unknown) => return End::Unknown,
                None => return End::Truncated,
            }
        }
    }

    /// One opcode with its arguments consumed (protocols 0-5). `None`: the data ended inside the arguments.
    fn step(&mut self, op: u8, rd: &mut Rd, prev: Option<String>) -> Option<Step> {
        match op {
            b'.' => return Some(Step::Stop),
            // no argument
            b'('
            | b'0'
            | b'1'
            | b'2'
            | b'N'
            | b'Q'
            | b'R'
            | b'a'
            | b'b'
            | b'd'
            | b'}'
            | b'e'
            | b'l'
            | b']'
            | b'o'
            | b's'
            | b't'
            | b')'
            | b'u'
            | 0x81
            | 0x85..=0x89
            | 0x8f..=0x92
            | 0x97
            | 0x98 => {}
            0x80 => {
                let v = u64::from(rd.byte()?);
                self.protocol.get_or_insert(v);
            }
            // fixed-width arguments
            b'K' | 0x82 => {
                rd.take(1)?;
            }
            b'M' | 0x83 => {
                rd.take(2)?;
            }
            b'J' | 0x84 => {
                rd.take(4)?;
            }
            b'G' | 0x95 => {
                rd.take(8)?;
            }
            // text lines
            b'F' | b'I' | b'L' | b'P' | b'S' | b'V' => {
                let l = rd.line()?;
                if op == b'S' || op == b'V' {
                    self.push_data(l);
                }
            }
            b'c' | b'i' => {
                let m = text(rd.line()?);
                let n = text(rd.line()?);
                self.globals.insert((m, n));
            }
            0x93 => {
                if let [m, n] = self.strs.as_slice() {
                    self.globals.insert((m.clone(), n.clone()));
                }
                self.strs.clear();
            }
            // memo
            0x94 => {
                let i = self.memo_n;
                self.memo_n += 1;
                self.store(i, prev);
            }
            b'q' => {
                let i = u64::from(rd.byte()?);
                self.store(i, prev);
            }
            b'r' => {
                let i = rd.le(4)?;
                self.store(i, prev);
            }
            b'p' => {
                let i = text(rd.line()?).parse().unwrap_or(u64::MAX);
                self.store(i, prev);
            }
            b'h' => {
                let i = u64::from(rd.byte()?);
                self.recall(i);
            }
            b'j' => {
                let i = rd.le(4)?;
                self.recall(i);
            }
            b'g' => {
                let i = text(rd.line()?).parse().unwrap_or(u64::MAX);
                self.recall(i);
            }
            // length-prefixed strings that matter for STACK_GLOBAL
            b'X' | b'T' => {
                let b = rd.sized(4)?;
                self.push_data(b);
            }
            b'U' | 0x8c => {
                let b = rd.sized(1)?;
                self.push_data(b);
            }
            0x8d => {
                let b = rd.sized(8)?;
                self.push_data(b);
            }
            // length-prefixed data that is skipped
            b'B' | 0x8b => {
                rd.sized(4)?;
            }
            b'C' | 0x8a => {
                rd.sized(1)?;
            }
            0x8e | 0x96 => {
                rd.sized(8)?;
            }
            _ => return Some(Step::Unknown),
        }
        Some(Step::Go)
    }
}

enum ZipFind<'a> {
    Found {
        data: Cow<'a, [u8]>,
        cut: bool,
        compressed: bool,
    },
    Missing {
        cut: bool,
    },
}

fn le(b: &[u8], i: usize, n: usize) -> usize {
    b[i..i + n].iter().rev().fold(0usize, |a, x| (a << 8) | usize::from(*x))
}

/// The `data.pkl` entry of a zip archive read from its start (local file headers only).
fn find_zip(bytes: &[u8]) -> ZipFind<'_> {
    let mut p = 0usize;
    loop {
        if p + 30 > bytes.len() {
            return ZipFind::Missing { cut: true };
        }
        if &bytes[p..p + 4] != b"PK\x03\x04" {
            return ZipFind::Missing { cut: false };
        }
        let method = le(bytes, p + 8, 2);
        let csize = le(bytes, p + 18, 4);
        let (nlen, elen) = (le(bytes, p + 26, 2), le(bytes, p + 28, 2));
        let name_end = p + 30 + nlen;
        let start = name_end + elen;
        if start > bytes.len() {
            return ZipFind::Missing { cut: true };
        }
        let name = String::from_utf8_lossy(&bytes[p + 30..name_end]);
        let want_end = start + csize;
        let cut = csize > 0 && want_end > bytes.len();
        if name.ends_with("data.pkl") {
            let end = if csize == 0 {
                bytes.len()
            } else {
                want_end.min(bytes.len())
            };
            let slice = &bytes[start..end];
            return match method {
                0 => ZipFind::Found {
                    data: Cow::Borrowed(slice),
                    cut,
                    compressed: false,
                },
                8 => {
                    let mut buf = Vec::new();
                    let ok = DeflateDecoder::new(slice)
                        .take(MAX_INFLATED)
                        .read_to_end(&mut buf)
                        .is_ok();
                    ZipFind::Found {
                        data: Cow::Owned(buf),
                        cut: cut || !ok,
                        compressed: true,
                    }
                }
                _ => ZipFind::Found {
                    data: Cow::Borrowed(&[]),
                    cut,
                    compressed: true,
                },
            };
        }
        if cut {
            return ZipFind::Missing { cut: true };
        }
        p = want_end;
    }
}

fn top(m: &str) -> &str {
    m.split('.').next().unwrap_or(m)
}

fn norm_module(m: &str) -> &str {
    if m == "__builtin__" { "builtins" } else { m }
}

/// Globals a plain PyTorch checkpoint legitimately imports.
fn is_allowed(m: &str, n: &str) -> bool {
    let m = norm_module(m);
    match top(m) {
        "torch" => {
            let hub_jit = m.starts_with("torch.hub") || m.starts_with("torch.jit");
            !hub_jit && !(m == "torch" && matches!(n, "load" | "hub" | "jit")) && n != "_load_from_bytes"
        }
        "collections" => m == "collections" && n == "OrderedDict",
        "numpy" => {
            matches!(m, "numpy" | "numpy.core.multiarray" | "numpy._core.multiarray")
                && matches!(n, "_reconstruct" | "ndarray" | "dtype" | "scalar")
        }
        "_codecs" => m == "_codecs" && n == "encode",
        "builtins" => matches!(
            n,
            "set"
                | "frozenset"
                | "dict"
                | "list"
                | "tuple"
                | "int"
                | "float"
                | "bytes"
                | "bytearray"
                | "slice"
                | "complex"
                | "bool"
                | "str"
        ),
        _ => false,
    }
}

/// Globals that run code or touch the system.
fn is_dangerous(m: &str, n: &str) -> bool {
    let m = norm_module(m);
    match top(m) {
        "os" | "posix" | "nt" | "subprocess" | "sys" | "runpy" | "socket" | "shutil" | "importlib" | "pickle"
        | "_pickle" | "webbrowser" | "requests" | "pty" | "commands" | "ctypes" | "urllib" | "multiprocessing"
        | "asyncio" | "code" => true,
        "builtins" => matches!(
            n,
            "eval"
                | "exec"
                | "getattr"
                | "__import__"
                | "open"
                | "compile"
                | "setattr"
                | "globals"
                | "input"
                | "breakpoint"
        ),
        _ => false,
    }
}

const FRAMEWORKS: [&str; 15] = [
    "transformers",
    "pytorch_lightning",
    "lightning",
    "fairseq",
    "ultralytics",
    "timm",
    "diffusers",
    "peft",
    "sentence_transformers",
    "detectron2",
    "mmengine",
    "mmcv",
    "deepspeed",
    "megatron",
    "nemo",
];

fn framework(globals: &BTreeSet<(String, String)>) -> Option<&'static str> {
    FRAMEWORKS
        .iter()
        .copied()
        .find(|f| globals.iter().any(|(m, _)| top(norm_module(m)) == *f))
}

fn qualified(g: &(String, String)) -> String {
    format!("{}.{}", g.0, g.1)
}

/// Scans the first bytes of a PyTorch `.bin` / `.pt` file.
pub fn scan(bytes: &[u8]) -> Value {
    let mut w = Walk::default();
    let (mut truncated, mut failed, mut compressed) = (false, false, false);
    let format = if bytes.starts_with(b"PK\x03\x04") {
        "zip"
    } else if matches!(bytes.first(), Some(0x80 | b'(' | b'c' | b']' | b'}')) {
        "legacy"
    } else {
        "unknown"
    };
    let mut n_pickles = 0usize;
    if format == "zip" {
        match find_zip(bytes) {
            ZipFind::Found {
                data,
                cut,
                compressed: c,
            } => {
                compressed = c;
                truncated = cut;
                n_pickles = 1;
                let mut rd = Rd { d: &data, p: 0 };
                match w.run(&mut rd) {
                    End::Stop => {}
                    End::Truncated => failed = !cut,
                    End::Unknown => failed = true,
                }
            }
            ZipFind::Missing { cut } => {
                truncated = cut;
                failed = !cut;
            }
        }
    } else if format == "legacy" {
        let mut rd = Rd { d: bytes, p: 0 };
        for i in 0..MAX_PICKLES {
            n_pickles += 1;
            match w.run(&mut rd) {
                End::Stop if rd.p < bytes.len() => {}
                End::Stop => break,
                // a raw pickle cut at the read limit cannot be told from a whole small file
                End::Truncated => {
                    truncated = true;
                    break;
                }
                End::Unknown => {
                    // after the object pickles come raw tensor bytes
                    failed = i < 4;
                    break;
                }
            }
        }
    }
    let (mut unsafe_g, mut dangerous) = (Vec::new(), false);
    for g in &w.globals {
        if is_dangerous(&g.0, &g.1) {
            dangerous = true;
        }
        if !is_allowed(&g.0, &g.1) {
            unsafe_g.push(qualified(g));
        }
    }
    let verdict = if dangerous {
        "dangerous"
    } else if !unsafe_g.is_empty() || failed || format == "unknown" {
        "suspicious"
    } else {
        "safe"
    };
    let mut all: Vec<String> = w.globals.iter().map(qualified).collect();
    all.sort();
    all.truncate(MAX_GLOBALS);
    unsafe_g.sort();
    unsafe_g.truncate(MAX_GLOBALS);
    json!({
        "format": format,
        "truncated": truncated,
        "compressed": compressed,
        "protocol": w.protocol,
        "n_pickles": n_pickles,
        "globals": all,
        "n_opcodes": w.n_ops,
        "unsafe_globals": unsafe_g,
        "verdict": verdict,
        "framework_hint": framework(&w.globals),
    })
}

/// Spec rows from a stored scan (`<repo>#weights.sample`).
pub fn derive(scan: &Value) -> Vec<Out> {
    let mut out = Vec::new();
    if scan
        .get("format")
        .and_then(Value::as_str)
        .is_none_or(|f| f == "unknown")
    {
        return out;
    }
    let mut put = |key: &str, v: Value| out.push(Out::new(key, v, None, "file_header", "hf_config", Raw::Sample, 0.9));
    if let Some(v) = scan.get("verdict").and_then(Value::as_str) {
        put("pickle_verdict", json!(v));
    }
    let bad: Vec<&str> = scan
        .get("unsafe_globals")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(20)
        .collect();
    if !bad.is_empty() {
        put("pickle_unsafe_globals", json!(bad.join(",")));
    }
    if let Some(f) = scan.get("framework_hint").and_then(Value::as_str) {
        put("pickle_framework_hint", json!(f));
    }
    if let Some(t) = scan.get("truncated").and_then(Value::as_bool) {
        put("pickle_truncated", json!(t));
    }
    out
}
