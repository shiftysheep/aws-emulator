Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads
Issue-Key: comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads|run#30|AssertionError|assert top == "es", f"translation's dominant language {top!r}, expected 'es': {langs!r}"
Issue-Finder-Service: com.amazonaws.rekognition#RekognitionService
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127 com.amazonaws.rekognition#RekognitionService com.amazonaws.textract#Textract com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: f69a1898992b3fcc0d0a09fb383482fed4804600

# comprehend__rekognition__textract__translate: DetectDominantLanguage ranks the en->es TranslateText output as Portuguese, so a Spanish string's dominant language comes back 'pt'

> _Note: this issue was identified against the code base at commit `f69a1898992b3fcc0d0a09fb383482fed4804600`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectDominantLanguage

## Description
One net-new root cause. It is the only failing check under this suite heading that the replay report marks neither ALREADY FILED nor OWNED (the other two checks of the heading are OWNED by 20261225T192903Z-comprehend-rekognition-textract-translat-comprehend-rekognition-textract-translate-2-net-new-causes.md and were skipped).

Related OPEN issue that does NOT carry this check's replay key: `20261226T182552Z-comprehend-rekognition-textract-translat-comprehend-rekognition-textract-translate-detectdominantlanguage-ranks-a-spanish.md` describes the same ranking defect but carries no Issue-Trace-Ids/Issue-Key headers, so the replay gate does not bind this check to it and the report did not mark the check OWNED. This filing exists to give the cause a keyed work item; a fixer closing one should close both.
Also NOT covering it: `20261225T192903Z-...-2-net-new-causes.md` (open) blames TranslateText's canned English notice, whose symptom is a dominant language of 'en'; here no 'en' entry appears in the ranking at all, so the text was not that notice. `20261220T225835Z-...-translatetext-answers-the-ocr.md` (fixed) closed the canned-notice path for this chain; the call is not refused and answers HTTP 200 with non-English text, so this is a later divergence, not a reopening of that fix.

Cause 1 of 1: Comprehend DetectDominantLanguage ranks the Spanish text Translate produces for an en->es pair below Portuguese, so the argmax LanguageCode of a Spanish sentence is 'pt'.
Failing check id: comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads.

