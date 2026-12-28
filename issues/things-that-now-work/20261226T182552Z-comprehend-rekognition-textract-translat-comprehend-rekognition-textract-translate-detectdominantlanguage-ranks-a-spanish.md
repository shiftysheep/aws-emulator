Issue-Severity: HIGH
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 15021e5763c08d55a34c90ecb86adc58405edf74

# comprehend__rekognition__textract__translate: DetectDominantLanguage ranks a Spanish TranslateText output as Portuguese, putting 'pt' above 'es'

> _Note: this issue was identified against the code base at commit `15021e5763c08d55a34c90ecb86adc58405edf74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectDominantLanguage

## Description
One net-new root cause, the only failing check of this cross-service suite that is neither marked ALREADY FILED nor OWNED in the replay report.

Related issues that do NOT cover it:
- `20261225T192903Z-comprehend-rekognition-textract-translat-comprehend-rekognition-textract-translate-2-net-new-causes.md` (open) describes TranslateText answering with a canned English notice, whose symptom is a dominant language of 'en'; it carries the other two checks' replay keys, not this one. The failure here is NOT the English notice: no 'en' appears in the ranking at all.
- `20261220T225835Z-comprehend-rekognition-textract-translat-comprehend-rekognition-textract-translate-translatetext-answers-the-ocr.md` (fixed) closed that canned-notice path for this chain. That fix moved the chain forward — the call is NOT refused and answers 200 with non-English text — so this is a new, later divergence, not a reopening of it.

Cause 1 of 1: Comprehend DetectDominantLanguage ranks the Spanish text produced by Translate for an en->es pair below Portuguese, so the dominant language of a Spanish string comes back 'pt'.
Failing check id: comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads.

AWS: Smithy (com.amazonaws.comprehend#DetectDominantLanguage): input `Text` @required `CustomerInputString` (@length min 1, @sensitive); output `Languages`: `ListOfDominantLanguages` of `DominantLanguage`, documented "Returns the code for the dominant language in the input text and the level of confidence that Amazon Comprehend has in the accuracy of the detection." Modeled errors are InternalServerException (500), InvalidRequestException (400) and TextSizeLimitExceededException (400) — none applies to a well-formed short sentence. The requirement: for a short, ordinary sentence written in one language, the `DominantLanguage` entry whose `Score` is highest carries that language's code. For a Spanish sentence the highest-scoring `LanguageCode` is 'es'. The model fixes no numeric scores, so the floor is recorded behavior: real Comprehend ranks 'es' first for plain Spanish prose, and the check only asserts the argmax of `Score` is 'es'.

Emulator: HTTP 200 with a well-formed `Languages` list, but the ranking is wrong for Spanish input. Replaying the chain, Translate returned a non-English rendering of the English line for SourceLanguageCode='auto' (detected 'en', which the check asserted and passed) with TargetLanguageCode='es'; DetectDominantLanguage on that `TranslatedText` answered a Romance-language ranking headed by Portuguese, with Spanish second and Italian third — argmax 'pt', expected 'es'. The scores observed in this run were pt 0.4893, es 0.3433, it 0.1622; those exact numbers are one run's values filling the general requirement, which is only that the argmax be the language the text is actually in. Note that 'en' does not appear in the ranking, so the translated text was not the previously filed canned English notice — the emulator translated, and the detection of the result is what diverges.

Why: a client that calls DetectDominantLanguage to route, label or index text gets a 200, a plausible-looking score list and the WRONG language. There is no error and no low-confidence signal to tell it apart from a correct detection, so Spanish content is tagged Portuguese and is then sent to the wrong language-specific model, the wrong translation pair, or the wrong index. In this chain it also makes the cross-service contract (OCR -> translate -> detect) unobservable: the chain cannot confirm that a translation landed in the requested target language.

Fix: the language-scoring path behind the DetectDominantLanguage handler in the comprehend crate (the scorer/model that assigns a `Score` per `LanguageCode`, shared with BatchDetectDominantLanguage) — the Spanish/Portuguese/Italian discrimination it performs on short Romance-language sentences. Hypothesis (stated by neither the model nor the recording): the scorer's features do not separate es from pt on short inputs, so the two languages' scores sit close together and ordering is effectively arbitrary; if instead the text TranslateText emits for an en->es pair is not idiomatic Spanish, the defect is in the translate crate's TranslateText text-production path for that pair and the ranking is a correct reading of bad input. The fixer should inspect the actual `TranslatedText` first to decide which of the two components to change; the end-to-end requirement is that an en->es TranslateText output be detected as 'es'.

Traces: comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads — fails at the final dominant-language assertion, after the Textract PDF read, the Rekognition InvalidImageFormatException refusal on PDF bytes, the Rekognition PNG read, the Comprehend DATE entity assertion and the Translate 'auto'-source detection all passed.

## Evidence
Replay of behavioral suite simparity-behavioral-aws-v1 against the emulator built from this checkout. Overall 101/113 (89.4%); comprehend__rekognition__textract__translate 0/3 (the other two checks of that heading are OWNED by 20261225T192903Z and skipped). bootstrap_signal=false, so the emulator was serving and answering.

[mismatch] comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads:
  AssertionError: translation's dominant language 'pt', expected 'es': [{'LanguageCode': 'pt', 'Score': 0.4892783761024475}, {'LanguageCode': 'es', 'Score': 0.3433067202568054}, {'LanguageCode': 'it', 'Score': 0.1622311919927597}]

  Preceding calls, all of which behaved as AWS does in this run:
  - Textract DetectDocumentText(Document={'Bytes': <PDF of a page drawing two lower-case English lines>}) -> the expected LINE count and >= 0.8 token recall.
  - Rekognition DetectText(Image={'Bytes': <same page as PDF>}) -> refused ('InvalidImageFormatException', 'Request has invalid image format'), as asserted.
  - Rekognition DetectText(Image={'Bytes': <same page as PNG>}) -> LINE detections recovering >= 0.8 of the page's tokens, including the date token.
  - Comprehend DetectEntities(Text=<the LINE holding the date token>, LanguageCode='en') -> a DATE entity.
  - Translate TranslateText(Text=<that same LINE>, SourceLanguageCode='auto', TargetLanguageCode='es') -> HTTP 200 with SourceLanguageCode='en', as asserted.

  Failing call: Comprehend DetectDominantLanguage(Text=<the TranslatedText above>).
  Expected: HTTP 200 and a `Languages` list whose highest `Score` carries LanguageCode 'es' (the language the text is in).
  Got: HTTP 200 and a `Languages` list whose highest `Score` carries LanguageCode 'pt', with 'es' second and 'it' third; no 'en' entry at all, so the input was not the previously filed canned English notice.

  Status and codes: no divergence in status (200 on both sides) and no error code is involved — the divergence is wholly in the ranked `Languages` payload. The three scores quoted are this run's values; the requirement is only that the argmax `LanguageCode` be the language of the input text.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay behavioral suite simparity-behavioral-aws-v1 (run_behavioral_suite) and re-run the check listed in trace_ids.
3. Minimal repro: call Translate TranslateText(Text=<a plain lower-case English sentence, e.g. the date line the chain OCRs>, SourceLanguageCode='auto', TargetLanguageCode='es'). Assert HTTP 200 and SourceLanguageCode=='en' (this already holds).
4. Call Comprehend DetectDominantLanguage(Text=<the TranslatedText from step 3>) and take max(Languages, key=Score)['LanguageCode']. Expect 'es'; observe 'pt' (pt ~0.49, es ~0.34, it ~0.16 in this run).
5. Isolate the two candidate components: (a) print the `TranslatedText` from step 3 and judge whether it is idiomatic Spanish; (b) call DetectDominantLanguage directly with a known-good short Spanish sentence (e.g. 'el paquete llega el seis de agosto') and confirm whether the argmax is 'es' or 'pt'. If (b) answers 'pt', the defect is the comprehend scorer; if (b) answers 'es' and (a) is not Spanish, the defect is the translate en->es text-production path.
6. With the detection correct, the check reaches its end; re-run it to confirm nothing further in this chain diverges.
