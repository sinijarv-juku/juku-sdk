//! The files written beside the image: the listing, the symbols and the
//! debug information.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::path::Path;

use crate::asm::{Kind, Program, Span, SymbolKind};
use crate::{path, sort};

impl Program {
    /// The listing: each line's address, its first four bytes and, for an
    /// instruction, its cycle count, then the line as written: lines joined
    /// with `\` each on a row of its own, with nothing before it but the
    /// first.
    pub fn listing(&self) -> String {
        let mut out = String::new();
        for l in &self.listing {
            let head = l.addr.map(|a| format!("{a:04X}")).unwrap_or_default();
            let mut hexes = l.bytes.iter().take(4).map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ");
            if l.bytes.len() > 4 {
                hexes.push_str(" …");
            }
            if l.dropped {
                hexes = "(left out)".to_string();
            }
            let cycles = l.cycles.map(|c| c.to_string()).unwrap_or_default();
            let mut rows = l.raw.split('\n');
            _ = writeln!(out, "{head:4}  {hexes:14} {cycles:>3}  {}", rows.next().unwrap_or(""));
            for row in rows {
                _ = writeln!(out, "{:26}{row}", "");
            }
        }
        out
    }

    /// Every label, EQU and struct's field as `name 1234`, in hex, in order
    /// of name: not a macro expansion's own, or a SET.
    pub fn symbols(&self) -> String {
        let mut out = String::new();
        for (name, v) in self.shown() {
            _ = writeln!(out, "{name} {:04X}", v & 0xFFFF);
        }
        out
    }

    /// The symbols the outputs show.
    fn shown(&self) -> impl Iterator<Item = (&String, &i64)> {
        self.symbols.iter().filter(|(name, _)| !name.contains('#') && self.kinds.get(*name) != Some(&SymbolKind::Set))
    }

