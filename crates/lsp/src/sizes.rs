//! What hovers say about memory: how far an `assert` is from failing, how
//! many bytes a label has, where a segment and a section are, and what a
//! line places.

use std::path::{Path, PathBuf};

use juku_asm::{Layout, NameKind};

use crate::calls::JUMPS;
use crate::edit::head_word;
use crate::names::{Def, Names, refers};
use crate::navigate::{At, CONDITIONAL, Query, hex_digits};
use crate::text::{self, Word};

/// Most lines of an expansion a hover shows.
const MOST_LINES: usize = 20;

/// How many cycles fewer a conditional call or return takes when it is not
/// taken: 11 for 17, 5 for 11.
const NOT_TAKEN: u32 = 6;

/// The sections, as the source writes them, in the order of `section`.
pub(crate) const SECTIONS: [&str; 4] = ["code", "const", "data", "bss"];

impl<'a> Query<'a> {
    /// The programs that have line `line` of `path`, the main files in
    /// order.
    pub(crate) fn programs_with(&self, path: &Path) -> Vec<&'a Names> {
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
        let cycles = p.cycles.map_or(String::new(), |c| format!(", {c} cycles"));
        Some(format!("`{word}`: {} at {}, in {}{cycles}", amount(p.size), address(p.address), SECTIONS[p.section]))
    }

    /// The expansion of the macro used on line `line` of `path`, as a code
    /// block: each line with its address, first bytes and cycles, as the
    /// listing has them.
    pub(crate) fn expansion_text(&self, path: &Path, line: usize) -> Option<String> {
        let e = self.programs_with(path).into_iter().find_map(|n| n.expansions.iter().find(|e| e.path == path && e.line == line))?;
        let mut rows = Vec::new();
        for l in e.lines.iter().take(MOST_LINES) {
            let text = format!("{}{}", "    ".repeat(l.depth + 1), l.text);
            let mut what = l.address.map_or(String::new(), address);
            if l.dropped {
                what += "  (left out)";
            } else if !l.bytes.is_empty() {
                let hexes: Vec<String> = l.bytes.iter().take(4).map(|b| format!("{b:02x}")).collect();
                what += &format!("  {}{}", hexes.join(" "), if l.bytes.len() > 4 { " …" } else { "" });
            }
            if let Some(c) = l.cycles {
                what += &format!("  {c} cycles");
            }
            rows.push(format!("{text:<31} ; {what}"));
        }
        if e.lines.len() > MOST_LINES {
            rows.push(format!("; and {} lines more", e.lines.len() - MOST_LINES));
        }
        let times = if e.times > 1 { format!(", the first of {} times", e.times) } else { String::new() };
        Some(format!("Its expansion{times}:\n\n```juku-asm\n{}\n```", rows.join("\n")))
    }

    /// `$` on a line: its address.
    pub(crate) fn here_text(&self, path: &Path, line: usize) -> Option<String> {
        let p = self.programs_with(path).into_iter().find_map(|n| n.placed.iter().find(|p| p.path == path && p.line == line))?;
        Some(format!("`$` = {}, the line's address", address(p.address)))
    }

    /// What a hover on `d` adds about memory, to its first line and below
    /// it: a label's bytes, up to the next label below it in its section;
    /// a segment's size and end, and its sections.
    pub(crate) fn memory_text(&mut self, d: &Def) -> Option<(String, String)> {
        let names = self.programs_with(&d.path).into_iter().find(|n| n.defs.iter().any(|e| e.name == d.name))?;
        match d.kind {
            NameKind::Label => self.label_size(names, d).map(|s| (s, String::new())),
            NameKind::Segment => {
                let layout = names.segments.iter().find(|s| s.name == d.name)?;
                Some(segment_text(layout))
            }
            _ => None,
        }
    }

    /// How many bytes label `d` has, and cycles if they are code: the
    /// lines from its own, in its segment and section, up to the next label
    /// there, and that label. When the last of them jumps back to `d`, the
    /// cycles are a pass round the loop.
    fn label_size(&mut self, names: &Names, d: &Def) -> Option<String> {
        let addr = d.value?;
        let mut lines: Vec<&crate::names::Placed> = names.placed.iter().filter(|p| p.path == d.path && p.line >= d.line).collect();
        crate::text::sort_by_key(&mut lines, |p| p.line);
        let first = lines.iter().find(|p| p.address == addr)?;
        let (segment, section) = (first.segment, first.section);
        let labels: Vec<&Def> = names.defs.iter().filter(|e| e.path == d.path && e.kind == NameKind::Label && e.line > d.line).collect();
        let mut end = addr;
        let mut next = None;
        // The cycles with each conditional call or return not taken, and
        // taken.
        let (mut least, mut most, mut timed) = (0, 0, false);
        let mut looped = false;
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
            // Up to the first jump back to the label: a pass round the loop.
            if let Some(c) = p.cycles
                && !looped
            {
                let head = self.head(&p.path, p.line);
                timed = true;
                most += c;
                least += if CONDITIONAL.contains(&head.to_uppercase().as_str()) { c - NOT_TAKEN } else { c };
                looped = self.jumps_to(&p.path, p.line, &d.name);
            }
        }
        // A local label of its own, or of the same label, as the source
        // writes it there: `.take`.
        let scope = |n: &str| n.rsplit_once('.').map(|(p, _)| p.to_string());
        let to = match next {
            Some(l) if scope(&l.name).is_some_and(|s| s == d.name || Some(s) == scope(&d.name)) => {
                format!(" to `.{}`", l.name.rsplit_once('.').map_or("", |(_, n)| n))
            }
            Some(l) => format!(" to `{}`", names.shown(&l.name, &d.path)),
            None => String::new(),
        };
        let mut out = format!("{}{to}, in {}", amount(end - addr), SECTIONS[section]);
        if timed {
            out += &match (least == most, looped) {
                (true, false) => format!(", {most} cycles"),
                (true, true) => format!(", {most} cycles a pass"),
                (false, false) => format!(", {least} to {most} cycles"),
                (false, true) => format!(", {least} to {most} cycles a pass"),
            };
        }
        Some(out)
    }

    /// Line `line` of `path` is a jump to `name`.
    fn jumps_to(&mut self, path: &Path, line: usize, name: &str) -> bool {
        let text = self.line(path, line);
        let code = text::strip_comment(&text);
        match head_word(code) {
            Some((hs, he)) if JUMPS.contains(&code[hs..he].to_lowercase().as_str()) => {
                text::words(code).iter().any(|&(k, s, e)| k == Word::Name && s > he && refers(name, &code[s..e]))
            }
            _ => false,
        }
    }

    /// The head word of line `line` of `path`: its mnemonic, directive or
    /// macro.
    fn head(&mut self, path: &Path, line: usize) -> String {
        let text = self.line(path, line);
        let code = text::strip_comment(&text);
        head_word(code).map_or(String::new(), |(s, e)| code[s..e].to_string())
    }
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
