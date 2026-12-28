Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: translate.translate-text-size-limit-counts-utf8-bytes-rejected
Issue-Shape-Id: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Key: translate.translate-text-size-limit-counts-utf8-bytes-rejected|run#12|AssertionError|assert not any(0x3040 <= ord(c) <= 0x9FFF for c in english), (
Issue-Finder-Service: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Trace-Services: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: 3fa368b99ef55c5e008344e57f9cc3bfebe113da

# TranslateText ja->en returns the Japanese source verbatim: the word-by-word lexicon renders nothing for a non-space-delimited script, so a 10,000-byte Japanese request answers 200 with untranslated source text

> _Note: this issue was identified against the code base at commit `3fa368b99ef55c5e008344e57f9cc3bfebe113da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TranslateText

## Description
One net-new cause in Amazon Translate's TranslateText data plane, grounded in the only failing check of this replay that is not already owned by an open issue.

Cause 1 of 1: TranslateText accepts a supported pair whose SOURCE language is written without word delimiters (ja -> en) and answers HTTP 200 with TranslatedText equal to the request's Text — the Japanese source, character for character — instead of English. The handler's translation path is a word-by-word lexicon lookup over space/punctuation-delimited tokens; for a script that is not space-delimited the whole input is one unmatched token, and the handler's documented policy of carrying an unmatched word through "as it was written" then returns the entire request text unchanged. The pair is NOT refused (Dictionary::for_pair reports the pair present, so no UnsupportedLanguagePairException is raised), so the response claims a successful ja->en translation while carrying no target-language text at all.

AWS: Smithy: TranslateText is documented "Translates input text from the source language to the target language." Output `TranslatedText` is @required, targets `TranslatedTextString` (@length 0..20000, @pattern `^[\P{M}\p{M}]{0,20000}$`), documented "The translated text."; `SourceLanguageCode`/`TargetLanguageCode` are @required `LanguageCodeString` (@length 2..5). Input `Text` is @required `BoundedLengthString` (@length 1..10000, pattern `^[\P{M}\p{M}]{1,10000}$`), documented "The text to translate. The text string can be a maximum of 10,000 bytes long. Depending on your character set, this may be fewer than 10,000 characters." HTTP 200 on success; the modeled refusals are DetectedLanguageLowConfidenceException / InvalidRequestException / TextSizeLimitExceededException / UnsupportedLanguagePairException (400), ResourceNotFoundException (404), TooManyRequestsException (429), InternalServerException (500), ServiceUnavailableException (503). ja and en are both supported languages and ja->en is a supported pair, so the behavioral requirement for a 200 is: `TranslatedText` is a rendering of the request's `Text` in the language named by `TargetLanguageCode` — for an en target it carries Latin-script English words and does NOT carry the source's CJK characters (Unicode U+3040..U+9FFF). Japanese is not space-delimited, so a faithful implementation must not make tokenization by spaces the precondition for translating at all; AWS translates such input whether or not any word boundary is marked. Nothing in the model makes the output's language depend on the source script.

Emulator: HTTP 200, SourceLanguageCode='ja' and TargetLanguageCode='en' both correct, and TranslatedText byte-identical to the submitted Japanese Text — the replay shows the returned "English" still consisting entirely of the repeated Japanese sentence of the request (CJK code points throughout, no Latin letters). No error is returned and no marker or notice is prepended, so the caller sees an ordinary success whose payload is the untranslated input. (Note the general shape: ANY ja-source request reproduces it; the specific sentence and its repetition count are this run's input filling the template.)

Why: a client that stores, displays, indexes, diffs, or chains the result gets the source text back while the response asserts it was translated into the requested target language. Because the untranslated payload is indistinguishable from a real translation at the API level (200, correct language codes, non-empty required member), nothing downstream can detect the loss: language detection, bilingual indexing and translate-then-back pipelines all silently treat source text as target text, and a re-translation of the stored "output" re-submits the original. A refusal would at least be visible; a successful echo is not.

Fix: the text-production path of the TranslateText handler and the shared lexicon/transform behind it — `Transform::new(terms).render(&input.text, &dictionary, ...)` in the handler and the `Dictionary`/`Transform` implementation in the crate's `state` module. Either the renderer must segment and render input whose script carries no space delimiters (so a ja source produces English words), or `Dictionary::for_pair` must not report present a pair it cannot render any of — but it must not answer 200 with the request's own text as the translation. The surrounding resolution (byte-size refusal, pair support, terminology resolution, applied settings) is unaffected.

Related open issues that do NOT cover this: `20261129T204240Z-translate-translatetext-does-not-translate-it-returns-a-canned.md` and `20261217T031745Z-translate-2-net-new-causes-translatetext-still-answers.md` describe the canned "No translation model runs in this emulator…" notice, a DIFFERENT answer the handler no longer produces on this path; `20261226T151634Z-translate-translatedocument-leaves-source-language-words-verbatim-in-translated.md` is the same class of lexicon passthrough but in TranslateDocument on en->de HTML, where individual unmatched WORDS survive — here the TranslateText answer is 100% source text because the source script has no word boundaries at all. Each must be closed on its own.

Traces: translate.translate-text-size-limit-counts-utf8-bytes-rejected. Handler sites in the checkout: services/service-com-amazonaws-translate-awsshinefrontendservice-20170701/src/ops/translate_text.rs lines 280-290 (`Dictionary::for_pair` / `is_absent`) and lines 317-322 (`Transform::new(terms).render(...)`), line 352 (`let translated_text = translation.text;`); the word-by-word policy is stated in the module doc at lines 9-15 and the `Dictionary`/`Transform` types live in the crate's `state` module (imported at lines 105-112).

Scope note: the same check's second half — the 10,001-byte request refused with TextSizeLimitExceededException and the message "Input text size exceeds limit. Max length of request text allowed is 10000 bytes while in this request the text size is 10001 bytes" (fixed text around the two byte counts, which come from the limit and the request) — was never reached, because the assertion above aborts the check first. It is therefore NOT claimed as a divergence here; re-replaying this check after the fix exercises it.

## Evidence
Replay of behavioral suite simparity-behavioral-aws-v1 against the emulator (29/43 passed; translate 21/28; bootstrap_signal=false, so the emulator was serving and answering).

[mismatch] translate.translate-text-size-limit-counts-utf8-bytes-rejected:
  AssertionError: the English output still holds Japanese characters: '今日は天気が良いです。今日は天気が良いです。今日は天気が良いです。…' (the full returned value is the submitted Japanese text)

Request: TranslateText(Text=<'今日は天気が良いです。' x 303 + '!'>, SourceLanguageCode='ja', TargetLanguageCode='en') — 3,334 characters, exactly 10,000 UTF-8 bytes, i.e. inside both the byte limit and the 1..10000 character constraint.
  Expected: HTTP 200 with SourceLanguageCode='ja', TargetLanguageCode='en' and TranslatedText an English rendering of the input — containing alphabetic characters and NO code point in U+3040..U+9FFF.
  Got: HTTP 200 with SourceLanguageCode='ja', TargetLanguageCode='en' (both correct) and TranslatedText = the request's Text, entirely Japanese; the check's assertion `not any(0x3040 <= ord(c) <= 0x9FFF for c in english)` fails on the returned value.

Fixed vs variable parts: the divergence is not a message but a payload — the fixed, required behavior is "TranslatedText is in TargetLanguageCode"; the Japanese sentence, its 303 repetitions and the trailing '!' are this run's request values filling that template, not part of the requirement. No error code or non-200 status is involved: the status is 200 in both AWS and the emulator; only the body's language diverges.

Subsequent, unreached assertion (reported for completeness, not filed): the 10,001-byte request is expected to be refused with ('TextSizeLimitExceededException', 'Input text size exceeds limit. Max length of request text allowed is 10000 bytes while in this request the text size is 10001 bytes'). The check aborted before issuing it.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay behavioral suite simparity-behavioral-aws-v1 (run_behavioral_suite) and re-run the check in trace_ids: translate.translate-text-size-limit-counts-utf8-bytes-rejected.
3. Call TranslateText(Text='今日は天気が良いです。' * 303 + '!', SourceLanguageCode='ja', TargetLanguageCode='en') — 10,000 UTF-8 bytes, 3,334 characters.
4. Assert status 200, SourceLanguageCode == 'ja', TargetLanguageCode == 'en', TranslatedText non-empty and containing at least one alphabetic character.
5. Assert no character of TranslatedText lies in U+3040..U+9FFF. Observe this fails: TranslatedText is the submitted Japanese text verbatim. Any ja-source request (even a single short Japanese sentence) reproduces it, as does any source language written without space delimiters.
6. Then call TranslateText(Text=<same body + '!!'>, SourceLanguageCode='ja', TargetLanguageCode='en') (10,001 bytes) and check it is refused with TextSizeLimitExceededException and the message 'Input text size exceeds limit. Max length of request text allowed is 10000 bytes while in this request the text size is 10001 bytes' — this leg is only reachable once step 5 passes.
