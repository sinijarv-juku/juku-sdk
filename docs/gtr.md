# GTR picture files

GTR ("Graafika- ja tekstiredaktor", graphics and text editor) is a
mouse-driven drawing program for the Juku. Its manual was published by
EKTA, Tallinn, in 1989, and the program calls itself "Turbo GTR 2.5B". It
saves three kinds of files:

| Extension | What it holds | Size |
|---|---|---|
| `.PIC` | a whole screen drawn in free mode, as a compressed bitmap | varies |
| `.PCD` | a screen drawn in straight mode, as a list of shapes | varies |
| `.PCC` | a sprite: a rectangle cut from the screen | always 1024 bytes |

This page describes all three. It is based on GTR's own code, the
routines that save, load and draw each kind of file, and on files GTR
wrote that survive on old disks. The SDK has no tool that reads or writes
them. The sample files in [gtr/](gtr/) were made for this page and
checked with a reader written from GTR's code. They have not been loaded
into GTR itself.

## The screen

GTR draws on the Juku's 320 × 240 screen. Each line is 40 bytes, starting
at D800h in memory. The most significant bit of a byte is its leftmost
pixel, and a set bit is a white pixel.

GTR uses the top 230 lines of the screen for the picture. That is 23 rows
of text, of 10 lines each. The 24th row holds GTR's menu and status line,
and is not part of the picture.

- A text position is a row (0 to 22) and a column (0 to 39).
- A point is x (0 to 319) and y (0 to 229), with 0, 0 at the top left.

## Text lists

GTR keeps text apart from the drawing, as characters rather than pixels.
PIC and PCD files both start with the text, in two lists:

1. the text written in reverse video (dark letters on a white background),
2. the text written in normal video.

Each list is a series of records, and the byte FFh ends the list:

| Byte | Meaning |
|---|---|
| row | the text row, counted from 0 |
| column | the column, counted from 0 |
| n | the number of characters that follow (0 means 256) |
| n bytes | the characters |

A file with no text starts `FF FF`. The text is written with the
console output, at its row and column, and each character covers the
8 × 10 pixels beneath it.

## PIC: compressed screens

A PIC file has three parts:

```text
text list 1   FF   text list 2   FF   mode   graphics stream
```

**The mode byte** says in which order the stream fills the screen:

| Mode | Order |
|---|---|
| 00h | by rows: line 0 from left to right, then line 1, and so on, as screen memory is laid out |
| FFh | by columns: the 230 bytes down the leftmost 8 pixels, then the 230 bytes down the next 8, and so on, 40 columns |

GTR packs each picture both ways when saving and keeps the shorter. Of
the files examined, five in six are by columns.

Any other mode byte means the file has text only, with no graphics.

### The graphics stream

The stream describes the picture's 9200 bytes (230 lines of 40 bytes) as
a series of records. The records come in pairs: a **fill slot**, then a
**data slot**, then a fill slot again, and so on.

- A fill slot holds a run of black or white bytes.
- A data slot holds anything else: bytes copied as they are, or a run of
  any byte value.
- Either slot can be empty, written as one 00h byte.
- An empty fill slot followed by an empty data slot (`00 00`) ends the
  picture.

**Fill slot.** The first byte is `cLnnnnnn`. Bit 7, c, is the color: 0
for black (00h bytes) or 1 for white (FFh bytes). Bit 6, L, picks the
short or the long form:

| Form | Bytes | Fills |
|---|---|---|
| short | `c0nnnnnn` | n bytes, 1 to 63 |
| long | `c1hhhhhh` `ll` | hhhhhh × 256 + ll bytes, up to 16383 |

**Data slot.** The first byte's top two bits pick one of four forms:

| Form | Bytes | Gives |
|---|---|---|
| short copy | `00nnnnnn`, then n bytes | the n bytes as they are, 1 to 63 |
| short run | `01nnnnnn` `vv` | n copies of byte vv |
| long copy | `10hhhhhh` `ll`, then the bytes | hhhhhh × 256 + ll bytes as they are |
| long run | `11hhhhhh` `ll` `vv` | hhhhhh × 256 + ll copies of byte vv |

