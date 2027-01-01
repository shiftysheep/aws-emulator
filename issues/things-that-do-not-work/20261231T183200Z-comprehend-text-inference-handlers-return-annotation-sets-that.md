Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-batch-detect-suite
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-batch-detect-suite comprehend-batch-key-phrases-whole-call-refusals comprehend-batch-syntax-whole-call-refusals comprehend-detect-suite-single-document
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*]
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].BeginOffset
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].EndOffset
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].MentionSentiment.Sentiment
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].Text
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].Type
Issue-Key: comprehend|BatchDetectKeyPhrases|2xx->2xx|$.ResultList[*].KeyPhrases[*]
Issue-Key: comprehend|BatchDetectKeyPhrases|2xx->2xx|$.ResultList[*].KeyPhrases[*].EndOffset
Issue-Key: comprehend|BatchDetectKeyPhrases|2xx->2xx|$.ResultList[*].KeyPhrases[*].Text
Issue-Key: comprehend|BatchDetectSyntax|2xx->2xx|$.ResultList[*].SyntaxTokens[*].PartOfSpeech.Tag
Issue-Key: comprehend|DetectTargetedSentiment|2xx->2xx|$.Entities[*].Mentions[*].BeginOffset
Issue-Key: comprehend|DetectTargetedSentiment|2xx->2xx|$.Entities[*].Mentions[*].EndOffset
Issue-Key: comprehend|DetectTargetedSentiment|2xx->2xx|$.Entities[*].Mentions[*].Text
Issue-Key: comprehend|DetectTargetedSentiment|2xx->2xx|$.Entities[*].Mentions[*].Type
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 08659da3af2891d3c78b3f326d076d0e98ca1899

# comprehend: text-inference handlers return annotation sets that diverge from AWS (4 causes)

> _Note: this issue was identified against the code base at commit `08659da3af2891d3c78b3f326d076d0e98ca1899`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDetectTargetedSentiment

## Description
Four net-new wire divergences in comprehend's synchronous text-inference handlers. Every one answers HTTP 200 with a well-formed envelope, so the shape and status are right and only the ANNOTATIONS inside ResultList/Entities diverge: the emulator's analyzers select, order and bound annotations by rules AWS does not use. Four causes, all in the same service, listed below. They are distinct from the open issue 'comprehend: BatchDetectSyntax/DetectSyntax emit PUNCT tokens for text that holds no token' (that one is about tokenless code points producing phantom tokens; Cause 3 here is about the part-of-speech TAG assigned to real word tokens), and from 'ComprehendMedical Infer* ontology linking returns fabricated entities' (a different service).

