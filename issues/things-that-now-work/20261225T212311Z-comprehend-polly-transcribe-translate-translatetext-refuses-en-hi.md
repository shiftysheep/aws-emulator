Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehend__polly__transcribe__translate.comprehend-rejects-syntax-in-detected-hindi-of-transcript comprehend__polly__transcribe__translate.hindi-speech-round-trip-keeps-language-codes-and-content-words comprehend__polly__transcribe__translate.japanese-speech-round-trip-keeps-language-codes-and-content-words
Issue-Key: translate|TranslateText|NotImplemented
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127 com.amazonaws.polly#Parrot_v1 com.amazonaws.transcribe#Transcribe com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: e6bfc274584265575f8fe5c1dc2a6674f760ee11

# comprehend__polly__transcribe__translate: TranslateText refuses en->hi and en->ja with NotImplemented (HTTP 501), so every speech-translation chain dies before Transcribe/Polly/Comprehend are reached

> _Note: this issue was identified against the code base at commit `e6bfc274584265575f8fe5c1dc2a6674f760ee11`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TranslateText

## Description
REOPENS 20261220T225835Z-comprehend-rekognition-textract-translat-comprehend-rekognition-textract-translate-translatetext-answers-the-ocr.md: its fix left the call refused. That issue asked TranslateText to stop answering 200 with a canned English notice and to produce target-language text (or refuse only with the modeled UnsupportedLanguagePairException). The emulator now produces real target-language text for the pairs it holds a lexicon for, but for en->hi and en->ja it REFUSES the call outright with a non-modeled NotImplemented error, so these chains are worse off than before: they no longer get a wrong answer, they get no answer at all.

Cause 1 of 1: TranslateText answers a language pair AWS supports with HTTP 501 / error code NotImplemented instead of a translation.
Failing check ids: comprehend__polly__transcribe__translate.comprehend-rejects-syntax-in-detected-hindi-of-transcript, comprehend__polly__transcribe__translate.hindi-speech-round-trip-keeps-language-codes-and-content-words, comprehend__polly__transcribe__translate.japanese-speech-round-trip-keeps-language-codes-and-content-words.

