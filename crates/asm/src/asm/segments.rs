//! SEGMENT: parts of a program, each with its own sections, that run at an
//! address of their own or are moved when the program runs; and RELOCS,
//! what to change to move one.

use std::collections::HashMap;

use super::{Assembler, BSS, Error, Line, NameKind, Result, SECTIONS, is_name, split_operands};
use crate::expr::Rel;

/// The program's own segment.
pub(crate) const OWN: &str = "~";

/// How a segment runs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SegKind {
    /// The program's own, `~`.
    Own,
    /// Copied to this address before it runs.
    At(i64),
    /// Moved by any number of bytes: its RELOCS is a word for each address
    /// in it.
    Reloc,
    /// Moved by whole pages: its RELOCS is a bitmap of the bytes that are
    /// an address's high byte.
    Page,
}

impl SegKind {
    pub fn moved(self) -> bool {
        matches!(self, SegKind::Reloc | SegKind::Page)
    }

    /// As SEGMENT and the debug information write it.
    pub fn text(self) -> &'static str {
        match self {
            SegKind::Own => OWN,
            SegKind::At(_) => "at",
            SegKind::Reloc => "reloc",
            SegKind::Page => "reloc page",
        }
    }
}

/// A segment as a pass laid it out, which the next one places it by.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Laid {
    pub name: String,
    pub kind: SegKind,
    /// Each section's start and end, at the addresses it runs at.
    pub bounds: [(i64, i64); 4],
}

impl Laid {
    pub fn start(&self) -> i64 {
        self.bounds.iter().map(|b| b.0).min().unwrap_or(0)
    }

    pub fn end(&self) -> i64 {
        self.bounds.iter().map(|b| b.1).max().unwrap_or(0)
    }

    /// Past the last byte of its CODE, CONST and DATA: what is in the image.
    pub fn image_end(&self) -> i64 {
        self.bounds[..BSS].iter().map(|b| b.1).max().unwrap_or(0).max(self.start())
    }
}

/// Where each segment of `layout` starts each of its sections, unless an
/// ORG places it, and how far its bytes in the image are from the addresses
/// it runs at. The segments' CODE, CONST and DATA follow each other in the
/// image, the program's own first; a segment AT an address runs there, and
/// the others where they are in the image. Each one's BSS is after its
/// DATA, and the program's after the last segment.
pub(crate) fn plan(layout: &[Laid]) -> Vec<([i64; 4], i64)> {
    let mut cursor = 0;
    let mut out = Vec::new();
    for s in layout {
        let b = s.bounds;
        let (first, offset) = match s.kind {
            SegKind::At(a) => (a, cursor - a),
            SegKind::Own => (0, 0),
            _ => (cursor, 0),
        };
        out.push(([first, b[0].1, b[1].1, b[2].1], offset));
        cursor = s.image_end() + offset;
    }
    if let Some(own) = out.first_mut() {
        own.0[BSS] = cursor;
    }
    out
}

/// A segment in the pass being assembled.
pub(crate) struct Seg {
    /// Its full name; OWN for the program's own.
    pub name: String,
    /// Its kind and layout in the pass before, if it had it.
    planned: Option<SegKind>,
    laid: Option<[(i64, i64); 4]>,
    /// Its kind as a SEGMENT line in this pass gives it.
    given: Option<SegKind>,
    /// When the source first names it in this pass, which orders the
    /// image, and that line.
    first: Option<(usize, Option<Line>)>,
    pub initial: [i64; 4],
    pub heres: [i64; 4],
    /// The lowest and highest address each section has a label or a byte at.
    pub extents: [Option<(i64, i64)>; 4],
    /// Where its bytes are in the image, from the addresses it runs at.
    pub offset: i64,
    /// The section it was left in.
    pub section: usize,
    /// What its RELOCS moves: in a segment moved by bytes each word's
    /// address, by pages each high byte's.
    pub moved: Vec<i64>,
}

