Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: textract.detect-document-text-reads-rendered-text
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract.detect-document-text-reads-rendered-text|run#8|AssertionError|assert "SIM2REAL" in joined and token in joined, (
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: 0bf8fd60c8f5974d3b27e511bd715a1b1b1ea577

# Textract DetectDocumentText (inline Document.Bytes) merges two adjacent drawn glyphs into one character: a page drawing 'SIM2REAL XGV6TNA7' reads back as 'SIM2REAL XGWTNA7'

> _Note: this issue was identified against the code base at commit `0bf8fd60c8f5974d3b27e511bd715a1b1b1ea577`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectDocumentText

## Description
This issue bundles 1 distinct root cause in the textract crate; a fixer must close it before submitting.

Cause 1 of 1 — DetectDocumentText with an inline Document.Bytes PNG returns LINE/WORD Block.Text in which a pair of adjacent drawn glyphs is collapsed into a single different character, so the recognized string is shorter than the string drawn on the page and contains a character that was never drawn.

AWS: Smithy (services/service-com-amazonaws-textract-textract/smithy-model/com-amazonaws-textract-textract.json): DetectDocumentText input {Document required}, output {DocumentMetadata, Blocks: BlockList, DetectDocumentTextModelVersion}; modeled errors AccessDeniedException, BadDocumentException, DocumentTooLargeException, InvalidParameterException, InvalidS3ObjectException, ProvisionedThroughputExceededException, UnsupportedDocumentException (all client, HTTP 400), InternalServerError and ThrottlingException (server, HTTP 500). Block$Text is documented as "The word or line of text that's recognized by Amazon Textract." The requirement is general and holds for ANY ASCII string the caller renders: for a legible PNG rendering a line of text, the WORD blocks AWS returns carry exactly the characters drawn, one recognized character per drawn glyph, and the LINE block carries them joined in reading order. In particular two distinct adjacent glyphs are never reported as one character, and no character appears in Block$Text that was not drawn. The response here is HTTP 200 on both AWS and the emulator — nothing about the status or error surface diverges, only the recognized characters.

Emulator: the emulator OCRs the page well enough to recover the surrounding words, but collapses an adjacent glyph pair. On a page drawing the two lines "SIM2REAL     <token>" and "TEXTRACT     CHECK", with the run's freshly generated token (8 characters from the OCR-unambiguous alphabet 23456789ABCDEFGHJKLMNPRSTUVWXYZ), the emulator answered HTTP 200 with LINE texts ['SIM2REAL XGWTNA7', 'TEXTRACT CHECK'] for a token whose drawn characters were XGV6TNA7: the drawn pair 'V'+'6' came back as the single character 'W', dropping one character from the token. 'SIM2REAL', 'TEXTRACT' and 'CHECK' were recognized correctly, so the defect is per-glyph-pair, not a wholesale garbling. Hypothesis: the recognizer's word segmentation merges two neighbouring ink components whose bounding boxes touch or overlap after the 6x LANCZOS upscale and then classifies the merged component as the single nearest glyph, so stroke-adjacent pairs such as V+6 are consumed as one character.

Why: a client calls DetectDocumentText to read identifiers, reference numbers and codes off a page. It receives a 200 whose shape validates, with a string that is one character shorter than what is printed and that contains a letter never drawn. Nothing in the response signals the loss — Confidence is reported for the merged block as for any other — so downstream matching, lookup and indexing silently key on a value that does not exist. The characters most at risk are exactly the ones a caller chooses for machine-readable tokens (the suite deliberately draws only OCR-unambiguous glyphs and the emulator still loses one), so the failure mode is not limited to visually ambiguous input.

Fix: the glyph segmentation and classification in the service's OCR module (the shared recognizer reached from the DetectDocumentText handler's inline-Bytes document read path; the same recognizer backs the S3Object and async Get* paths), specifically the step that groups connected ink into per-character components before classification — touching or overlapping components of two distinct glyphs must be split into one recognized character each rather than classified as a single glyph. No change is needed to the error/refusal paths or to the response serializer.

