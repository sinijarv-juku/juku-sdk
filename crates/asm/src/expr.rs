//! Operand expressions, evaluated by recursive descent.

use crate::asm::{Assembler, CALLERS, Error, Result, SegKind, check_caller, name_len};
use crate::case::Case;

/// What a value is made of besides numbers: addresses in segments that are
/// moved when the program runs, which RELOCS must say how to move.
#[derive(Clone, Default, PartialEq, Debug)]
pub(crate) struct Rel {
    /// (segment, use, times): the value moves `times` as far as the
    /// segment does, in bytes or in pages; or it uses the segment's
    /// addresses otherwise than adding a number to them (times 0).
    terms: Vec<(usize, Use, i64)>,
}

/// How a value has an address in a moved segment.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Use {
    /// The address, moved in bytes.
    Bytes,
    /// `high()` of an address in a segment moved by pages.
    Pages,
    /// Used otherwise than adding a number to it: no longer an address.
    Spoiled,
}

impl Rel {
    /// An address in segment `seg`.
    pub fn of(seg: usize) -> Rel {
        Rel { terms: vec![(seg, Use::Bytes, 1)] }
    }

    /// No address of a moved segment in it.
    pub fn is_plain(&self) -> bool {
        self.terms.is_empty()
    }

    /// How many times it moves as far as segment `seg`, in bytes or, with
    /// `high`, in pages.
    pub fn count(&self, seg: usize, high: bool) -> i64 {
        let used = if high { Use::Pages } else { Use::Bytes };
        self.terms.iter().filter(|t| t.0 == seg && t.1 == used).map(|t| t.2).sum()
    }

    /// It uses segment `seg`'s addresses otherwise than adding a number to
    /// them.
    pub fn spoils(&self, seg: usize) -> bool {
        self.terms.iter().any(|t| t.0 == seg && t.1 == Use::Spoiled)
    }

    /// Adds `n` times segment `seg`, used as `used`.
    fn put(&mut self, seg: usize, used: Use, n: i64) {
        match self.terms.iter_mut().find(|t| t.0 == seg && t.1 == used) {
            Some(t) => t.2 += n,
            None => self.terms.push((seg, used, n)),
        }
    }

    /// This one plus `sign` times `other`.
    fn add(mut self, other: Rel, sign: i64) -> Rel {
        for (seg, used, n) in other.terms {
            self.put(seg, used, sign * n);
        }
        self.terms.retain(|t| t.2 != 0 || t.1 == Use::Spoiled);
        self
    }

    /// Both, used otherwise than added: no longer addresses.
    fn spoil(self, other: Rel) -> Rel {
        let mut out = Rel::default();
        for (seg, ..) in self.add(other, 1).terms {
            out.put(seg, Use::Spoiled, 0);
        }
        out
    }
}

/// A value, and the addresses of moved segments in it.
#[derive(Clone, Default, PartialEq, Debug)]
pub(crate) struct Val {
    pub v: i64,
    pub rel: Rel,
}

impl Val {
    fn num(v: i64) -> Val {
        Val { v, rel: Rel::default() }
    }
}

#[derive(Clone, PartialEq)]
enum Token<'a> {
    Num(i64),
    /// `$`.
    Here,
    /// Qualified: a local label has its scope.
    Name(String),
    /// An anonymous label: -1 for `@-`, 2 for `@++`.
    Anon(i64),
    Op(&'a str),
}

/// The binary operators, loosest first.
const LEVELS: [&[&str]; 7] = [
    &["|"],
    &["^"],
    &["&"],
    &["==", "!=", "<", ">", "<=", ">="],
    &["<<", ">>"],
    &["+", "-"],
    &["*", "/", "%"],
];

