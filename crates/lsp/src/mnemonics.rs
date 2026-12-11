//! What each 8080 mnemonic does, for its hover: a sentence, the registers
//! and memory it changes, and the flags, as Intel's 8080 manual gives
//! them. ANA and ANI set AC from bit 3 of their operands, as the 8080
//! does and the 8085 does not.

/// One mnemonic's description. In `changes`, `{1}` and `{2}` are its first
/// and second register operands.
struct Doc {
    mnemonic: &'static str,
    what: &'static str,
    changes: &'static str,
    flags: &'static str,
}

const fn doc(mnemonic: &'static str, what: &'static str, changes: &'static str, flags: &'static str) -> Doc {
    Doc { mnemonic, what, changes, flags }
}

const UNCHANGED: &str = "unchanged";
const ALL: &str = "S, Z, AC, P and CY from the result";
const STEP: &str = "S, Z, AC and P from the result; CY unchanged";
const LOGIC: &str = "S, Z and P from the result; CY and AC cleared";
const AND: &str = "S, Z and P from the result; CY cleared; AC set if bit 3 of A or of the operand is";
const COMPARE: &str = "S, Z, AC, P and CY as A minus the operand would set them: Z if they are equal, CY if A is less";
const ROTATE: &str = "CY, the bit rotated out of A; the others unchanged";

const DOCS: [Doc; 48] = [
    doc("MOV", "Copies the second register to the first. M is the byte at HL.", "{1}", UNCHANGED),
    doc("MVI", "Loads the byte into the register. M is the byte at HL.", "{1}", UNCHANGED),
    doc("LXI", "Loads the word into the register pair.", "{1}", UNCHANGED),
    doc("LDA", "Loads A from the address.", "A", UNCHANGED),
    doc("STA", "Stores A at the address.", "the byte at the address", UNCHANGED),
    doc("LHLD", "Loads L from the address and H from the one after it.", "HL", UNCHANGED),
    doc("SHLD", "Stores L at the address and H at the one after it.", "the two bytes at the address", UNCHANGED),
    doc("LDAX", "Loads A from the address in BC or DE.", "A", UNCHANGED),
    doc("STAX", "Stores A at the address in BC or DE.", "the byte at that address", UNCHANGED),
    doc("XCHG", "Exchanges HL and DE.", "HL, DE", UNCHANGED),
    doc("ADD", "Adds the register to A. M is the byte at HL.", "A", ALL),
    doc("ADC", "Adds the register and CY to A. M is the byte at HL.", "A", ALL),
    doc("SUB", "Subtracts the register from A; CY is the borrow. M is the byte at HL.", "A", ALL),
    doc("SBB", "Subtracts the register and CY from A; CY is the borrow. M is the byte at HL.", "A", ALL),
    doc("ANA", "ANDs the register into A. M is the byte at HL.", "A", AND),
    doc("XRA", "Exclusive-ORs the register into A: `xra a` clears A. M is the byte at HL.", "A", LOGIC),
    doc("ORA", "ORs the register into A: `ora a` sets the flags from A. M is the byte at HL.", "A", LOGIC),
    doc("CMP", "Compares the register with A, which is left as it is. M is the byte at HL.", "", COMPARE),
    doc("ADI", "Adds the byte to A.", "A", ALL),
    doc("ACI", "Adds the byte and CY to A.", "A", ALL),
    doc("SUI", "Subtracts the byte from A; CY is the borrow.", "A", ALL),
    doc("SBI", "Subtracts the byte and CY from A; CY is the borrow.", "A", ALL),
    doc("ANI", "ANDs the byte into A.", "A", AND),
    doc("XRI", "Exclusive-ORs the byte into A.", "A", LOGIC),
    doc("ORI", "ORs the byte into A.", "A", LOGIC),
    doc("CPI", "Compares the byte with A, which is left as it is.", "", COMPARE),
    doc("INR", "Adds 1 to the register. M is the byte at HL.", "{1}", STEP),
    doc("DCR", "Subtracts 1 from the register. M is the byte at HL.", "{1}", STEP),
    doc("INX", "Adds 1 to the register pair.", "{1}", "unchanged, Z too when the pair wraps to 0"),
    doc("DCX", "Subtracts 1 from the register pair.", "{1}", "unchanged, Z too when the pair reaches 0"),
    doc("DAD", "Adds the register pair to HL.", "HL", "CY, the carry out of bit 15; the others unchanged"),
    doc("DAA", "Adjusts A to two BCD digits after an addition of BCD numbers.", "A", ALL),
    doc("RLC", "Rotates A left: bit 7 goes to bit 0 and to CY.", "A", ROTATE),
    doc("RRC", "Rotates A right: bit 0 goes to bit 7 and to CY.", "A", ROTATE),
    doc("RAL", "Rotates A left through CY: CY goes to bit 0, bit 7 to CY.", "A", ROTATE),
    doc("RAR", "Rotates A right through CY: CY goes to bit 7, bit 0 to CY.", "A", ROTATE),
    doc("CMA", "Complements A: each bit inverted.", "A", UNCHANGED),
    doc("STC", "Sets CY.", "", "CY set; the others unchanged"),
    doc("CMC", "Complements CY.", "", "CY inverted; the others unchanged"),
    doc("JMP", "Jumps to the address.", "PC", UNCHANGED),
    doc("CALL", "Pushes the address of the next instruction and jumps to the address.", "PC, SP, the stack", UNCHANGED),
    doc("RET", "Pops the return address into PC.", "PC, SP", UNCHANGED),
    doc("RST", "Calls address 8 × n: `rst 1` calls 0008h.", "PC, SP, the stack", UNCHANGED),
    doc("PCHL", "Jumps to the address in HL.", "PC", UNCHANGED),
    doc("PUSH", "Pushes the register pair: the high byte at SP - 1, the low at SP - 2. PSW is A and the flags.", "SP, the stack", UNCHANGED),
    doc("POP", "Pops the register pair: the low byte from SP, the high from SP + 1. PSW is A and the flags.", "{1}, SP", "unchanged, but for `pop psw`, which takes them from the stack"),
    doc("XTHL", "Exchanges HL with the word at the top of the stack.", "HL, the stack", UNCHANGED),
    doc("SPHL", "Loads SP from HL.", "SP", UNCHANGED),
];

