//! Calls: who calls a routine or a macro, and what it calls, for the call
//! hierarchy requests.
//!
//! A call is a CALL or a conditional call, a JMP or a conditional jump,
//! whose operand is a label's or an `equ`'s name, or a macro's use. It is
//! made by the routine it is in: a label in the first column whose name has
//! no dot after the file's namespace, and the lines below it to the next
//! one; or, on a line between `macro` and its `endm`, the macro. A jump to
//! the routine itself or to one of its local labels is the routine's own
//! flow, not a call.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use juku_asm::NameKind;
use juku_json::{Value, obj};

use crate::edit::head_word;
use crate::names::{Def, Names, refers};
use crate::navigate::Query;
use crate::text::{self, Word};

pub(crate) const CALLS: [&str; 9] = ["call", "cnz", "cz", "cnc", "cc", "cpo", "cpe", "cp", "cm"];
pub(crate) const JUMPS: [&str; 9] = ["jmp", "jnz", "jz", "jnc", "jc", "jpo", "jpe", "jp", "jm"];

/// One call: on line `line` of `path`, by `caller`, to `target`, at the
/// bytes `start..end` of the line.
struct Call<'a> {
    path: &'a Path,
    line: usize,
    caller: &'a Def,
    target: &'a Def,
    start: usize,
    end: usize,
}

/// A file's routines and macros, by their lines.
#[derive(Default)]
pub(crate) struct Outline<'a> {
    /// The routines' labels, in the order of their lines.
    routines: Vec<&'a Def>,
    /// Each macro's lines, from its `macro` to its `endm`.
    macros: Vec<(usize, usize, &'a Def)>,
}

impl<'a> Outline<'a> {
    /// What line `line` is in: a macro, or else a routine.
    pub(crate) fn owner(&self, line: usize) -> Option<&'a Def> {
        if let Some(&(_, _, m)) = self.macros.iter().find(|&&(s, e, _)| s <= line && line <= e) {
            return Some(m);
        }
        self.routines.iter().rev().find(|d| d.line <= line).copied()
    }
}

impl<'a> Query<'a> {
    /// `textDocument/prepareCallHierarchy`: the label, `equ` or macro at the
    /// position.
    pub fn prepare_calls(&mut self, params: &Value) -> Value {
        let Some(at) = self.at(params) else { return Value::Null };
        let Some((name, mains)) = self.resolve(&at) else { return Value::Null };
        let Some(d) = self.defs(&name, &mains).into_iter().find(|d| callable(d)) else { return Value::Null };
        vec![self.item(d)].into()
    }

    /// `callHierarchy/incomingCalls`: who calls the item's name, each
    /// caller once with the places of its calls.
    pub fn incoming_calls(&mut self, params: &Value) -> Value {
        let Some(name) = params["item"]["data"]["name"].as_str() else { return Value::Null };
        let calls: Vec<Call> = self.calls().into_iter().filter(|c| c.target.name == name).collect();
        let mut out: Vec<(&Def, Vec<Value>)> = Vec::new();
        for c in &calls {
            let range = self.call_range(c);
            match out.iter_mut().find(|(d, _)| d.name == c.caller.name) {
                Some((_, ranges)) => ranges.push(range),
                None => out.push((c.caller, vec![range])),
            }
        }
        out.into_iter().map(|(d, ranges)| obj([("from", self.item(d)), ("fromRanges", ranges.into())])).collect::<Vec<_>>().into()
    }

    /// `callHierarchy/outgoingCalls`: what the item's routine or macro
    /// calls, each name once with the places of its calls.
    pub fn outgoing_calls(&mut self, params: &Value) -> Value {
        let Some(name) = params["item"]["data"]["name"].as_str() else { return Value::Null };
        let calls: Vec<Call> = self.calls().into_iter().filter(|c| c.caller.name == name).collect();
        let mut out: Vec<(&Def, Vec<Value>)> = Vec::new();
        for c in &calls {
            let range = self.call_range(c);
            match out.iter_mut().find(|(d, _)| d.name == c.target.name) {
                Some((_, ranges)) => ranges.push(range),
                None => out.push((c.target, vec![range])),
            }
        }
        out.into_iter().map(|(d, ranges)| obj([("to", self.item(d)), ("fromRanges", ranges.into())])).collect::<Vec<_>>().into()
    }

