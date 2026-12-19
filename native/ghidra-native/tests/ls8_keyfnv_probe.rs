//! LS-8 M1 diagnostic: compare the Java index-key dump with the kernel's raw index keys on
//! the same `.gbf`, and say whether a keyfnv mismatch is *order*, *encoding*, or
//! *comparison rule* — instead of guessing.
//!
//! Inputs (environment):
//! * `LS8_KEYFNV_DB` — database to read. Without it the probe prints a skip and returns.
//! * `LS8_KEYFNV_JAVA` — file written by `db.Ls8IndexKeyfnvProbeTest` (optional; when absent
//!   only the native keys are dumped).
//! * `LS8_KEYFNV_TABLES` — comma-separated `Table#column` list.
//! * `LS8_KEYFNV_REQUIRE` — `1` makes a missing database a failure, so CI cannot pass on a
//!   skip.
//!
//! Per table the verdict is, in this order:
//! * `MATCH` — raw bytes and order identical;
//! * `ENCODING` — order and logical keys identical once the *stored* encoding is accounted
//!   for (the Java probe's `key1` is produced by `db.IndexField.write`, so it carries the
//!   4-byte length prefix of a variable-length value and the 64-byte truncation); the
//!   current oracle (`key0`) is `getBinaryData()+primaryKey`, which omits both;
//! * `ORDER` — the same raw keys in a different order (a comparison-rule difference shows up
//!   here, because this scan is unbounded and follows the leaf chain, so the only way it
//!   reorders is if the two sides disagree about the order of the same keys);
//! * `KEY_BYTES_DIFFER` — neither: the key bytes themselves differ by more than the stored
//!   encoding (a stale index entry, or a value the primary row no longer matches);
//! * `EMPTY` — one side has no rows; an empty table proves nothing and is never `MATCH`.
//!
//! Run:
//! `LS8_KEYFNV_DB=... LS8_KEYFNV_JAVA=... LS8_KEYFNV_REQUIRE=1 \
//!  cargo test --test ls8_keyfnv_probe -- --nocapture`

use std::collections::{BTreeMap, HashMap};
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use ghidra_native::db::native_reader::{Database, TableMeta};

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
const PROBE_KEYS: usize = 16;

/// The six M1 mismatches (all IndexField(String,Long)), a seventh 0x34 table that the M1
/// table set may not include (`Symbols#9`, the rule-control), and two 0x33 controls.
const DEFAULT_TABLES: &str = "Symbols#0,Symbols#10,Fragment Table0#0,Module Table0#0,Trees#0,\
                              Bookmarks0#1,Symbols#9,Relocations#0,Comment History#0";

#[derive(Default)]
struct JavaTable {
    count: usize,
    key_type: u8,
    root: i32,
    fields: String,
    keyfnv0: u64,
    keyfnv1: u64,
    keys0: BTreeMap<usize, Vec<u8>>,
    keys1: BTreeMap<usize, Vec<u8>>,
}

fn fnv(mut state: u64, bytes: &[u8]) -> u64 {
    for &byte in bytes {
        state ^= u64::from(byte);
        state = state.wrapping_mul(FNV_PRIME);
    }
    state
}

