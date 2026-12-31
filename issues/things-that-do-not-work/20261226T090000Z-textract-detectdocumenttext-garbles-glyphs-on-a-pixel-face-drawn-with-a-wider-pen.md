Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehend__rekognition__textract__translate.rendered-image-matrix-text-reads-back-through-ocr-translation-and-entities comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities
Issue-Key: comprehend__rekognition__textract__translate.rendered-image-matrix-text-reads-back-through-ocr-translation-and-entities|run#6|AssertionError|assert score >= _TOKEN_RECALL, (
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127 com.amazonaws.rekognition#RekognitionService com.amazonaws.textract#Textract com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: ed8ee16c1b9c85064ac97824db71d0c94de45e20

# textract: DetectDocumentText garbles the glyphs of a page set in a pixel face drawn with a pen wider than the ground it leaves

> _Split out of `20261225T192903Z-comprehend-rekognition-textract-translat-comprehend-rekognition-textract-translate-2-net-new-causes.md`, whose other cause (TranslateText answering a supported pair with text part source language and part target) is fixed. This file carries the Textract cause alone, with what has since been measured about it, so the record keeps it open._

## Operation
DetectDocumentText

## Description
DetectDocumentText mis-recognises characters on a page rendered in a small pixel (bitmap) font,
returning LINE/WORD text that is not what the page drew.

AWS: Smithy (`com.amazonaws.textract#DetectDocumentText` -> `DetectDocumentTextResponse.Blocks`:
`BlockList` of `Block`): `Block.Text` is documented "The word or line of text that's recognized by
Amazon Textract", LINE is "a string of space-delimited, contiguous words that are detected on a
document page", and WORD is "a word detected on a document page ... one or more ISO basic Latin
script characters that aren't separated by spaces". The requirement: for a legibly rendered page of
plain lower-case ASCII English words, the LINE blocks' `Text` (and the WORD children that spell it)
reproduce the words the page drew, so that a client can recover the page's text. The model states
no accuracy floor, so the floor is recorded behaviour: real Textract reads these renderings back
essentially exactly, and the check accepts any read recovering >= 0.8 of each rendered line's
distinct tokens.

Emulator: HTTP 200 with the right block structure (one PAGE, the expected LINE count, WORD children
that spell the LINE text, tops descending the page), but the recognised characters are wrong: for a
page drawing "the market opens on the ninth of june" the LINE text came back as
"the nazwet epens en the ninth ot jvne" — 0.29 of the rendered tokens against the >= 0.8 floor. The
corruption is per-glyph substitution of visually similar characters while word and line
segmentation stay correct. The same check's vector-font images pass.

Why it matters: a client doing OCR gets a 200 and a well-formed block tree whose text it cannot
trust — no error, no low `Confidence` signal — so every downstream consumer (the key/value and
entity extraction the check runs next, search indexing, document classification) silently works on
words the document never contained.

## What has been measured about the page (added by the fixer that split this issue)
The recogniser was instrumented and the failing page's own pixels read back through the replay:

* its glyphs stand 20 px for an x-height letter and 28 px for an ascender, on a 4-px cell — every
  ink run on the page is 4, 8 or 12 px;
* its strokes are TWO cells wide around counters ONE cell wide: an `o` whose ring is thicker than
  the counter it encloses, an `f` with a foot, an `a` filled to a sliver.

That is a pixel face drawn with a pen one pixel wider than the face cuts its strokes with. Every cut
in the recogniser's bank is drawn with its face's own pen, so such a mark is named after whichever
character lays the most ink down, which is exactly the substitution class observed (`o`→`e`,
`u`→`v`, `f`→`t`, `a`→`e`, `n`→`m`). The same defect shows at page 2 of the PDF unit as `l` read as
`i` (`billing`→`biiiing`, `help`→`heip`), and reproduces locally as `l` read as `f` on a page set in
the outline face at 14 px.

## Approaches already tried, and what each cost
All four were implemented and measured against `services/service-com-amazonaws-textract-textract`;
none was submitted, because each either re-words the misread or breaks readings that work today.

1. HEAVY cuts of the small pixel faces in the bank (each face's own sheet drawn with a two-pixel
   pen). Pages drawn that way then read back exactly, but two of the module's own bank invariants
   break — `a_face_agrees_with_its_own_character_best` (the pen closes `c` onto `o` and `0` onto
   `O`, so one cut can no longer tell two characters apart) and
   `a_bare_stem_carries_no_stroke_along_it` — and a filled picture reads as `M`/`S`, because
   `drawn_as_an_area` lets any cut of the named character vouch that the ink is strokes. On the
   recorded page the reading changed without recovering (`tho mazket qpens en tho minth ot juno`).
2. Two further real pixel families (ProFont, IBM437) added to the bank: they fix pages set in those
   faces and cost four existing readings (`SIGNAL`→`51GNAL`, `10.00`→`10.OO`, `6859`→`6989`, a bare
   stem read as `t`).
3. HEAVY cuts of the proportional outline face at a pen of a quarter of the size: far worse — the
   dilated anti-aliased templates match almost anything.
4. STROKE-WEIGHT NORMALISATION of the mark (measure each mark's stroke width and the ground it
   leaves, erode by that pen, name the thinned mark). Instrumented over a heavy page: 20 660 marks
   measure as heavy and 13 602 of the thinned marks are named, but the thinned reading beats the
   reading of the ink as drawn only 866 times — a square-kernel erosion is not the face's own cut,
   so the correct reading scores BELOW the inky wrong one; preferring it regardless drops the page
   altogether, because the page-level confidence (`PageRead::read_share`,
   `MOST_PAGE_INK_A_READING_NAMES`) then reads the page as carrying no text.

## What it appears to need
A reading that normalises stroke weight faithfully (a morphological opening or a stroke skeleton
rather than a square min-filter, with the page-level confidence measured on the normalised ink), or
a trained text recogniser. Template matching over a few dozen cuts cannot resolve a face the bank
holds no cut of at a five-pixel cell; the maintained Rust recognisers do not run in this emulator
(`ocrs` fetches its model files at runtime, the tesseract bindings need the native library or an
external process).

## Steps to Reproduce
1. Render a page of plain lower-case English lines in a small pixel font drawn with a pen one pixel
   wider than the face's own stroke (a 5x7-class face dilated by one pixel, each pixel drawn as a
   4x4 block) and submit it as PNG to `DetectDocumentText`.
2. Assert each LINE block's `Text` recovers >= 0.8 of its rendered line's distinct tokens.
3. Observe per-glyph substitutions of visually similar characters and a recall of ~0.29.
4. Repeat with the same text in a vector font to confirm the defect is specific to that raster path.
5. Replay `comprehend__rekognition__textract__translate.rendered-image-matrix-text-reads-back-through-ocr-translation-and-entities`
   to see the token-recall assertion fail on the third image.
