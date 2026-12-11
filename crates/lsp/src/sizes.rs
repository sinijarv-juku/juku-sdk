//! What hovers say about memory: how far an `assert` is from failing, how
//! many bytes a label has, where a segment and a section are, and what a
//! line places.

use std::path::{Path, PathBuf};

use juku_asm::{Layout, NameKind};

use crate::names::{Def, Names};
use crate::navigate::{At, Query, hex_digits};

/// The sections, as the source writes them, in the order of `section`.
pub(crate) const SECTIONS: [&str; 4] = ["code", "const", "data", "bss"];

impl<'a> Query<'a> {
    /// The programs that have line `line` of `path`, the main files in
    /// order.
    fn programs_with(&self, path: &Path) -> Vec<&'a Names> {
        let mut mains: Vec<(&PathBuf, &Names)> = self.project.names.iter().collect();
        crate::text::sort_by(&mut mains, |a, b| a.0.cmp(b.0));
        mains.into_iter().filter(|(_, n)| n.placed.iter().any(|p| p.path == path) || n.defs.iter().any(|d| d.path == path)).map(|(_, n)| n).collect()
    }

    /// An `assert`'s hover: whether it holds, its sides, and how far they
    /// are from making it fail.
    pub(crate) fn assert_text(&self, at: &At) -> Option<String> {
        let a = self.programs_with(&at.path).into_iter().find_map(|n| n.asserts.iter().find(|a| a.path == at.path && a.line == at.first))?;
        let state = if a.holds { "holds" } else { "fails" };
        let Some((left, op, right)) = &a.sides else { return Some(format!("`assert`: {state}")) };
        let spare = match op.as_str() {
            "<=" => Some(right - left),
            "<" => Some(right - left - 1),
            ">=" => Some(left - right),
            ">" => Some(left - right - 1),
            _ => None,
        };
        let mut out = format!("`assert`: {} {op} {}: {state}", value(*left), value(*right));
        match spare {
            Some(n) if n >= 0 => out += &format!(", {n} to spare"),
            Some(n) => out += &format!(", {} over", -n),
            None => {}
        }
        Some(out)
    }

    /// A section directive's hover: where the section is, in the segment
    /// the lines below it are in.
    pub(crate) fn section_text(&self, at: &At, section: usize) -> Option<String> {
        let names = self.programs_with(&at.path).into_iter().next()?;
        let below = names.placed.iter().filter(|p| p.path == at.path && p.line > at.first && p.section == section).min_by_key(|p| p.line);
        let segment = below.map_or(0, |p| p.segment);
        let layout = names.segments.get(segment)?;
        let (start, end) = layout.sections[section];
        let of = if layout.name.is_empty() { "the program's".to_string() } else { format!("segment `{}`'s", layout.name) };
        Some(format!("`{}`: {of}, {}", SECTIONS[section], span(start, end)))
    }

    /// A line's own hover, where nothing else says more: what it places.
    pub(crate) fn line_text(&self, path: &Path, line: usize, word: &str) -> Option<String> {
        let p = self.programs_with(path).into_iter().find_map(|n| n.placed.iter().find(|p| p.path == path && p.line == line))?;
        Some(format!("`{word}`: {} at {}, in {}", amount(p.size), address(p.address), SECTIONS[p.section]))
    }

    /// `$` on a line: its address.
    pub(crate) fn here_text(&self, path: &Path, line: usize) -> Option<String> {
        let p = self.programs_with(path).into_iter().find_map(|n| n.placed.iter().find(|p| p.path == path && p.line == line))?;
        Some(format!("`$` = {}, the line's address", address(p.address)))
    }

    /// What a hover on `d` adds about memory, to its first line and below
    /// it: a label's bytes, up to the next label below it in its section;
    /// a segment's size and end, and its sections.
    pub(crate) fn memory_text(&self, d: &Def) -> Option<(String, String)> {
        let names = self.programs_with(&d.path).into_iter().find(|n| n.defs.iter().any(|e| e.name == d.name))?;
        match d.kind {
            NameKind::Label => label_size(names, d).map(|s| (s, String::new())),
            NameKind::Segment => {
                let layout = names.segments.iter().find(|s| s.name == d.name)?;
                Some(segment_text(layout))
            }
            _ => None,
        }
    }
}

/// How many bytes label `d` has: the lines from its own, in its segment
/// and section, up to the next label there, and that label.
fn label_size(names: &Names, d: &Def) -> Option<String> {
    let addr = d.value?;
    let mut lines: Vec<&crate::names::Placed> = names.placed.iter().filter(|p| p.path == d.path && p.line >= d.line).collect();
    crate::text::sort_by_key(&mut lines, |p| p.line);
    let first = lines.iter().find(|p| p.address == addr)?;
    let (segment, section) = (first.segment, first.section);
    let labels: Vec<&Def> = names.defs.iter().filter(|e| e.path == d.path && e.kind == NameKind::Label && e.line > d.line).collect();
    let mut end = addr;
    let mut next = None;
    for p in lines.iter().filter(|p| p.segment == segment && p.section == section && p.line >= first.line) {
        if let Some(l) = labels.iter().filter(|l| l.line <= p.line && l.value == Some(end)).min_by_key(|l| l.line) {
            next = Some(*l);
            break;
        }
        // An ORG ends it too.
        if p.address != end {
            break;
        }
        end = p.address + p.size;
    }
    // A local label of its own as the source writes it there: `.take`.
    let to = match next {
        Some(l) => match l.name.strip_prefix(d.name.as_str()).filter(|r| r.starts_with('.')) {
            Some(local) => format!(" to `{local}`"),
            None => format!(" to `{}`", names.shown(&l.name, &d.path)),
        },
        None => String::new(),
    };
    Some(format!("{}{to}, in {}", amount(end - addr), SECTIONS[section]))
}

/// A segment's size and end, and where its bytes are in the image if not
/// where it runs; and each of its sections that has anything.
fn segment_text(s: &Layout) -> (String, String) {
    let mut first = format!("{} to {}", amount(s.end - s.start), address(s.end));
    if s.load != s.start {
        first += &format!(", its bytes at {} in the image", address(s.load));
    }
    let list: Vec<String> =
        s.sections.iter().enumerate().filter(|(_, b)| b.1 > b.0).map(|(i, &(start, end))| format!("- {}: {}", SECTIONS[i], span(start, end))).collect();
    (first, list.join("\n"))
}

/// `start`-`end`, and how many bytes.
fn span(start: i64, end: i64) -> String {
    format!("{}-{}, {}", address(start), address(end), amount(end - start))
}

fn address(v: i64) -> String {
    hex_digits(v & 0xFFFF, 4)
}

/// A count of bytes: `1 byte`, `3610 bytes`.
fn amount(n: i64) -> String {
    if n == 1 { "1 byte".to_string() } else { format!("{n} bytes") }
}

/// A value in decimal and hex: `29158 (71e6h)`.
fn value(v: i64) -> String {
    if (0..10).contains(&v) { v.to_string() } else { format!("{v} ({})", hex_digits(v & 0xFFFF_FFFF, 1)) }
}
