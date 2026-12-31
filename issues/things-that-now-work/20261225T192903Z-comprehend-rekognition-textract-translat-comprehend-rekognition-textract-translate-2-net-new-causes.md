Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehend__rekognition__textract__translate.rendered-image-matrix-text-reads-back-through-ocr-translation-and-entities comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities
Issue-Key: comprehend__rekognition__textract__translate.rendered-image-matrix-text-reads-back-through-ocr-translation-and-entities|run#6|AssertionError|assert score >= _TOKEN_RECALL, (
Issue-Key: comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities|run#25|AssertionError|assert top == "es", (
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127 com.amazonaws.rekognition#RekognitionService com.amazonaws.textract#Textract com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: ed8ee16c1b9c85064ac97824db71d0c94de45e20

# comprehend__rekognition__textract__translate: 2 net-new causes — DetectDocumentText garbles glyphs on small pixel-font renderings, and TranslateText returns a canned English notice instead of target-language text

> _RESOLUTION: Cause 2 (TranslateText) is fixed — a served translation now writes every word of an
> ordinary English text in the target language, and Comprehend reads it as that language. Cause 1
> (Textract DetectDocumentText) is NOT fixed by that change and was SPLIT OUT into its own open
> report, `issues/things-that-do-not-work/20261226T090000Z-textract-detectdocumenttext-garbles-glyphs-on-a-pixel-face-drawn-with-a-wider-pen.md`,
> which carries its replay key, what has since been measured about the page (a pixel face drawn
> with a pen one pixel wider than the face's own stroke), the four approaches already tried and
> what each cost. Read that file, not this one, for the Textract cause._

> _Note: this issue was identified against the code base at commit `ed8ee16c1b9c85064ac97824db71d0c94de45e20`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectDocumentText

## Description
Two net-new root causes behind the two failing checks of this cross-service suite that are not already filed or owned. They are independent and must both be closed. Neither failing check id below is carried by any open issue, and neither is marked ALREADY FILED or OWNED in the replay report.

Related open issues that do NOT cover these:
- `20261215T024552Z-textract-detectdocumenttext-inline-document-bytes-merges-two-adjacent.md` and `20261030T113700Z-textract-detectdocumenttext-positive-control-after-a-rejected-corrupt-image.md` and `20261222T041203Z-textract-tables-cell-token-and-async-pdf-page-marker-misread.md` describe other Textract misreads (glyph merging, a corrupt-image positive control, TABLES cells and a PDF page marker); they carry other replay keys, not the check id under Cause 1.
- `20261217T031745Z-comprehend-polly-translate-translatetext-s-canned-no-translation.md` and `20261217T031745Z-comprehend-polly-transcribe-translate-2-net-new-causes.md` describe the same TranslateText notice under the comprehend__polly__translate / comprehend__polly__transcribe__translate headings; they carry only those suites' replay keys, so the check under Cause 2 is not covered by them.

Cause 1 of 2: Textract DetectDocumentText mis-recognises characters on a page rendered in a small bitmap (pixel) font, returning LINE/WORD text that is not what the page drew.
Failing check id: comprehend__rekognition__textract__translate.rendered-image-matrix-text-reads-back-through-ocr-translation-and-entities.
AWS: Smithy (com.amazonaws.textract#DetectDocumentText -> DetectDocumentTextResponse.Blocks: BlockList of Block): `Block.Text` is documented "The word or line of text that's recognized by Amazon Textract", LINE is "a string of space-delimited, contiguous words that are detected on a document page", and WORD is "a word detected on a document page ... one or more ISO basic Latin script characters that aren't separated by spaces". The requirement: for a legibly rendered page of plain lower-case ASCII English words, the LINE blocks' `Text` (and the WORD children that spell it) reproduce the words the page drew — character for character for a clean machine rendering — so that a client can recover the page's text. The model states no accuracy floor, so the floor is recorded behavior: real Textract reads these renderings back essentially exactly, and the check accepts any read recovering >= 0.8 of each rendered line's distinct tokens.
Emulator: HTTP 200 with the right block structure (one PAGE, the expected LINE count, WORD children that spell the LINE text, tops descending the page), but the recognised characters are wrong on small pixel-font renderings: for a page drawing "the market opens on the ninth of june" the LINE text came back as "the nazwet epens en the ninth ot jvne" — recovering 0.29 of the rendered tokens against the >= 0.8 floor. The corruption is per-glyph substitution ('market'->'nazwet', 'opens'->'epens', 'on'->'en', 'of'->'ot', 'june'->'jvne'), i.e. visually similar characters swapped, while word and line segmentation stay correct. The same check's vector-font images pass, so the defect is specific to the small/bitmap-font raster path.
Why: a client doing OCR gets a 200 and a well-formed block tree whose text it cannot trust. There is no error, no low `Confidence` signal and no way to tell a misread from a read, so every downstream consumer — the key/value and entity extraction the check runs next, search indexing, document classification — silently works on words the document never contained.
Fix: the glyph-recognition path behind the DetectDocumentText handler in the textract crate (the raster/bitmap-font branch of the character recogniser shared by DetectDocumentText and GetDocumentTextDetection), not the block assembly, which is already correct. Character-level substitution of visually similar glyphs at small raster sizes is the behavior to correct.
Traces: comprehend__rekognition__textract__translate.rendered-image-matrix-text-reads-back-through-ocr-translation-and-entities (fails at the per-line token-recall assertion on the third image, a pixel-font rendering; the quoted strings are one run's values filling the general requirement, not the requirement itself).

Cause 2 of 2: Translate TranslateText does not translate — it answers a supported en->es pair with a fixed English notice describing the request, so the text the chain feeds to Comprehend DetectDominantLanguage is detected as English rather than the requested target.
Failing check id: comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities.
AWS: Smithy (com.amazonaws.translate#TranslateText): input `Text` @required (@length 1..10000), `SourceLanguageCode`/`TargetLanguageCode` @required; output `TranslatedText` @required `TranslatedTextString` (@length 0..20000), documented "The translated text." HTTP 200 for a supported pair; `UnsupportedLanguagePairException` (400) is the modeled refusal for a pair that cannot be translated. The requirement: TranslateText(Text=<English sentences>, SourceLanguageCode='en', TargetLanguageCode='es') returns those sentences rendered in Spanish, so Comprehend DetectDominantLanguage on `TranslatedText` ranks 'es' highest.
Emulator: HTTP 200 with the correct `SourceLanguageCode`='en' and `TargetLanguageCode`='es', but `TranslatedText` is a fixed English sentence about the request rather than target-language text (it differs from the source, so the check's "not the English source unchanged" assertion passes and the divergence surfaces one assertion later). Comprehend then correctly ranks it English: Languages = [en 0.5103, es 0.1687, it 0.1644, pt 0.1154], top 'en', expected 'es'. The notice's FIXED text is the emulator's own wording ("No translation model runs in this emulator. The " / " character(s) of " / " text this request carried were not translated into " / "." as quoted in the related issue above); its only VARIABLE parts are the request's character count and the resolved source/target codes — no part of it comes from AWS.
Why: a client translating text gets a 200, the requested target code and a required `TranslatedText` that is English prose about the emulator. It cannot detect the failure from the response (no modeled error, no flag), so it stores, displays or re-processes the notice as the translation; here it also makes the rest of this chain's contract unobservable.
Fix: the text-production path of the TranslateText handler in the translate crate and the shared helper behind it in that crate's state module — it must derive target-language text from the request's `Text` for the resolved pair, or refuse an unsupported pair with `UnsupportedLanguagePairException`, instead of assembling a notice from request metadata. Nothing in Comprehend needs to change for this chain: DetectDominantLanguage ranked the English notice correctly.
Traces: comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities (fails at the page-1 dominant-language assertion, after the Textract async job, PAGE/LINE and Rekognition stages all passed). The scores above are one run's values.

## Evidence
Replay of behavioral suite simparity-behavioral-aws-v1 against the emulator built from this checkout. Overall 64/78; comprehend__rekognition__textract__translate 0/3 (the third check of that service is owned by 20261221T013040Z and skipped). bootstrap_signal=false, so the emulator was serving and answering.

Cause 1 — [mismatch] comprehend__rekognition__textract__translate.rendered-image-matrix-text-reads-back-through-ocr-translation-and-entities:
  AssertionError: image 2 (pixel 4): rendered line 0 ['the', 'market', 'opens', 'on', 'the', 'ninth', 'of', 'june'] recovers 0.29 from LINE text ['the', 'nazwet', 'epens', 'en', 'the', 'ninth', 'ot', 'jvne'], expected >= 0.8
  Request: DetectDocumentText(Document={'Bytes': <PNG of a page drawing three lower-case English lines in a 4px bitmap font>}).
  Expected: Blocks whose LINE `Text` reproduces the drawn lines (>= 0.8 of each line's distinct tokens recovered).
  Got: HTTP 200, correct PAGE/LINE/WORD structure and ordering, but per-glyph substitutions ('market'->'nazwet', 'opens'->'epens', 'on'->'en', 'of'->'ot', 'june'->'jvne'); 0.29 recovered.
  Unreached as a result: the remaining images, the AnalyzeDocument TABLES 4x3 cell-grid assertions and the aggregate entity-recall assertion at the end of the check.

Cause 2 — [mismatch] comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities:
  AssertionError: page 1: translation's dominant language 'en', expected 'es': [{'LanguageCode': 'en', 'Score': 0.5103065371513367}, {'LanguageCode': 'es', 'Score': 0.16871073842048645}, {'LanguageCode': 'it', 'Score': 0.16441987454891205}, {'LanguageCode': 'pt', 'Score': 0.11540427058935165}]
  Request: TranslateText(Text='the bakery sells fresh bread', SourceLanguageCode='en', TargetLanguageCode='es'), then Comprehend DetectDominantLanguage(Text=TranslatedText).
  Expected: HTTP 200, TargetLanguageCode='es', TranslatedText in Spanish, dominant language 'es'.
  Got: HTTP 200 with SourceLanguageCode='en'/TargetLanguageCode='es' but TranslatedText is the emulator's fixed English notice about the request; dominant language 'en' at 0.51.
  Unreached as a result: page 2's translation assertions and the aggregate DATE/QUANTITY/EMAIL entity-recall assertion.

The quoted strings, scores and character counts are this run's values filling the general requirement; the requirements are the recognised text matching what the page drew (Cause 1) and TranslatedText being target-language text (Cause 2).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay behavioral suite simparity-behavioral-aws-v1 (run_behavioral_suite) and re-run the two checks listed in trace_ids.
3. Cause 1: render a page of plain lower-case English lines in a small bitmap/pixel font (e.g. a 4px font, three lines such as 'the market opens on the ninth of june') as PNG and call DetectDocumentText(Document={'Bytes': png}). Assert each LINE block's Text recovers >= 0.8 of its rendered line's distinct tokens. Observe per-glyph substitutions ('market'->'nazwet', 'opens'->'epens', 'of'->'ot', 'june'->'jvne') and a recall of ~0.29. Repeat with a vector font at the same text to confirm the defect is specific to the small raster path.
4. Cause 2: call TranslateText(Text='the bakery sells fresh bread', SourceLanguageCode='en', TargetLanguageCode='es'). Assert HTTP 200, TargetLanguageCode=='es', and that Comprehend DetectDominantLanguage(Text=TranslatedText) ranks 'es' highest. Observe TranslatedText is the fixed English notice and the dominant language is 'en' (~0.51).
5. With real target-language text returned, continue the two-page chain to its remaining assertions: page 2's translation, and the share of date/amount/email lines carrying DATE/QUANTITY/EMAIL (>= 0.6). With correct OCR, continue the matrix chain to the AnalyzeDocument TABLES 4x3 grid assertions. Those stages are unreachable until steps 3 and 4 behave as AWS does, and may reveal further divergences to file separately.