impl Seg {
    fn new(name: String, planned: Option<SegKind>, laid: Option<[(i64, i64); 4]>, initial: [i64; 4], offset: i64) -> Seg {
        Seg {
            name,
            planned,
            laid,
            given: None,
            first: None,
            initial,
            heres: initial,
            extents: [None; 4],
            offset,
            section: 0,
            moved: Vec::new(),
        }
    }

    /// Its kind: as given in this pass, else as in the pass before; until
    /// then, moved by bytes.
    pub fn kind(&self) -> SegKind {
        self.given.or(self.planned).unwrap_or(SegKind::Reloc)
    }

    /// Each section's start and end in this pass: from its lowest label or
    /// byte to past its highest, or where it would start if it has none.
    fn bounds(&self) -> [(i64, i64); 4] {
        std::array::from_fn(|s| self.extents[s].unwrap_or((self.initial[s], self.initial[s])))
    }

    fn laid(&self) -> Laid {
        Laid { name: self.name.clone(), kind: self.kind(), bounds: self.bounds() }
    }
}

/// What a segment's RELOCS is, from the segment as laid out: for one moved
/// by bytes each word's offset from its start, a word, in order; by pages
/// a bit for each byte of its CODE, CONST and DATA, the first in bit 7 of
/// the first byte, set for a high byte.
fn table(seg: &Seg) -> Vec<u8> {
    let laid = seg.laid();
    let start = laid.start();
    if seg.kind() == SegKind::Page {
        let len = (laid.image_end() - start) as usize;
        let mut bits = vec![0u8; len.div_ceil(8)];
        for &a in &seg.moved {
            let i = (a - start) as usize;
            if i < len {
                bits[i / 8] |= 0x80 >> (i % 8);
            }
        }
        return bits;
    }
    let mut offsets: Vec<i64> = seg.moved.iter().map(|a| a - start).collect();
    offsets.sort();
    offsets.dedup();
    offsets.iter().flat_map(|o| [*o as u8, (*o >> 8) as u8]).collect()
}

/// A segment of the program, `~` aside, for the debug information.
pub(crate) struct SegmentRow {
    pub name: String,
    pub kind: SegKind,
    /// Where it runs, where its bytes are in the image, and how many they
    /// are.
    pub start: i64,
    pub load: i64,
    pub size: i64,
}

/// The rows of `layout`'s segments, `~` aside.
pub(crate) fn rows(layout: &[Laid]) -> Vec<SegmentRow> {
    let plan = plan(layout);
    layout
        .iter()
        .zip(plan)
        .skip(1)
        .map(|(s, (_, offset))| SegmentRow {
            name: s.name.clone(),
            kind: s.kind,
            start: s.start(),
            load: s.start() + offset,
            size: s.image_end() - s.start(),
        })
        .collect()
}

impl Assembler {
    /// The segments at the start of a pass: those of the pass before, in
    /// its order, the program's own first.
    pub(super) fn start_segments(&mut self) {
        let own = Laid { name: OWN.to_string(), kind: SegKind::Own, bounds: [(0, 0); 4] };
        let layout = self.last_layout.clone().unwrap_or_else(|| vec![own]);
        self.segs = layout
            .iter()
            .zip(plan(&layout))
            .map(|(l, (initial, offset))| Seg::new(l.name.clone(), Some(l.kind), Some(l.bounds), initial, offset))
            .collect();
        self.segs[0].given = Some(SegKind::Own);
        self.segs[0].first = Some((0, None));
        (self.segment, self.section, self.seen) = (0, 0, 1);
        self.here = self.segs[0].heres[0];
    }

