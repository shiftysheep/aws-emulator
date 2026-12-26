Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-batch-key-phrases-whole-call-refusals
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-batch-key-phrases-whole-call-refusals comprehend-batch-syntax-whole-call-refusals comprehend-detect-suite-single-document
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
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
Issue-Commit: b932c4dafa8aa3d6dd1f73ee9368640751150478

# Comprehend inference handlers mis-derive analysis output: key-phrase boundaries, POS tags and targeted-sentiment entity order (3 causes)

> _Note: this issue was identified against the code base at commit `b932c4dafa8aa3d6dd1f73ee9368640751150478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDetectKeyPhrases

## Description
Three net-new causes, all in comprehend's synchronous text-inference handlers. Each returns HTTP 200 with a well-formed envelope, so the divergence is entirely in the derived analysis payload: the emulator computes offsets, part-of-speech labels and entity-group ordering from its own heuristics rather than reproducing the analysis AWS returns for the same document. All three must be closed before this issue is submitted.

Cause 1 of 4 is not present; there are exactly 3 causes, numbered below.

=== Cause 1 of 3: BatchDetectKeyPhrases ends a key phrase at the document truncation index instead of at the phrase's own last character, and drops the remaining phrase(s) ===
Fixture comprehend-batch-key-phrases-whole-call-refusals, step task#1 (operation BatchDetectKeyPhrases).
AWS: Smithy: BatchDetectKeyPhrases.TextList -> CustomerInputStringList (required, @length min 1, sensitive); output ResultList -> ListOfDetectKeyPhrasesResult (required). Smithy: KeyPhrase.Text is documented as "The text of a key noun phrase" (@length min 1); KeyPhrase.BeginOffset is "the zero-based offset from the beginning of the source text to the first character in the key phrase" and KeyPhrase.EndOffset is "the zero-based offset ... to the last character in the key phrase". The offsets are therefore properties of the detected noun phrase, delimited by the phrase's own token boundaries inside the submitted document; they are not properties of the request body or of any size cap the service applies to it. The recording shows AWS, for a long single-document entry in the batch, closing the first key phrase at the last character of the last whole word of that phrase and then emitting a further key phrase element for the text beyond it.
Emulator: for the same batch entry it emits one key phrase whose EndOffset is the document's truncation index and whose Text runs to that index, cutting mid-token, and it does not emit the subsequent KeyPhrases element at all. Replay reports on $.ResultList[1]: KeyPhrases[0].EndOffset value_mismatch (expected 4949, got 5000), KeyPhrases[0].Text value_mismatch (the expected value stops at a whole-word boundary, the actual one continues to the 5000-character cut), and a divergence on $.ResultList[1].KeyPhrases[1].
Why: a client that uses BeginOffset/EndOffset to slice the key phrase back out of its own copy of the document gets a span that is not a noun phrase — it ends wherever the emulator's size cap fell, mid-word — and because the trailing element is missing, a client iterating KeyPhrases believes the tail of a long document contains no key phrases. Any downstream highlight, redaction or index built from these offsets is misaligned for exactly the large documents this batch entry exercises.
Fix: the BatchDetectKeyPhrases handler's key-phrase extraction (the same phrase-segmentation code DetectKeyPhrases shares). The phrase boundary must be derived from the token boundaries of the phrase it describes, and the document-size cap must bound which text is analysed rather than being written into the last phrase's EndOffset; every phrase found in the analysed text must get its own ResultList[i].KeyPhrases element. 5000/4949 are this recording's values, not the requirement.
Traces: comprehend-batch-key-phrases-whole-call-refusals#task#1.

=== Cause 2 of 3: BatchDetectSyntax tags common nouns PROPN instead of NOUN ===
Fixture comprehend-batch-syntax-whole-call-refusals, step task#1 (operation BatchDetectSyntax).
AWS: Smithy: BatchDetectSyntax.LanguageCode -> SyntaxLanguageCode (required); output ResultList -> ListOfDetectSyntaxResult (required); SyntaxToken.PartOfSpeech -> PartOfSpeechTag, one record per word in the source text. Smithy: PartOfSpeechTagType is a closed enum with values ADJ, ADP, ADV, AUX, CONJ, CCONJ, DET, INTJ, NOUN, NUM, O, PART, PRON, PROPN, PUNCT, SCONJ, SYM, VERB. NOUN and PROPN are distinct members: PROPN labels a proper noun (a name), NOUN labels a common noun. The recording shows AWS labelling the common-noun tokens of this document NOUN.
Emulator: it returns PROPN for those same tokens. Replay reports value_mismatch (expected 'NOUN', got 'PROPN') on $.ResultList[1].SyntaxTokens[N].PartOfSpeech.Tag for more than twenty token positions in one document (6, 10, 13, 17, 18, 23, 24, 25, 28, 29, 33, 36, 40, 41, 44, 45, 46, 55, 57, 63, 67, 68, 69, 70 and beyond — the detail list is truncated). The positions are scattered through the document rather than clustered, which is consistent with a per-token heuristic (Hypothesis: capitalization or sentence position) standing in for part-of-speech tagging; nothing in the model or the recording states the emulator's rule.
Why: PROPN is how a client distinguishes names from ordinary vocabulary. A consumer doing entity shortlisting, keyword extraction or anonymisation off BatchDetectSyntax treats every one of these common nouns as a proper name, so it over-collects candidate names from any document whose nouns trip the heuristic, and it never sees the NOUN tag it filters on.
Fix: the BatchDetectSyntax handler's part-of-speech tagger (shared with DetectSyntax). PROPN must be reserved for proper nouns and common nouns must tag NOUN; the specific token indices above are this recording's, not the requirement.
Traces: comprehend-batch-syntax-whole-call-refusals#task#1.

=== Cause 3 of 3: DetectTargetedSentiment returns the entity groups in first-mention offset order, so Entities[i] is the wrong entity ===
Fixture comprehend-detect-suite-single-document, step task#7 (operation DetectTargetedSentiment).
AWS: Smithy: DetectTargetedSentiment.Text -> CustomerInputString (required, @length min 1, sensitive); output Entities -> ListOfTargetedSentimentEntities. Smithy: TargetedSentimentEntity.Mentions is "an array of mentions of the entity in the document ... a co-reference group" and DescriptiveMentionIndex indexes into it; TargetedSentimentEntityType is the enum PERSON, LOCATION, ORGANIZATION, FACILITY, BRAND, COMMERCIAL_ITEM, MOVIE, MUSIC, BOOK, SOFTWARE, GAME, PERSONAL_TITLE, EVENT, DATE, QUANTITY, ATTRIBUTE, OTHER. The model does not state a sort key for Entities, so this is recorded behavior only: the recording shows AWS returning the same three co-reference groups in an order that is NOT ascending first-mention BeginOffset.
Emulator: it returns the identical three groups permuted into ascending first-mention offset order. Replay reports a coherent shift across all four members of each group at $.Entities[2..4]: the position AWS fills with the OTHER-typed email mention (BeginOffset 196, EndOffset 218) holds the ORGANIZATION group (150-162); the position AWS fills with the ORGANIZATION group holds the LOCATION group (166-173); and the position AWS fills with the LOCATION group holds the OTHER/email group. Text, Type, BeginOffset and EndOffset all move together, which is what distinguishes this from a wrong-analysis defect: the group contents are right, their ordering is not.
Why: Entities is a positional list and DescriptiveMentionIndex is positional within a group, so a client that records "Entities[2]" from one call — a review queue, a cached annotation, a test assertion, a UI row index — resolves it to a different entity, of a different Type, at a different offset, than AWS resolves it to. The mis-ordering is silent: every value is individually plausible, so nothing surfaces until the wrong entity's sentiment is attributed to the wrong target.
Fix: the DetectTargetedSentiment handler's entity-group assembly / response serializer — the ordering of the Entities list, not the per-group analysis. Note the open issue 20261215T021913Z-comprehend-batchdetecttargetedsentiment-fan-out-returns-a-different-entity.md covers the BATCH operation BatchDetectTargetedSentiment returning a different entity and mention SET than the submitted document; that is a different operation and a different fault (wrong membership, not wrong order) and it does not cover this cluster, which replay reports as unowned.
Traces: comprehend-detect-suite-single-document#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, /__admin/health 200, 247 steps, 180 passed, score 72.9%). All three causes are verdict=mismatch with expected_status 200 and actual_status 200, stub_path empty and owned_by empty.

Cause 1 — comprehend-batch-key-phrases-whole-call-refusals#task#1, BatchDetectKeyPhrases:
  $.ResultList[1].KeyPhrases[0].EndOffset: value_mismatch (expected 4949, got 5000)
  $.ResultList[1].KeyPhrases[0].Text: value_mismatch (expected text ending at a whole-word boundary; actual text continues to the 5000-character cut)
  $.ResultList[1].KeyPhrases[1]: divergent (present in the expected response)

Cause 2 — comprehend-batch-syntax-whole-call-refusals#task#1, BatchDetectSyntax:
  $.ResultList[1].SyntaxTokens[6].PartOfSpeech.Tag: value_mismatch (expected 'NOUN', got 'PROPN')
  ... and the same expected 'NOUN' / got 'PROPN' mismatch at SyntaxTokens 10, 13, 17, 18, 23, 24, 25, 28, 29, 33, 36, 40, 41, 44, 45, 46, 55, 57, 63, 67, 68, 69, 70 (detail list truncated by the reporter)

Cause 3 — comprehend-detect-suite-single-document#task#7, DetectTargetedSentiment:
  $.Entities[2].Mentions[0].Text: value_mismatch (expected 'john.smith@example.com', got 'Example Corp'); .Type expected 'OTHER', got 'ORGANIZATION'; .BeginOffset expected 196, got 150; .EndOffset expected 218, got 162
  $.Entities[3].Mentions[0].Text: value_mismatch (expected 'Example Corp', got 'Seattle'); .Type expected 'ORGANIZATION', got 'LOCATION'; .BeginOffset expected 150, got 166; .EndOffset expected 162, got 173
  $.Entities[4].Mentions[0].Text: value_mismatch (expected 'Seattle', got 'john.smith@example.com'); .Type expected 'LOCATION', got 'OTHER'; .BeginOffset expected 166, got 196; .EndOffset expected 173, got 218

Model grounding: Smithy KeyPhrase.BeginOffset/EndOffset docs ("first/last character in the key phrase"); Smithy PartOfSpeechTagType enum (NOUN and PROPN are separate members); Smithy TargetedSentimentEntity.Mentions (co-reference group) and TargetedSentimentEntityType enum. The Entities ordering is recorded behavior only — the model states no sort key.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture comprehend-batch-key-phrases-whole-call-refusals, step task#1 — BatchDetectKeyPhrases over a TextList whose entry at index 1 is longer than the service's document-size cap. Compare $.ResultList[1].KeyPhrases: the emulator's first phrase ends at the truncation index with Text cut mid-token, and the following KeyPhrases element is absent.
4. Cause 2: replay fixture comprehend-batch-syntax-whole-call-refusals, step task#1 — BatchDetectSyntax over the same batch. Compare $.ResultList[1].SyntaxTokens[*].PartOfSpeech.Tag: common-noun tokens come back PROPN where AWS returns NOUN.
5. Cause 3: replay fixture comprehend-detect-suite-single-document, step task#7 — DetectTargetedSentiment over the single document. Compare $.Entities[2..4]: the same three co-reference groups are returned, but sorted ascending by first-mention BeginOffset instead of in AWS's order, so each index holds a different entity's Text/Type/offsets.
6. All three steps answer 200; the divergence is in the response body only.
