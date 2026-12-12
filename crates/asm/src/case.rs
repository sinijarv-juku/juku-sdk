//! ASCII letters' case changed by a call to one copy of the code: std's
//! `to_ascii_uppercase` and `to_ascii_lowercase` are inlined at each use.
//! Mnemonics, registers and directives are ASCII; in names and strings,
//! other letters keep their case.

/// A text's case changed.
pub trait Case {
    /// In lower case.
    fn lower(&self) -> String;
    /// In upper case.
    fn upper(&self) -> String;
}

impl Case for str {
    #[inline(never)]
    fn lower(&self) -> String {
        self.to_ascii_lowercase()
    }

    #[inline(never)]
    fn upper(&self) -> String {
        self.to_ascii_uppercase()
    }
}
