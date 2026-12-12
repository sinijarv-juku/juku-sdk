//! STRUCT and UNION: a layout of named fields, their offsets as symbols,
//! and data laid out in it.

use std::rc::Rc;

use super::{Assembler, BSS, CALLERS, DIRECTIVES, Error, Line, NameKind, Result, SymbolKind, check_caller, head, is_name, memory, split_operands, string_bytes, strip_comment};
use crate::case::Case;
use crate::expr::Rel;
use crate::{encode, macros};

/// A struct: its fields in order, and their bytes when no value is given.
/// A union is one whose fields all start at 0.
pub(crate) struct Struct {
    /// Its full name.
    name: String,
    fields: Vec<Field>,
    default: Vec<u8>,
    union: bool,
}

impl Struct {
    pub fn size(&self) -> i64 {
        self.default.len() as i64
    }
}

struct Field {
    /// None for bytes with no name, which a value cannot be given for.
    name: Option<String>,
    offset: usize,
    size: usize,
    /// What pads a string shorter than the field: DS's fill, else 00h.
    pad: u8,
    /// A DW's value is a number, even `'c'`.
    word: bool,
    /// A field that is a struct, whose value is a list.
    inner: Option<Rc<Struct>>,
    /// Its line: where an editor finds its name defined.
    at: (Rc<str>, usize),
}

impl Assembler {
    /// Line `i` of `lines`, as `line`, if it defines a struct or a union,
    /// up to its ENDS: the line to go on with.
    pub(super) fn struct_line(&mut self, lines: &[Line], i: usize, line: &Line) -> Result<Option<usize>> {
        let (label, word, rest) = head(strip_comment(&line.raw).trim_end());
        if word.eq_ignore_ascii_case("ENDS") {
            return Err(Error::new("ENDS without STRUCT or UNION"));
        }
        let union = word.eq_ignore_ascii_case("UNION");
        if !union && !word.eq_ignore_ascii_case("STRUCT") {
            return Ok(None);
        }
        let kind = word.upper();
        let name = label.filter(|l| is_name(l)).ok_or_else(|| Error::new(format!("{kind} needs a name")))?;
        let upper = name.upper();
        if encode::is_mnemonic(&upper) || DIRECTIVES.contains(&upper.as_str()) {
            return Err(Error::new(format!("{name} is a mnemonic or a directive")));
        }
        let ends = |l: &Line| head(strip_comment(&l.raw).trim_end()).1.eq_ignore_ascii_case("ENDS");
        let end = i + 1 + lines[i + 1..].iter().position(ends).ok_or_else(|| Error::new(format!("{kind} without ENDS")))?;
        let full = self.defining(name);
        if !self.structs_defined.insert(full.clone()) || self.macros.contains_key(&full) || self.is_segment(&full) {
            return Err(Error::new(format!("{full} defined twice")));
        }
        for l in &lines[i..=end] {
            self.note(l.shown());
        }
        // An error is its field's line's; before the last pass the struct
        // is left as it was, and the lines after it go on.
        self.note_definition(&full, if union { NameKind::Union } else { NameKind::Struct });
        let at = self.shown_at.clone();
        // Its own values are numbers: no address that a segment's move
        // changes.
        self.in_struct = true;
        let fields = self.fields(&full, union, rest, &lines[i + 1..end]);
        self.in_struct = false;
        (self.shown_at, self.written_at) = (at.clone(), at);
        match fields {
            Ok(s) => {
                self.name_fields(&full, &s, 0, SymbolKind::Field, &Rel::default())?;
                self.broken.remove(&full);
                self.structs.insert(full, Rc::new(s));
            }
            Err(_) if !self.last_pass => {
                self.unresolved = true;
                self.broken.insert(full);
            }
            Err(e) => return Err(e),
        }
        Ok(Some(end + 1))
    }