/// The value of `text`. Before the last pass a symbol not defined yet is 0,
/// and notes that the pass has one.
pub(crate) fn eval(text: &str, asm: &mut Assembler) -> Result<Val> {
    let tokens = tokens(text, asm)?;
    let mut e = Expr { tokens, pos: 0, asm };
    let v = e.binary(0)?;
    if e.pos != e.tokens.len() {
        return Err(Error::new("unexpected text in expression"));
    }
    Ok(v)
}

/// The two sides of `text` and its operator, if it is one comparison and
/// nothing more (`a <= b`), as [`eval`] finds them.
pub(crate) fn comparison(text: &str, asm: &mut Assembler) -> Result<Option<(i64, String, i64)>> {
    let tokens = tokens(text, asm)?;
    let mut e = Expr { tokens, pos: 0, asm };
    let left = e.binary(4)?;
    let Some(Token::Op(op)) = e.take() else { return Ok(None) };
    if !LEVELS[3].contains(&op) {
        return Ok(None);
    }
    let right = e.binary(4)?;
    Ok((e.pos == e.tokens.len()).then(|| (left.v, op.to_string(), right.v)))
}

fn tokens<'a>(text: &'a str, asm: &Assembler) -> Result<Vec<Token<'a>>> {
    let mut out = Vec::new();
    let mut s = text.trim_start();
    while let Some(c) = s.chars().next() {
        let (token, len) = if c.is_ascii_digit() {
            let b = s.as_bytes();
            let mut n = 1 + b[1..].iter().take_while(|c| c.is_ascii_hexdigit()).count();
            if b.get(n).is_some_and(|c| b"HhBbDd".contains(c)) {
                n += 1;
            }
            (Token::Num(number(&s[..n])?), n)
        } else if let Some((v, n)) = char_literal(s) {
            (Token::Num(v), n)
        } else if let n @ 1.. = name_len(s) {
            check_caller(&s[..n], asm.depth())?;
            (Token::Name(asm.qualify(&s[..n])), n)
        } else if let Some(rest) = s.strip_prefix(CALLERS)
            && !matches!(out.last(), Some(Token::Num(_) | Token::Here | Token::Name(_) | Token::Anon(_) | Token::Op(")")))
            && let n @ 1.. = name_len(rest)
        {
            // A full name, as a macro's argument: `^name`.
            (Token::Name(format!("{CALLERS}{}", &rest[..n])), 1 + n)
        } else if let Some(rest) = s.strip_prefix('@') {
            let sign = rest.chars().next().filter(|c| *c == '+' || *c == '-').ok_or_else(|| Error::new("expected @+ or @-"))?;
            let n = rest.chars().take_while(|&c| c == sign).count();
            (Token::Anon(if sign == '-' { -(n as i64) } else { n as i64 }), 1 + n)
        } else if c == '$' {
            (Token::Here, 1)
        } else {
            let two = ["<<", ">>", "==", "!=", "<=", ">="].iter().any(|op| s.starts_with(op));
            let n = if two { 2 } else { c.len_utf8() };
            (Token::Op(&s[..n]), n)
        };
        out.push(token);
        s = s[len..].trim_start();
    }
    Ok(out)
}

/// 123, 0FFh, 1010b or 123d.
fn number(text: &str) -> Result<i64> {
    let t = text.upper();
    let (digits, radix) = if let Some(h) = t.strip_suffix('H') {
        (h, 16)
    } else if let Some(b) = t.strip_suffix('B')
        && b.bytes().all(|c| c == b'0' || c == b'1')
    {
        (b, 2)
    } else if let Some(d) = t.strip_suffix('D') {
        (d, 10)
    } else {
        (t.as_str(), 10)
    };
    i64::from_str_radix(digits, radix).map_err(|_| Error::new(format!("bad number {text}")))
}

/// `'c'`, or `''''` for the quote: its value and length.
fn char_literal(s: &str) -> Option<(i64, usize)> {
    let mut chars = s.chars();
    if chars.next()? != '\'' {
        return None;
    }
    match (chars.next()?, chars.next()?) {
        ('\'', '\'') => (chars.next()? == '\'').then_some(('\'' as i64, 4)),
        (c, '\'') => Some((c as i64, 2 + c.len_utf8())),
        _ => None,
    }
}

