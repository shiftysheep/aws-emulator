Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: textract.detect-document-text-reads-rendered-text
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract.detect-document-text-reads-rendered-text|run#8|AssertionError|assert "SIM2REAL" in joined and token in joined, (
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: 5451702aee9ecc3c3262b7d73b9f86b0715e89e8

# DetectDocumentText (inline Document.Bytes) misclassifies a drawn digit: a page drawing 'SIM2REAL H966MYF8' reads back as 'SIM2REAL H066MYF8'

> _Note: this issue was identified against the code base at commit `5451702aee9ecc3c3262b7d73b9f86b0715e89e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectDocumentText

## Description
This issue bundles 1 distinct root cause in the textract crate; a fixer must close it before submitting.

Cause 1 of 1 — DetectDocumentText's glyph classifier still resolves at least one drawn digit to a different character, so Block$Text reports a string the submitted page never drew.

AWS: Smithy (services/service-com-amazonaws-textract-textract/smithy-model/com-amazonaws-textract-textract.json): DetectDocumentText input {Document required}, output {DocumentMetadata, Blocks: BlockList, DetectDocumentTextModelVersion}; modeled client errors AccessDeniedException, BadDocumentException, DocumentTooLargeException, InvalidParameterException, InvalidS3ObjectException, ProvisionedThroughputExceededException, UnsupportedDocumentException (all HTTP 400). Block$Text is documented as "The word or line of text that's recognized by Amazon Textract." The requirement is general and per-glyph: for any legibly rendered ASCII page, each LINE/WORD Block$Text AWS returns spells the characters actually drawn on that page — whatever string the caller renders — so a character that was never drawn must never appear in the recognized text. This cause is about response CONTENT only; no status, error code or error message diverges here (the call is a correct HTTP 200).

Emulator: the check renders a 2-line PNG whose first line is "SIM2REAL" followed by a run-fresh 8-character token (the token alphabet is deliberately restricted to 23456789ABCDEFGHJKLMNPRSTUVWXYZ, i.e. it EXCLUDES the OCR-ambiguous glyphs 0/O and 1/I/Q, so a token can never contain a zero). The emulator answered HTTP 200 with structurally valid blocks and correct segmentation — two LINE blocks, the fixed words SIM2REAL, TEXTRACT and CHECK all recognized — but the token line came back with one digit substituted: the drawn digit 9 was reported as the digit 0 (observed this run: drawn 'H966MYF8' reported as 'H066MYF8'). Because 0 is outside the rendered alphabet, the emitted character provably was not on the page; the substitution is a 9-vs-0 classifier confusion, not a legitimate ambiguity. The variable part here is the token itself, which is generated per run — the requirement is that whatever 8 characters are drawn come back verbatim, not this run's particular value.

Why: a client calls DetectDocumentText to read identifiers, reference numbers and codes off a document and then matches, indexes or looks them up. It receives a 200 whose shape passes schema validation while a character inside a recognized word is wrong, and nothing in the response (Confidence stays in range, geometry stays in [0,1], DetectDocumentTextModelVersion is present) signals the corruption. A single-digit substitution inside an identifier is worse than wholesale garbling: it is silently plausible, so the client propagates a value that looks valid and refers to the wrong thing.

Fix: per-glyph classification in the service's OCR module (the recognizer reached from the DetectDocumentText handler's inline Document.Bytes read path, shared with the S3Object and async Get* paths) — digit discrimination, specifically the closed-loop digits 9 and 0, must resolve to the character actually drawn before any WORD/LINE Block$Text is emitted. Segmentation, geometry, confidence and the refusal paths need no change.

Related open issues, neither of which covers this check (the suite did not mark it OWNED, so a fixer closing them would never re-replay it): 20261030T113700Z-textract-detectdocumenttext-positive-control-after-a-rejected-corrupt-image.md reports whole-string garbling on the corrupt-image positive control, and 20261225T192903Z-comprehend-rekognition-textract-translat-...-2-net-new-causes.md reports glyph garbling on small pixel-font renderings in the cross-service chain. 20261222T041203Z-textract-tables-cell-token-and-async-pdf-page-marker-misread.md owns the sibling TABLES-cell and async-PDF misreads. If one recognizer change fixes all of them, close them together; this issue exists so textract.detect-document-text-reads-rendered-text is itself re-replayed.

Traces: textract.detect-document-text-reads-rendered-text.

## Evidence
Suite simparity-behavioral-aws-v1 replayed against the emulator booted from this checkout: 67/78 checks passed (85.9%), 6 mismatched, 5 errored, 0 skipped, 0 unloadable; bootstrap_signal false (the emulator was serving — textract alone passed 61/64). Ten of the eleven failures are marked OWNED by already-filed issues; this one is not.

Cause 1 — [mismatch] textract.detect-document-text-reads-rendered-text:
  Request: detect_document_text(Document={"Bytes": png}) where png is a 420x100 white PNG, upscaled 6x with LANCZOS, drawing two black lines: "SIM2REAL     <token>" and "TEXTRACT     CHECK". <token> is 8 characters drawn fresh per run from the alphabet 23456789ABCDEFGHJKLMNPRSTUVWXYZ (no 0/O, no 1/I/Q).
  Response: HTTP 200. LINE Block$Text values, upper-cased: ['SIM2REAL H066MYF8', 'TEXTRACT CHECK'].
  Expected: the first LINE to contain the drawn token verbatim — this run 'H966MYF8'.
  Actual: 'H066MYF8' — the drawn digit 9 reported as the digit 0. Every other character of both lines was recognized correctly, and the second line matched exactly.
  AssertionError: expected run-specific token 'H966MYF8' in OCR output, got: ['SIM2REAL H066MYF8', 'TEXTRACT CHECK']
  Note on generality: the token differs every run, so 'H966MYF8' is not the requirement — the requirement is that the 8 drawn characters come back unchanged. The reported 0 cannot be a legitimate reading of any token character, because the generator excludes 0 entirely; that pins the defect to glyph classification (9 -> 0) rather than to segmentation, which was correct (4 WORD blocks across 2 LINE blocks, confidences in [0,100], bounding boxes inside [0,1] with positive extent).
  No status, error code or error message diverged: the operation returned 200 and DetectDocumentTextModelVersion was populated.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the simparity-behavioral-aws-v1 behavioral suite (textract group).
2. Run textract.detect-document-text-reads-rendered-text. It renders a PNG drawing "SIM2REAL     <token>" and "TEXTRACT     CHECK", where <token> is 8 characters chosen fresh per run from 23456789ABCDEFGHJKLMNPRSTUVWXYZ, and calls DetectDocumentText with the bytes inline.
3. Observe HTTP 200 with two LINE blocks whose joined text contains SIM2REAL, TEXTRACT and CHECK, but whose token substring differs from the drawn token by one character: a drawn 9 is reported as 0 (this run: drawn 'H966MYF8', reported 'H066MYF8').
4. Confirm the substitution is a classifier error, not an environment artifact: 0 is not in the token alphabet, so no token character could legitimately be read as 0. Re-render with tokens that contain a 9 at different positions and with tokens containing no 9 — the 9-bearing renders misread, the others read back verbatim.
5. Re-replay textract.detect-document-text-reads-rendered-text after the fix; the LINE text must contain the drawn token exactly, for any token the generator produces.
