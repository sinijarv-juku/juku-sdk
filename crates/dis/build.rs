//! The names of the include files built into juku-dis, as juku-asm defines
//! them, worked out here so that juku-dis does not link the assembler:
//! `$OUT_DIR/headers.rs`, which `src/lib.rs` includes.

use std::fmt::Write;

fn main() {
    let options = juku_asm::Options::default();
    let mut out = String::from("/// The include files built into juku-dis: each one's names and values.\nconst HEADERS: &[(&str, &[(&str, i64)])] = &[\n");
    for file in ["rombios.inc", "ekdos.inc", "ports.inc"] {
        let names = juku_asm::names(file, &options).unwrap_or_else(|e| panic!("{file}: {e}"));
        _ = writeln!(out, "    (\"{file}\", &[");
        for (name, value) in names {
            _ = writeln!(out, "        (\"{name}\", {value}),");
        }
        out.push_str("    ]),\n");
    }
    out.push_str("];\n");
    let path = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("headers.rs");
    std::fs::write(path, out).unwrap();
    // juku-asm, a build dependency, brings the include files in: a change
    // to one builds it, and this, again.
    println!("cargo::rerun-if-changed=build.rs");
}
