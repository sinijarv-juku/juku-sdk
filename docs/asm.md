# juku-asm

juku-asm is the SDK's assembler for the Intel 8080. It turns a source file
into a binary image. It can also write a listing with cycle counts, a
symbol file, and debug information that a debugger uses to step through
the program's source.

## Running it

```sh
juku-asm [-l] [-s] [-g] [-o image.bin] [-I folder]... main.asm
juku-asm --version
```

| Option | What it does |
|---|---|
| (none) | Writes the image beside the source, with the extension `.bin`: `juku-asm src/demo.asm` writes `src/demo.bin`. |
| `-l` | Also writes the listing, `demo.lst`. |
| `-s` | Also writes the symbols, `demo.sym`. |
| `-g` | Also writes the debug information, `demo.dbg`. |
| `-o file` | Names the image, with any extension. The other outputs take the same name: `juku-asm -o build/game.com -g src/main.asm` writes `build/game.com` and `build/game.dbg`. |
| `-I folder` | Adds a folder that `include` and `incbin` search ([Include files](#include-files)). It can be given more than once. |

Options can be combined (`-lsg`) and can come before or after the source.
juku-asm never writes an output over the source or over another output:
such a name is an error, and nothing is written. The files are described
under [Outputs](#outputs).

### As a library

The same code is a Rust library, `crates/asm`:

- `juku_asm::assemble` assembles a file. `assemble_with` also takes
  include folders, and source text that an editor has not saved yet.
- An error gives its file and line (`Error::place`) separately from what
  is wrong (`Error::message`).
- `juku_asm::index` is for editors. It assembles a program and lists
  where each name is defined and used, what each `include` includes, and
  what each line places in memory, at which address, in which segment
  and section, and in how many cycles. It also lists where each segment
  and its sections are, each `assert` with whether it holds and, for a
  comparison, the values of its two sides, and each macro's use with the
  lines its expansion made, as the listing shows them. When the source has an error, it still lists the names that the
  lines without errors define and use.

`crates/asm/tests/demos/` has example programs. `cargo test` assembles
them and compares the results with the expected outputs beside them.

## Source

```asm
tto     equ 0ffd9h              ; RomBios: print the character in A

        org 100h

main:   lxi h, greeting
.next:  mov a, m
        ora a
        rz
        call tto
        inx h
        jmp .next

greeting:
        db 'Hello, Juku!', 0
```

### Lines and labels

A line has up to four parts, each optional: a label, a mnemonic or
directive, its operands, and a comment after `;`.

- Mnemonics, registers and directives are Intel's, in upper or lower
  case. Names are case-sensitive: `COUNT equ 3` and a label `count:` are
  two different symbols.
- A label is a name followed by a colon, or a name that starts in the
  first column.
- **Local labels** start with a dot and belong to the last label above
  them that does not: `.next` after `main:` is `main.next`. Other code can
  refer to it by that full name. An `equ` does not start a new scope.
- **Anonymous labels** are `@:` in the first column. `@-` refers to the
  nearest one above the line (or on it), and `@+` to the nearest one
  below; each extra sign goes one further (`@--`, `@++`). A reference only
  reaches anonymous labels in its own file and its own scope, that is,
  between the labels around it that do not start with a dot. Anonymous
  labels are not symbols and do not start a scope. Each repetition of a
  `rept` body has its own.

  ```asm
  count:  mvi b, 8                ; count the bits set in A, into C
  @:      rlc
          jnc @+
          inr c
  @:      dcr b
          jnz @--
          ret
  ```

### Long lines

A `\` at the end of a line's code continues the statement on the next
line, as if the two lines were one, with a space in place of the `\`:

```asm
dph_a   dph xlt=skew, dpb=dpb_a, \  ; the drive's tables
            csv=csv_a, alv=alv_a
```

- A comment can follow the `\`.
- A `\` inside quotes is part of the string and does not continue the
  line.
- The joined lines count as one line, numbered as the first: an error in
  any of them is reported on the first. The listing shows each line as
  written.
- A `\` on the last line of a file is an error.

### Numbers and expressions

Numbers are written `123` or `12d` (decimal), `0ffh` (hexadecimal, starting
with a digit), `1010b` (binary) or `'c'` (a character's code).

Expressions can use:

- arithmetic: `+ - * / %`. Division rounds down, and division by 0 gives 0;
- bitwise operators: `& | ^ << >>`;
- comparisons: `== != < > <= >=`, which give 1 or 0;
- unary `-`, `~` (NOT) and `!`, and parentheses;
- `$`, the current address;
- these functions:

  | Function | Value |
  |---|---|
  | `high(x)`, `low(x)` | The high or low byte of `x`. |
  | `start(s)`, `end(s)`, `size(s)` | Where a section or segment starts, where it ends (just past its last byte), and its length ([Sections](#sections), [Segments](#segments)). |
  | `load(s)` | Where a segment's bytes are in the image ([Segments](#segments)). |
  | `size(t)` | The size of a struct or union, or of one of its fields: `size(sprite.name)` ([Structs](#structs)). |
  | `cstr('text')` | The address of a zero-terminated copy of the string, kept in `const` ([Macros](#strings-cstr)). |

### Directives

| Directive | Meaning |
|---|---|
| `name equ expr` | A constant. |
| `name set value` | A number, string or list that a later `set` can change ([Macros](#values-that-change-set)). |
| `org expr` | Continue at this address in the current section. The first `org` outside `bss` is the load address. |
| `db expr or 'string', ...` | Bytes. |
| `dw expr, ...` | Words, low byte first. |
| `ds count[, fill]` | `count` bytes of 00h, or of `fill`. |
| `align n` | 00h bytes up to the next multiple of `n`. |
| `samepage` ... `endsamepage` | Keep the lines in between within one 256-byte page ([In one page](#in-one-page)). |
| `rept count` ... `endm` | The lines in between, `count` times. |
| `for name, list` ... `endm` | The lines in between, once for each item of the list ([Macros](#repeating-for-each-item-for)). |
| `name macro params` ... `endm` | A macro ([Macros](#macros)). |
| `name struct [size]` ... `ends` | A struct ([Structs](#structs)). |
| `name union [size]` ... `ends` | A union: a struct whose fields all start at 0 ([Unions](#unions)). |
| `label struct values` | Lay out a struct, its fields named under the label ([Structs](#structs)). |
| `name struct at address` | Name a struct's fields at an address, placing nothing ([At an address](#at-an-address)). |
| `opt on`, `opt off` | Whether macro expansions leave out instructions that do nothing ([Macros](#leaving-out-what-does-nothing-opt)). |
| `if expr` ... `elseif expr` ... `else` ... `endif` | The lines of the first branch whose condition is not 0, else those of `else`. `elseif` and `else` are optional. |
| `include 'file' [as name] [(name, ...)]` | Assemble another source file here ([Include files](#include-files)). |
| `incbin 'file'` | Place a file's bytes here. |
| `assert expr[, 'message']` | An error if `expr` is 0. |
| `code`, `const`, `data`, `bss` | Continue in that section ([Sections](#sections)). |
| `seg name[, kind]`, `seg ~` | Continue in that segment ([Segments](#segments)). |
| `relocs name` | The table a program needs to move segment `name` ([Moved when it runs](#moved-when-it-runs)). |

### General rules

- A name can be used above its definition, whatever its value depends
  on. juku-asm works out the order itself.
- juku-asm reports the first error in the source. An `assert` therefore
  stops the assembly before any error in the lines after it.
- Memory ends at FFFFh. A line that would place or reserve a byte past it
  is an error, and so is a count larger than memory (in `ds`, `align`,
  `rept`, or a struct's size).

## Sections

A program's lines go into four sections, which say what they hold:

| Section | Holds | In the image |
|---|---|---|
| `code` | instructions | yes |
| `const` | data that is only read | yes |
| `data` | data that is written, with first values | yes |
| `bss` | memory reserved with no first value | no |

```asm
        include 'rombios.inc' as rb
        org 100h
main:   lxi b, greeting         ; code
        call rb.ttcon
        lxi h, count
        inr m
        ret

        const                   ; read-only, by convention
greeting:
        db 'Hello', 0

        data                    ; written, with a first value
count:  db 0

        bss                     ; reserved: not in the image
buffer: ds 64
```

- A program starts in `code`; one that names no section is all code. A
  section's name switches to it, and the lines go on where that section
  was left.
- The sections are laid out in the order `code`, `const`, `data`, `bss`,
  each starting where the one before ends. An `org` in a section moves it
  to that address instead, and the sections after it follow from there.
- `bss` only reserves memory, after the image. It takes only `ds` without
  a fill value, `align` and structs ([Structs](#structs)).
- Nothing else is checked: code in `const`, or a write to it, is the
  program's own business (but see [What the sections hold](#what-the-sections-hold)).
- `start(data)`, `end(data)` and `size(data)` give where a section starts,
  where it ends (just past its last byte) and its length. `start(bss)` and
  `size(bss)` are the memory to clear at startup. Without segments,
  `end(data)` is the end of the image. A section with nothing in it
  starts and ends where it would start.
- `$` is the current address in the current section. `align` pads to an
  address, so the alignment holds wherever the section starts.
- After an `include`, the including file goes on in the section it was in.
  An included file can put its strings in `const` without leaving its
  includer in `const`.
- The listing shows the lines in source order, each at its address.

### In one page

```asm
        bss
        samepage
list:   ds 8                    ; walked with L alone:
list_end: ds 1                  ; mvi h, high(list)
        endsamepage
```

`samepage` up to `endsamepage` keeps the lines in between within one
256-byte page. All their addresses have the same high byte, so code can
step through them by changing L alone.

- If the lines fit before the next page boundary, they stay where they
  are. If not, `samepage` pads with 00h up to the boundary and the lines
  start there. The padding is at most one byte less than the lines take,
  and the listing shows it on the `samepage` line.
- Unlike `align`, it pads only when it has to. `align 32` before a 22-byte
  table also keeps it in one page, but may pad 31 bytes when none are
  needed.
- The lines can be anything within one section: data, reserved memory,
  structs, code, macros and includes. They cannot contain `align`, `org`,
  a section name or another `samepage`, because their size must not depend
  on where they are. A size that does (for example `ds` with `$` in its
  count) is an error, and so is a block of more than 256 bytes.
- Neither line takes a label, since a label on `samepage` would be the
  address before the padding. Put the label on the next line.
- To also start the lines at an alignment, put `align` before
  `samepage`.

## Segments

A segment is code that the program copies or moves before running it,
such as a resident driver, a loader, or an overlay. It has its own `code`,
`const`, `data` and `bss`, like the program, and its lines can come from
any file. A segment either:

- runs at a fixed address other than its place in the image (`at`), or
- is moved to any address when the program runs, using a table of the
  bytes to change (`reloc` or `reloc page`).

This program installs a resident routine below the TPA, as EKDOS's
printer drivers do. It copies the routine to just below the address at
6, then points 6 at it:

```asm
        include 'rombios.inc' as rb

        org 100h
start:  lhld 6                  ; on to the lowest module
        shld resident.next+1
        lxi d, -size(resident)  ; its code, constants, data and bss
        dad d
        shld place
        xchg                    ; copy its bytes there
        lxi h, start(resident)
        lxi b, start(resident.bss) - start(resident)
        call copy
        ...                     ; add how far it moved to each word in moved
        lhld place
        shld 6
        shld rb.userend
        jmp 0

        const
moved:  relocs resident         ; the offsets of the words to change
moved_end:

        bss
place:  ds 2

        seg resident, reloc     ; moved when the program runs
        jmp answer
.next:  jmp 0                   ; resident.next: set above
answer: mov a, c
        cpi 12
        jnz resident.next       ; an address in the segment: in the table
        lxi h, count
        inr m
        ...

        bss                     ; resident's own: moved with it
count:  ds 1

        seg ~                   ; back to the program's own
        ...
```

### Switching segments

- The program itself is a segment, written `~`. `code`, `const`, `data`
  and `bss` switch sections within the current segment.
- `seg name, kind` continues in segment `name`, in the section where it
  was left (`code` at first). A name not used before makes a new segment.
  `seg ~` goes back to the program's own segment.
- The kind, `at address`, `reloc` or `reloc page`, is given on exactly one
  of the segment's `seg` lines, anywhere in the program. None, or a second
  one, is an error. `seg` without a name is an error, and so is a label on
  a `seg` line.
- After an `include`, the including file goes on in the segment and
  section it was in.
- A `seg` line inside a `macro`, `rept` or `for` body is an error, wherever
  the body is used: segment switches stay visible in the source, and a
  macro cannot end its caller's scope. Inside an `if` it is allowed, to
  choose a segment or its kind for a build.

### Layout and functions

- A segment's sections are laid out like the program's: `code`, `const`
  and `data` one after the other, then `bss`, which is memory only.
- In the image, the segments' bytes come after the program's `data`, in
  the order the source first names them. The program's `bss` comes after
  the last segment.
- `start()`, `end()` and `size()` of a segment's name cover all four of its
  sections, `bss` included. Of `resident.code`, `resident.bss` and the
  others, they cover one section. The bytes to copy are those from
  `start(resident)` up to `start(resident.bss)`.
- `load()` of a segment or one of its sections is where its bytes are in
  the image. It is the same as `start()`, except for an `at` segment.
- `~` stands for the program's own segment wherever a segment's name can:
  `seg ~`, and `start(~)`, `end(~)` and `size(~)`, which cover its four
  sections (`assert end(~) <= 0a400h`). The program's sections keep their
  plain names, `start(bss)` and `size(code)`; there is no `~.bss`, which
  would read as NOT of a local label `.bss`. Elsewhere `~` is NOT, which
  always needs a value after it, so the two cannot be confused.

### Names in segments

- A segment's name follows the same rules as a label's, including
  namespaces, but has no dot. A label, struct, macro or section with the
  same name is an error. A segment's name where a number is needed is an
  error too: use `start(resident)`.
- Labels are named the same way whichever segment they are in: `count`
  above is `count`, not `resident.count`.
- A `seg` line ends the scope of local labels. A local label after it,
  before the next ordinary label, belongs to the segment's name: `.next`
  above is `resident.next`. After `seg ~` there is no name to belong to,
  so such a label is an error. `@-` and `@+` do not reach across a `seg`
  line.
- In an included file, a `seg` line ends the scope in that file only.
  After the `include`, the including file goes on in its own scope.

### Running at another address

```asm
        org 0ca00h              ; the boot sector, where RomBios loads it
boot:   lxi h, load(loader)     ; copy the loader's bytes to 100h
        lxi d, start(loader)
        lxi b, start(loader.bss) - start(loader)
        call copy
        jmp read_dir

        seg loader, at 100h
read_dir:
        lxi sp, 100h            ; assembled for 1xxh, not CAxxh
        ...
        include 'disk.asm'      ; can go on in the loader too
```

`seg name, at address` is assembled to run at `address`. Its `code`
starts there, and its `const`, `data` and `bss` follow. The address must
be known when the program is assembled; it can be a label, above or
below. The segment's bytes are in the image with the other segments', and
the program copies them from `load(name)` to `start(name)` before running
them.

- Its labels and `$` are the addresses it runs at. `align` and `samepage`
  apply to those addresses, which is what the code relies on; the padding
  is in the image with the rest.
- It takes no `org`: `at` says where it runs, and its bytes follow the
  previous segment's in the image.
- Nothing checks the addresses it runs at. It can overwrite the program
  that copies it, which is often the point.
- The listing, the symbols and the debug information show the addresses
  it runs at ([Debugging](#debugging)).

### Moved when it runs

`seg name, reloc` is a segment that the program can move to any address
when it runs. It is assembled at its place in the image, with its `bss`
after its `data`. That `bss` is memory only: until the segment is moved,
the next segment's bytes or the program's `bss` can be there.

`relocs name` places the segment's relocation table. It can be in any
section of another segment, above or below. The table has a word for
each word in the segment's `code`, `const` and `data` that holds an
address in the segment (`bss` included): the word's offset from the
segment's start, in order of address. To install the segment at `place`,
a program copies it there, then adds `place - start(name)` to the word at
`place` plus each offset. The code then runs where it is, with its `bss`
after it. The original bytes are left unchanged, so the segment can be
copied again.

- The table has no end mark, because 0 is a valid offset: a segment can
  start with a word that holds an address in it. Find its length from
  labels around it: `(moved_end - moved) / 2` words in the example above.
- An address in the segment is a label in it, `$` in it, or `start()`,
  `end()` or `load()` of it or one of its sections, plus or minus a
  number, also through an `equ` or `set`: `jmp answer`, `dw
  resident.next`, `lxi h, count`.
- Everything else is a number and is not changed by a move: the
  difference of two addresses, labels outside the segment (`call rb.tto`,
  `jmp 0`), `mvi b, size(resident)`. That includes addresses in the
  program that installed the segment.
- A label in the segment used from another segment is the address it was
  assembled at. In the example, `shld resident.next+1` writes into the
  segment's bytes before they are copied.
- An address in the segment must be placed as a whole word to be in the
  table. Putting one in a byte (`db`, `mvi`, `cpi`, `high()`, `low()`),
  using it in any other way than adding a number (`* 2`, `>> 8`, `&
  0ff00h`), or using it as `ds`'s fill is an error, because the table
  cannot say how to move it. The error names the line.
- A struct's own default values are numbers. An address in a moved
  segment as a default is an error; give it as a value where the struct
  is laid out, and it is moved with the rest.
- A `cstr()` string used in the segment is at the end of the segment's
  `const`, so it moves with the segment.
- Conditions, `assert` and `ds` counts use the addresses as assembled:
  `assert size(resident) < 256` works as anywhere else.
- It takes no `align` or `samepage`, which a move by any number of bytes
  would undo, and no `org`.

### Moved by whole pages

`seg name, reloc page` is a segment moved by a whole number of 256-byte
pages, as CP/M 3 moves a PRL file or an RSX. The low bytes of its
addresses stay the same, and only the high bytes change. This example
makes a PRL file:

```asm
; A PRL file: a header record, the code assembled at 100h, its bitmap.
        org 0                   ; the header, 256 bytes
        db 0
        dw start(prl.bss) - start(prl)  ; the code's length
        db 0
        dw size(prl.bss)        ; the memory it needs after its code
        ds 100h - $

        seg prl, reloc page
        org 100h
        lxi h, table
        mvi a, high(buffer)     ; allowed: moved with its page
        ...

        const
table:  db 1, 2, 3

        bss
buffer: ds 128                  ; not in the file: header bytes 4-5

        seg ~
        const
        org end(prl.data)       ; right after the code, where prl's bss
        relocs prl              ; would be: a bit for each byte of it
```

- Its `relocs` table is a bitmap, as in a PRL file: one bit for each byte
  of its `code`, `const` and `data`, the first byte's in bit 7 of the
  table's first byte. A bit is 1 for each byte that is the high byte of an
  address in the segment: a word's second byte, or the byte `high()`
  gives. A program that moves the segment by N pages adds N to each of
  those bytes.
- `low()` of an address in it is a number, since it does not change.
  Other uses of an address in a byte are errors, as in a `reloc` segment.
- It need not start on a page boundary, but to be moved by pages it
  usually is, with an `org` at its start; CP/M 3's PRL files start at
  100h. With an `org`, its bytes are at that address in the image too.
  `samepage` and `align` to a number that divides 256 are allowed, since
  a move by whole pages keeps them.

**PRL files and RSXs.** A PRL file is the image from address 0: the
256-byte header in the program's `code`, the segment's `code`, `const`
and `data` from 100h, and the bitmap in the program's `const` after them.

- In the header, bytes 1-2 are the length of the code and data (which is
  also where the bitmap starts, counted from 100h), and bytes 4-5 the
  number of bytes reserved for data with no first value: the segment's
  `bss`. The other bytes are 0. Bytes 7-8 hold a load address only in an
  overlay, and bytes 10-11 a code base only with LINK-80's [B] option
  (seasip.info/Cpm/prl.html).
- Since `bss` is memory only, other bytes of the image can be placed
  where the segment's `bss` is assembled, as the bitmap is here.
- An RSX is such a file, renamed; GENCOM takes its code and bitmap.
- Digital Research's CP/M 3 LOADER reads only bytes 1-2 of a PRL file and
  gives an RSX room for its code alone. A module for it keeps its buffers
  in `data`, not `bss`.

The symbols and the debug information have the addresses a moved segment
was assembled at ([Debugging](#debugging)).

### What the sections hold

Each section says what its lines hold, in a segment as in the program:
`code` instructions, `const` data that is only read, `data` data that is
written, and `bss` reserved memory with no first value. This would let a
future version of juku-asm change a section's bytes safely. juku-asm
makes none of these changes yet:

- **Merging constants**: identical strings or tables in `const` kept once,
  with their labels at the same address. Never in `data`, since each copy
  there may be written separately.
- **Removing duplicate code**: identical routines in `code` kept once.

Such changes would stay within a segment, because a segment that is moved
or copied cannot share bytes with the program that moves it, which may be
gone by then. With them, the section names become a promise: nothing
writes to `const` or runs from `data`. juku-asm does not check this, so a
program that breaks it might run differently once such changes are made.
They would come with a way to turn them off.

### Debugging

The debug information ([Outputs](#outputs)) has a row for each of the
program's segments other than `~`, with the segment's own lines, data and
labels, so that a debugger can tell which segment is in memory:

```json
"segments": [
  {
    "name": "loader",
    "kind": "at",
    "start": 256,
    "load": 51744,
    "size": 1200,
    "lines": [
      [256,0,25,3,1,3]
    ],
    "data": [[1290,16]],
    "labels": [
      ["read_dir",256]
    ]
  }
]
```

- A row has the segment's name, its kind (`at`, `reloc` or `reloc page`),
  where it runs (`start()`), where its bytes are in the image (`load()`),
  and how many bytes those are: its `code`, `const` and `data`, not its
  `bss`.
- Its `lines`, `data` and `labels` have the same form as the program's own
  ([Outputs](#outputs)), at the addresses the listing shows: where it runs
  for an `at` segment, and where it was assembled for a moved one. The
  `equs` are all in the program's own table, since they have no address.
- An `at` segment is in memory when the bytes at its `start()` are its
  bytes from the image. A debugger can then show its lines and name its
  labels; before the program has copied it, the debugger shows whatever
  bytes are at those addresses. When two segments run at the same
  addresses, as overlays do, the one in memory is the one whose bytes are
  there. The Juku emulator's debugger compares the first byte of each of
  the segment's instructions, which the program does not change as it may
  change data; a segment with no instructions never counts as in memory.
- A moved segment's lines and labels are at the addresses it was
  assembled at. Once the program has moved it, they are not where it runs.

## Structs

```asm
        include 'ekdos.inc' as dos  ; dos.fcb, a CP/M file control block

point   struct
x       db 0
y       db 0
        ends

sprite  struct
pos     point 10, 20            ; a struct in a struct, with values
name    ds 8, ' '               ; padded with spaces
speed   dw 100h
        ds 2                    ; no name: bytes no value is given for
        ends

        org 100h
main:   lxi d, file
        mvi c, dos.F_OPEN
        call dos.bdos
        lda hero.pos.y          ; a field of the data below
        lxi d, sprite.speed     ; an offset, to add to a pointer in HL
        dad d
        ret

        data
file    dos.fcb f='HELLO', t='TXT'
hero    sprite [5], 'HERO'      ; pos.x 5, pos.y 20, name 'HERO    '
        sprite speed=0          ; with no label

        bss
foes    ds 4 * size(sprite)
spare   sprite                  ; reserved: spare.pos.x and the rest
```

### Defining a struct

- `name struct` up to `ends` defines a struct. Each line in between is a
  field: a name and `db`, `dw`, `ds` or another struct's name, as when
  laying out data. The values on the line are the field's default bytes.
  A line without a name is bytes of the struct that no value can be given
  for.
- Each field's offset is a symbol under the struct's name: `sprite.name`
  is 2, and `sprite.pos.y` is 1. The struct's name itself is not a
  symbol. `size(sprite)` is the struct's size, 14, and `size(sprite.name)`
  a field's, 8.
- A struct's name follows the namespaces around it, as a label's does
  (`dos.fcb`), and the struct can be used above its definition.
- `name struct size` makes the struct exactly `size` bytes, padded with
  00h that no value can be given for. Fields of more bytes are an error.
  `obj struct 16` keeps an object at 16 bytes as fields are added.

### Laying out a struct

- A struct's name in place of a mnemonic lays it out, as `db` would. A
  label on the line names each field under it: `hero.pos.y` is the
  address of hero's `pos.y`.
- Values are given in the order of the fields, or as `field=value` after
  those given in order. A field that is left out, or left blank (`, 'X'`),
  keeps its default.
- A string is padded to its field with the `ds` fill, or with 00h. A
  number fills the field, low byte first. A `dw` field's value is a
  number, even `'c'`. A struct field's value is a list of that struct's
  values, `[5]` or `[x=5]`.
- In `bss`, a struct only reserves memory and takes no values; the labels
  are the same.
- In the debug information, the label of a struct, or of one of its
  fields, has its size (what a watchpoint on it watches), and the offsets
  are among the `equs`.

### Unions

```asm
lift    struct                  ; goes between top and bottom
top     db 0
bottom  db 0
        ends

params  union                   ; what an object's kind keeps
lift    lift
wait    db 0                    ; a drip: the updates between drops
        ends

obj     struct 8
kind    db 0
k       params                  ; obj.k.lift.top and obj.k.wait are both 1
        ends

        data
cage    obj 1, [lift=[10, 40]]
drip    obj 2, [wait=25]
```

- `name union` up to `ends` is a struct whose fields all start at offset
  0, sharing the same bytes. It is as long as its longest field, or the
  size given. It is used like a struct, on its own or as a struct's field.
- Without a value, each byte of a union comes from the first field, in
  order, that covers it.
- A value is given to one field only, by name or in order: `[lift=[10,
  40]]`. Values for two fields are an error.

### At an address

A struct whose bytes are not the program's, such as a system table,
another program's data, or a buffer read as a struct, can be named at
its address without being laid out:

```asm
        include 'cpm3.inc' as cpm

scb     cpm.scb at 9ch          ; the SCB, at 9Ch of its page
values  cpm.scb_values at 90h   ; the 12 bytes before it

        ...                     ; H: the SCB's page
        mvi l, scb.user         ; 9Ch + the field's offset
        mov a, m

fcb     cpm.fcb at buffer       ; the buffer read as an FCB
        lda fcb.cr
```

- `name struct at address` defines `name` as `address`, and names each
  field under it, `name.field`, as laying the struct out at that address
  would. It places and reserves nothing, so the section and `$` are
  unchanged.
- It takes no values, since the bytes are not the program's.
- The address is an expression that can use any names, above or below,
  as an `equ` can. An address in a moved segment stays one: `lxi h,
  fcb.cr` there is in the segment's relocation table.
- `name` does not start a scope for local labels, as an `equ` does not.
- In the outputs, `name` and its fields are `equ`s, not labels. The
  address is often not one the program can use as it is, such as an
  offset within a page, so the debugger does not name memory with them.

## Macros

```asm
print   macro text              ; print a string kept in const
        lxi b, cstr(text)
        call rb.ttcon
        endm

pushr   macro regs...           ; push each pair, in order
        for r, regs
        push r
        endm
        endm

popr    macro regs...           ; pop them, last first
        for r, reverse(regs)
        pop r
        endm
        endm

main:   pushr b, d, h
        print 'Hello'
        popr b, d, h
        ret
```

### Defining and using a macro

- `name macro params` up to `endm` defines a macro. A line then uses it
  as it would a mnemonic: `print 'Hello'`.
- A macro must be defined above its first use. It cannot have the name of
  a mnemonic or a directive. Its name follows the namespaces around it,
  as a label's does (`tx.print`).

### Parameters and arguments

- Parameters are names, but not register names. `row=0` gives a parameter
  a default for when its argument is left out; without a default, a
  missing argument is blank.
- The last parameter can be `name...`, which takes the remaining
  arguments as a list, `[b, d, h]`.
- An argument can contain commas inside parentheses, brackets or quotes.
- In the body, each parameter's name stands for its argument's text,
  except inside quotes.
- An argument means what it would on the line that uses the macro:
  `.done` is the caller's local label, and `foo` is the caller's `foo`,
  even if the macro's own file has a `foo`. The listing shows such a name
  as `^foo`. `@+` and `@-` cannot be arguments.

### Names inside a macro

- Each expansion is a scope of its own. Its local labels (`.loop`) and
  anonymous labels belong to that expansion: they do not clash with
  another expansion's or the caller's, and they are not symbols.
- The body's other names are those of where the macro is defined. A label
  without a dot in a macro is a global label, so using the macro twice
  defines it twice, which is an error.
- `..name` in a macro is a local label, or a `set` name, of the scope the
  macro is used in: `jmp ..done` in a macro used in `draw` is `jmp
  draw.done`. Macros that work together in a routine can keep what they
  share there, each routine its own. In a macro used by another macro, it
  belongs to that macro's expansion. Outside a macro, it is an error.

### Joining text: `{name}`

`{name}` joins a parameter's text to the text around it, to build names.
`{upper(name)}` and `{lower(name)}` change its case first, of the
letters A to Z (others, such as `ä`, stay as they are):

```asm
sfx     macro name              ; sfx jump: the effect sfx_jump
        lxi h, sfx_{name}
        call snd_play
        endm

dirty   macro part              ; dirty oil: S_OIL to set_dirty
        mvi a, S_{upper(part)}
        call set_dirty
        endm
```

The same works with a `for` name and with a string or list that `set`
gave a name. The case of a string changes inside its quotes:
`{upper(text)}` with `'hi'` is `'HI'`.

### Repeating for each item: `for`

`for name, list` up to `endm` assembles the lines in between once for
each item of `list`, with `name` standing for the item, inside a macro or
outside one. A list is items separated by commas, with or without
brackets (`b, d, h` or `[b, d, h]`), a `name...` parameter, a name that
`set` made a list, or `reverse(list)`.

### Testing arguments

These functions look at an argument's text, for `if` and other
expressions. All but `count` give 1 or 0:

| Function | Value |
|---|---|
| `same(x, y)` | 1 if the texts are the same apart from spaces; registers in any case. |
| `reg(x)` | 1 if `x` is a register (`a` to `l`, or `m`). |
| `pair(x)` | 1 if `x` is a register pair (`b`, `d`, `h`, `sp`, `psw`). |
| `const(x)` | 1 if `x` is a value whose names are all defined above it, not a register. |
| `blank(x)` | 1 if `x` is empty, as an argument left out, or `[]`. |
| `defined(name)` | 1 if `name` is defined above: a label, a constant or a `set`. |
| `count(list)` | The number of items in the list. |

```asm
put     macro r, v=0            ; r = v; for A = 0 the flags change
        if const(v) & same(v, 0) & same(r, a)
        xra a
        else
        mvi r, v
        endif
        endm
```

### Values that change: `set`

`name set value` gives a name a value that a later `set` can change. A
macro can keep a count, or what it did, for the next use. The value is a
number (`x + 1`), a string (`'Hello'`) or a list (`[b, d, h]`), and the
next `set` can give it a different kind.

- A string or a list is text. Wherever the name appears, except as a
  label or in `defined()`, the text is put in its place, as a parameter's
  is: `msg set 'Hello'` then `db msg, 0`; `regs set [b, d]` then `for r,
  regs`. The text is taken when it is set, including any macro arguments
  in it. A list where a number is needed is an error.
- A `set` name can be used after its first `set` in the source, and has
  the value of the last `set` above the use.
- A `set` name is not in the symbols or the debug information. A name
  defined by `equ` or as a label cannot be `set`.

### Strings: `cstr()`

`cstr('text'[, byte, ...])` places the string, any bytes given after it,
and a 0 at the end of `const` (the segment's `const` in a segment), and
gives its address. Each distinct string is placed once, and a string that
ends another, as `'lo'` ends `'Hello'`, uses the end of that one. The
listing shows the strings after everything else, each at its first use.

### Leaving out what does nothing: `opt`

With `opt on`, the default, an expansion leaves out a `mov` of a register
to itself: with `mov dst, src` in the body, `load a, a` makes no code. The
listing shows the line as `(left out)`. Code written directly is never
changed. `opt off` keeps expansions as written too, for code whose cycles
are counted.

### In the listing and the debugger

The listing shows an expansion under the line that uses the macro, with
its cycles added up on that line. Only the lines that place something are
shown, not its `if`, `for` or `set` lines. In the debug information, the
expansion's code is on the line that uses the macro, so a debugger steps
over a macro as over one instruction.

### macros.inc

The SDK's `macros.inc`, built in like the other include files, has macros
for saving register pairs:

```asm
        include 'macros.inc'

work:   save b, d, h            ; push b, push d, push h
        ...
        jz .out
        restore                 ; pop h, pop d, pop b
        ret
.out:   restore
        ret

        pushr b, d              ; push b, push d
        popr b, d               ; pop d, pop b
```

- `pushr` pushes the pairs in order. `popr`, given the same list, pops
  them in reverse order.
- `save` pushes the pairs and remembers their list in the routine, as
  `..saved_pairs`. Each `restore` after it in the same routine pops them in
  reverse order, so a routine can restore at each of its exits. A
  `restore` in a routine without a `save` is an error. A second `save`
  replaces the first, so saves do not nest; `pushr` and `popr` do.

  ```asm
  save    macro pairs...
          for r, pairs
          push r
          endm
  ..saved_pairs set pairs
          endm

  restore macro
          assert defined(..saved_pairs), 'restore without a save in its routine'
          for r, reverse(..saved_pairs)
          pop r
          endm
          endm
  ```

## Include files

`include 'name'` and `incbin 'name'` look for the file in this order:

1. beside the file that has the line;
2. in each folder given with `-I`, in order;
3. for `include` only, among the SDK's include files, which are built
   into juku-asm: `rombios.inc`, `ekdos.inc`, `ports.inc` and
   `macros.inc` (see the SDK's README). A file of the same name found
   earlier is used instead.

An absolute path is used as it is. Messages and the listing name a
built-in file as `<juku-sdk>/rombios.inc`.

### Namespaces

A plain `include` defines the file's names as they are, next to the
program's own. A program that includes `rombios.inc` that way cannot also
have its own `fill` or `move`. `as` and a list of names keep them apart:

```asm
        include 'rombios.inc' as rb
        include 'ports.inc' (t2_0, ppi1_c)

        call rb.fill
        in t2_0
        out ports.ppi1_a
        call fill               ; the program's own
        ret

fill:   mvi b, 20
        ret
```

- With `as rb`, every name the file defines is under `rb`: `tto` becomes
  `rb.tto`, just as a local label is under its label.
- With a list, the names in it are defined as they are, with their local
  labels: `(draw)` also gives `draw.loop`. The file's other names are under
  the name given with `as`, or else under the file's name without its
  extension (`ports`). A file whose name is not a valid name needs `as`.
  A listed name that the file does not define is an error.
- Inside the file, a name refers to the file's own definition if it has
  one, and otherwise to the includer's: the file's `helper` before the
  program's, and the program's `main` when the file has none.
- A file that the included file includes with a plain `include` is under
  the same namespace. One included with `as` or a list gets a namespace of
  its own inside it (`gfx.font.WIDTH`).
- An included file's labels never change the includer's scope: a `.next`
  after the `include` still belongs to the includer's last label.

The listing, the symbols and the debug information give each symbol's
full name (`rb.tto`). Every name in a program is defined once, so a full
name identifies the symbol, whichever file defines it.

## Outputs

### Image

`<out.bin>` has the bytes from the load address to the last byte placed,
with 00h in any gaps: the program's `code`, `const` and `data`, then the
segments' bytes.

### Listing (`-l`)

Each line's address, its first four bytes, the cycle count of an
instruction (for a conditional call or return, the count when taken), and
the line itself.

### Symbols (`-s`)

Every label, constant and struct field as `name 1234`, the value in hex,
sorted by name (upper case first). It leaves out `set` names and the
local labels of macro expansions.

### Debug information (`-g`)

JSON, version 3. For the program under [Source](#source), saved as
`hello.asm` and assembled to `hello.bin`:

```json
{
  "version": 3,
  "image": "hello.bin",
  "load": 256,
  "size": 26,
  "entry": 256,
  "files": ["hello.asm"],
  "lines": [
    [256,0,5,3,1,1,1,1,1,1,1,3,1,1,1,3]
  ],
  "data": [[269,13]],
  "labels": [
    ["main",256],
    ["main.next",259],
    ["greeting",269,13]
  ],
  "equs": [
    ["tto",65497]
  ],
  "segments": []
}
```

- Paths are relative to the `.dbg` file.
- `lines`, `data` and `labels` are those of the program's own segment.
  `segments` has a row for each other segment, with its own
  ([Debugging](#debugging)).
- `data` lists the address ranges that `db`, `dw`, `ds`, `align` and
  `incbin` filled, joined where they meet.
- `labels` are `[name, address]`. A label on a line of data, or on memory
  reserved in `bss`, has a third field: the size of that line or memory,
  which is what a watchpoint on it watches. `equs` are `[name, value]`.
  Both are sorted by value. Memory reserved in `bss` is named in `labels`,
  not in `lines`.

#### `lines`

`lines` maps each instruction to the source line it came from, which is
what a debugger needs to stop at a line and to show where the program is.
It covers instructions only; `data` covers the rest. Each row is a run of
instructions that follow each other in memory, from one file:

```text
[address, file, line, length,  step, length,  step, length, ...]
```

- The first four numbers are the run's first instruction: its address, its
  file (an index into `files`), its line (the first line of a file is 1)
  and its length in bytes.
- Each `step, length` pair after them is the next instruction. It starts
  where the previous one ends, `step` lines further down, and is `length`
  bytes long. `step` is 1 for the next line, more when lines without
  instructions are in between, and 0 for another instruction on the same
  line: a macro's expansion is all on the line that uses it, and a
  one-line `rept` body repeats its line.
- A new row starts when the next instruction does not directly follow the
  last one in memory (data or an `org` is in between), is in another file,
  or is on a line above the last one, as on the next repetition of a
  `rept` body of several lines.

To read a row, start at its address and line, and for each pair add the
previous length to the address and the step to the line. The row above
reads:

| Address | Line | Bytes | Source |
|---|---|---|---|
| 256 | 5 | 3 | `main:   lxi h, greeting` |
| 259 | 6 | 1 | `.next:  mov a, m` |
| 260 | 7 | 1 | `ora a` |
| 261 | 8 | 1 | `rz` |
| 262 | 9 | 3 | `call tto` |
| 265 | 10 | 1 | `inx h` |
| 266 | 11 | 3 | `jmp .next` |

The other rules, in a program with a macro, a `rept`, and a byte of data
between two instructions:

```asm
        org 100h                ; line 1
        include 'macros.inc'
main:   pushr b, d              ; line 3: push b, push d
        mvi a, 1
        rept 2
        nop                     ; line 6, twice
        endm
        db 0                    ; data: the run ends
        ret                     ; line 9
```

```json
"lines": [
  [256,0,3,1,0,1,1,2,2,1,0,1],
  [263,0,9,1]
]
```

`push b` is at 256 on line 3, and `push d` on the same line (`0,1`).
`mvi a, 1` is one line further down (`1,2`), the first `nop` two lines
further (`2,1`), and the second `nop` on the same line (`0,1`). The `db 0`
at 262 is not an instruction, so `ret`, at 263, starts a new row.

The Juku emulator's debug server, `juku-dap` in juku-emu, reads this
format.
