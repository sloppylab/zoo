use serde_json::json;

use super::*;

fn zip_entry(name: &str, data: &[u8]) -> Vec<u8> {
    let mut z = b"PK\x03\x04".to_vec();
    z.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // version, flags, method 0, time, date, crc
    z.extend((data.len() as u32).to_le_bytes());
    z.extend((data.len() as u32).to_le_bytes());
    z.extend((name.len() as u16).to_le_bytes());
    z.extend([0, 0]);
    z.extend(name.as_bytes());
    z.extend(data);
    z
}

const OS_SYSTEM: &[u8] = b"\x80\x02cos\nsystem\nq\x00X\x04\x00\x00\x00echoq\x01\x85q\x02Rq\x03.";

#[test]
fn protocol_2_ordered_dict_is_safe() {
    let s = scan(b"\x80\x02ccollections\nOrderedDict\nq\x00)Rq\x01}q\x02b.");
    assert_eq!(s["format"], json!("legacy"));
    assert_eq!(s["protocol"], json!(2));
    assert_eq!(s["globals"], json!(["collections.OrderedDict"]));
    assert_eq!(s["n_opcodes"], json!(10));
    assert_eq!(s["unsafe_globals"], json!([]));
    assert_eq!(s["verdict"], json!("safe"));
    assert_eq!(s["truncated"], json!(false));
}

#[test]
fn os_system_is_dangerous() {
    let s = scan(OS_SYSTEM);
    assert_eq!(s["globals"], json!(["os.system"]));
    assert_eq!(s["unsafe_globals"], json!(["os.system"]));
    assert_eq!(s["verdict"], json!("dangerous"));
}

#[test]
fn protocol_4_stack_global_reads_memoized_strings() {
    let s = scan(b"\x80\x04\x95\x20\x00\x00\x00\x00\x00\x00\x00\x8c\x05posix\x94\x8c\x06system\x94\x93.");
    assert_eq!(s["globals"], json!(["posix.system"]));
    assert_eq!(s["verdict"], json!("dangerous"));
    assert_eq!(s["protocol"], json!(4));
    // second use through BINGET of the memoized names
    let s = scan(b"\x80\x04\x8c\x02os\x94\x8c\x06system\x94\x930h\x00h\x01\x93.");
    assert_eq!(s["globals"], json!(["os.system"]));
}

#[test]
fn builtins_eval_is_dangerous_but_builtins_set_is_allowed() {
    let s = scan(b"\x80\x02c__builtin__\neval\nq\x00.");
    assert_eq!(s["verdict"], json!("dangerous"));
    let s = scan(b"\x80\x02cbuiltins\nset\nq\x00.");
    assert_eq!(s["verdict"], json!("safe"));
}

#[test]
fn unknown_imports_are_suspicious_and_framework_is_hinted() {
    let s = scan(b"\x80\x02ctransformers.trainer\nTrainingArguments\nq\x00.");
    assert_eq!(s["verdict"], json!("suspicious"));
    assert_eq!(s["framework_hint"], json!("transformers"));
    let s = scan(b"\x80\x02ctorch._utils\n_rebuild_tensor_v2\nq\x00.");
    assert_eq!(s["verdict"], json!("safe"));
    assert_eq!(s["framework_hint"], json!(null));
    let s = scan(b"\x80\x02ctorch\nload\nq\x00.");
    assert_eq!(s["verdict"], json!("suspicious"));
}

#[test]
fn truncated_pickles_stop_cleanly() {
    let s = scan(b"\x80\x02ccollections\nOrderedDict\nq\x00)R");
    assert_eq!(s["truncated"], json!(true));
    assert_eq!(s["globals"], json!(["collections.OrderedDict"]));
    assert_eq!(s["verdict"], json!("safe"));
    let s = scan(b"\x80\x02cos\nsys");
    assert_eq!(s["truncated"], json!(true));
    assert_eq!(s["globals"], json!([]));
}

#[test]
fn unknown_opcode_before_stop_is_suspicious() {
    let s = scan(b"\x80\x02\xff");
    assert_eq!(s["truncated"], json!(false));
    assert_eq!(s["verdict"], json!("suspicious"));
}

#[test]
fn zip_wrapper_is_unwrapped() {
    let mut z = zip_entry("archive/version", b"3\n");
    z.extend(zip_entry("archive/data.pkl", OS_SYSTEM));
    let s = scan(&z);
    assert_eq!(s["format"], json!("zip"));
    assert_eq!(s["globals"], json!(["os.system"]));
    assert_eq!(s["verdict"], json!("dangerous"));
    assert_eq!(s["truncated"], json!(false));
    // cut inside the entry
    let s = scan(&z[..z.len() - 8]);
    assert_eq!(s["truncated"], json!(true));
    assert_eq!(s["globals"], json!(["os.system"]));
    // cut before the entry
    let s = scan(&z[..40]);
    assert_eq!(s["truncated"], json!(true));
    assert_eq!(s["verdict"], json!("safe"));
}

#[test]
fn other_bytes_are_not_a_pickle_and_give_no_rows() {
    let s = scan(b"<html>not found</html>");
    assert_eq!(s["format"], json!("unknown"));
    assert!(derive(&s).is_empty());
}

#[test]
fn derive_emits_the_scan_rows() {
    let o = derive(&scan(OS_SYSTEM));
    let get = |k: &str| o.iter().find(|x| x.key == k).map(|x| x.value.clone());
    assert_eq!(get("pickle_verdict"), Some(json!("dangerous")));
    assert_eq!(get("pickle_unsafe_globals"), Some(json!("os.system")));
    assert_eq!(get("pickle_truncated"), Some(json!(false)));
    assert_eq!(get("pickle_framework_hint"), None);
}
