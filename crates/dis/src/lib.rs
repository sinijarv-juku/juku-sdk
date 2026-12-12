//! The 8080 disassembler: an image back into juku-asm's source, one
//! instruction after another from where it is told to start.
//!
//! Instructions are written as the SDK's source is: `lxi h, 012bh`,
//! `call rb.tto`. An undocumented opcode is written as the bytes it is, `db`,
//! with what it does in a comment, so that the source assembles back to the
//! same bytes; so is an instruction cut off by the end of the image.

use std::collections::{HashMap, HashSet};

use juku_i8080::{Data, OPS};
use juku_json::Value;

include!(concat!(env!("OUT_DIR"), "/headers.rs"));

/// The names and values the include file `file` defines, if it is one of
/// those built in: `rombios.inc`, `ekdos.inc`, `ports.inc`.
pub fn built_in(file: &str) -> Option<&'static [(&'static str, i64)]> {
    HEADERS.iter().find(|h| h.0 == file).map(|h| h.1)
}

/// The name the SDK's source includes the include file `file` under, as in
/// `include 'rombios.inc' as rb`: `rb` for `rombios.inc`, `dos` for
/// `ekdos.inc`, `io` for `ports.inc`; none for another file, which is
/// included as it is.
pub fn namespace(file: &str) -> Option<&'static str> {
    match file {
        "rombios.inc" => Some("rb"),
        "ekdos.inc" => Some("dos"),
        "ports.inc" => Some("io"),
        _ => None,
    }
}

/// `name` from the include file `file`, as the source names it: `rb.tto`.
pub fn qualified(file: &str, name: &str) -> String {
    match namespace(file) {
        Some(ns) => format!("{ns}.{name}"),
        None => name.to_string(),
    }
}

/// The line that includes `file`, as the SDK's source writes it.
pub fn include_line(file: &str) -> String {
    match namespace(file) {
        Some(ns) => format!("        include '{file}' as {ns}\n"),
        None => format!("        include '{file}'\n"),
    }
}

/// Names for values: addresses for word operands, ports for IN and OUT.
#[derive(Default)]
pub struct Names {
    /// Each one's name, and whether the source is to define it.
    words: HashMap<u16, (String, bool)>,
    ports: HashMap<u8, String>,
}

impl Names {
    /// Names word operands equal to `value` `name`, an include file's,
    /// unless another name was given for it first.
    pub fn word(&mut self, value: u16, name: &str) {
        self.words.entry(value).or_insert_with(|| (name.to_string(), false));
    }

    /// Names word operands equal to `value` `name`, a program's label, which
    /// the source defines, unless another name was given for it first.
    pub fn label(&mut self, value: u16, name: &str) {
        self.words.entry(value).or_insert_with(|| (name.to_string(), true));
    }

    /// Names addresses by the names of the built-in include file `file`,
    /// as the source names them (`rb.tto`): all but those in upper case
    /// only, constants. False if `file` is not built in.
    pub fn include(&mut self, file: &str) -> bool {
        let Some(names) = built_in(file) else { return false };
        for (name, value) in names {
            if name.chars().any(|c| c.is_ascii_lowercase()) {
                self.word(*value as u16, &qualified(file, name));
            }
        }
        true
    }

    /// Names ports by the names of the SDK's `ports.inc`: `io.t2_1`.
    pub fn ports(&mut self) {
        for (name, value) in built_in("ports.inc").unwrap_or_default() {
            self.port(*value as u8, &qualified("ports.inc", name));
        }
    }

    /// Names addresses by the labels of a program's debug information, as
    /// juku-asm writes it: `text`, its JSON. The labels of its segments are
    /// at the addresses they run at.
    pub fn debug_info(&mut self, text: &str) -> Result<(), String> {
        let bad = || "not juku-asm's debug information".to_string();
        let info = Value::parse(text).map_err(|_| bad())?;
        if info.get("version").as_i64().is_none() || info.get("labels").is_null() {
            return Err(bad());
        }
        let tables = std::iter::once(&info).chain(info.get("segments").as_array());
        for row in tables.flat_map(|t| t.get("labels").as_array()) {
            match (row.as_array().first().and_then(Value::as_str), row.as_array().get(1).and_then(Value::as_i64)) {
                (Some(name), Some(value)) => self.label(value as u16, name),
                _ => return Err(bad()),
            }
        }
        Ok(())
    }

    /// The name of word operands equal to `value`, if the source is to
    /// define it.
    fn own(&self, value: u16) -> Option<&str> {
        self.words.get(&value).filter(|w| w.1).map(|w| w.0.as_str())
    }

    /// Names the port `port` of IN and OUT `name`, unless another name was
    /// given for it first.
    pub fn port(&mut self, port: u8, name: &str) {
        self.ports.entry(port).or_insert_with(|| name.to_string());
    }
}

/// A line of the disassembly.
pub struct Line {
    pub addr: u32,
    pub bytes: Vec<u8>,
    /// A label for the address, when an operand names it.
    pub label: Option<String>,
    /// The word operand, if there is one.
    pub word: Option<u16>,
    /// The instruction, as source: `mvi a, 34h`, or `db 0cbh, 34h, 12h`.
    pub text: String,
    pub comment: Option<String>,
}