AWS: Smithy (com.amazonaws.comprehend#Comprehend_20171127, DetectDominantLanguage): input `Text` @required -> `CustomerInputString` (@length min 1, @sensitive); output `Languages` -> `ListOfDominantLanguages` of `DominantLanguage` ({LanguageCode, Score}), documented as returning "the code for the dominant language in the input text and the level of confidence that Amazon Comprehend has in the accuracy of the detection". Modeled errors are InternalServerException (500), InvalidRequestException (400) and TextSizeLimitExceededException (400) — none of which applies to a well-formed short sentence. The requirement: for a short, ordinary sentence written in one language, the `DominantLanguage` entry with the highest `Score` carries that language's code; for Spanish prose that code is 'es'. The model fixes no numeric scores, so the score values are recorded behavior only — the graded requirement is solely the argmax.

Emulator: HTTP 200 with a well-formed `Languages` list, but the ordering is wrong for Spanish input. In the chain, Translate TranslateText(SourceLanguageCode='auto', TargetLanguageCode='es') answered 200 with SourceLanguageCode='en' (asserted and passing) and non-English text; DetectDominantLanguage on that `TranslatedText` returned a Romance-language ranking headed by Portuguese with Spanish second and Italian third — argmax 'pt', expected 'es'. No status or error-code divergence (200 on both sides, no error involved); the divergence is wholly in the ranked `Languages` payload. The per-run scores quoted under Evidence fill the template; the requirement is only that the argmax be the language the text is actually in.

Why: a client that calls DetectDominantLanguage to route, label or index text receives a 200, a plausible score list and the WRONG language, with no error and no low-confidence signal distinguishing it from a correct detection. Spanish content is then tagged Portuguese and sent to the wrong language-specific model, the wrong translation pair or the wrong index. In this chain it also makes the cross-service contract (OCR -> translate -> detect) unobservable: the chain cannot confirm a translation landed in the requested target language.

Fix: the language-scoring path behind the DetectDominantLanguage handler in the comprehend crate (the scorer assigning a `Score` per `LanguageCode`, shared with BatchDetectDominantLanguage) — specifically its es/pt/it discrimination on short Romance-language sentences. Hypothesis (stated by neither the model nor the recording): the scorer's features do not separate es from pt on short inputs, so the two scores sit close and the ordering is effectively arbitrary. If instead the text TranslateText emits for en->es is not idiomatic Spanish, the component at fault is the translate crate's TranslateText text-production path for that pair and the ranking is a correct reading of bad input; a fixer should inspect the actual `TranslatedText` first to decide which component to change. The end-to-end requirement is that an en->es TranslateText output be detected as 'es'.

Traces: comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads — fails at the final dominant-language assertion, after the Textract PDF read, the Rekognition InvalidImageFormatException refusal on PDF bytes, the Rekognition PNG read, the Comprehend DATE entity assertion and the Translate 'auto'-source detection all passed.

## Evidence
Replay of behavioral suite simparity-behavioral-aws-v1 against the emulator built from this checkout. Overall 63/79 (79.7%); comprehend__rekognition__textract__translate 0/3 (the other two checks of that heading are OWNED by 20261225T192903Z and skipped). bootstrap_signal=false, so the emulator was serving and answering.

[mismatch] comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads:
  AssertionError: translation's dominant language 'pt', expected 'es': [{'LanguageCode': 'pt', 'Score': 0.4892783761024475}, {'LanguageCode': 'es', 'Score': 0.3433067202568054}, {'LanguageCode': 'it', 'Score': 0.1622311919927597}]

Preceding calls, all behaving as AWS does in this run:
  - Textract DetectDocumentText(Document={'Bytes': <PDF of a page drawing two lower-case English lines>}) -> the expected LINE count and >= 0.8 token recall.
  - Rekognition DetectText(Image={'Bytes': <the same page as PDF>}) -> refused ('InvalidImageFormatException', 'Request has invalid image format') exactly as asserted.
  - Rekognition DetectText(Image={'Bytes': <the same page as PNG>}) -> LINE detections recovering >= 0.8 of the page's tokens, the date token among them.
  - Comprehend DetectEntities(Text=<the LINE holding the date token>, LanguageCode='en') -> a DATE entity.
  - Translate TranslateText(Text=<that same LINE>, SourceLanguageCode='auto', TargetLanguageCode='es') -> HTTP 200 with SourceLanguageCode='en', as asserted.

Failing call: Comprehend DetectDominantLanguage(Text=<the TranslatedText above>).
  Expected: HTTP 200 and a `Languages` list whose highest `Score` carries LanguageCode 'es' (the language the text is in).
  Got: HTTP 200 and a `Languages` list whose highest `Score` carries LanguageCode 'pt', 'es' second, 'it' third; no 'en' entry at all, so the input was not the previously filed canned English notice.

Status/error wording: no status divergence (200 on both sides) and no error code or message is involved — the divergence is entirely in the ranked `Languages` payload. The three scores above are this run's values; the only fixed requirement is that the argmax `LanguageCode` be the language of the input text.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay behavioral suite simparity-behavioral-aws-v1 (run_behavioral_suite) and re-run the check listed in trace_ids: comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads.
3. Minimal repro: call Translate TranslateText(Text=<a plain lower-case English sentence, e.g. the date line the chain OCRs>, SourceLanguageCode='auto', TargetLanguageCode='es'). Assert HTTP 200 and SourceLanguageCode=='en' (this already holds).
4. Call Comprehend DetectDominantLanguage(Text=<the TranslatedText from step 3>) and take max(Languages, key=lambda l: l['Score'])['LanguageCode']. Expect 'es'; observe 'pt' (pt ~0.49, es ~0.34, it ~0.16 in this run).
5. Isolate the two candidate components: (a) print the `TranslatedText` from step 3 and judge whether it is idiomatic Spanish; (b) call DetectDominantLanguage directly with a known-good short Spanish sentence and check whether the argmax is 'es' or 'pt'. If (b) answers 'pt', the defect is the comprehend scorer; if (b) answers 'es' while (a) is not Spanish, the defect is the translate en->es text-production path.
6. With the detection correct, the check runs to its end; re-run it to confirm nothing further in this chain diverges.