fn fnv_keys(keys: &[Vec<u8>]) -> u64 {
    keys.iter().fold(FNV_OFFSET, |state, key| fnv(state, key))
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn csv(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::from("-");
    }
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn decode_hex(text: &str) -> Result<Vec<u8>, String> {
    if text.len() % 2 != 0 {
        return Err(format!("odd hex length: {text}"));
    }
    let raw = text.as_bytes();
    let mut out = Vec::with_capacity(raw.len() / 2);
    for pair in raw.chunks(2) {
        let hi = (pair[0] as char)
            .to_digit(16)
            .ok_or_else(|| format!("bad hex: {text}"))?;
        let lo = (pair[1] as char)
            .to_digit(16)
            .ok_or_else(|| format!("bad hex: {text}"))?;
        out.push(((hi << 4) | lo) as u8);
    }
    Ok(out)
}

fn parse_java(text: &str) -> Result<BTreeMap<String, JavaTable>, String> {
    let mut out: BTreeMap<String, JavaTable> = BTreeMap::new();
    for (line_no, line) in text.lines().enumerate() {
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        let tag = fields[0];
        if tag != "JAVA" && tag != "JAVAKEY0" && tag != "JAVAKEY1" {
            continue;
        }
        let spec = *fields
            .get(1)
            .ok_or_else(|| format!("line {}: no table name", line_no + 1))?;
        if tag == "JAVA" {
            let mut table = JavaTable {
                key_type: 0xff,
                ..Default::default()
            };
            for field in &fields[2..] {
                let (key, value) = field
                    .split_once('=')
                    .ok_or_else(|| format!("line {}: bad field {field}", line_no + 1))?;
                match key {
                    "count" => {
                        table.count = value
                            .parse()
                            .map_err(|_| format!("line {}: bad count", line_no + 1))?
                    }
                    "keytype" => {
                        table.key_type = u8::from_str_radix(value.trim_start_matches("0x"), 16)
                            .map_err(|_| format!("line {}: bad keytype", line_no + 1))?
                    }
                    "root" => {
                        table.root = value
                            .parse()
                            .map_err(|_| format!("line {}: bad root", line_no + 1))?
                    }
                    "fields" => table.fields = String::from(value),
                    "keyfnv0" => {
                        table.keyfnv0 = u64::from_str_radix(value, 16)
                            .map_err(|_| format!("line {}: bad keyfnv0", line_no + 1))?
                    }
                    "keyfnv1" => {
                        table.keyfnv1 = u64::from_str_radix(value, 16)
                            .map_err(|_| format!("line {}: bad keyfnv1", line_no + 1))?
                    }
                    _ => {}
                }
            }
            out.insert(String::from(spec), table);
        } else {
            let index: usize = fields
                .get(2)
                .ok_or_else(|| format!("line {}: no key index", line_no + 1))?
                .parse()
                .map_err(|_| format!("line {}: bad key index", line_no + 1))?;
            let key = decode_hex(
                fields
                    .get(3)
                    .ok_or_else(|| format!("line {}: no key hex", line_no + 1))?,
            )?;
            let table = out.entry(String::from(spec)).or_default();
            if tag == "JAVAKEY0" {
                table.keys0.insert(index, key);
            } else {
                table.keys1.insert(index, key);
            }
        }
    }
    Ok(out)
}

/// Rebuild `[i32 length][value][primary key]` from the Java oracle bytes
/// (`value + primary key`), the stored `IndexField` layout the kernel returns.
fn add_prefix(key: &[u8], pk_len: usize) -> Option<Vec<u8>> {
    let value_len = key.len().checked_sub(pk_len)?;
    let mut out = Vec::with_capacity(key.len() + 4);
    out.extend_from_slice(&(value_len as i32).to_be_bytes());
    out.extend_from_slice(key);
    Some(out)
}

/// `value + primary key` from the stored `[i32 length][value][primary key]` bytes.
fn strip_prefix(key: &[u8]) -> Option<Vec<u8>> {
    let raw = key.get(0..4)?;
    let length = i32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]);
    if length < 0 {
        return key.get(4..).map(<[u8]>::to_vec);
    }
    let end = 4usize.checked_add(length as usize)?;
    if end > key.len() {
        return None;
    }
    let mut out = Vec::with_capacity(key.len() - 4);
    out.extend_from_slice(&key[4..end]);
    out.extend_from_slice(&key[end..]);
    Some(out)
}

fn seq_equal(left: &[Vec<u8>], right: &[Vec<u8>]) -> bool {
    left.len() == right.len() && left.iter().zip(right.iter()).all(|(a, b)| a == b)
}

fn first_div(left: &[Vec<u8>], right: &[Vec<u8>]) -> Option<usize> {
    (0..left.len().max(right.len())).find(|&index| left.get(index) != right.get(index))
}

fn multiset_equal(left: &[Vec<u8>], right: &[Vec<u8>]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut counts: HashMap<&[u8], isize> = HashMap::new();
    for key in left {
        *counts.entry(key.as_slice()).or_default() += 1;
    }
    for key in right {
        *counts.entry(key.as_slice()).or_default() -= 1;
    }
    counts.values().all(|count| *count == 0)
}

fn sorted_equal(left: &[Vec<u8>], right: &[Vec<u8>]) -> bool {
    let mut left = left.to_vec();
    let mut right = right.to_vec();
    left.sort();
    right.sort();
    left == right
}

fn ordered(keys: &BTreeMap<usize, Vec<u8>>, count: usize) -> Option<Vec<Vec<u8>>> {
    (0..count).map(|index| keys.get(&index).cloned()).collect()
}

fn fmt_index(index: Option<usize>) -> String {
    index.map_or_else(|| String::from("-"), |value| value.to_string())
}