/// A number as juku-asm reads it: `34h`, `0ffd9h`.
pub fn hex(v: u32, digits: usize) -> String {
    let text = format!("{v:0digits$x}h");
    if text.starts_with(|c: char| c.is_ascii_alphabetic()) { format!("0{text}") } else { text }
}

/// The label of address `addr`: a program's own name for it, else
/// `l0103`.
fn label(addr: u32, names: &Names) -> String {
    names.own(addr as u16).map_or_else(|| format!("l{addr:04x}"), str::to_string)
}

/// Disassembles `image`, whose first byte is at `base`, from `start` up to
/// `end` (not included; an instruction that starts before it is whole).
/// With `labels`, a word operand that is the address of one of the
/// instructions is written as that instruction's label: a program's own
/// name for it, else `l0103`.
pub fn disassemble(image: &[u8], base: u32, start: u32, end: u32, names: &Names, labels: bool) -> Vec<Line> {
    let byte = |a: u32| a.checked_sub(base).and_then(|i| image.get(i as usize)).copied();
    let mut lines = Vec::new();
    let mut at = start;
    while at < end {
        let Some(code) = byte(at) else { break };
        let op = &OPS[code as usize];
        let bytes: Vec<u8> = (at..at + op.size() as u32).map_while(byte).collect();
        lines.push(Line { addr: at, bytes, label: None, word: None, text: String::new(), comment: None });
        at += op.size() as u32;
    }
    let starts: HashSet<u32> = lines.iter().map(|l| l.addr).collect();
    let mut targets = HashSet::new();
    for line in &mut lines {
        let op = &OPS[line.bytes[0] as usize];
        let data = match (op.data, &line.bytes[..]) {
            (Data::Byte, [_, b]) => {
                let name = if matches!(op.mnemonic, "IN" | "OUT") { names.ports.get(b) } else { None };
                Some(name.cloned().unwrap_or_else(|| hex(*b as u32, 2)))
            }
            (Data::Word, [_, lo, hi]) => {
                let v = u16::from_le_bytes([*lo, *hi]);
                line.word = Some(v);
                Some(if labels && starts.contains(&(v as u32)) {
                    targets.insert(v as u32);
                    label(v as u32, names)
                } else {
                    names.words.get(&v).map_or_else(|| hex(v as u32, 4), |w| w.0.clone())
                })
            }
            (Data::None, _) => None,
            _ => {
                line.text = db(&line.bytes);
                line.comment = Some("cut off by the end of the image".to_string());
                continue;
            }
        };
        let mut operands: Vec<String> = op.regs[..op.reg_count()].iter().map(|r| r.to_ascii_lowercase()).collect();
        operands.extend(data);
        let mut text = op.mnemonic.to_ascii_lowercase();
        if !operands.is_empty() {
            text = format!("{text} {}", operands.join(", "));
        }
        if op.documented {
            line.text = text;
        } else {
            line.text = db(&line.bytes);
            line.comment = Some(format!("undocumented: {text}"));
            line.word = None;
        }
    }
    for line in &mut lines {
        if targets.contains(&line.addr) {
            line.label = Some(label(line.addr, names));
        }
    }
    lines
}

fn db(bytes: &[u8]) -> String {
    format!("db {}", bytes.iter().map(|&b| hex(b as u32, 2)).collect::<Vec<_>>().join(", "))
}

/// The lines as a listing: each one's address and bytes, then the
/// instruction.
pub fn listing(lines: &[Line]) -> String {
    let mut out = String::new();
    for l in lines {
        let bytes = l.bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ");
        let mut text = format!("{:04X}  {bytes:9} {}", l.addr, l.text);
        if let Some(c) = &l.comment {
            text = format!("{text:32} ; {c}");
        }
        out += text.trim_end();
        out.push('\n');
    }
    out
}

/// The `equ` lines that define a program's names the lines use but do not
/// label, for their source: `print equ 0121h`.
pub fn definitions(lines: &[Line], names: &Names) -> String {
    // By value, as a table of every address: no sort.
    let mut used = vec![false; 0x10000];
    for v in lines.iter().filter_map(|l| l.word) {
        used[v as usize] = true;
    }
    for l in lines.iter().filter(|l| l.label.is_some()) {
        used[l.addr as usize] = false;
    }
    (0..0x10000u32).filter(|&v| used[v as usize]).filter_map(|v| names.own(v as u16).map(|name| format!("{name} equ {}\n", hex(v, 4)))).collect()
}

/// The lines as source juku-asm assembles back to the same bytes, after
/// `head`: comments, `include` lines, definitions.
pub fn source(lines: &[Line], head: &str) -> String {
    let mut out = head.to_string();
    if let Some(first) = lines.first() {
        out += &format!("        org {}\n\n", hex(first.addr, 4));
    }
    for l in lines {
        let label = l.label.as_ref().map(|n| format!("{n}:")).unwrap_or_default();
        let mut text = format!("{label:7} {}", l.text);
        if let Some(c) = &l.comment {
            text = format!("{text:31} ; {c}");
        }
        out += text.trim_end();
        out.push('\n');
    }
    out
}