**A count of 0.** GTR's reader counts a low count byte of 0 as 256: a
long count of `01 00` gives 512 bytes, not 256, and a short run `40 vv`
gives 256. Of the files examined, only one has such a count, so GTR's
packer seldom if ever writes one, but a reader should follow the same rule
to show the files as GTR does.

### Sample

[gtr/sample.pic](gtr/sample.pic) holds 55 bytes, padded with zeros to
128, as GTR writes files in whole 128-byte records:

![The sample PIC: the word GTR in reverse video at the top, a white band, a
checkered band, a dashed line, and "Juku 1989" near the
bottom](gtr/sample-pic.png)

```text
02 12 03 47 54 52           text list 1: row 2, column 18, 3 characters, "GTR"
FF                          end of list 1
14 0F 09 4A 75 6B 75 20     text list 2: row 20, column 15, 9 characters,
   31 39 38 39                "Juku 1989"
FF                          end of list 2
00                          mode: by rows

47 D0                       fill:  black, long, 07D0h = 2000 bytes (lines 0-49)
C0 A0 FF                    data:  long run, 00A0h = 160 bytes of FFh (lines 50-53)
40 50                       fill:  black, long, 0050h = 80 bytes (lines 54-55)
68 AA                       data:  short run, 28h = 40 bytes of AAh (line 56)
00                          fill:  empty
68 55                       data:  40 bytes of 55h (line 57)
00                          fill:  empty
68 AA                       data:  40 bytes of AAh (line 58)
00                          fill:  empty
68 55                       data:  40 bytes of 55h (line 59)
40 60                       fill:  black, long, 60h = 96 bytes (lines 60-61, and 16 bytes of line 62)
08 FF 00 FF 00 FF 00 FF 00  data:  short copy, 8 bytes (dashes in the middle of line 62)
5A 28                       fill:  black, long, 1A28h = 6696 bytes (the rest)
00                          data:  empty
00 00                       end
```

The counts add up to 9200 bytes. In a file GTR wrote, the rest of the
last record is whatever was in its memory.

### Showing a PIC in a program

