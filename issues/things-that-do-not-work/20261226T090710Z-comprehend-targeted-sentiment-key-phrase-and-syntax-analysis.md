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
Issue-Commit: 631466990f7595ba487bf9a4dcf0b7a2427be07a

# Comprehend targeted-sentiment, key-phrase and syntax analysis diverge from recorded AWS output (4 causes)

> _Note: this issue was identified against the code base at commit `631466990f7595ba487bf9a4dcf0b7a2427be07a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDetectTargetedSentiment

## Description
Four net-new causes, all in the comprehend service's text-analysis engine. Every one answers HTTP 200 with a structurally valid body, so no status or error code is involved: the ANALYSIS CONTENT (entity groups, entity ordering, phrase boundaries, part-of-speech tags) differs from what AWS returns for the same document, which is what a client reads. These are NOT per-run values (no ids, hosts, timestamps or request ids are involved) - they are deterministic properties of the document being analysed. None of the open comprehend issues covers them: 20261022T171625Z-comprehend-detectkeyphrases-stub.md is the single-document DetectKeyPhrases stub (a different operation from BatchDetectKeyPhrases, which does answer here) and 20261221T013040Z-...-comprehend-detectentities-finds-no-date-... is about DetectEntities DATE recognition.

Cause 1 of 4: BatchDetectTargetedSentiment emits an extra co-reference entity group and attributes the wrong mention to the first group (fixture comprehend-batch-detect-suite, step task#6).
AWS: Smithy: BatchDetectTargetedSentiment -> ResultList[*].Entities: ListOfTargetedSentimentEntities of TargetedSentimentEntity {DescriptiveMentionIndex, Mentions: ListOfMentions}; TargetedSentimentMention has Text, Type (TargetedSentimentEntityType, values include PERSON/LOCATION/ORGANIZATION/OTHER), MentionSentiment, BeginOffset, EndOffset. The model fixes the shape but not which spans are targets, so for the span set this is recorded behavior only: for this document AWS returns exactly ONE entity group, whose single mention is the span 'staff' at BeginOffset 31/EndOffset 36, Type PERSON, MentionSentiment.Sentiment POSITIVE. Targeted sentiment reports only spans that are targets of an opinion, grouped by co-reference.
Emulator: returns TWO entity groups for the same document. Entities[0].Mentions[0] is the span 'flight' at BeginOffset 4/EndOffset 10, Type OTHER, MentionSentiment.Sentiment NEGATIVE, and the group AWS returns ('staff', 31-36, PERSON, POSITIVE) is pushed down to Entities[1], which AWS does not emit at all (replay: '$.ResultList[0].Entities[1]: extra (expected None, got {...Text: staff, Type: PERSON...})').
Why: a client walking Entities takes the first group as the document's target. It reads the opinion target as a non-entity span typed OTHER with the opposite sentiment (NEGATIVE instead of POSITIVE), and sees a target count of 2 where AWS reports 1, so any per-target aggregation double-counts.
Fix: the targeted-sentiment handler's target-selection/co-reference-grouping stage in the comprehend service crate - spans that are not opinion targets must not become entity groups, and the surviving group must carry the PERSON/POSITIVE classification.
Traces: comprehend-batch-detect-suite#task#6.

Cause 2 of 4: DetectTargetedSentiment orders the Entities list differently from AWS (fixture comprehend-detect-suite-single-document, step task#7).
AWS: Smithy: DetectTargetedSentiment -> Entities: ListOfTargetedSentimentEntities; the list is ordered and the model states no ordering rule, so recorded behavior only: for this document AWS returns, at positions 2..4, the groups whose mentions are 'john.smith@example.com' (196-218, OTHER), then 'Example Corp' (150-162, ORGANIZATION), then 'Seattle' (166-173, LOCATION) - i.e. NOT ascending by BeginOffset.
Emulator: returns the same three groups sorted by BeginOffset: 'Example Corp' (150-162, ORGANIZATION), 'Seattle' (166-173, LOCATION), 'john.smith@example.com' (196-218, OTHER). Entities[2..4].Mentions[0].Text/Type/BeginOffset/EndOffset all mismatch as a straight rotation of the three groups; the group contents themselves agree.
Why: the Entities list is positional. A client that indexes it (Entities[2]) or renders the first N targets, and any assertion or snapshot keyed on list position, gets a different entity than AWS returned for the identical request. Hypothesis: the emulator sorts groups by first-mention offset, while AWS orders them by the grouping/ranking it produced.
Fix: the ordering applied to the entity-group list in the DetectTargetedSentiment handler (and the shared targeted-sentiment result builder) - do not re-sort groups by offset.
Traces: comprehend-detect-suite-single-document#task#7.

Cause 3 of 4: BatchDetectKeyPhrases ends a key phrase at the raw truncation point instead of the last whole word (fixture comprehend-batch-key-phrases-whole-call-refusals, step task#1).
AWS: Smithy: BatchDetectKeyPhrases -> ResultList[*].KeyPhrases[*] of KeyPhrase {Score, Text (@length min 1, 'the text of a key noun phrase'), BeginOffset, EndOffset - 'zero-based offset ... to the last character in the key phrase'}. Recorded behavior only for the segmentation: on the long repeated-noun-phrase document in this fixture AWS ends the first key phrase of ResultList[1] at EndOffset 4949, on a word boundary, and Text is exactly the document slice [BeginOffset, 4949) - and it emits a further KeyPhrases[1] after it.
Emulator: ends the same phrase at EndOffset 5000 - the document/processing length boundary, not a token boundary - so Text runs past the last complete word to the cut point, and the following KeyPhrases[1] entry AWS returns differs/absent (replay: '$.ResultList[1].KeyPhrases[0].EndOffset: value_mismatch (expected 4949, got 5000)', '...KeyPhrases[0].Text: value_mismatch', '...KeyPhrases[1]').
Why: Text and EndOffset are the contract a client slices the document with. A phrase whose end is the truncation index rather than a word boundary yields a partial final word, and any downstream re-slice of the source by [BeginOffset, EndOffset) is off, for every document that reaches the processing-size boundary.
Fix: the key-phrase extraction/offset computation in the BatchDetectKeyPhrases handler - clamp phrase ends to the last complete token at or before the limit and keep Text consistent with BeginOffset/EndOffset, rather than cutting at the byte/char limit.
Traces: comprehend-batch-key-phrases-whole-call-refusals#task#1.

Cause 4 of 4: BatchDetectSyntax tags proper nouns NOUN instead of PROPN (fixture comprehend-batch-syntax-whole-call-refusals, step task#1).
AWS: Smithy: BatchDetectSyntax -> ResultList[*].SyntaxTokens[*] of SyntaxToken {TokenId, Text, BeginOffset, EndOffset, PartOfSpeech: PartOfSpeechTag {Tag: PartOfSpeechTagType, Score}}; PartOfSpeechTagType enumerates NOUN and PROPN as distinct values, and PartOfSpeechTag.Tag 'identifies the part of speech that the token represents'. Recorded behavior only for which token gets which tag: AWS tags the proper-noun tokens of ResultList[1] PROPN.
Emulator: tags every one of them NOUN - 47 SyntaxTokens[*].PartOfSpeech.Tag positions in ResultList[1] mismatch, each 'expected PROPN, got NOUN', with no PROPN produced anywhere in the result. The emulator's tagger appears never to emit PROPN, collapsing the proper-noun class into the common-noun one.
Why: PROPN vs NOUN is exactly the distinction a client uses to pull names of people, places and products out of a parse. Against the emulator that filter returns nothing, so name extraction built on BatchDetectSyntax silently yields empty results while the call looks successful.
Fix: the part-of-speech tagger behind BatchDetectSyntax/DetectSyntax in the comprehend service crate - it must classify proper nouns as PROPN.
Traces: comprehend-batch-syntax-whole-call-refusals#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 247 steps, 205 passed, 42 mismatched, 4 divergence clusters - all four are service=comprehend, all expected_status 200 / actual_status 200 (no status or error-code divergence), stub_path empty and owned_by empty for every one.

Cause 1 - comprehend-batch-detect-suite#task#6, BatchDetectTargetedSentiment, verdict mismatch:
  $.ResultList[0].Entities[0].Mentions[0].Text: expected 'staff', got 'flight'
  $.ResultList[0].Entities[0].Mentions[0].Type: expected 'PERSON', got 'OTHER'
  $.ResultList[0].Entities[0].Mentions[0].MentionSentiment.Sentiment: expected 'POSITIVE', got 'NEGATIVE'
  $.ResultList[0].Entities[0].Mentions[0].BeginOffset: expected 31, got 4
  $.ResultList[0].Entities[0].Mentions[0].EndOffset: expected 36, got 10
  $.ResultList[0].Entities[1]: extra (expected None, got a group whose mention is Text 'staff', Type 'PERSON', Sentiment 'POSITIVE', BeginOffset 31, EndOffset 36)

Cause 2 - comprehend-detect-suite-single-document#task#7, DetectTargetedSentiment, verdict mismatch:
  $.Entities[2].Mentions[0].Text: expected 'john.smith@example.com', got 'Example Corp'  (Type expected 'OTHER', got 'ORGANIZATION'; offsets expected 196/218, got 150/162)
  $.Entities[3].Mentions[0].Text: expected 'Example Corp', got 'Seattle'               (Type expected 'ORGANIZATION', got 'LOCATION'; offsets expected 150/162, got 166/173)
  $.Entities[4].Mentions[0].Text: expected 'Seattle', got 'john.smith@example.com'    (Type expected 'LOCATION', got 'OTHER'; offsets expected 166/173, got 196/218)
  -> the three groups are present but rotated into ascending-BeginOffset order.

Cause 3 - comprehend-batch-key-phrases-whole-call-refusals#task#1, BatchDetectKeyPhrases, verdict mismatch:
  $.ResultList[1].KeyPhrases[0].EndOffset: expected 4949, got 5000
  $.ResultList[1].KeyPhrases[0].Text: value_mismatch (expected text ends on a word boundary at 4949; emulator text runs to the 5000 cut point)
  $.ResultList[1].KeyPhrases[1]: diverges

Cause 4 - comprehend-batch-syntax-whole-call-refusals#task#1, BatchDetectSyntax, verdict mismatch:
  $.ResultList[1].SyntaxTokens[N].PartOfSpeech.Tag: expected 'PROPN', got 'NOUN' for N = 1,2,3,4,5,7,8,9,11,12,14,15,16,19,20,21,22,26,27,30,31,32,34,35,37,38,39,42,43,47,48,49,50,51,52,53,54,56,58,59,60,61,62,64,65,66,70 (47 token positions; no PROPN emitted anywhere).

Model used: services/service-com-amazonaws-comprehend-comprehend-20171127/smithy-model/com-amazonaws-comprehend-comprehend-20171127.json - PartOfSpeechTagType values [ADJ, ADP, ADV, AUX, CONJ, CCONJ, DET, INTJ, NOUN, NUM, O, PART, PRON, PROPN, PUNCT, SCONJ, SYM, VERB]; TargetedSentimentEntityType values include PERSON, LOCATION, ORGANIZATION, OTHER; KeyPhrase.EndOffset documented as the offset to the last character in the key phrase.

## Steps to Reproduce
1. Clone the repo and build/boot the emulator from this checkout (the replay harness does this; /__admin/health answered 200 and the :43043 data listener accepts).
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus with no arguments).
3. Cause 1: replay fixture comprehend-batch-detect-suite, step task#6 - BatchDetectTargetedSentiment over the recorded TextList. Compare ResultList[0].Entities: AWS returns one entity group (mention 'staff', 31-36, PERSON, POSITIVE); the emulator returns two, led by 'flight' (4-10, OTHER, NEGATIVE).
4. Cause 2: replay fixture comprehend-detect-suite-single-document, step task#7 - DetectTargetedSentiment over the recorded Text. Compare Entities[2], Entities[3], Entities[4] by position: the emulator returns the same three groups sorted by BeginOffset instead of in AWS's order.
5. Cause 3: replay fixture comprehend-batch-key-phrases-whole-call-refusals, step task#1 - BatchDetectKeyPhrases. Inspect ResultList[1].KeyPhrases[0]: EndOffset is 5000 (the processing cut point) instead of 4949 (the word boundary), and Text runs past the last whole word.
6. Cause 4: replay fixture comprehend-batch-syntax-whole-call-refusals, step task#1 - BatchDetectSyntax. Grep ResultList[1].SyntaxTokens[*].PartOfSpeech.Tag: every proper-noun token comes back NOUN; no token is ever tagged PROPN.
7. After fixing, re-replay all four fixtures/steps named in Issue-Trace/Issue-Step and trace_ids; each must pass.
