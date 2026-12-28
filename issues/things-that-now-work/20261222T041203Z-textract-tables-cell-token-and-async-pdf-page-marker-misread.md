Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: textract.analyze-document-tables-cell-grid-maps-rendered-tokens
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract.analyze-document-tables-cell-grid-maps-rendered-tokens|run#14|AssertionError|assert holders == [pos], f"token {token!r} rendered at {pos!r} was read in cells {holders!r}"
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: 2733d2ac349ef48bed6d940323a6c1ad1b792b84

# RESOLVED: Textract read a token the page printed in a TABLES cell as something the page never drew

> _Split out of `20261222T041203Z-textract-ocr-text-layer-drops-and-misreads-rendered.md`, whose
> other two causes are resolved: the recogniser's template bank held no SERIF family, so a page set
> in the face most printed documents are set in was read as the grotesque letter each of its letters
> stands nearest._
>
> _Cause 2 of this report — the marker printed on one page of a multi-page PDF
> (`textract.get-document-text-detection-pages-three-page-pdf-by-max-results`) — STILL DIVERGES and
> is split out in turn, with its own key and the evidence gathered for it, into
> `issues/things-that-do-not-work/20261228T000000Z-textract-a-tail-at-the-foot-of-a-bowl-is-read-as-the-bowl.md`.
> This report is resolved for cause 1 and carries cause 1's key alone._

## Operation
AnalyzeDocument

## Description
AnalyzeDocument(TABLES) CELL blocks did not carry the token rendered at their
(RowIndex, ColumnIndex).
AWS: Smithy: Block$RowIndex "The row in which a table cell is located. The first row position is 1",
Block$ColumnIndex the same for its column, both returned only by the analysis operations; a CELL is
a CHILD of a TABLE and holds its text through its own CHILD WORD blocks. For a ruled grid with one
printed token per cell, the token rendered at row r, column c is reachable as a CHILD WORD of the
CELL whose RowIndex is r and ColumnIndex is c, and of no other cell.
Emulator: replay reported the token 'BRICK' rendered at (RowIndex 1, ColumnIndex 2) "was read in
cells []" — the TABLE and CELL blocks were returned and no orphan-cell assertion fired, so the cell
grid itself was right and the cell's CHILD WORD text did not include the token.
Traces: textract.analyze-document-tables-cell-grid-maps-rendered-tokens.

## What it was
The grid's tokens came back spelled with a letter the page never drew: 'BRICK' as 'BRIOK' and
'CLOUD' as 'OLOUD'. A COUNTER is ground a character's own strokes close around, and the recogniser
charged a counter a character closes and a mark does not enclose HALF of one in every case
(`glyphs::STROKE_LOST`) — the allowance for detail a page's own rendering takes away — and charged
it nothing at all in the comparison of the ink as drawn. Over a bank of a few dozen cuts some
face's `O` lays its ring exactly over the ink of a `C` whose own face draws its terminals long: for
the recorded grid that `O` agreed 0.892 against the best `C`'s 0.833, and half a counter (0.025)
did not cover the difference.

## The rule it now follows
A counter missing from a mark is detail a rendering took only where it could have taken it: a ring
it BROKE keeps its counter (ground open over a notch is counted enclosed) and a counter small
enough to FILL IN fills with ink. Where the mark's ink does not reach across that bowl at all —
ground running clear out of the letterform over bands of the mark's own height — the letterform is
drawn OPEN there, and the character drawn around a closed counter accounts for the whole of it
(`Mark::counters_left_open`, `Profile::apart`). Asserted over a table of inks in
`src/state/ocr/glyphs/open_bowls.rs` and over pages of round-lettered words in
`src/state/ocr/round_letterforms.rs`.

## Steps to Reproduce (now passing)
Render a PNG with a ruled 3x3 table, one distinct printed token centred in each cell; call
AnalyzeDocument(Document.Bytes, FeatureTypes=['TABLES']); for each CELL, join its CHILD WORD Texts
and index by (RowIndex, ColumnIndex) — the token rendered in a cell is found under its own
(RowIndex, ColumnIndex) and under no other. Replay
textract.analyze-document-tables-cell-grid-maps-rendered-tokens.