/// Human-readable decode of one index key, including the sign of every long component.
fn decode(key_type: u8, key: &[u8]) -> String {
    let indexed = key_type & 0x0f;
    if indexed == 4 || indexed == 5 {
        if let Some(stripped) = strip_prefix(key) {
            if stripped.len() >= 8 {
                let split = stripped.len() - 8;
                let pk = i64::from_be_bytes(stripped[split..].try_into().unwrap());
                let text = String::from_utf8_lossy(&stripped[..split]);
                return format!("value=\"{text}\" pk={pk}");
            }
        }
        return format!("undecodable={}", hex(key));
    }
    match (key_type, key.len()) {
        (0x33, 16) => {
            let value = i64::from_be_bytes(key[0..8].try_into().unwrap());
            let pk = i64::from_be_bytes(key[8..16].try_into().unwrap());
            format!("value={value} pk={pk}")
        }
        (0x30 | 0x80, 9) => {
            let value = key[0] as i8;
            let pk = i64::from_be_bytes(key[1..9].try_into().unwrap());
            format!("value={value} pk={pk}")
        }
        (0x03, 8) => format!("value={}", i64::from_be_bytes(key.try_into().unwrap())),
        _ => hex(key),
    }
}

fn probe_one(
    database: &Database,
    metas: &[TableMeta],
    spec: &str,
    java: Option<&JavaTable>,
) -> Result<&'static str, String> {
    let (name, _) = spec
        .rsplit_once('#')
        .ok_or_else(|| format!("{spec}: expected Table#column"))?;
    let meta = metas
        .iter()
        .find(|meta| meta.label() == spec)
        .ok_or_else(|| format!("{spec}: the master table has no such index"))?;
    let rows = database.rows_raw(meta)?;
    let native: Vec<Vec<u8>> = rows.into_iter().map(|(key, _)| key).collect();
    let primary = metas
        .iter()
        .find(|meta| meta.name == name && meta.indexed_column < 0);

    println!(
        "PROBE\t{spec}\tnative_count={}\tjava_count={}\tnative_keytype=0x{:02x}\
         \tjava_keytype={}\tnative_root={}\tjava_root={}\tnative_fields={}\tjava_fields={}\
         \tprimary_fields={}\tnative_keyfnv={:016x}",
        native.len(),
        java.map_or_else(|| String::from("-"), |table| table.count.to_string()),
        meta.key_type,
        java.map_or_else(|| String::from("-"), |table| format!("0x{:02x}", table.key_type)),
        meta.root_buffer_id,
        java.map_or_else(|| String::from("-"), |table| table.root.to_string()),
        csv(&meta.field_types),
        java.map_or_else(|| String::from("-"), |table| table.fields.clone()),
        csv(primary.map_or(&[] as &[u8], |meta| meta.field_types.as_slice())),
        fnv_keys(&native)
    );

    for (index, key) in native.iter().take(PROBE_KEYS).enumerate() {
        println!("NATIVEKEY\t{spec}\t{index}\t{}", hex(key));
    }

    let Some(java) = java else {
        println!("VERDICT\t{spec}\tNO_JAVA_DUMP");
        return Ok("no_java");
    };
    for index in 0..PROBE_KEYS {
        if let Some(key) = java.keys0.get(&index) {
            println!("JAVAKEY0\t{spec}\t{index}\t{}", hex(key));
        }
        if let Some(key) = java.keys1.get(&index) {
            println!("JAVAKEY1\t{spec}\t{index}\t{}", hex(key));
        }
    }

    let (Some(java0), Some(java1)) = (
        ordered(&java.keys0, java.count),
        ordered(&java.keys1, java.count),
    ) else {
        println!(
            "VERDICT\t{spec}\tJAVA_KEYS_INCOMPLETE\tjava_count={}\tjava_key0_lines={}\
             \tjava_key1_lines={}",
            java.count,
            java.keys0.len(),
            java.keys1.len()
        );
        return Ok("incomplete");
    };

    if native.is_empty() || java0.is_empty() {
        // An empty table proves nothing (the same rule compare_digest enforces), so it must
        // not be reported as MATCH.
        println!(
            "VERDICT\t{spec}\tEMPTY\tjava_count={}\tnative_count={}",
            java.count,
            native.len()
        );
        return Ok("empty");
    }
    let seq0 = seq_equal(&java0, &native);
    let seq1 = seq_equal(&java1, &native);
    let stripped: Option<Vec<Vec<u8>>> = native.iter().map(|key| strip_prefix(key)).collect();
    let seq_strip = stripped
        .as_ref()
        .map(|keys| seq_equal(&java0, keys))
        .unwrap_or(false);
    let multiset = multiset_equal(&java0, &native);
    let sorted = sorted_equal(&java0, &native);
    let div0 = first_div(&java0, &native);
    let div1 = first_div(&java1, &native);
    let div_strip = stripped
        .as_ref()
        .and_then(|keys| first_div(&java0, keys));

    println!(
        "CMP\t{spec}\tcount_equal={}\tjava_count={}\tnative_count={}\tseq0={}\tseq1={}\
         \tseq_strip={}\tmultiset_raw={}\tsorted_raw={}\tfirst_div0={}\tfirst_div1={}\
         \tfirst_div_strip={}",
        java0.len() == native.len(),
        java0.len(),
        native.len(),
        seq0,
        seq1,
        seq_strip,
        multiset,
        sorted,
        fmt_index(div0),
        fmt_index(div1),
        fmt_index(div_strip)
    );

    if let Some(index) = div0 {
        if let (Some(left), Some(right)) = (java0.get(index), native.get(index)) {
            println!(
                "DIV0\t{spec}\t{index}\tjava={}\tnative={}\tjava_native_prefix={}",
                hex(left),
                hex(right),
                if meta.key_type & 0x0f == 4 || meta.key_type & 0x0f == 5 {
                    add_prefix(left, 8)
                        .map_or_else(|| String::from("-"), |key| hex(&key))
                } else {
                    String::from("-")
                }
            );
        }
    }
    if let Some(index) = div1 {
        if let (Some(left), Some(right)) = (java1.get(index), native.get(index)) {
            println!(
                "DIV1\t{spec}\t{index}\tjava={}\tnative={}",
                hex(left),
                hex(right)
            );
        }
    }
    if let Some(index) = div_strip {
        if let (Some(left), Some(right)) =
            (java0.get(index), stripped.as_ref().and_then(|keys| keys.get(index)))
        {
            println!(
                "DIV_STRIP\t{spec}\t{index}\tjava={}\tnative_stripped={}",
                hex(left),
                hex(right)
            );
        }
    }

    for index in 0..PROBE_KEYS.min(native.len()).min(java1.len()) {
        println!(
            "DECODE\t{spec}\t{index}\tjava={}\tnative={}",
            decode(meta.key_type, &java1[index]),
            decode(meta.key_type, &native[index])
        );
    }

    let verdict = if seq0 {
        "MATCH"
    } else if seq1 || seq_strip {
        "ENCODING"
    } else if multiset {
        "ORDER"
    } else {
        "KEY_BYTES_DIFFER"
    };
    println!(
        "VERDICT\t{spec}\t{verdict}\tjava_count={}\tnative_count={}\tjava_keyfnv0={:016x}\
         \tjava_keyfnv1={:016x}\tnative_keyfnv={:016x}",
        java.count,
        native.len(),
        java.keyfnv0,
        java.keyfnv1,
        fnv_keys(&native)
    );
    Ok(verdict)
}

