Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-batch-detect-suite
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-batch-detect-suite comprehend-detect-suite-single-document comprehend-batch-key-phrases-whole-call-refusals comprehend-batch-syntax-whole-call-refusals
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*]
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].BeginOffset
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].EndOffset
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].MentionSentiment.Sentiment
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].Text
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].Type
Issue-Key: comprehend|DetectTargetedSentiment|2xx->2xx|$.Entities[*].Mentions[*].BeginOffset
Issue-Key: comprehend|DetectTargetedSentiment|2xx->2xx|$.Entities[*].Mentions[*].EndOffset
Issue-Key: comprehend|DetectTargetedSentiment|2xx->2xx|$.Entities[*].Mentions[*].Text
Issue-Key: comprehend|DetectTargetedSentiment|2xx->2xx|$.Entities[*].Mentions[*].Type
Issue-Key: comprehend|BatchDetectKeyPhrases|2xx->2xx|$.ResultList[*].KeyPhrases[*]
Issue-Key: comprehend|BatchDetectKeyPhrases|2xx->2xx|$.ResultList[*].KeyPhrases[*].EndOffset
Issue-Key: comprehend|BatchDetectKeyPhrases|2xx->2xx|$.ResultList[*].KeyPhrases[*].Text
Issue-Key: comprehend|BatchDetectSyntax|2xx->2xx|$.ResultList[*].SyntaxTokens[*].PartOfSpeech.Tag
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 73269aeb957a23ada58a31e2031c6a04e7ccb3d3

# Comprehend text-inference handlers emit annotations that diverge from AWS: targeted-sentiment entity grouping/order, PROPN tagging, key-phrase segmentation (4 causes)