    /// At the end of a pass: the segments as it laid them out, in the order
    /// the source first names them, and their RELOCS tables. Errors are the
    /// last pass's.
    pub(super) fn end_segments(&mut self) -> Result<()> {
        if self.last_pass
            && let Some(seg) = self.segs.iter().find(|s| s.first.is_some() && s.given.is_none())
        {
            let e = Error::new(format!("segment {} has no kind: at address, reloc or reloc page, on one of its SEGMENT lines", seg.name));
            let line = seg.first.as_ref().and_then(|f| f.1.as_ref());
            return Err(match line {
                Some(line) => e.at(line),
                None => e,
            });
        }
        let mut seen: Vec<&Seg> = self.segs.iter().filter(|s| s.first.is_some()).collect();
        seen.sort_by_key(|s| s.first.as_ref().map(|f| f.0));
        let layout: Vec<Laid> = seen.iter().map(|s| s.laid()).collect();
        let tables: HashMap<String, Vec<u8>> = seen.iter().filter(|s| s.kind().moved()).map(|s| (s.name.clone(), table(s))).collect();
        if self.last_pass
            && let Some(name) = tables.keys().find(|n| self.last_tables.get(*n) != tables.get(*n))
        {
            return Err(Error::new(format!("relocs {name}: the table never settles: it depends on where it is")));
        }
        self.last_layout = Some(layout);
        self.last_tables = tables;
        Ok(())
    }

    /// Goes on in segment `segment`, in the section it was left in.
    pub(super) fn enter(&mut self, segment: usize) {
        let seg = &mut self.segs[self.segment];
        seg.heres[self.section] = self.here;
        seg.section = self.section;
        self.segment = segment;
        self.section = self.segs[segment].section;
        self.here = self.segs[segment].heres[self.section];
    }

    /// SEGMENT `operands`, on the line `raw`: `name[, kind]`, or `~` for the
    /// program's own.
    pub(super) fn segment_line(&mut self, operands: &str, raw: &str) -> Result<()> {
        if self.depth > 0 || self.loops > 0 {
            return Err(Error::new("SEGMENT in a macro, a REPT or a FOR: switch segments where the source shows it"));
        }
        if self.same.is_some() {
            return Err(Error::new("SEGMENT inside SAMEPAGE: the block is in one section"));
        }
        let (name, kind) = match split_operands(operands)[..] {
            [name] => (name, None),
            [name, kind] => (name, Some(kind)),
            [] => return Err(Error::new("SEGMENT takes a name, or ~ for the program's own")),
            _ => return Err(Error::new("SEGMENT takes a name and a kind")),
        };
        self.scopes += 1;
        self.scope_id = self.scopes;
        if name == OWN {
            if kind.is_some() {
                return Err(Error::new("~ is the program's own segment: it takes no kind"));
            }
            self.enter(0);
            self.scope = OWN.to_string();
            self.mark(self.here, raw);
            return Ok(());
        }
        if !is_name(name) || name.contains('.') {
            return Err(Error::new(format!("not a segment's name: {name}")));
        }
        if SECTIONS.contains(&name.to_uppercase().as_str()) {
            return Err(Error::new(format!("{name} is a section's name, not a segment's")));
        }
        let full = self.defining(name);
        if self.kinds.contains_key(&full) || self.structs.contains_key(&full) || self.macros.contains_key(&full) {
            return Err(Error::new(format!("{full} defined twice")));
        }
        let kind = match kind {
            Some(k) => Some(self.segment_kind(k)?),
            None => None,
        };
        let i = match self.segs.iter().position(|s| s.name == full) {
            Some(i) => i,
            None => {
                // Not laid out yet: where it is comes with the next pass.
                self.unresolved = true;
                self.segs.push(Seg::new(full.clone(), None, None, [0; 4], 0));
                self.segs.len() - 1
            }
        };
        if let Some(kind) = kind {
            if self.segs[i].given.is_some() {
                return Err(Error::new(format!("{full}'s kind given twice: give it on one of its SEGMENT lines only")));
            }
            self.segs[i].given = Some(kind);
            self.note_definition(&full, NameKind::Segment);
        } else {
            self.note_use(&full);
        }
        if self.segs[i].first.is_none() {
            let line = self.written_at.clone().map(|(path, number)| Line { path, number, raw: raw.to_string() });
            self.segs[i].first = Some((self.seen, line));
            self.seen += 1;
        }
        self.enter(i);
        // Its local labels are under its name, until the next label.
        self.scope = name.to_string();
        self.mark(self.here, raw);
        Ok(())
    }