Related: several resolved issues report glyph SUBSTITUTION on this same path — 20261124T120152Z-textract-detectdocumenttext-document-bytes-misrecognises-glyphs-in-a-rendered.md and 20261206T205026Z-textract-detectdocumenttext-inline-document-bytes-ocr-substitutes-characters.md — and the open 20261030T113700Z-textract-detectdocumenttext-positive-control-after-a-rejected-corrupt-image.md, 20261212T123735Z-textract-detectdocumenttext-document-s3object-source-misreads-the-submitted.md and 20261207T090000Z-textract-analyzedocument-forms-value-reads-a-crossbarred-stem-as-a-bare-stem.md own other checks. None of them carries this check's replay key, and this failure is a different defect: character COUNT loss from merging two components, not a one-for-one misclassification. The suite did not mark this check owned, so it is filed here to make sure textract.detect-document-text-reads-rendered-text is re-replayed.

Traces: textract.detect-document-text-reads-rendered-text.

## Evidence
Suite simparity-behavioral-aws-v1 replayed against the emulator booted from this checkout: 33/39 checks passed (84.6%), 4 mismatched, 2 errored, 0 skipped, 0 unloadable; bootstrap_signal false, so the emulator was serving. Per-service: textract 32/36 (89%), cloudformation__textract 0/2, iam__s3__sns__sqs__textract 1/1. Five of the six failures are marked OWNED by already-filed issues; this one is not.

Cause 1 — [mismatch] textract.detect-document-text-reads-rendered-text:
  The check renders a 420x(40*lines+20) white PNG, draws "SIM2REAL     <token>" and "TEXTRACT     CHECK" in black, upscales it 6x with LANCZOS, and calls detect_document_text(Document={"Bytes": png_bytes}). <token> is 8 characters drawn fresh per run from the alphabet "23456789ABCDEFGHJKLMNPRSTUVWXYZ" (0/O, 1/I/Q and other OCR-ambiguous glyphs deliberately excluded).
  Expected: the joined upper-cased LINE Block.Text contains 'SIM2REAL', the token exactly as drawn, 'TEXTRACT' and 'CHECK'.
  Actual: HTTP 200 with LINE texts ['SIM2REAL XGWTNA7', 'TEXTRACT CHECK'] for the drawn token 'XGV6TNA7'.
  AssertionError (check_textract_detect_document_text_reads_rendered_text.py line 29): expected run-specific token 'XGV6TNA7' in OCR output, got: ['SIM2REAL XGWTNA7', 'TEXTRACT CHECK']
  The particular token value is per-run and is NOT the requirement; the requirement is that whatever 8 characters are drawn come back as those same 8 characters. What generalizes here is the shape of the error: 8 drawn glyphs reported as 7 characters, with the adjacent drawn pair 'V'+'6' replaced by the single undrawn character 'W'. The surrounding words 'SIM2REAL', 'TEXTRACT' and 'CHECK' were recognized correctly and the word-break between 'SIM2REAL' and the token was preserved, so segmentation into words works and the loss is inside one word.
  No status, error code or error message diverged: the call returned 200 and DetectDocumentTextModelVersion was non-empty. The later assertions (>=4 WORD blocks, Confidence in [0,100], BoundingBox origin in [0,1] and positive extent) were never reached because the text assertion fails first.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the simparity-behavioral-aws-v1 behavioral suite.
2. Run textract.detect-document-text-reads-rendered-text. It renders a PNG drawing "SIM2REAL     <token>" and "TEXTRACT     CHECK" (token = 8 characters from "23456789ABCDEFGHJKLMNPRSTUVWXYZ"), upscales it 6x, and calls DetectDocumentText with Document={"Bytes": png}.
3. Observe HTTP 200 whose joined LINE Block.Text reports only 7 of the 8 drawn token characters, with an adjacent drawn glyph pair replaced by a single character that was never drawn (observed: drawn 'XGV6TNA7' read back as 'XGWTNA7', the pair 'V6' collapsed to 'W').
4. Generalize: re-run so a different token is drawn, and render tokens that place other letter+digit pairs next to each other (e.g. V2, N4, K6). Pairs whose ink nearly touches after the upscale are reported as one character, confirming the defect is in per-character segmentation and not tied to one token value.
5. Confirm the surrounding words still read correctly ('SIM2REAL', 'TEXTRACT', 'CHECK'), which isolates the defect to intra-word glyph segmentation rather than whole-page garbling.
6. Re-replay textract.detect-document-text-reads-rendered-text after the fix: every drawn character must appear exactly once in the recognized WORD/LINE text, and the remaining assertions (>=4 WORD blocks, Confidence in [0,100], BoundingBox within [0,1] with positive extent, non-empty DetectDocumentTextModelVersion) must also pass.