> _Note: this issue was identified against the code base at commit `73269aeb957a23ada58a31e2031c6a04e7ccb3d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDetectTargetedSentiment

## Description
Four net-new divergences, all in comprehend's synchronous text-inference handlers. Every one answers HTTP 200 with a structurally valid body, so no status or error code is involved: the DEFECT is that the annotations the emulator synthesizes (which entity groups exist and in what order, which part-of-speech tag a token gets, where a key phrase ends) do not match what Amazon Comprehend returns for the same input and LanguageCode. A client that reads the result by index, by entity count, or by tag value gets a different answer from the emulator than from AWS. All four must be closed before this issue is submitted.

Cause 1 of 4 - BatchDetectTargetedSentiment over-detects targeted-sentiment entity groups and orders them by document offset (fixture comprehend-batch-detect-suite, step task#6).
AWS: Smithy: BatchDetectTargetedSentiment -> BatchDetectTargetedSentimentResponse.ResultList (ListOfDetectTargetedSentimentResult), each result carrying Entities (ListOfTargetedSentimentEntities) of TargetedSentimentEntity {DescriptiveMentionIndex, Mentions}; TargetedSentimentMention.Type is the TargetedSentimentEntityType enum (PERSON, LOCATION, ORGANIZATION, FACILITY, BRAND, COMMERCIAL_ITEM, MOVIE, MUSIC, BOOK, SOFTWARE, GAME, PERSONAL_TITLE, EVENT, DATE, QUANTITY, ATTRIBUTE, OTHER) and MentionSentiment carries Sentiment + SentimentScore. The model documents no ordering or selection rule, so this cause is grounded in recorded behavior only: for this batch document AWS returns ONE entity group for ResultList[0], whose single mention is the PERSON 'staff' with MentionSentiment.Sentiment POSITIVE, spanning the offsets at which that noun occurs in the submitted text. AWS reports only the entities that targeted sentiment actually groups as targets - it does not emit a group for every noun in the document, and it does not order the groups it does emit by ascending BeginOffset.
Emulator: returns TWO entity groups for the same document. Entities[0] is a group the recording has no counterpart for - the first noun of the document ('flight'), typed OTHER, with MentionSentiment.Sentiment NEGATIVE and the offsets of that leading noun (BeginOffset 4, EndOffset 10) - and the group AWS returns first ('staff', PERSON, POSITIVE, BeginOffset 31, EndOffset 36) is pushed to Entities[1]. Replay reports every member of Entities[0].Mentions[0] as a value_mismatch (BeginOffset expected 31 got 4, EndOffset expected 36 got 10, Text expected 'staff' got 'flight', Type expected 'PERSON' got 'OTHER', MentionSentiment.Sentiment expected 'POSITIVE' got 'NEGATIVE') plus Entities[1] as extra. The pattern is a handler that walks the document left to right, makes a group out of each noun it finds, and types anything it cannot classify as OTHER with the clause-level sentiment attached.
Why: a client reading ResultList[0].Entities[0] - the documented way to reach the primary target - gets a filler entity typed OTHER with the opposite Sentiment instead of the real target, and len(Entities) is larger than AWS's, so any loop over the targets processes an entity AWS never reported.
Fix: the BatchDetectTargetedSentiment handler's targeted-sentiment entity extraction in the comprehend crate - the stage that decides which spans become TargetedSentimentEntity groups and in what order they are appended to ResultList[i].Entities. The offsets, texts and types must come from the submitted text, never from a fixed table.
Traces: comprehend-batch-detect-suite#task#6 (BatchDetectTargetedSentiment, 200 vs 200, 6 diverging paths under $.ResultList[0].Entities).

Cause 2 of 4 - DetectTargetedSentiment returns the right entity set in the wrong order: the emulator sorts the Entities list by ascending BeginOffset (fixture comprehend-detect-suite-single-document, step task#7).
AWS: Smithy: DetectTargetedSentiment -> DetectTargetedSentimentResponse.Entities (ListOfTargetedSentimentEntities). The model states no ordering rule, so recorded behavior only: for this document AWS returns the trailing e-mail-address mention (Type OTHER, the span of the address) at Entities[2], the organization mention (Type ORGANIZATION) at Entities[3] and the city mention (Type LOCATION) at Entities[4] - i.e. the group order is NOT the order the mentions occur in the text.
Emulator: emits exactly the same three groups but reordered strictly by document position: Entities[2] is the ORGANIZATION at the earliest offset, Entities[3] the LOCATION at the next, Entities[4] the OTHER e-mail span at the latest. Replay reports twelve value_mismatches that are a clean rotation of the three groups: $.Entities[2..4].Mentions[0].{Text,Type,BeginOffset,EndOffset} each hold the values AWS puts at a different index (expected 'john.smith@example.com'/OTHER at [2], got 'Example Corp'/ORGANIZATION; expected 'Example Corp'/ORGANIZATION at [3], got 'Seattle'/LOCATION; expected 'Seattle'/LOCATION at [4], got 'john.smith@example.com'/OTHER). Same root cause as Cause 1 - the handler's ordering is positional - which is why they are bundled, but it is a separate operation and a separate failing step and needs its own fix and re-replay.
Why: Entities is an ordered list and clients address targets by index (Entities[0] as the principal target, fixed indices in tests and golden files). A positional ordering silently hands back a different entity for the same index, so a caller attributes a sentiment to the wrong target.
Fix: the DetectTargetedSentiment handler's entity-group ordering in the comprehend crate, shared with the batch variant in Cause 1.
Traces: comprehend-detect-suite-single-document#task#7 (DetectTargetedSentiment, 200 vs 200, 12 diverging paths under $.Entities[2..4]).

Cause 3 of 4 - BatchDetectSyntax tags proper nouns NOUN instead of PROPN (fixture comprehend-batch-syntax-whole-call-refusals, step task#1).
AWS: Smithy: BatchDetectSyntax -> ResultList (ListOfDetectSyntaxResult) of SyntaxToken {TokenId, Text, BeginOffset, EndOffset, PartOfSpeech}; PartOfSpeechTag.Tag is the PartOfSpeechTagType enum, which contains BOTH NOUN and PROPN. AWS distinguishes them: a token that is a proper noun (a name, a capitalized non-sentence-initial nominal) is tagged PROPN, a common noun NOUN. The recording shows AWS tagging every proper-noun token of ResultList[1]'s document PROPN.
Emulator: tags all of them NOUN. Replay reports PartOfSpeech.Tag value_mismatch (expected 'PROPN', got 'NOUN') on ~47 tokens of $.ResultList[1].SyntaxTokens (indices 1-5, 7-9, 11-12, 14-16, 19-22, 26-27, 30-32, 34-35, 37-39, 42-43, 47-54, 56, 58-62, 64-66, 70, ...), with no token in that document ever receiving PROPN. The handler's tagger never produces the PROPN member of the enum at all - it collapses the whole nominal class onto NOUN.
Why: PROPN is how a caller finds names in syntax output (entity pre-filters, redaction passes, noun-phrase chunkers keyed on PROPN). Against the emulator those filters match nothing and every name is misclassified as a common noun.
Fix: the BatchDetectSyntax handler's part-of-speech tagger in the comprehend crate - it must emit PROPN for proper-noun tokens rather than defaulting the nominal class to NOUN; the same tagger backs DetectSyntax.
Traces: comprehend-batch-syntax-whole-call-refusals#task#1 (BatchDetectSyntax, 200 vs 200, ~47 diverging $.ResultList[1].SyntaxTokens[*].PartOfSpeech.Tag paths).

Cause 4 of 4 - BatchDetectKeyPhrases does not segment a long document: one key phrase is run out to the end of the input instead of being closed at the phrase boundary and followed by the next phrase (fixture comprehend-batch-key-phrases-whole-call-refusals, step task#1).
AWS: Smithy: BatchDetectKeyPhrases -> ResultList (ListOfDetectKeyPhrasesResult) of KeyPhrase {Score, Text, BeginOffset, EndOffset}, where BeginOffset/EndOffset are documented as the zero-based offsets of the first and last character of the key noun phrase. Recorded behavior only for the segmentation itself: for ResultList[1]'s long repetitive document AWS closes the first key phrase at EndOffset 4949 - short of the end of the submitted text - and emits a further KeyPhrase entry after it, so KeyPhrases has more than one element and no element's EndOffset is simply the input length.
Emulator: emits a single key phrase whose Text is the whole repeated run and whose EndOffset is the end of the submitted text (expected 4949, got 5000), and the following KeyPhrases entry AWS reports is absent, so $.ResultList[1].KeyPhrases[1] diverges as well. The handler treats the document as one undivided noun phrase bounded only by the input length, rather than detecting phrase boundaries inside it.
Why: a client that uses EndOffset to slice the key phrase out of its own copy of the text gets a span running to the end of the document, and a client that counts or iterates the key phrases of a long document sees one phrase where AWS reports several - key-phrase ranking and de-duplication over long inputs break entirely.
Fix: the BatchDetectKeyPhrases handler's key-phrase extraction in the comprehend crate - phrase boundaries (and therefore BeginOffset/EndOffset and the number of KeyPhrase entries) must be derived from the text, not clamped to the input length. Note the single-document sibling DetectKeyPhrases is still an unimplemented stub, tracked by the open issue 20261022T171625Z-comprehend-detectkeyphrases-stub.md; that issue does NOT cover this one - it is about the batch operation, which already answers 200.
Traces: comprehend-batch-key-phrases-whole-call-refusals#task#1 (BatchDetectKeyPhrases, 200 vs 200, diverging $.ResultList[1].KeyPhrases[0].EndOffset, [0].Text and [1]).

No other open comprehend issue covers these four: the open comprehend/comprehendmedical issues concern unimplemented stubs (DetectKeyPhrases, ComprehendMedical DetectEntities/DetectEntitiesV2, PHI job handlers), ComprehendMedical ontology linking, CloudFormation resource-type registration, and Translate/Polly chains - none of them carries a replay key for these steps.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 247 steps, 205 passed, 42 mismatched, clustered into 4 divergences - all four on service 'comprehend', all HTTP 200 expected and 200 actual, so these are body-fidelity divergences, not status or error-code divergences.

1) comprehend-batch-detect-suite#task#6 - BatchDetectTargetedSentiment, verdict mismatch, 200 -> 200:
   $.ResultList[0].Entities[0].Mentions[0].BeginOffset: expected 31, got 4
   $.ResultList[0].Entities[0].Mentions[0].EndOffset: expected 36, got 10
   $.ResultList[0].Entities[0].Mentions[0].Text: expected 'staff', got 'flight'
   $.ResultList[0].Entities[0].Mentions[0].Type: expected 'PERSON', got 'OTHER'
   $.ResultList[0].Entities[0].Mentions[0].MentionSentiment.Sentiment: expected 'POSITIVE', got 'NEGATIVE'
   $.ResultList[0].Entities[1]: extra (expected None, got the 'staff'/PERSON/POSITIVE group at offsets 31-36)
   => expected 1 entity group, emulator returned 2, with the real target displaced to index 1.

2) comprehend-detect-suite-single-document#task#7 - DetectTargetedSentiment, verdict mismatch, 200 -> 200: twelve value_mismatches forming a rotation of three groups -
   $.Entities[2].Mentions[0]: expected Text 'john.smith@example.com', Type 'OTHER', BeginOffset 196, EndOffset 218; got Text 'Example Corp', Type 'ORGANIZATION', BeginOffset 150, EndOffset 162
   $.Entities[3].Mentions[0]: expected 'Example Corp'/'ORGANIZATION'/150/162; got 'Seattle'/'LOCATION'/166/173
   $.Entities[4].Mentions[0]: expected 'Seattle'/'LOCATION'/166/173; got 'john.smith@example.com'/'OTHER'/196/218
   => identical entity set, emulator ordered by ascending BeginOffset (150, 166, 196) where the recording's order is 196, 150, 166.

3) comprehend-batch-syntax-whole-call-refusals#task#1 - BatchDetectSyntax, verdict mismatch, 200 -> 200: ~47 paths of the form $.ResultList[1].SyntaxTokens[n].PartOfSpeech.Tag: value_mismatch (expected 'PROPN', got 'NOUN') at n = 1,2,3,4,5,7,8,9,11,12,14,15,16,19,20,21,22,26,27,30,31,32,34,35,37,38,39,42,43,47,48,49,50,51,52,53,54,56,58,59,60,61,62,64,65,66,70. No token in that result is tagged PROPN by the emulator.

4) comprehend-batch-key-phrases-whole-call-refusals#task#1 - BatchDetectKeyPhrases, verdict mismatch, 200 -> 200:
   $.ResultList[1].KeyPhrases[0].EndOffset: expected 4949, got 5000 (the end of the submitted text)
   $.ResultList[1].KeyPhrases[0].Text: value_mismatch - the emulator's phrase text runs on past the recorded phrase's end
   $.ResultList[1].KeyPhrases[1]: diverges - the recording has a further key phrase after the first, the emulator's list stops at one.

Model evidence used (services/service-com-amazonaws-comprehend-comprehend-20171127/smithy-model/com-amazonaws-comprehend-comprehend-20171127.json):
 - PartOfSpeechTagType enum values: ADJ, ADP, ADV, AUX, CONJ, CCONJ, DET, INTJ, NOUN, NUM, O, PART, PRON, PROPN, PUNCT, SCONJ, SYM, VERB - NOUN and PROPN are distinct members.
 - TargetedSentimentEntityType enum includes PERSON, LOCATION, ORGANIZATION ... OTHER; TargetedSentimentMention has Score, GroupScore, Text, Type, MentionSentiment, BeginOffset, EndOffset.
 - KeyPhrase.BeginOffset/EndOffset are documented as the zero-based offsets of the first and last character of the key phrase.
 - SyntaxToken docs: 'There is one syntax token record for each word in the source text.'
The model documents no ordering or selection rule for TargetedSentimentEntity groups and no key-phrase segmentation rule, so those requirements are taken from the recorded responses and are labelled recorded behavior only above.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout (the data listener answered /__admin/health 200 during this run).
2. Replay the wire corpus simparity-wire-aws-v1. All four steps below answer HTTP 200 with a body that diverges from the recording.
3. Cause 1: replay fixture comprehend-batch-detect-suite step task#6 - POST BatchDetectTargetedSentiment (X-Amz-Target Comprehend_20171127.BatchDetectTargetedSentiment) with the fixture's TextList/LanguageCode. Compare $.ResultList[0].Entities: the recording has one group (the PERSON mention, POSITIVE); the emulator returns two, with an OTHER/NEGATIVE group for the document's first noun at index 0.
4. Cause 2: replay fixture comprehend-detect-suite-single-document step task#7 - POST DetectTargetedSentiment with the fixture's Text/LanguageCode. Compare $.Entities[2], [3], [4].Mentions[0].{Text,Type,BeginOffset,EndOffset}: the emulator's three groups are the recording's three groups re-sorted into ascending BeginOffset order.
5. Cause 3: replay fixture comprehend-batch-syntax-whole-call-refusals step task#1 - POST BatchDetectSyntax with the fixture's TextList/LanguageCode. Grep $.ResultList[1].SyntaxTokens[*].PartOfSpeech.Tag for 'PROPN': the recording contains ~47 PROPN tokens, the emulator's response contains none (all NOUN).
6. Cause 4: replay fixture comprehend-batch-key-phrases-whole-call-refusals step task#1 - POST BatchDetectKeyPhrases with the fixture's TextList/LanguageCode. Check $.ResultList[1].KeyPhrases: the emulator returns a single phrase ending at the input length (EndOffset 5000); the recording closes the first phrase at 4949 and emits at least one more KeyPhrase.
7. After fixing, re-replay all four fixture#step bindings - the representative comprehend-batch-detect-suite#task#6 plus comprehend-detect-suite-single-document#task#7, comprehend-batch-syntax-whole-call-refusals#task#1 and comprehend-batch-key-phrases-whole-call-refusals#task#1 - and confirm every one passes before submitting.