Cause 1 of 4 — BatchDetectTargetedSentiment emits an extra targeted-sentiment entity group for a non-target common noun (fixture comprehend-batch-detect-suite, step task#6).
AWS: Smithy: BatchDetectTargetedSentiment input TextList -> CustomerInputStringList (@required, @length min 1, @sensitive), LanguageCode -> LanguageCode (@required); output ResultList -> ListOfDetectTargetedSentimentResult (@required), ErrorList -> BatchItemErrorList (@required). TargetedSentimentEntity carries DescriptiveMentionIndex plus Mentions (a co-reference group); TargetedSentimentMention carries Score, GroupScore, Text, Type -> TargetedSentimentEntityType (PERSON, LOCATION, ORGANIZATION, FACILITY, BRAND, COMMERCIAL_ITEM, MOVIE, MUSIC, BOOK, SOFTWARE, GAME, PERSONAL_TITLE, EVENT, DATE, QUANTITY, ATTRIBUTE, OTHER), MentionSentiment and BeginOffset/EndOffset. The model does not state which spans become entity groups; recorded behavior only: for this batch entry AWS returns exactly ONE entity group for the document — the PERSON mention 'staff' (Type PERSON, MentionSentiment.Sentiment POSITIVE, BeginOffset 31, EndOffset 36) — and no group for the generic noun subject of the complaint.
Emulator: returns TWO groups for the same entry: Entities[0] is the generic noun ('flight', Type OTHER, MentionSentiment.Sentiment NEGATIVE, BeginOffset 4, EndOffset 10) and Entities[1] is the PERSON group AWS returned as Entities[0]. Every field of the expected Entities[0].Mentions[0] therefore mismatches (Text, Type, Sentiment, BeginOffset, EndOffset) and Entities[1] is reported as extra.
Why: a client that reads Entities[0] as 'the entity this document is about', or that counts entity groups, or that indexes groups by position, gets the wrong target and the wrong sentiment — here a NEGATIVE OTHER mention in place of a POSITIVE PERSON mention. Over-detecting generic nouns as OTHER-typed targets also inflates every per-entity sentiment aggregate a caller computes.
Fix: the targeted-sentiment entity selection step behind the BatchDetectTargetedSentiment handler (the analyzer that decides which spans become TargetedSentimentEntity groups, shared with DetectTargetedSentiment). Generic common nouns must not be promoted to OTHER-typed entity groups; only spans AWS recognises as targets are grouped.
Traces: comprehend-batch-detect-suite#task#6.

Cause 2 of 4 — BatchDetectKeyPhrases returns one key phrase spanning the entire input instead of phrase-bounded key phrases (fixture comprehend-batch-key-phrases-whole-call-refusals, step task#1).
AWS: Smithy: BatchDetectKeyPhrases input TextList -> CustomerInputStringList (@required, @length min 1), LanguageCode (@required); output ResultList -> ListOfDetectKeyPhrasesResult (@required), ErrorList (@required). KeyPhrase = {Score, Text (@length min 1), BeginOffset, EndOffset} where the offsets are documented as 'the zero-based offset from the beginning of the source text to the first/last character in the key phrase'. The model does not define phrase segmentation; recorded behavior only: for this long repeated-noun-phrase entry AWS bounds the first key phrase at a phrase boundary — KeyPhrases[0].EndOffset 4949, its Text ending on a complete noun phrase — and returns at least one FURTHER key phrase (KeyPhrases[1]) covering the remainder of the text.
Emulator: returns a single key phrase for the entry whose EndOffset is the full length of the submitted text (5000), whose Text is therefore the whole input including the trailing incomplete phrase, and no KeyPhrases[1] at all (expected element missing).
Why: key phrases are the unit a caller indexes, highlights or deduplicates on. One phrase equal to the whole document makes BeginOffset/EndOffset useless for highlighting, drops every phrase after the first, and makes phrase counts and per-phrase Score meaningless — a caller that renders phrase spans over the source text highlights the entire document.
Fix: the key-phrase extraction step behind the BatchDetectKeyPhrases handler (shared with DetectKeyPhrases). Phrases must be segmented at noun-phrase boundaries, each with Text exactly equal to Text[BeginOffset:EndOffset], rather than the whole entry being emitted as one phrase bounded only by the text length.
Traces: comprehend-batch-key-phrases-whole-call-refusals#task#1.

Cause 3 of 4 — BatchDetectSyntax tags proper nouns NOUN; PROPN is never assigned (fixture comprehend-batch-syntax-whole-call-refusals, step task#1).
AWS: Smithy: BatchDetectSyntax input TextList -> CustomerInputStringList (@required, @length min 1), LanguageCode -> SyntaxLanguageCode (@required); output ResultList -> ListOfDetectSyntaxResult (@required), ErrorList (@required). SyntaxToken = {TokenId, Text, BeginOffset, EndOffset, PartOfSpeech -> PartOfSpeechTag}, and PartOfSpeechTagType enumerates ADJ, ADP, ADV, AUX, CONJ, CCONJ, DET, INTJ, NOUN, NUM, O, PART, PRON, PROPN, PUNCT, SCONJ, SYM, VERB — so PROPN is a modelled tag distinct from NOUN. Recorded behavior: AWS tags the proper-noun tokens of this entry PROPN.
Emulator: tags every one of those tokens NOUN. Across ResultList[1].SyntaxTokens this affects tokens at indices 1,2,3,4,5,7,8,9,11,12,14,15,16,19,20,21,22,26,27,30,31,32,34,35,37,38,39,42,43,47,48,49,50,51,52,53,54,56,58,59,60,61,62,64,65,66,70 — i.e. every token AWS calls PROPN — while the function words and punctuation between them match. No token in the response carries PROPN, so the emulator's tagger has no PROPN classification path at all.
Why: PROPN vs NOUN is the distinction callers use to pull names of people, places and products out of text, to build entity candidates, and to filter common nouns away. Against the emulator that filter returns nothing and the common-noun filter returns the names too, so any downstream NER or term-extraction step built on DetectSyntax silently produces the wrong set.
Fix: the part-of-speech tagger behind the BatchDetectSyntax / DetectSyntax handlers (the tag-assignment step, shared by both). It must assign PROPN to proper-noun tokens instead of collapsing them into NOUN; TokenId numbering and BeginOffset/EndOffset are already correct and must not change.
Traces: comprehend-batch-syntax-whole-call-refusals#task#1.

Cause 4 of 4 — DetectTargetedSentiment orders the Entities list by BeginOffset instead of AWS's grouping order (fixture comprehend-detect-suite-single-document, step task#7).
AWS: Smithy: DetectTargetedSentiment input Text -> CustomerInputString (@required, @length min 1, @sensitive), LanguageCode (@required); output Entities -> ListOfTargetedSentimentEntities. The model gives Entities no ordering trait; recorded behavior only: AWS returns the co-reference groups in an order that is NOT ascending BeginOffset — in this document the OTHER-typed contact-string group (BeginOffset 196, EndOffset 218) precedes the ORGANIZATION group (150-162), which precedes the LOCATION group (166-173).
Emulator: returns the same three groups sorted by ascending BeginOffset — ORGANIZATION (150-162), then LOCATION (166-173), then OTHER (196-218) — so Entities[2], Entities[3] and Entities[4] each carry a different group than recorded (all of Text, Type, BeginOffset and EndOffset mismatch at those three positions, while Entities[0] and Entities[1] agree).
Why: the Entities list has no key, so callers address groups positionally or take the leading groups as the most salient. A caller that reads Entities[2] or that truncates to the first N groups receives a different entity, and a different type and sentiment, than on AWS — and comparing emulator output against recorded AWS output fails for every document holding more than two entity groups.
Fix: the entity-group emission order in the DetectTargetedSentiment handler's serializer/analyzer (the same grouping step Cause 1 touches). Groups must be emitted in AWS's grouping order rather than re-sorted by mention BeginOffset.
Traces: comprehend-detect-suite-single-document#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (44 fixtures, 249 steps, 207 passed) reported these four clusters, all verdict=mismatch, all expected_status 200 / actual_status 200:

Cause 1 — comprehend-batch-detect-suite#task#6, BatchDetectTargetedSentiment:
  $.ResultList[0].Entities[0].Mentions[0].Text: expected 'staff', got 'flight'
  $.ResultList[0].Entities[0].Mentions[0].Type: expected 'PERSON', got 'OTHER'
  $.ResultList[0].Entities[0].Mentions[0].MentionSentiment.Sentiment: expected 'POSITIVE', got 'NEGATIVE'
  $.ResultList[0].Entities[0].Mentions[0].BeginOffset: expected 31, got 4
  $.ResultList[0].Entities[0].Mentions[0].EndOffset: expected 36, got 10
  $.ResultList[0].Entities[1]: extra (expected None, got the PERSON/'staff' group AWS returned at Entities[0])

Cause 2 — comprehend-batch-key-phrases-whole-call-refusals#task#1, BatchDetectKeyPhrases:
  $.ResultList[1].KeyPhrases[0].EndOffset: expected 4949, got 5000
  $.ResultList[1].KeyPhrases[0].Text: expected the phrase-bounded prefix, got the whole 5000-character entry
  $.ResultList[1].KeyPhrases[1]: expected a second key phrase, emulator returned none

Cause 3 — comprehend-batch-syntax-whole-call-refusals#task#1, BatchDetectSyntax:
  $.ResultList[1].SyntaxTokens[N].PartOfSpeech.Tag: expected 'PROPN', got 'NOUN' for N = 1,2,3,4,5,7,8,9,11,12,14,15,16,19,20,21,22,26,27,30,31,32,34,35,37,38,39,42,43,47,48,49,50,51,52,53,54,56,58,59,60,61,62,64,65,66,70 (47 tokens; no other field of any token mismatches)

Cause 4 — comprehend-detect-suite-single-document#task#7, DetectTargetedSentiment:
  $.Entities[2].Mentions[0]: expected Text 'john.smith@example.com' / Type 'OTHER' / 196-218, got 'Example Corp' / 'ORGANIZATION' / 150-162
  $.Entities[3].Mentions[0]: expected 'Example Corp' / 'ORGANIZATION' / 150-162, got 'Seattle' / 'LOCATION' / 166-173
  $.Entities[4].Mentions[0]: expected 'Seattle' / 'LOCATION' / 166-173, got 'john.smith@example.com' / 'OTHER' / 196-218

Model facts cited: BatchDetectTargetedSentiment / BatchDetectKeyPhrases / BatchDetectSyntax output ResultList + ErrorList both @required; DetectTargetedSentiment output Entities -> ListOfTargetedSentimentEntities; PartOfSpeechTagType includes both NOUN and PROPN; TargetedSentimentEntityType includes PERSON, ORGANIZATION, LOCATION and OTHER; KeyPhrase.BeginOffset/EndOffset documented as offsets of the first/last character of the key phrase.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus), or drive the four steps directly with a botocore comprehend client pointed at the emulator's data listener.
2. Cause 1: replay fixture comprehend-batch-detect-suite step task#6 (BatchDetectTargetedSentiment over the recorded TextList). Inspect ResultList[0].Entities — AWS recorded one group (PERSON 'staff', POSITIVE, 31-36); the emulator returns two, with a generic-noun OTHER/NEGATIVE group first.
3. Cause 2: replay fixture comprehend-batch-key-phrases-whole-call-refusals step task#1 (BatchDetectKeyPhrases). Inspect ResultList[1].KeyPhrases — AWS recorded a first phrase ending at EndOffset 4949 plus a further phrase; the emulator returns a single phrase with EndOffset 5000 spanning the whole entry.
4. Cause 3: replay fixture comprehend-batch-syntax-whole-call-refusals step task#1 (BatchDetectSyntax). Collect the set of PartOfSpeech.Tag values in ResultList[1].SyntaxTokens — PROPN never appears; every token AWS tagged PROPN comes back NOUN.
5. Cause 4: replay fixture comprehend-detect-suite-single-document step task#7 (DetectTargetedSentiment over the recorded Text). Compare the order of Entities — the emulator's groups are sorted by ascending Mentions[0].BeginOffset, so Entities[2..4] hold different groups than the recording.
6. Each step answers HTTP 200 in both cases; the divergence is entirely in the annotation content, so compare response bodies field-by-field against the recorded ones.