    /// The struct, or with `union` the union, `name` whose fields are
    /// `lines`: `size` bytes, padded with 00h, if it is not blank.
    fn fields(&mut self, name: &str, union: bool, size: &str, lines: &[Line]) -> Result<Struct> {
        let mut s = Struct { name: name.to_string(), fields: Vec::new(), default: Vec::new(), union };
        for l in lines {
            self.at = Some((l.path.clone(), l.number));
            (self.shown_at, self.written_at) = (self.at.clone(), self.at.clone());
            self.field(&mut s, l).map_err(|e| e.at(l))?;
        }
        if !size.is_empty() {
            let size = self.ev(size)?;
            memory(size)?;
            let n = s.default.len();
            if n as i64 > size {
                let short = name.rsplit('.').next().unwrap_or(name);
                return Err(Error::new(format!("{short}'s fields are {n} bytes, more than its {size}")));
            }
            s.default.resize(size as usize, 0);
        }
        Ok(s)
    }

    /// Adds the field on line `l` to `s`.
    fn field(&mut self, s: &mut Struct, l: &Line) -> Result<()> {
        let code = strip_comment(&l.raw).trim_end();
        if code.trim().is_empty() {
            return Ok(());
        }
        let (label, word, ops) = head(code);
        let name = match label {
            Some(n) if is_name(n) && !n.contains('.') => Some(n.to_string()),
            Some(n) => return Err(Error::new(format!("a field's name has no dot: {n}"))),
            None => None,
        };
        if let Some(n) = &name
            && s.fields.iter().any(|f| f.name.as_ref() == Some(n))
        {
            return Err(Error::new(format!("{n} twice in {}", s.name)));
        }
        let (mut pad, mut word_field, mut inner) = (0, false, None);
        let bytes = match word.upper().as_str() {
            "DB" => {
                let mut bytes = Vec::new();
                for op in split_operands(ops) {
                    if macros::is_string(op) && op.chars().count() != 3 {
                        bytes.extend(string_bytes(op)?);
                    } else {
                        bytes.push(self.byte_at(op, 0)? as u8);
                    }
                }
                bytes
            }
            "DW" => {
                word_field = true;
                let mut bytes = Vec::new();
                for op in split_operands(ops) {
                    let v = self.word_at(op, 0)?;
                    bytes.extend([v as u8, (v >> 8) as u8]);
                }
                bytes
            }
            "DS" => {
                let ops = split_operands(ops);
                let count = self.ev(ops.first().ok_or_else(|| Error::new("DS takes a count"))?)?;
                if let Some(fill) = ops.get(1) {
                    pad = self.byte_at(fill, 0)? as u8;
                }
                vec![pad; memory(count)?]
            }
            _ => {
                let t = self.find_struct(word).ok_or_else(|| Error::new(format!("a field is DB, DW, DS or a struct: {word}")))?;
                self.note_use(&t.name);
                let bytes = self.values(&t, t.default.clone(), ops, 0)?;
                inner = Some(t);
                bytes
            }
        };
        // A union's fields all start at 0, and where they overlap its bytes
        // are the first one's.
        let offset = if s.union { 0 } else { s.default.len() };
        let at = (l.path.clone(), l.number);
        s.fields.push(Field { name, offset, size: bytes.len(), pad, word: word_field, inner, at });
        if offset + bytes.len() > s.default.len() {
            s.default.extend(&bytes[s.default.len() - offset..]);
        }
        Ok(())
    }

    /// Defines `prefix.field` for each named field of `s`, at `base` and
    /// its offset, and a field's own fields under it; labels have their
    /// field's size, and equs `base`'s relocation, `rel`.
    fn name_fields(&mut self, prefix: &str, s: &Struct, base: i64, kind: SymbolKind, rel: &Rel) -> Result<()> {
        for f in &s.fields {
            let Some(name) = &f.name else { continue };
            let full = format!("{prefix}.{name}");
            let at = base + f.offset as i64;
            // A struct's field is defined on its line; a label's, on the
            // label's.
            let line = self.shown_at.clone();
            if kind == SymbolKind::Field {
                self.shown_at = Some(f.at.clone());
            }
            let defined = self.define(full.clone(), at, kind);
            self.shown_at = line;
            defined?;
            if kind == SymbolKind::Equ && !rel.is_plain() {
                self.rels.insert(full.clone(), rel.clone());
            }
            if kind == SymbolKind::Label {
                self.sizes.insert(full.clone(), f.size as i64);
            }
            if let Some(inner) = &f.inner {
                self.name_fields(&full, inner, at, kind, rel)?;
            }
        }
        Ok(())
    }