/// The ones with no pattern among the others.
const MORE: [Doc; 6] = [
    doc("IN", "Reads the port into A.", "A", UNCHANGED),
    doc("OUT", "Writes A to the port.", "", UNCHANGED),
    doc("EI", "Enables interrupts, from after the next instruction.", "", UNCHANGED),
    doc("DI", "Disables interrupts.", "", UNCHANGED),
    doc("HLT", "Stops until an interrupt.", "", UNCHANGED),
    doc("NOP", "Does nothing.", "", UNCHANGED),
];

/// The conditions of the conditional jumps, calls and returns: the
/// mnemonic's ending, and when it is met.
const CONDITIONS: [(&str, &str); 8] = [
    ("NZ", "Z is clear: not zero"),
    ("Z", "Z is set: zero"),
    ("NC", "CY is clear: no carry"),
    ("C", "CY is set: carry"),
    ("PO", "P is clear: parity odd"),
    ("PE", "P is set: parity even"),
    ("P", "S is clear: plus"),
    ("M", "S is set: minus"),
];

/// What register `r` is in what an instruction changes: a pair by its two
/// registers' names, M as memory.
fn register(r: &str, pairs: bool) -> &str {
    match (r, pairs) {
        ("B", true) => "BC",
        ("D", true) => "DE",
        ("H", true) => "HL",
        ("PSW", true) => "A and the flags",
        ("M", false) => "the byte at HL",
        _ => r,
    }
}

/// What mnemonic `mn` (upper case) does, as the hover's paragraphs:
/// with `regs`, its register operands where they are known; else said of
/// any (`count` of them, pairs or not).
pub(crate) fn describe(mn: &str, regs: Option<&[&str]>, count: usize, pairs: bool) -> Option<String> {
    let (what, changes, flags) = match DOCS.iter().chain(&MORE).find(|d| d.mnemonic == mn) {
        Some(d) => (d.what.to_string(), d.changes.to_string(), d.flags),
        None => {
            let (kind, cond) = ["J", "C", "R"].iter().find_map(|k| {
                let cond = mn.strip_prefix(k)?;
                CONDITIONS.iter().find(|(c, _)| *c == cond).map(|(_, when)| (*k, *when))
            })?;
            let (what, changes) = match kind {
                "J" => ("Jumps to the address", "PC"),
                "C" => ("Calls the address", "PC, SP, the stack"),
                _ => ("Returns", "PC, SP"),
            };
            (format!("{what} if {cond}."), format!("{changes}, if it does"), UNCHANGED)
        }
    };
    let operand = |n: usize| match regs {
        Some(regs) => register(regs.get(n).copied().unwrap_or(""), pairs).to_string(),
        None if count == 1 => (if pairs { "the register pair" } else { "the register" }).to_string(),
        None => (if n == 0 { "the first register" } else { "the second register" }).to_string(),
    };
    let changes = changes.replace("{1}", &operand(0)).replace("{2}", &operand(1));
    let changes = if changes.is_empty() { String::new() } else { format!("Changes {changes}. ") };
    Some(format!("{what}\n\n{changes}Flags: {flags}."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use juku_i8080::OPS;

    #[test]
    fn every_mnemonic_has_one() {
        for op in OPS.iter().filter(|op| op.documented) {
            assert!(describe(op.mnemonic, None, op.reg_count(), op.pairs).is_some(), "{}", op.mnemonic);
        }
        assert_eq!(describe("FROB", None, 0, false), None);
        assert_eq!(describe("JX", None, 0, false), None);
    }

    #[test]
    fn descriptions() {
        assert_eq!(
            describe("MOV", Some(&["A", "M"]), 2, false).unwrap(),
            "Copies the second register to the first. M is the byte at HL.\n\nChanges A. Flags: unchanged."
        );
        assert_eq!(describe("INR", Some(&["M"]), 1, false).unwrap().split("\n\n").nth(1), Some("Changes the byte at HL. Flags: S, Z, AC and P from the result; CY unchanged."));
        assert_eq!(describe("POP", Some(&["PSW"]), 1, true).unwrap().split("\n\n").nth(1).unwrap().split(". ").next(), Some("Changes A and the flags, SP"));
        assert_eq!(describe("INX", None, 1, true).unwrap().split("\n\n").nth(1).unwrap().split(". ").next(), Some("Changes the register pair"));
        assert_eq!(describe("MOV", None, 2, false).unwrap().split("\n\n").nth(1).unwrap().split(". ").next(), Some("Changes the first register"));
        assert_eq!(describe("JNZ", None, 0, false).unwrap(), "Jumps to the address if Z is clear: not zero.\n\nChanges PC, if it does. Flags: unchanged.");
        assert_eq!(describe("RPE", None, 0, false).unwrap(), "Returns if P is set: parity even.\n\nChanges PC, SP, if it does. Flags: unchanged.");
        assert_eq!(describe("CMP", None, 1, false).unwrap().split("\n\n").nth(1).unwrap(), format!("Flags: {COMPARE}."));
    }
}