    /// The debug information (the SDK's docs/asm.md, Outputs), in JSON, to
    /// be written to `dbg`, for the image written to `image`. Paths are
    /// relative to the file's folder.
    ///
    /// `lines` has a row for each run of code from one file with no gap: its
    /// address, file and first line, the first line's length in bytes, then
    /// for each line after it how many lines on it is and its length. `data`
    /// is the ranges DB, DW, DS, ALIGN and INCBIN made. A label on a line of
    /// data, or on memory reserved in BSS, has the size of that line as a
    /// third field: what a watchpoint on it watches. Those are the program's
    /// own segment's; `segments` has each other one's name, kind, where it
    /// runs, where its bytes are in the image and how many they are, and
    /// its own `lines`, `data` and `labels`.
    pub fn debug_info(&self, dbg: &Path, image: &Path) -> String {
        let folder = path::absolute(dbg).parent().map(Path::to_path_buf).unwrap_or_default();
        let mut spans: Vec<_> = self.spans.iter().collect();
        sort::sort_by(&mut spans, |a, b| (a.segment, a.addr, a.len, &*a.path, a.line, a.kind).cmp(&(b.segment, b.addr, b.len, &*b.path, b.line, b.kind)));

        let mut files: Vec<String> = Vec::new();
        let mut file_of: HashMap<&str, i64> = HashMap::new();
        for s in spans.iter().filter(|s| s.kind == Kind::Code) {
            file_of.entry(&s.path).or_insert_with(|| {
                let name = path::portable(Path::new(&*s.path), &folder);
                (files.iter().position(|n| *n == name).unwrap_or_else(|| {
                    files.push(name);
                    files.len() - 1
                })) as i64
            });
        }

        let mut symbols: Vec<_> = self.shown().map(|(name, v)| (v & 0xFFFF, name)).collect();
        sort::sort(&mut symbols);
        let equs: Vec<String> = symbols
            .iter()
            .filter(|(_, name)| matches!(self.kinds[*name], SymbolKind::Equ | SymbolKind::Field))
            .map(|(v, name)| format!("[{},{v}]", json_string(name)))
            .collect();
        let tables = |segment: usize, indent: &str| {
            let spans: Vec<&&Span> = spans.iter().filter(|s| s.segment == segment).collect();
            let labels: Vec<(i64, &String)> = symbols
                .iter()
                .filter(|(_, name)| self.kinds[*name] == SymbolKind::Label && self.label_segments.get(*name).copied().unwrap_or(0) == segment)
                .map(|&(v, name)| (v, name))
                .collect();
            let reserved = self.reserved.iter().filter(|r| r.2 == segment).map(|r| (r.0, r.1));
            let (lines, data, labels) = self.tables(&spans, reserved, &labels, &file_of);
            let rows = |rows: &[String]| table(rows, indent);
            format!(
                "{indent}\"lines\": {},\n{indent}\"data\": [{}],\n{indent}\"labels\": {}",
                rows(&lines),
                data.join(","),
                rows(&labels)
            )
        };

        let segments: Vec<String> = self
            .segments
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let head = format!(
                    "      \"name\": {},\n      \"kind\": {},\n      \"start\": {},\n      \"load\": {},\n      \"size\": {},",
                    json_string(&s.name),
                    json_string(s.kind.text()),
                    s.start,
                    s.load,
                    s.size
                );
                format!("{{\n{head}\n{}\n    }}", tables(i + 1, "      "))
            })
            .collect();
        let files: Vec<_> = files.iter().map(|f| json_string(f)).collect();
        let mut out = String::new();
        out.push_str("{\n");
        out.push_str("  \"version\": 3,\n");
        _ = writeln!(out, "  \"image\": {},", json_string(&path::portable(image, &folder)));
        _ = writeln!(out, "  \"load\": {},", self.load);
        _ = writeln!(out, "  \"size\": {},", self.image.len());
        _ = writeln!(out, "  \"entry\": {},", self.load);
        _ = writeln!(out, "  \"files\": [{}],", files.join(", "));
        _ = writeln!(out, "{},", tables(0, "  "));
        _ = writeln!(out, "  \"equs\": {},", table(&equs, "  "));
        _ = writeln!(out, "  \"segments\": {}", table(&segments, "  "));
        out.push_str("}\n");
        out
    }

    /// The rows of `lines`, `data` and `labels` for the code and data
    /// `spans`, sorted by address, the memory `reserved` in BSS and the
    /// `labels`, of one segment.
    fn tables(
        &self,
        spans: &[&&Span],
        reserved: impl Iterator<Item = (i64, i64)>,
        labels: &[(i64, &String)],
        file_of: &HashMap<&str, i64>,
    ) -> (Vec<String>, Vec<String>, Vec<String>) {
        let mut blocks: Vec<Vec<i64>> = Vec::new();
        let (mut end, mut last) = (0, 0);
        for s in spans.iter().filter(|s| s.kind == Kind::Code) {
            let f = file_of[&*s.path];
            let line = s.line as i64;
            match blocks.last_mut() {
                Some(b) if s.addr == end && f == b[1] && line >= last => b.extend([line - last, s.len]),
                _ => blocks.push(vec![s.addr, f, line, s.len]),
            }
            (end, last) = (s.addr + s.len, line);
        }

        let mut data: Vec<[i64; 2]> = Vec::new();
        for s in spans.iter().filter(|s| s.kind == Kind::Data) {
            match data.last_mut() {
                Some(d) if d[0] + d[1] == s.addr => d[1] += s.len,
                _ => data.push([s.addr, s.len]),
            }
        }

        let code_at: HashSet<i64> = spans.iter().filter(|s| s.kind == Kind::Code).map(|s| s.addr).collect();
        let mut sizes = HashMap::new();
        let data_spans = spans.iter().filter(|s| s.kind == Kind::Data).map(|s| (s.addr, s.len));
        for (a, n) in data_spans.chain(reserved) {
            sizes.entry(a).or_insert(n);
        }
        let labels = labels
            .iter()
            .map(|&(v, name)| {
                let quoted = json_string(name);
                match self.sizes.get(name).or_else(|| sizes.get(&v).filter(|_| !code_at.contains(&v))) {
                    Some(n) => format!("[{quoted},{v},{n}]"),
                    None => format!("[{quoted},{v}]"),
                }
            })
            .collect();
        let numbers = |row: &[i64]| row.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        let blocks = blocks.iter().map(|b| format!("[{}]", numbers(b))).collect();
        let data = data.iter().map(|d| format!("[{}]", numbers(d))).collect();
        (blocks, data, labels)
    }
}

/// A JSON array with a row on each line, the array's key indented by
/// `indent`.
fn table(rows: &[String], indent: &str) -> String {
    if rows.is_empty() {
        return "[]".to_string();
    }
    let rows: Vec<_> = rows.iter().map(|r| format!("{indent}  {r}")).collect();
    format!("[\n{}\n{indent}]", rows.join(",\n"))
}

/// A JSON string, in ASCII.
fn json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            c => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    _ = write!(out, "\\u{unit:04x}");
                }
            }
        }
    }
    out.push('"');
    out
}