AWS: Smithy (services/service-com-amazonaws-translate-awsshinefrontendservice-20170701, com.amazonaws.translate#TranslateText) models input Text (BoundedLengthString, @length 1..10000, @required), SourceLanguageCode and TargetLanguageCode (LanguageCodeString, @length 2..5, both @required), and @required output TranslatedText (TranslatedTextString, @length 0..20000) plus SourceLanguageCode/TargetLanguageCode; the operation is documented "Translates input text from the source language to the target language." The complete modeled error set is DetectedLanguageLowConfidenceException (400), InvalidRequestException (400), ResourceNotFoundException (404), TextSizeLimitExceededException (400), TooManyRequestsException (429), UnsupportedLanguagePairException (400), InternalServerException (500), ServiceUnavailableException (503). There is NO NotImplemented error and NO 501 in the operation's contract. Hindi (hi) and Japanese (ja) are languages Amazon Translate serves from and into English, so TranslateText(Text=<English sentence>, SourceLanguageCode='en', TargetLanguageCode='hi'|'ja') is answered HTTP 200 with TranslatedText being that sentence expressed in Devanagari Hindi / Japanese script and the two language codes echoed. The only refusal AWS has for a pair it cannot serve is UnsupportedLanguagePairException, HTTP 400, whose message is the fixed text "Unsupported language pair: " plus the resolved source code, " to ", and the target code — i.e. every variable part is taken from the request.

Emulator: HTTP 501 with error code NotImplemented and the message "this emulator holds no bilingual lexicon for <source> into <target>, so a translation of that language pair is not implemented here" (fixed text with the resolved source and target codes from the request filled in; observed as "...for en into hi..." and "...for en into ja..."). The handler validates size, terminology count and pair support, then looks up Dictionary::for_pair and, when the lexicon is absent, returns a Scaffolded::NotImplemented channel refusal instead of a modeled error or a translation. Neither the error code nor the status appears anywhere in the operation's modeled contract, and botocore surfaces it as ClientError(NotImplemented) for an operation that declares no such error.

Why: a client that localizes text into Hindi or Japanese — the exact case these chains cover: translate English into hi/ja, synthesize it with Polly (Kajal, Takumi), transcribe the audio back with the hi-IN/ja-JP locale and analyze it with Comprehend — receives a status and an error code AWS never returns for TranslateText. Its generated SDK error model has no NotImplemented member for this operation, so the failure deserializes as an unmodeled/unknown error and no retry or fallback policy matches: 501 is not retryable, not a throttle, and not the UnsupportedLanguagePairException a client would branch on to pick another target language. Every downstream stage is unreachable, so a consumer of this emulator cannot tell whether Polly synthesis for hi-IN/ja-JP, Transcribe's language-code round trip, or Comprehend's DetectSyntax enum refusal are implemented at all.

Fix: the TranslateText handler of the translate service — services/service-com-amazonaws-translate-awsshinefrontendservice-20170701/src/ops/translate_text.rs, the Dictionary::for_pair / dictionary.is_absent() branch that raises the Scaffolded::NotImplemented channel refusal, and the bilingual-lexicon data behind Dictionary in the crate's state module. The lexicon coverage must extend to the pairs the service claims to support (is_supported_language already accepts hi and ja, so the handler passes the pair check and then refuses on missing data — the two must agree); an operation the model binds no NotImplemented error to must never answer 501 from a handler path.

Traces: the three failing checks named above. Each fails on its first TranslateText call, before any Polly, Transcribe or Comprehend assertion in the chain is reached, so nothing about those services is exercised by these runs.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (comprehend__polly__transcribe__translate 3/7; bootstrap_signal=false, so the emulator was serving).

[error] comprehend__polly__transcribe__translate.hindi-speech-round-trip-keeps-language-codes-and-content-words:
  botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the TranslateText operation: this emulator holds no bilingual lexicon for en into hi, so a translation of that language pair is not implemented here
  Request: TranslateText(Text=<English sentence>, SourceLanguageCode='en', TargetLanguageCode='hi').

[error] comprehend__polly__transcribe__translate.comprehend-rejects-syntax-in-detected-hindi-of-transcript: same refusal, same request shape (TargetLanguageCode='hi', voice Kajal, locale hi-IN).

[error] comprehend__polly__transcribe__translate.japanese-speech-round-trip-keeps-language-codes-and-content-words:
  botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the TranslateText operation: this emulator holds no bilingual lexicon for en into ja, so a translation of that language pair is not implemented here
  Request: TranslateText(Text=<English sentence>, SourceLanguageCode='en', TargetLanguageCode='ja') (voice Takumi, locale ja-JP).

Expected (AWS): HTTP 200; TranslatedText the same content in Hindi/Japanese script; SourceLanguageCode 'en'; TargetLanguageCode 'hi'/'ja'. A pair the service does not serve is refused HTTP 400 UnsupportedLanguagePairException with message "Unsupported language pair: <source> to <target>." — never 501/NotImplemented.
Actual (emulator): HTTP 501, error code NotImplemented, message "this emulator holds no bilingual lexicon for <source> into <target>, so a translation of that language pair is not implemented here" (fixed text; <source>/<target> from the request).

Handler site in the checkout: services/service-com-amazonaws-translate-awsshinefrontendservice-20170701/src/ops/translate_text.rs lines 280-293 (the dictionary.is_absent() -> Scaffolded::NotImplemented branch); the crate doc at lines 9-15 states the 501 behavior explicitly. Lines 262-272 show is_supported_language already accepting the pair before the lexicon check rejects it.

The particular sentences and character counts are per-run inputs, not part of the requirement; the requirement is that en->hi and en->ja are answered 200 with target-language text.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Call TranslateText(Text='The young farmer carries fresh milk to the market every morning.', SourceLanguageCode='en', TargetLanguageCode='hi').
3. Observe HTTP 501 with error code NotImplemented and the message "this emulator holds no bilingual lexicon for en into hi, so a translation of that language pair is not implemented here" instead of HTTP 200 with Hindi text.
4. Repeat with TargetLanguageCode='ja' and observe the same refusal naming 'ja'.
5. Re-replay the checks in trace_ids: each stops at that first TranslateText call, so the Polly hi-IN/ja-JP synthesis, the Transcribe round trip and the Comprehend DetectSyntax enum refusal in the same chains are never exercised.