    /// The struct `name` names, as the line it is on means it.
    pub(super) fn find_struct(&self, name: &str) -> Option<Rc<Struct>> {
        (0..=self.frames.len()).rev().map(|d| self.full(name, d)).find_map(|n| self.structs.get(&n).cloned())
    }

    /// The struct `name` names a field of, and the field's full name and
    /// size: `fcb.t` of struct `fcb`, `sprite.pos.y` of a struct in a struct.
    fn find_field(&self, name: &str) -> Option<(Rc<Struct>, String, i64)> {
        let dots: Vec<usize> = name.match_indices('.').map(|(i, _)| i).filter(|&i| i > 0).collect();
        for &dot in dots.iter().rev() {
            let Some(owner) = self.find_struct(&name[..dot]) else { continue };
            let mut s = owner.clone();
            let mut parts = name[dot + 1..].split('.').peekable();
            loop {
                let part = parts.next()?;
                let f = s.fields.iter().find(|f| f.name.as_deref() == Some(part))?;
                if parts.peek().is_none() {
                    let size = f.size as i64;
                    return Some((owner.clone(), format!("{}{}", owner.name, &name[dot..]), size));
                }
                s = f.inner.clone()?;
            }
        }
        None
    }

    /// SIZE() of `name`, qualified, when it is not a section: the size of
    /// the struct or the struct's field. Before the last pass one not found
    /// is 0, and noted.
    pub fn struct_size(&mut self, name: &str) -> Result<i64> {
        if let Some(s) = self.find_struct(name) {
            if self.strict && !self.structs_defined.contains(&s.name) {
                return Err(Error::new("not known yet"));
            }
            self.note_use(&s.name);
            return Ok(s.size());
        }
        match self.find_field(name) {
            Some((s, _, _)) if self.strict && !self.structs_defined.contains(&s.name) => Err(Error::new("not known yet")),
            Some((_, full, size)) => {
                self.note_use(&full);
                Ok(size)
            }
            None if self.last_pass => Err(Error::new(format!(
                "size() takes a section (code, const, data, bss), a segment, a struct or a struct's field: {}",
                name.trim_start_matches(CALLERS)
            ))),
            None => {
                self.unresolved = true;
                Ok(0)
            }
        }
    }

    /// `name`, qualified, is a struct's.
    pub fn is_struct(&self, name: &str) -> bool {
        self.find_struct(name).is_some()
    }

    /// Lays out struct `s` with the values `operands` at the current
    /// address; `label` is the full name of the line's label, which names
    /// the fields under it. In BSS it only reserves.
    pub(super) fn instance(&mut self, label: Option<String>, s: &Struct, operands: &str, raw: &str) -> Result<()> {
        self.note_use(&s.name);
        if let Some(label) = label {
            self.sizes.insert(label.clone(), s.size());
            self.name_fields(&label, s, self.here, SymbolKind::Label, &Rel::default())?;
        }
        let bytes = if self.section == BSS {
            if !operands.trim().is_empty() {
                return Err(Error::new("a struct in BSS takes no values: it is reserved, not set"));
            }
            vec![0; s.default.len()]
        } else {
            self.values(s, s.default.clone(), operands, 0)?
        };
        self.emit(bytes.into_iter().map(i64::from).collect(), raw, None)
    }

    /// `name s at address`, `label` its name and `address` what follows
    /// AT: `label` is `address`, and each field is named under it as a
    /// label laid out there would be, as equs. Nothing is placed.
    pub(super) fn placed(&mut self, label: &str, s: &Struct, address: &str, raw: &str) -> Result<()> {
        if split_operands(address).len() > 1 {
            return Err(Error::new(format!("{} at an address takes no values: its bytes are not the program's", s.name)));
        }
        check_caller(label, self.depth)?;
        let name = self.defining(&self.qualify(label));
        let value = self.ev_val(address)?;
        self.note_use(&s.name);
        self.define(name.clone(), value.v, SymbolKind::Equ)?;
        if !value.rel.is_plain() {
            self.rels.insert(name.clone(), value.rel.clone());
        }
        self.name_fields(&name, s, value.v, SymbolKind::Equ, &value.rel)?;
        self.note(raw);
        Ok(())
    }

