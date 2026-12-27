Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: translate.translate-document-html-do-not-translate-span-kept-verbatim
Issue-Shape-Id: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Key: translate.translate-document-html-do-not-translate-span-kept-verbatim|run#13|AssertionError|assert text.strip() and text.strip() != _PHRASE and "wooden" not in text.lower(), (
Issue-Finder-Service: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Trace-Services: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: 71015c5cda897a78390c8097f5b81521384d7ef4

# TranslateDocument leaves source-language words verbatim in translated HTML text: word-by-word lexicon lookup passes through any word the en->de lexicon lacks

> _Note: this issue was identified against the code base at commit `71015c5cda897a78390c8097f5b81521384d7ef4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TranslateDocument

## Description
One net-new root cause in Amazon Translate's synchronous document data plane, on the HTML path. TranslateDocument now does emit target-language text (so this is NOT the whole-document pass-through already filed), but it produces it by substituting one source word at a time out of a bilingual lexicon, and any word that lexicon does not hold is written back into the answer exactly as it arrived. The result is a document that is part target language and part source language, with source-language word order.

Cause 1 of 1 — a text node that is NOT protected by translate="no" comes back only partly translated: words missing from the pair's lexicon survive in the source language.

AWS: Smithy: TranslateDocument input Document is @required (Document.Content documented "The content and content type for the document to be translated"), SourceLanguageCode and TargetLanguageCode are @required (LanguageCodeString, @length 2..5); output TranslatedDocument is @required, its Content member documented "The document containing the translated content." The operation is documented "Translates the input document from the source language to the target language. This synchronous operation supports text, HTML, or Word documents as the input document" and "TranslateDocument supports translations from English to any supported language". AWS additionally documents (https://docs.aws.amazon.com/translate/latest/dg/customizing-translations-tags.html) that only text inside an element carrying translate="no" is kept verbatim; all OTHER text of the document is translated. The contract for a supported pair such as en -> de is therefore: HTTP 200, SourceLanguageCode/TargetLanguageCode echoed as requested, markup structure preserved, the translate="no" span's text byte-identical to the request, and every other text node — including the text of an unmarked <span> — rendered in the target language, i.e. containing none of the request's source-language content words. There is no modeled error for "word not in lexicon"; a supported pair must translate.

Emulator: for an HTML document translated en -> de, the emulator answers 200 and preserves the html/body/p/span structure and the translate="no" span correctly, but the text of an UNMARKED span comes back as a word-for-word substitution with holes. For the English source phrase "the old wooden bridge" inside <span>…</span> the emulator returns 'der alt wooden Brücke': the determiner and the head noun were substituted, the adjective was substituted in an uninflected form, and the adjective 'wooden' — absent from the emulator's en->de lexicon — was carried through in English. The behavior is by construction: the handler's own module doc states "the text of each of the document's own text nodes is translated word by word out of this service's bilingual lexicons and the terms of the custom terminology the request named; a word neither of them holds is carried through as it was written". So the output of any text node is a mixed-language string whenever the source uses vocabulary outside the lexicon, which for ordinary prose is routine rather than exceptional.

Why: a client that submits a document for synchronous translation receives a document that reports TargetLanguageCode='de' and HTTP 200 while still containing English words in English word order. Nothing in the response distinguishes it from a correct translation, so any pipeline that publishes, indexes, diffs, spell-checks or language-detects the returned document silently stores mixed-language content. It also breaks the documented translate="no" contract's whole point: the marked span and the unmarked span become indistinguishable for any phrase the lexicon does not cover, so a caller cannot tell protected text from merely-untranslated text. And because TranslateText shares this transform, a caller sees the same partial translation whether the text arrives as text or inside a document.

Fix: the shared translation transform in the translate service crate — the per-segment text production that TranslateDocument's markup path routes every unprotected text node through (Translation::segment -> Transform::render over the pair's Dictionary), together with the lexicon/state it resolves against. A text node of a supported pair must be rendered wholly in the target language rather than word-substituted with pass-through gaps; the surrounding behavior the handler already gets right (content-type dispatch, markup round-tripping via quick-xml, the translate attribute read case-insensitively, terminology resolution, size budget) must be kept. Related open issue that does NOT cover this: 20261103T181229Z-translate-translatedocument-does-not-translate-the-response-document-is.md is scoped to TranslateDocument returning the source bytes behind a synthetic '[mt:...]' marker with no translation at all and is grounded in translate.translate-document-plain-text-round-trip; here the marker is gone and translation does happen, but incompletely, so closing that issue would leave this check failing.

Traces: translate.translate-document-html-do-not-translate-span-kept-verbatim. Behavior located in the checkout at services/service-com-amazonaws-translate-awsshinefrontendservice-20170701/src/ops/translate_document.rs — module doc lines 11-19 ('a word neither of them holds is carried through as it was written'), Translation::segment lines 275-294 and its Transform::render call lines 279-281, reached from rewrite_markup (lines 325+) for every text node whose enclosing element does not state translate="no" (translate_attribute, lines 311-317).

## Evidence
Replay of behavioral suite simparity-behavioral-aws-v1 against the emulator (translate 21/28 passed; bootstrap_signal=false, so the emulator was serving and answered this call with HTTP 200).

Cause 1 — [mismatch] translate.translate-document-html-do-not-translate-span-kept-verbatim:
  AssertionError: the span without translate=no should hold a translation of the phrase, got 'der alt wooden Brücke'

  Request: TranslateDocument(Document={Content=<utf-8 bytes of '<html><body><p>Every summer we walk across <span>the old wooden bridge</span> to the village market.</p></body></html>'>, ContentType='text/html'}, SourceLanguageCode='en', TargetLanguageCode='de').
  Expected (AWS): HTTP 200, SourceLanguageCode='en', TargetLanguageCode='de', the html/body/p/span structure preserved, the unmarked span carrying no translate attribute, and its text being a German rendering of the phrase — non-empty, not equal to the source phrase, and containing none of the source's English content words.
  Got (emulator): HTTP 200 with the correct language codes and the correct structure, but the unmarked span's text is 'der alt wooden Brücke' — the English adjective 'wooden' survives verbatim and the remaining words are uninflected one-for-one substitutions in English word order.

  The companion assertions in the same check pass: the preceding request, the same document with <span translate="no">the old wooden bridge</span>, correctly returns that span's text byte-identical and translates the text around it. So the divergence is specifically that unprotected text is only partially translated, not that markup or the translate attribute is mishandled.

(The phrase, the pair en->de and the string 'der alt wooden Brücke' are this check's input and this run's output. The requirement is the general behavior: for a supported pair, every text node not covered by translate="no" is returned wholly in the target language, with no source-language words carried through.)

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay behavioral suite simparity-behavioral-aws-v1 (run_behavioral_suite) and re-run the check in trace_ids: translate.translate-document-html-do-not-translate-span-kept-verbatim.
3. Directly: call TranslateDocument with Document={'Content': b'<html><body><p>Every summer we walk across <span>the old wooden bridge</span> to the village market.</p></body></html>', 'ContentType': 'text/html'}, SourceLanguageCode='en', TargetLanguageCode='de'.
4. Assert the response is HTTP 200 with SourceLanguageCode='en' and TargetLanguageCode='de'.
5. Decode TranslatedDocument.Content as UTF-8, parse it, and locate the single <span>. Assert it carries no translate attribute, that its text is non-empty, that it differs from 'the old wooden bridge', and that it contains no English content word of the source (e.g. 'wooden'). Today the span's text is 'der alt wooden Brücke', so step 5 fails on 'wooden'.
6. Contrast: repeat step 3 with <span translate="no">the old wooden bridge</span>. That span's text is correctly returned verbatim, confirming the defect is in the translation of UNPROTECTED text, not in the translate-attribute handling.