    /// `d` as a CallHierarchyItem, with its full name as its data.
    fn item(&mut self, d: &Def) -> Value {
        let mut s = self.symbol(d, &d.name);
        s.set("uri", self.uri(&d.path).into());
        s.set("data", obj([("name", d.name.as_str().into())]));
        s
    }

    fn call_range(&mut self, c: &Call) -> Value {
        let text = self.line(c.path, c.line);
        self.range(c.line, &text, c.start, c.end)
    }

    /// Every call in the main files' programs, each line's once.
    fn calls(&mut self) -> Vec<Call<'a>> {
        let project = self.project;
        let mut outlines: HashMap<&Path, Outline> = HashMap::new();
        let mut defs: HashMap<&str, &Def> = HashMap::new();
        let mut mains: Vec<(&PathBuf, &Names)> = project.names.iter().collect();
        text::sort_by(&mut mains, |a, b| a.0.cmp(b.0));
        for (_, names) in &mains {
            for d in &names.defs {
                defs.entry(d.name.as_str()).or_insert(d);
                if !outlines.contains_key(d.path.as_path()) {
                    let outline = self.outline(&d.path, names);
                    outlines.insert(&d.path, outline);
                }
            }
        }
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (_, names) in &mains {
            for u in &names.uses {
                if !seen.insert((&u.path, u.line, &u.name)) {
                    continue;
                }
                let Some(&target) = defs.get(u.name.as_str()) else { continue };
                if !callable(target) {
                    continue;
                }
                let text = self.line(&u.path, u.line);
                let code = text::strip_comment(&text);
                let Some((hs, he)) = head_word(code) else { continue };
                let head = code[hs..he].to_lowercase();
                let jump = JUMPS.contains(&head.as_str());
                let word = if target.kind == NameKind::Macro {
                    // A macro's use: its name is the head word.
                    refers(&target.name, &code[hs..he]).then_some((hs, he))
                } else if jump || CALLS.contains(&head.as_str()) {
                    text::words(code).into_iter().find(|&(k, s, e)| k == Word::Name && s > he && refers(&target.name, &code[s..e])).map(|(_, s, e)| (s, e))
                } else {
                    None
                };
                let Some((start, end)) = word else { continue };
                let Some(caller) = outlines.get(u.path.as_path()).and_then(|o| o.owner(u.line)) else { continue };
                let own = target.name == caller.name || target.name.strip_prefix(caller.name.as_str()).is_some_and(|r| r.starts_with('.'));
                if jump && own {
                    continue;
                }
                out.push(Call { path: &u.path, line: u.line, caller, target, start, end });
            }
        }
        out
    }

    /// The routines and macros of file `path`, as `names` defines them.
    pub(crate) fn outline(&mut self, path: &'a Path, names: &'a Names) -> Outline<'a> {
        let mut outline = Outline::default();
        let mut defs: Vec<&Def> = names.defs.iter().filter(|d| d.path == path).collect();
        text::sort_by_key(&mut defs, |d| d.line);
        for d in defs {
            match d.kind {
                NameKind::Macro => {
                    let end = self.macro_end(path, d.line);
                    outline.macros.push((d.line, end, d));
                }
                NameKind::Label
                    if !names.shown(&d.name, path).contains('.')
                        && self.line(path, d.line).starts_with(|c: char| !c.is_whitespace())
                        && !outline.routines.iter().any(|r| r.line == d.line) =>
                {
                    outline.routines.push(d);
                }
                _ => {}
            }
        }
        outline
    }

    /// The line of the `endm` that ends the macro defined on line `start`
    /// of `path`, past the REPT and FOR in it; else the file's last line.
    fn macro_end(&mut self, path: &Path, start: usize) -> usize {
        let mut depth = 0;
        let mut n = start + 1;
        loop {
            let text = self.line(path, n);
            if text.is_empty() && self.line_count(path) <= n {
                return n.saturating_sub(1);
            }
            let code = text::strip_comment(&text);
            if let Some((s, e)) = head_word(code) {
                match code[s..e].to_lowercase().as_str() {
                    "macro" | "rept" | "for" => depth += 1,
                    "endm" if depth == 0 => return n,
                    "endm" => depth -= 1,
                    _ => {}
                }
            }
            n += 1;
        }
    }
}

/// `d` can be called: a label, an `equ` (an address outside the program,
/// as RomBios's) or a macro.
fn callable(d: &Def) -> bool {
    matches!(d.kind, NameKind::Label | NameKind::Equ | NameKind::Macro)
}