    /// `bytes`, laid out as `s`, with the values `text`: each one in the
    /// order of the fields, or `field=value`; a field with none, or a blank
    /// one, keeps its bytes. They are at byte `at` of the line's.
    fn values(&mut self, s: &Struct, mut bytes: Vec<u8>, text: &str, at: usize) -> Result<Vec<u8>> {
        let named: Vec<usize> = (0..s.fields.len()).filter(|&i| s.fields[i].name.is_some()).collect();
        let mut given = vec![false; s.fields.len()];
        let (mut next, mut by_name) = (0, false);
        for item in split_operands(text) {
            let (i, value) = match named_value(item) {
                Some((name, value)) => {
                    by_name = true;
                    let i = named.iter().copied().find(|&i| s.fields[i].name.as_deref() == Some(name));
                    (i.ok_or_else(|| Error::new(format!("{} has no field {name}", s.name)))?, value)
                }
                None if by_name => return Err(Error::new("a value without its field's name after one with it")),
                None => {
                    let i = *named.get(next).ok_or_else(|| Error::new(format!("{} has {} fields", s.name, named.len())))?;
                    next += 1;
                    (i, item)
                }
            };
            let f = &s.fields[i];
            if std::mem::replace(&mut given[i], true) {
                return Err(Error::new(format!("{} given twice", f.name.as_deref().unwrap_or(""))));
            }
            if s.union
                && let Some(j) = (0..s.fields.len()).find(|&j| j != i && given[j])
            {
                let (a, b) = (s.fields[j].name.as_deref().unwrap_or(""), f.name.as_deref().unwrap_or(""));
                return Err(Error::new(format!("{a} and {b} are the same bytes of {}: give only one a value", s.name)));
            }
            if value.is_empty() {
                continue;
            }
            let range = f.offset..f.offset + f.size;
            let value = self.field_value(f, bytes[range.clone()].to_vec(), value, at + f.offset)?;
            bytes[range].copy_from_slice(&value);
        }
        Ok(bytes)
    }

    /// The bytes of field `f`, now `bytes`, with the value `text`: a
    /// struct's from a list, a string padded to the field, or a number, low
    /// byte first. The field is at byte `at` of the line's.
    fn field_value(&mut self, f: &Field, bytes: Vec<u8>, text: &str, at: usize) -> Result<Vec<u8>> {
        let name = f.name.as_deref().unwrap_or("");
        if let Some(inner) = &f.inner {
            if !macros::is_list(text) {
                return Err(Error::new(format!("{name} is a struct: its value is a list, [...]")));
            }
            let t = text.trim();
            return self.values(inner, bytes, &t[1..t.len() - 1], at);
        }
        if !f.word && macros::is_string(text) {
            let mut bytes = string_bytes(text)?;
            if bytes.len() > f.size {
                return Err(Error::new(format!("{text} is longer than {name}, {} bytes", f.size)));
            }
            bytes.resize(f.size, f.pad);
            return Ok(bytes);
        }
        let v = match f.size {
            1 => return Ok(vec![self.byte_at(text, at)? as u8]),
            2 => self.word_at(text, at)?,
            _ => self.number_placed(text)?,
        };
        Ok((0..f.size).map(|i| if i < 8 { (v >> (8 * i)) as u8 } else { 0 }).collect())
    }
}

/// `name=value`, for a field's name: not `==` or another operator.
fn named_value(item: &str) -> Option<(&str, &str)> {
    let (name, value) = item.split_once('=')?;
    let name = name.trim();
    (is_name(name) && !name.contains('.') && !value.starts_with('=')).then(|| (name, value.trim()))
}
