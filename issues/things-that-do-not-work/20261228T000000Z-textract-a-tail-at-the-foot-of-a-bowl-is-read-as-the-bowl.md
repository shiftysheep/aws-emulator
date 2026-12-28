Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: textract.get-document-text-detection-pages-three-page-pdf-by-max-results
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract.get-document-text-detection-pages-three-page-pdf-by-max-results|run#27|AssertionError|assert where == [n], f"marker {marker!r} rendered on page {n} was read on pages {where!r}"
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: 2733d2ac349ef48bed6d940323a6c1ad1b792b84

# Textract reads the marker printed on one page of a multi-page PDF as another letter: a tail at the FOOT of a bowl is read as the bowl alone

> _Split out of `20261222T041203Z-textract-tables-cell-token-and-async-pdf-page-marker-misread.md`,
> whose other cause is resolved: a counter a character closes and a mark does not enclose was
> charged to that character as detail the rendering took even where the mark's ink did not reach
> across that bowl at all, so a `C` whose own face draws its terminals long was read as the `O` its
> ink lies inside. That cause is fixed; this one still diverges, so it keeps its own key here._

## Operation
GetDocumentTextDetection

## Description
GetDocumentTextDetection on a multi-page PDF omits one page's distinctive text.
AWS: Smithy: GetDocumentTextDetection(JobId required, MaxResults, NextToken) -> JobStatus, Blocks,
NextToken, DocumentMetadata; Block$Page "The page on which a block was detected ... Page values
greater than 1 are only returned for multipage documents that are in PDF or TIFF format". The union
of all paged responses of a SUCCEEDED job covers every page of the PDF, so a word printed only on
page n appears in a WORD or LINE block whose Page is n.
Emulator: the job reaches SUCCEEDED with DocumentMetadata.Pages 3 and pages correctly over
MaxResults=50 (PAGE blocks on pages [1,2,3]), but the marker printed only on page 2 is in no
returned block: replay reports marker 'QUARTZ' rendered on page 2 "was read on pages []".

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator:

[mismatch] textract.get-document-text-detection-pages-three-page-pdf-by-max-results
  AssertionError: marker 'QUARTZ' rendered on page 2 was read on pages []

## What is already established, so the next fixer need not repeat it
Measured off the emulator's own reading of the recorded document, with the recogniser instrumented:

* the structure is right: every page of the document draws ONE picture (a 1700x2200 JPEG), each
  picture is decoded and recognised, and the blocks of all three pages are returned;
* the line that carries the marker reads `SEGTION OUARTZ` — the page's `Q` is read as `O` and its
  `C` as `G`. Nothing is dropped: the defect is which CHARACTER the ink is named;
* that `Q`'s mark measures 36x43 pixels on a line whose capitals are 41 pixels, and carries no ink
  above or below its own box: the face the page is set in draws the `Q`'s tail AT THE FOOT of the
  bowl, inside the capital height, rather than below the baseline. Its candidates are
  `O 0.922` against `Q 0.865`, both from the same cut of the bank;
* every cut of the bank that draws a `Q` sets that tail BELOW the baseline — its ink stands 1.17 to
  1.29 capital heights tall — except the embedded 8x8 bitmap font and one X11 fixed face, whose
  rasters are far too coarse to meet an anti-aliased mark 43 pixels tall. The one stroke that
  separates an `O` from a `Q` is therefore measured where the TEMPLATE's own face lays it, which is
  not where this page's face lays it, and no measure of the two grids recovers it: the tail is a
  twentieth of the mark's ink and the mark's width profile is NARROWER at its foot than the `O`
  cut's, so neither the agreement, the shape counts nor the band profile sees it;
* the same page's `C` read as `G` is the same gap in the same family.

So what this cause needs is a cut of that family in the recogniser's bank — a Helvetica-metric
grotesque, whose `C` stands about 0.9 capital heights wide with terminals cut at its widest point
and whose `Q` sets its tail at the foot. No crate available to this workspace ships one:
`liberation-fonts`, `liberation-sans`, `arimo`, `nimbus-sans`, `fira-sans` and `ttf-opensans` are
absent from the registry, and `u8g2-fonts` (which carries the X11 Helvetica bitmaps) declares no
license. Adding the families that ARE available — `dejavu::sans`, `dejavu::sans_mono`,
`dejavu::serif::bold` — names neither letter correctly, because all of them descend their `Q` and
draw a `C` with a wider aperture, and it makes other readings worse (tried and reverted).

## Steps to Reproduce
Build a 3-page PDF where each page prints one marker word unique to that page in a Helvetica-metric
grotesque, rasterise its pages, put it in S3, StartDocumentTextDetection on it, poll
GetDocumentTextDetection(MaxResults=50) to SUCCEEDED and page via NextToken to the end; search the
union of blocks for each marker — the marker whose word carries a `Q` is in no block, because the
page's `Q` is read as an `O`. Replay
textract.get-document-text-detection-pages-three-page-pdf-by-max-results.