#[test]
fn ls8_keyfnv_probe() {
    let required = env::var("LS8_KEYFNV_REQUIRE").map(|value| value == "1").unwrap_or(false);
    let db_path = match env::var("LS8_KEYFNV_DB") {
        Ok(value) if !value.is_empty() => value,
        _ => {
            if required {
                panic!("LS8_KEYFNV_REQUIRE=1 but LS8_KEYFNV_DB is not set");
            }
            eprintln!("LS8_KEYFNV_DB not set: LS-8 keyfnv probe skipped");
            return;
        }
    };
    let tables =
        env::var("LS8_KEYFNV_TABLES").unwrap_or_else(|_| String::from(DEFAULT_TABLES));
    let java_path = env::var("LS8_KEYFNV_JAVA")
        .ok()
        .filter(|value| !value.is_empty());

    let java = match &java_path {
        Some(path) => {
            let text =
                fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
            parse_java(&text).unwrap_or_else(|e| panic!("cannot parse {path}: {e}"))
        }
        None => {
            eprintln!("LS8_KEYFNV_JAVA not set: native keys only, no comparison");
            BTreeMap::new()
        }
    };

    let database = Database::open(&PathBuf::from(&db_path))
        .unwrap_or_else(|e| panic!("cannot open {db_path}: {e}"));
    let metas = database
        .master()
        .unwrap_or_else(|e| panic!("cannot read the master table: {e}"));

    let mut total = 0usize;
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for spec in tables.split(',').map(str::trim).filter(|spec| !spec.is_empty()) {
        total += 1;
        match probe_one(&database, &metas, spec, java.get(spec)) {
            Ok(verdict) => *counts.entry(verdict).or_default() += 1,
            Err(error) => {
                println!("ERROR\t{spec}\t{error}");
                *counts.entry("error").or_default() += 1;
            }
        }
    }

    println!(
        "SUMMARY\ttables={total}\tmatch={}\tencoding={}\torder={}\
         \tkey_bytes_differ={}\tempty={}\tno_java={}\tincomplete={}\terror={}",
        counts.get("MATCH").copied().unwrap_or(0),
        counts.get("ENCODING").copied().unwrap_or(0),
        counts.get("ORDER").copied().unwrap_or(0),
        counts.get("KEY_BYTES_DIFFER").copied().unwrap_or(0),
        counts.get("empty").copied().unwrap_or(0),
        counts.get("no_java").copied().unwrap_or(0),
        counts.get("incomplete").copied().unwrap_or(0),
        counts.get("error").copied().unwrap_or(0)
    );
}
