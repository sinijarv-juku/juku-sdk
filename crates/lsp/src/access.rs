//! Who reads and writes a variable, for its hover: the routines and macros
//! whose lines load or store it, take its address, pass it to a macro, or
//! name it in an `equ`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use juku_asm::NameKind;

use crate::calls::{CALLS, JUMPS, Outline};
use crate::edit::head_word;
use crate::names::{Def, Names, refers};
use crate::navigate::Query;
use crate::text::{self, Case, Word};
use crate::uri;

/// Most routines a kind of use lists; the rest are counted.
const MOST: usize = 8;

/// The kinds of use, in the order the hover lists them.
const KINDS: [&str; 5] = ["Written by", "Read by", "Address taken by", "Passed to macros by", "Named in the `equ` of"];
const WRITE: usize = 0;
const READ: usize = 1;
const ADDRESS: usize = 2;
const MACRO: usize = 3;
const EQU: usize = 4;

impl<'a> Query<'a> {
    /// What reads and writes `d`, a label outside code or an `equ` that is
    /// loaded or stored: by kind of use, each routine or macro with its
    /// lines. None for a name nothing reads or writes so.
    pub(crate) fn access_text(&mut self, d: &Def) -> Option<String> {
        if !matches!(d.kind, NameKind::Label | NameKind::Equ) {
            return None;
        }
        let names = self.programs_with(&d.path).into_iter().find(|n| n.defs.iter().any(|e| e.name == d.name))?;
        if d.kind == NameKind::Label && self.in_code(names, d) {
            return None;
        }
        let mut outlines: HashMap<&Path, Outline<'a>> = HashMap::new();
        // Each kind's users, in the order found, with their lines.
        let mut kinds: Vec<Vec<(String, PathBuf, Vec<usize>)>> = vec![Vec::new(); KINDS.len()];
        let mut uses: Vec<(&PathBuf, usize)> = names.uses.iter().filter(|u| u.name == d.name).map(|u| (&u.path, u.line)).collect();
        text::sort(&mut uses);
        uses.dedup();
        for (path, line) in uses {
            let text = self.line(path, line);
            let code = text::strip_comment(&text);
            let Some((hs, he)) = head_word(code) else { continue };
            if !text::words(code).iter().any(|&(k, s, e)| k == Word::Name && s > he && refers(&d.name, &code[s..e])) {
                continue;
            }
            let head = code[hs..he].lower();
            let is_macro = names.defs.iter().any(|m| m.kind == NameKind::Macro && refers(&m.name, &code[hs..he]));
            let kind = match head.as_str() {
                "sta" | "shld" => WRITE,
                "lda" | "lhld" => READ,
                "equ" | "set" => EQU,
                _ if CALLS.contains(&head.as_str()) || JUMPS.contains(&head.as_str()) => continue,
                _ if is_macro => MACRO,
                _ => ADDRESS,
            };
            let who = if kind == EQU {
                // The name the line defines.
                names.defs.iter().find(|e| e.path == *path && e.line == line).map(|e| e.name.clone())
            } else {
                if !outlines.contains_key(path.as_path()) {
                    let outline = self.outline(path, names);
                    outlines.insert(path, outline);
                }
                outlines[path.as_path()].owner(line).map(|o| o.name.clone())
            };
            let Some(who) = who else { continue };
            match kinds[kind].iter_mut().find(|(w, p, _)| *w == who && p == path) {
                Some((_, _, lines)) => lines.push(line),
                None => kinds[kind].push((who, path.clone(), vec![line])),
            }
        }
        if kinds[WRITE].is_empty() && kinds[READ].is_empty() && (d.kind == NameKind::Equ || kinds.iter().all(Vec::is_empty)) {
            return None;
        }
        let mut out = Vec::new();
        for (kind, users) in kinds.iter().enumerate().filter(|(_, u)| !u.is_empty()) {
            let mut listed: Vec<String> = users.iter().take(MOST).map(|(who, path, lines)| place(who, path, lines, self.links)).collect();
            if users.len() > MOST {
                listed.push(format!("and {} more", users.len() - MOST));
            }
            out.push(format!("- {}: {}", KINDS[kind], listed.join(", ")));
        }
        Some(out.join("\n"))
    }

    /// Label `d` is in code: the line it is on, or the first below it at
    /// its address, places code.
    fn in_code(&self, names: &Names, d: &Def) -> bool {
        let Some(addr) = d.value else { return false };
        let mut lines: Vec<&crate::names::Placed> = names.placed.iter().filter(|p| p.path == d.path && p.line >= d.line && p.address == addr).collect();
        text::sort_by_key(&mut lines, |p| p.line);
        lines.first().is_some_and(|p| p.section == 0 && p.cycles.is_some())
    }
}

/// A user and its lines, from 1: `` `set_lamp` (fx.asm:80, 84) ``. With
/// `links`, each line is a link to it: `fx.asm:[80](file:///…/fx.asm#L80)`.
fn place(who: &str, path: &Path, lines: &[usize], links: bool) -> String {
    let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let uri = if links { uri::from_path(path) } else { String::new() };
    let lines: Vec<String> = lines
        .iter()
        .map(|l| if links { format!("[{n}]({uri}#L{n})", n = l + 1) } else { (l + 1).to_string() })
        .collect();
    format!("`{who}` ({file}:{})", lines.join(", "))
}