struct Expr<'a, 'b> {
    tokens: Vec<Token<'a>>,
    pos: usize,
    asm: &'b mut Assembler,
}

impl<'a> Expr<'a, '_> {
    fn peek(&self) -> Option<&Token<'a>> {
        self.tokens.get(self.pos)
    }

    fn take(&mut self) -> Option<Token<'a>> {
        let token = self.tokens.get(self.pos).cloned();
        self.pos += 1;
        token
    }

    fn binary(&mut self, level: usize) -> Result<Val> {
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut v = self.binary(level + 1)?;
        while let Some(&Token::Op(op)) = self.peek()
            && LEVELS[level].contains(&op)
        {
            self.pos += 1;
            let r = self.binary(level + 1)?;
            // Only adding and subtracting keep an address one.
            let rel = match op {
                "+" => v.rel.add(r.rel, 1),
                "-" => v.rel.add(r.rel, -1),
                _ => v.rel.spoil(r.rel),
            };
            v = Val { v: apply(op, v.v, r.v)?, rel };
        }
        Ok(v)
    }

    fn unary(&mut self) -> Result<Val> {
        match self.take() {
            Some(Token::Op("-")) => {
                let v = self.unary()?;
                Ok(Val { v: v.v.wrapping_neg(), rel: Rel::default().add(v.rel, -1) })
            }
            Some(Token::Op("~")) => {
                let v = self.unary()?;
                Ok(Val { v: !v.v, rel: v.rel.spoil(Rel::default()) })
            }
            Some(Token::Op("!")) => {
                let v = self.unary()?;
                Ok(Val { v: (v.v == 0) as i64, rel: v.rel.spoil(Rel::default()) })
            }
            Some(Token::Op("(")) => self.parenthesized(),
            Some(Token::Op("[")) => Err(Error::new("a list is not a number")),
            Some(Token::Num(v)) => Ok(Val::num(v)),
            Some(Token::Here) => Ok(Val { v: self.asm.here, rel: self.asm.here_rel() }),
            Some(Token::Anon(_)) if self.asm.strict => Err(Error::new("not known yet")),
            Some(Token::Anon(n)) => self.asm.anon(n),
            Some(Token::Name(name)) => {
                let base = if name.starts_with('.') { name.rsplit('.').next().unwrap_or("") } else { &name };
                let (high, low) = (base.eq_ignore_ascii_case("HIGH"), base.eq_ignore_ascii_case("LOW"));
                if (high || low) && self.peek() == Some(&Token::Op("(")) {
                    self.pos += 1;
                    let v = self.parenthesized()?;
                    let rel = self.half(v.rel, high);
                    return Ok(Val { v: if high { (v.v >> 8) & 0xFF } else { v.v & 0xFF }, rel });
                }
                let bound = ["START", "END", "SIZE", "LOAD"].iter().position(|f| name.eq_ignore_ascii_case(f));
                if let Some(what) = bound
                    && self.peek() == Some(&Token::Op("("))
                {
                    self.pos += 1;
                    return self.bound(what, &name);
                }
                if self.asm.strict && !self.asm.is_defined(&name) {
                    return Err(Error::new("not known yet"));
                }
                if let Some((v, rel)) = self.asm.lookup(&name)? {
                    return Ok(Val { v, rel });
                }
                if self.asm.last_pass {
                    let name = name.trim_start_matches('^');
                    if self.asm.is_struct(name) {
                        return Err(Error::new(format!("{name} is a struct, not a number: size({name}) is its size")));
                    }
                    if self.asm.segment_named(name).is_some() {
                        return Err(Error::new(format!("{name} is a segment, not a number: start({name}) is where it starts")));
                    }
                    return Err(Error::new(format!("undefined symbol {name}")));
                }
                self.asm.unresolved = true;
                Ok(Val::num(0))
            }
            _ => Err(Error::new("bad expression")),
        }
    }

    /// START, END, SIZE or LOAD (`what` 0 to 3), called `name`, of what is
    /// in the parentheses after it: a section, a segment, a segment's
    /// section, `~`, or for SIZE a struct.
    fn bound(&mut self, what: usize, name: &str) -> Result<Val> {
        let arg = self.take();
        let closed = self.take() == Some(Token::Op(")"));
        let f = name.lower();
        let takes = if what == 2 { "a section (code, const, data, bss), a segment, a struct or a struct's field" } else { "a section (code, const, data, bss) or a segment" };
        // A full name after `^` is one CSTR() wrote.
        let used = !matches!(&arg, Some(Token::Name(s)) if s.starts_with(CALLERS));
        let target = match (&arg, closed) {
            (Some(Token::Op("~")), true) => Some((0, None)),
            (Some(Token::Name(s)), true) => self.asm.target(s),
            _ => return Err(Error::new(format!("{f}() takes {takes}"))),
        };
        let Some((segment, section)) = target else {
            let Some(Token::Name(s)) = arg else { unreachable!("a name") };
            if what == 2 {
                return self.asm.struct_size(&s).map(Val::num);
            }
            if self.asm.last_pass {
                return Err(Error::new(format!("{f}() takes {takes}: {}", s.trim_start_matches(CALLERS))));
            }
            self.asm.unresolved = true;
            return Ok(Val::num(0));
        };
        if self.asm.strict {
            return Err(Error::new("not known yet"));
        }
        Ok(self.asm.bound(what, segment, section, used))
    }

    /// The addresses in `rel` as HIGH() (`high`) or LOW() takes them: of a
    /// segment moved by pages, the high byte moves with it and the low one
    /// does not; of one moved by bytes, neither can be moved.
    fn half(&self, rel: Rel, high: bool) -> Rel {
        let mut out = Rel::default();
        for (seg, used, n) in rel.terms {
            match (used, self.asm.seg_kind(seg)) {
                (Use::Bytes, SegKind::Page) if high => out.put(seg, Use::Pages, n),
                (Use::Bytes, SegKind::Page) => {}
                _ => out.put(seg, Use::Spoiled, 0),
            }
        }
        out
    }

    /// The rest of `( expr )`, after the opening parenthesis.
    fn parenthesized(&mut self) -> Result<Val> {
        let v = self.binary(0)?;
        if self.take() != Some(Token::Op(")")) {
            return Err(Error::new("missing )"));
        }
        Ok(v)
    }
}

/// Division rounds down, and by 0 is 0.
fn apply(op: &str, v: i64, r: i64) -> Result<i64> {
    if (op == "<<" || op == ">>") && r < 0 {
        return Err(Error::new("negative shift count"));
    }
    Ok(match op {
        "|" => v | r,
        "^" => v ^ r,
        "&" => v & r,
        "+" => v.wrapping_add(r),
        "-" => v.wrapping_sub(r),
        "*" => v.wrapping_mul(r),
        "/" if r == 0 => 0,
        "%" if r == 0 => 0,
        "/" => {
            let q = v.wrapping_div(r);
            if v.wrapping_rem(r) != 0 && (v < 0) != (r < 0) { q - 1 } else { q }
        }
        "%" => {
            let m = v.wrapping_rem(r);
            if m != 0 && (m < 0) != (r < 0) { m + r } else { m }
        }
        "<<" if r >= 64 => 0,
        "<<" => v << r,
        ">>" => v >> r.min(63),
        "==" => (v == r) as i64,
        "!=" => (v != r) as i64,
        "<" => (v < r) as i64,
        ">" => (v > r) as i64,
        "<=" => (v <= r) as i64,
        ">=" => (v >= r) as i64,
        _ => unreachable!("{op} is not an operator"),
    })
}