    /// A segment's kind as SEGMENT writes it: `at address`, `reloc` or
    /// `reloc page`.
    fn segment_kind(&mut self, text: &str) -> Result<SegKind> {
        let words: Vec<String> = text.split_whitespace().map(str::to_uppercase).collect();
        match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            ["RELOC"] => Ok(SegKind::Reloc),
            ["RELOC", "PAGE"] => Ok(SegKind::Page),
            ["AT", ..] => {
                let address = text.trim_start()[2..].trim();
                Ok(SegKind::At(self.ev(address)? & 0xFFFF))
            }
            _ => Err(Error::new(format!("a segment's kind is at address, reloc or reloc page, not {text}"))),
        }
    }

    /// RELOCS `name`: the table of what to change to move segment `name`.
    pub(super) fn relocs_line(&mut self, name: &str, raw: &str) -> Result<()> {
        let takes = || Error::new(format!("relocs takes a segment that is moved: {name}"));
        if name.is_empty() {
            return Err(Error::new("relocs takes a segment that is moved"));
        }
        if name == OWN {
            return Err(takes());
        }
        let Some(i) = self.segment_named(name) else {
            if self.last_pass {
                return Err(takes());
            }
            self.unresolved = true;
            return Ok(());
        };
        let seg = &self.segs[i];
        let full = seg.name.clone();
        if !seg.kind().moved() {
            return Err(Error::new(format!("{full} is not moved: relocs takes a segment that is reloc or reloc page")));
        }
        if i == self.segment {
            return Err(Error::new(format!("relocs {full} in {full} itself: the table goes in another segment")));
        }
        self.note_use(&full);
        match self.last_tables.get(&full).cloned() {
            Some(bytes) => self.emit(bytes.into_iter().map(i64::from).collect(), raw, None),
            None if self.last_pass => Err(Error::new(format!("relocs {full}: the table never settles"))),
            None => {
                self.unresolved = true;
                Ok(())
            }
        }
    }

    /// The segment `name` names, as the line it is on means it; a full
    /// name after `^`.
    pub fn segment_named(&self, name: &str) -> Option<usize> {
        if let Some(full) = name.strip_prefix(super::CALLERS) {
            return self.segs.iter().position(|s| s.name == full);
        }
        (0..=self.frames.len()).rev().map(|d| self.full(name, d)).find_map(|n| self.segs.iter().position(|s| s.name == n))
    }

    /// What `name`, qualified, is in START() and the others: a section of
    /// the program's own segment, a segment, or a segment's section
    /// (`resident.bss`).
    pub fn target(&self, name: &str) -> Option<(usize, Option<usize>)> {
        let section = |s: &str| SECTIONS.iter().position(|n| s.eq_ignore_ascii_case(n));
        if let Some(s) = section(name) {
            return Some((0, Some(s)));
        }
        if let Some((seg, s)) = name.rsplit_once('.')
            && let Some(s) = section(s)
            && let Some(i) = self.segment_named(seg)
        {
            return Some((i, Some(s)));
        }
        self.segment_named(name).map(|i| (i, None))
    }

    /// START, END, SIZE or LOAD (`what` 0 to 3) of segment `segment`, or of
    /// one of its sections, as the pass before laid it out; in the first
    /// pass 0, and noted. Where a moved segment starts and ends moves with
    /// it. With `used`, the line uses the segment's name.
    pub fn bound(&mut self, what: usize, segment: usize, section: Option<usize>, used: bool) -> crate::expr::Val {
        if used && segment != 0 {
            let name = self.segs[segment].name.clone();
            self.note_use(&name);
        }
        let seg = &self.segs[segment];
        let Some(bounds) = seg.laid else {
            self.unresolved = true;
            return crate::expr::Val::default();
        };
        let laid = Laid { name: String::new(), kind: seg.kind(), bounds };
        let (start, end) = match section {
            Some(s) => bounds[s],
            None => (laid.start(), laid.end()),
        };
        let v = [start, end, end - start, start + seg.offset][what];
        let rel = if what != 2 && seg.kind().moved() { Rel::of(segment) } else { Rel::default() };
        crate::expr::Val { v, rel }
    }

    /// `full` is a segment's full name.
    pub(super) fn is_segment(&self, full: &str) -> bool {
        self.segs.iter().any(|s| s.name == full)
    }

    /// The kind of segment `segment`.
    pub fn seg_kind(&self, segment: usize) -> SegKind {
        self.segs[segment].kind()
    }

    /// What `$` is besides a number: an address in the segment, if it is
    /// moved.
    pub fn here_rel(&self) -> Rel {
        self.moved_segment().map(Rel::of).unwrap_or_default()
    }

    /// The segment being assembled, if it is moved when the program runs.
    pub(super) fn moved_segment(&self) -> Option<usize> {
        self.segs[self.segment].kind().moved().then_some(self.segment)
    }

    /// The value of `text`, placed as a word at byte `at` of the line's
    /// bytes. An address in the segment, if it is moved, is noted for its
    /// RELOCS.
    pub(crate) fn word_at(&mut self, text: &str, at: usize) -> Result<i64> {
        let val = self.ev_val(text)?;
        self.relocate(&val.rel, at, 2)?;
        Ok(val.v & 0xFFFF)
    }

    /// The value of `text`, placed as a byte at byte `at` of the line's
    /// bytes: of a segment moved by pages, the high byte of an address in
    /// it is noted for its RELOCS.
    pub(crate) fn byte_at(&mut self, text: &str, at: usize) -> Result<i64> {
        let val = self.ev_val(text)?;
        self.relocate(&val.rel, at, 1)?;
        self.byte(val.v)
    }

    /// The value of `text`, placed in some other way than a byte or a word
    /// (DS's fill, a field of more bytes): no address of a moved segment
    /// being assembled.
    pub(crate) fn number_placed(&mut self, text: &str) -> Result<i64> {
        let val = self.ev_val(text)?;
        self.relocate(&val.rel, 0, 0)?;
        Ok(val.v)
    }

    /// Notes what RELOCS must change for a value whose moved addresses are
    /// `rel`, placed `width` bytes wide (0: as a plain number) at byte `at`
    /// of the line's bytes. A use RELOCS cannot say how to move is an error.
    fn relocate(&mut self, rel: &Rel, at: usize, width: usize) -> Result<()> {
        if self.in_struct {
            if self.last_pass && !rel.is_plain() {
                return Err(Error::new("a struct's own value cannot be an address in a segment that is moved: give it where the struct is laid out"));
            }
            return Ok(());
        }
        let Some(s) = self.moved_segment() else {
            return Ok(());
        };
        let kind = self.segs[s].kind();
        let (n, high) = (rel.count(s, false), rel.count(s, true));
        let spoiled = rel.spoiled.contains(&s);
        let mark = match (width, kind, n, high) {
            _ if spoiled => Err("otherwise"),
            (_, _, 0, 0) => Ok(None),
            (2, SegKind::Reloc, 1, 0) => Ok(Some(at)),
            (2, SegKind::Page, 1, 0) => Ok(Some(at + 1)),
            (1, SegKind::Page, 0, 1) => Ok(Some(at)),
            (1, SegKind::Reloc, 1, 0) => Err("byte"),
            (1, SegKind::Page, 1, 0) => Err("page byte"),
            _ => Err("otherwise"),
        };
        match mark {
            Ok(Some(at)) => self.marks.push(at),
            Ok(None) => {}
            Err(_) if !self.last_pass => {}
            Err(why) => {
                let name = &self.segs[s].name;
                return Err(Error::new(match why {
                    "byte" => format!("an address in {name} in a byte: relocs {name} cannot say how to move it"),
                    "page byte" => format!("an address in {name} in a byte: only its high() moves with the page"),
                    _ => format!("an address in {name} used otherwise than adding a number to it: relocs {name} cannot say how to move it"),
                }));
            }
        }
        Ok(())
    }
}