PMOOD ("GTR-i pildilugemismoodul", GTR's picture-reading module) draws a
PIC from memory: the graphics first, then the two text lists over them.
Its graphics code is GTR's own reader. A program loads the file, then
passes its address on the stack:

```asm
        lxi h, picture
        push h
        call pmood              ; draws the picture and removes the address
```

## PCD: shapes

In straight mode GTR remembers what was drawn as shapes, by their
coordinates, rather than as pixels. A PCD file is that list:

```text
text list 1   FF   text list 2   FF   10 sections   10 zero bytes
```

Each section holds one kind of shape. It is a count byte, then that many
records. The sections always come in the order of the table below, and an
empty section is a single 00h byte.

**Points.** A point P is 3 bytes: x as a 16-bit word, low byte first,
then y as a byte. For example, `37 01 DD` is x = 0137h = 311, y = DDh =
221.

| # | Section | Record | Bytes |
|---|---|---|---|
| 1 | lines | P1, P2: a line between them | 6 |
| 2 | rectangles | P1, P2: opposite corners | 6 |
| 3 | circles | P, r: center and radius in pixels | 4 |
| 4 | polylines | n, P0, P1 … Pn: lines from P0 to P1, P1 to P2, and so on | 3n + 4 |
| 5 | line fans | n, P0, P1 … Pn: a line from P0 to each of P1 … Pn | 3n + 4 |
| 6 | rectangle fans | n, P0, P1 … Pn: a rectangle from P0 to each of P1 … Pn | 3n + 4 |
| 7 | concentric circles | n, P0, r1 … rn: circles around P0 | n + 4 |
| 8 | arrowheads | d, P: an arrowhead with its tip at P | 4 |
| 9 | fills | P, p: fill the area around P with pattern p | 4 |
| 10 | data fields | see below | 8 |

- Sections 4 to 7 are what GTR's Multiply command makes: one shape repeated
  from a shared point. GTR keeps each record in 40 bytes of memory, so a
  record holds at most 12 points, or 36 radii.
- An arrowhead's d is the letter `U`, `D`, `L` or `R`, the direction it
  points. It is two diagonal strokes from the tip, each 3 pixels across
  and 3 pixels up or down. The shaft is a separate line.
- A fill paints the black area around P, up to the white lines that
  enclose it, with one of GTR's ten patterns (below).
- No color is stored: shapes are drawn in white.

When GTR loads a PCD, it draws the text, then sections 1 to 8, then the
fills, so a fill sees every line.

### Fill patterns

The patterns are 8 × 8 pixels, aligned to the screen's bytes and
repeating every 8 lines. These are their bytes, top row first, as they
are in GTR:

![GTR's ten fill patterns, numbered 0 to 9](gtr/fill-patterns.png)

| p | Bytes | Looks like |
|---|---|---|
| 0 | `88 44 22 11 88 44 22 11` | diagonal lines |
| 1 | `FF FF FF FF FF FF FF FF` | solid white |
| 2 | `55 AA 55 AA 55 AA 55 AA` | fine checkerboard |
| 3 | `E2 F4 F8 7C 3E 5E 8E 01` | woven diagonals |
| 4 | `F0 F0 F0 F0 0F 0F 0F 0F` | large checkerboard |
| 5 | `55 EE 55 BB 55 EE 55 BB` | dense dots |
| 6 | `88 9C 88 41 22 1C 22 41` | rings |
| 7 | `08 08 7F 1C 1C 22 41 00` | stars |
| 8 | `C0 60 30 19 03 06 0C 18` | zigzag |
| 9 | `FF 80 80 80 FF 08 08 08` | bricks |

### Data fields

A data field marks a place on the screen where a program is meant to show
a value, which makes a PCD a screen form as well as a drawing. GTR shows
a field as a row of `#` characters, one for each character of its length.

| Byte | Meaning |
|---|---|
| 0, 1 | the field's name, two characters |
| 2 | the text row; bit 7 set: the field is a column of values, one row each |
| 3 | the text column; bit 7 set: the field is a row of values |
| 4 | the length in characters |
| 5 | the type: `I`, `R`, `H`, `E`, `S` or `B` |
| 6 | the number of digits after the decimal point, 0 to 9, asked for type `R` only |
| 7 | not known |

GTR asks for the index as `V`, `H` or `M` and stores it in the two bit 7
flags: `V` sets the row's, `H` the column's, and `M` both. GTR has a
routine that finds a field by its name and moves the cursor to it, given
an index i, and for `M` a second index j:

- `V`: i rows down, a column of values;
- `H`: i × (length + 1) columns to the right, a row of values with a space
  between them;
- `M`: i rows down and j × (length + 1) columns to the right, a table.

GTR's prompt gives no names for the types. They are probably integer,
real, hexadecimal, exponent, string and binary, but this is not
confirmed.

### Sample

[gtr/sample.pcd](gtr/sample.pcd) holds 89 bytes, padded with zeros to 128:

![The sample PCD: a frame, the word PLAN in reverse video, an arrow, a
zigzag line, three circles with a filled center, and "Total:"
followed by a field of six # characters](gtr/sample-pcd.png)

```text
01 02 04 50 4C 41 4E          text list 1: row 1, column 2, "PLAN"
FF
15 02 06 54 6F 74 61 6C 3A    text list 2: row 21, column 2, "Total:"
FF

01                            1 line:
   14 00 28  96 00 28           (20, 40) to (150, 40)
01                            1 rectangle:
   08 00 08  37 01 DD           (8, 8) to (311, 221), the frame
01                            1 circle:
   F0 00 64  1E                 center (240, 100), radius 30
01                            1 polyline:
   03  14 00 B4                 3 lines, from (20, 180)
       3C 00 8C  64 00 A0       to (60, 140), to (100, 160),
       8C 00 78                 to (140, 120)
00                            no line fans
00                            no rectangle fans
01                            1 set of concentric circles:
   02  F0 00 64  0A 14          2 circles around (240, 100), radii 10 and 20
01                            1 arrowhead:
   52  96 00 28                 'R', pointing right, tip at (150, 40)
01                            1 fill:
   F0 00 64  02                 at (240, 100), pattern 2
01                            1 data field:
   54 54  15  09  06  49        name "TT", row 21, column 9, 6 characters, type 'I',
   00  00                       no decimals, unused
00 00 00 00 00 00 00 00 00 00 the end
```

The arrowhead makes the line an arrow. The fill point is inside the
smallest circle, so only that circle is filled.

## PCC: sprites

GTR's Sprite command cuts a rectangle from the screen and can paste it
anywhere, in free mode. A PCC file is the cut rectangle:

| Byte | Meaning |
|---|---|
| 0 | the left edge: one bit set, for the pixel of the first byte where the sprite's leftmost column is (80h: the byte's first pixel, 01h: its last) |
| 1 | no meaning (see below) |
| 2 | the width in bytes |
| 3 | the height in lines |
| 4 … | width × height bytes of the screen, row by row |

The file is always 1024 bytes. GTR writes its whole sprite buffer, so the
bytes after the sprite are whatever was left in that memory. GTR lets a
sprite of up to 1023 bytes be cut, but saves only one of up to 956 bytes
intact: in a larger one, bytes 956 to 959 are lost.

**Why byte 0 is needed.** A sprite is stored with its pixels where they
were on the screen, which need not be at the start of a byte. To paste
it, GTR shifts the whole sprite left or right a pixel at a time until byte
0 matches the pixel the mouse points at, then ORs it onto the screen, so
the black parts of a sprite let the picture show through. The width
includes one spare byte, on the right, to shift into.

**Why byte 1 has no meaning.** To save, GTR moves the sprite up 4 bytes in
memory, then writes bytes 0, 2 and 3. Byte 1 keeps what was there, which
is a copy of the sprite's own second byte.

### Sample

[gtr/sample.pcc](gtr/sample.pcc) is an 8 × 8 face. The first 20 bytes are
the sprite, and the remaining 1004 are zero:

![The sample sprite, enlarged: a round smiling face, 8 pixels wide and
high, at the left of a 16-pixel-wide sprite](gtr/sample-pcc.png)

```text
80                       left edge: the first pixel of a byte
00                       a copy of the second sprite byte
02                       2 bytes wide (the face's 8 pixels and a spare byte)
08                       8 lines high
3C 00                    ..####.. ........
42 00                    .#....#. ........
A5 00                    #.#..#.# ........
81 00                    #......# ........
A5 00                    #.#..#.# ........
99 00                    #..##..# ........
42 00                    .#....#. ........
3C 00                    ..####.. ........
```

Cut 3 pixels further to the right, the same face would be saved as below,
with byte 0 at 10h, the fourth pixel:

![The same face shifted 3 pixels to the right](gtr/sample-pcc-shifted.png)

```text
10 80 02 08
07 80  08 40  14 A0  10 20  14 A0  13 20  08 40  07 80
```

## Where this comes from

The layouts are taken from these routines in GTR.COM, Turbo GTR 2.5B
(27520 bytes), for anyone who wants to check them:

| Address | Routine |
|---|---|
| 2643h, 26A1h | write and read a file |
| 2D6Fh | pack the screen for a PIC |
| 2DACh | unpack a PIC; PMOOD's code is the same |
| 1047h | write a PCD's sections |
| 0B06h | find a loaded PCD's sections |
| 3CA5h | draw a PCD: the text, the shapes and the fills |
| 3CD6h, 3CDFh | find a data field and move the cursor to it |
| 3E11h | print a text list |
| 4850h, 488Fh | save and read a sprite |
| 4C37h, 4CC2h | shift a sprite and paste it |
| 3DB6h | the ten fill patterns |
| 4284h | fill an area |

The meaning of each command comes from GTR's user manual ("Graafika- ja
tekstiredaktor GTR, kasutaja juhend", EKTA, Tallinn 1989) and its menus.
