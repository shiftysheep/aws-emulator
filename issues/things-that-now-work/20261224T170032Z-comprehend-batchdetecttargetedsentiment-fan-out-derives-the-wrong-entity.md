Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-batch-detect-suite
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-batch-detect-suite
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*]
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].BeginOffset
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].EndOffset
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].MentionSentiment.Sentiment
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].Text
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].Type
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 4d9f5264bcb5ff5fd5bec430905f0462421a645b

# Comprehend BatchDetectTargetedSentiment fan-out derives the wrong entity groups, mention spans and mention sentiment

> _Note: this issue was identified against the code base at commit `4d9f5264bcb5ff5fd5bec430905f0462421a645b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDetectTargetedSentiment

## Description
One net-new cause, in comprehend's BatchDetectTargetedSentiment fan-out. The call answers HTTP 200 with a well-formed envelope (ResultList present, one element per TextList entry), so the whole divergence is in the derived targeted-sentiment analysis: for every document in the batch the emulator produces a different set of co-reference groups, in a different order, with mention spans cut at the wrong token boundaries and mention sentiment labelled differently from the analysis AWS returns for the same text.

=== Cause 1 of 1: BatchDetectTargetedSentiment returns a different entity-group set/order, mis-bounded mention spans and wrong MentionSentiment.Sentiment for each batch document ===
Fixture comprehend-batch-detect-suite, step task#6 (operation BatchDetectTargetedSentiment).

AWS: Smithy: BatchDetectTargetedSentiment.TextList -> CustomerInputStringList (required, @length min 1, sensitive), LanguageCode -> LanguageCode (required); output ResultList -> ListOfDetectTargetedSentimentResult (required) and ErrorList -> BatchItemErrorList (required); errors BatchSizeLimitExceededException, InvalidRequestException, TextSizeLimitExceededException, UnsupportedLanguageException, InternalServerException. Smithy: TargetedSentimentEntity.Mentions is "An array of mentions of the entity in the document. The array represents a co-reference group", and DescriptiveMentionIndex is "One or more index into the Mentions array that provides the best name for the entity group" — so Entities and Mentions are positional lists whose membership is one group per distinct entity in that document. Smithy: TargetedSentimentMention.Text is "The text in the document that identifies the entity", BeginOffset is "The offset into the document text where the mention begins" and EndOffset "where the mention ends" — the span is delimited by the mention's own token boundaries in the submitted text, so Text must equal text[BeginOffset:EndOffset]. Type is the closed enum TargetedSentimentEntityType (PERSON, LOCATION, ORGANIZATION, FACILITY, BRAND, COMMERCIAL_ITEM, MOVIE, MUSIC, BOOK, SOFTWARE, GAME, PERSONAL_TITLE, EVENT, DATE, QUANTITY, ATTRIBUTE, OTHER) and MentionSentiment.Sentiment is the SentimentType enum (POSITIVE, NEGATIVE, NEUTRAL, MIXED). The model states no sort key for Entities, so the ordering is recorded behavior only: the recording shows AWS NOT returning the groups in ascending first-mention BeginOffset order, and shows each document's groups matching the entities actually named in that document.

Emulator: for the same TextList it answers 200 but the per-document analysis differs in four ways that all point at one derivation step:
  (a) Group set and order. For ResultList[0] the emulator puts a group AWS does not have at that position (Mentions[0] Text 'flight', Type OTHER, Sentiment NEGATIVE, offsets 4-10) where AWS returns the PERSON group ('staff', POSITIVE, offsets 31-36), and emits AWS's 'staff' group as an EXTRA trailing element Entities[1] — i.e. the groups are permuted into ascending first-mention offset order and an additional group is synthesized.
  (b) Merged groups. For ResultList[1] the emulator collapses two adjacent entities into one: Entities[1].Mentions[0].Text comes back 'product quality' (EndOffset 52) where AWS returns 'product' (EndOffset 44), and AWS's separate ATTRIBUTE group for 'quality' (offsets 45-52) is missing entirely from ResultList[1].Entities[2].
  (c) Under-extended spans. For ResultList[2] the emulator returns Mentions[0].Text 'Friday' at BeginOffset 33 where AWS returns the full DATE mention 'next Friday' at BeginOffset 28 — the modifier that is part of the mention is dropped from the span.
  (d) Mention sentiment. ResultList[0].Entities[0].Mentions[0].MentionSentiment.Sentiment comes back 'NEGATIVE' where AWS returns 'POSITIVE', and ResultList[1].Entities[0].Mentions[0].MentionSentiment.Sentiment comes back 'NEGATIVE' where AWS returns 'NEUTRAL' — the mention's own sentiment is replaced by what looks like a document-level or default polarity. Hypothesis: a single document-level sentiment is fanned out to every mention; neither the model nor the recording states the emulator's rule.
Mention Type is wrong wherever the group is wrong (expected 'PERSON', got 'OTHER' at ResultList[0].Entities[0]).

Why: Entities is a positional list and DescriptiveMentionIndex indexes positionally into Mentions, so a client that stores "ResultList[i].Entities[j]" — a review queue row, a cached annotation, an aspect-level sentiment dashboard, a test assertion — resolves it to a different entity, of a different Type, at a different offset, than AWS resolves it to. Because a merged group swallows the following entity and an extra group is appended, the group count per document is wrong too, so a consumer iterating the list silently attributes one target's sentiment to another and loses the ATTRIBUTE target completely. Clients that slice the document with BeginOffset/EndOffset to highlight or redact the mention get a span that is not the mention AWS identified ('product quality' instead of 'product', 'Friday' instead of 'next Friday'). And because MentionSentiment.Sentiment is the whole point of targeted sentiment, a POSITIVE mention reported NEGATIVE inverts the business signal the API exists to provide. Every individual value is plausible, so nothing surfaces as an error — the call returns 200.

Fix: the BatchDetectTargetedSentiment handler's per-document targeted-sentiment derivation and entity-group assembly (the code it shares with DetectTargetedSentiment): co-reference grouping must yield one group per distinct entity named in that document (no merging of adjacent entities, no synthesized extra group), mention spans must be delimited by the mention's own token boundaries so Text equals text[BeginOffset:EndOffset] including modifiers that belong to the mention, mention Type must come from the mention rather than a positional default, MentionSentiment.Sentiment must be computed for the mention rather than copied from a document-level polarity, and the Entities list must be emitted in AWS's order rather than sorted by first-mention offset. The specific texts, types, offsets and sentiments quoted above are this recording's values, not the requirement.

Related open issue, which does NOT cover this cluster: 20261220T074524Z-comprehend-inference-handlers-mis-derive-analysis-output-key.md covers the single-document DetectTargetedSentiment ordering fault plus BatchDetectKeyPhrases/BatchDetectSyntax; replay reports those clusters as owned by it and reports THIS BatchDetectTargetedSentiment cluster as unowned. The older issue 20261215T021913Z-comprehend-batchdetecttargetedsentiment-fan-out-returns-a-different-entity.md is in the resolved folder and therefore covers nothing.

Traces: comprehend-batch-detect-suite#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, /__admin/health 200, 247 steps total, 190 passed, score 76.9%). The cluster is verdict=mismatch, expected_status 200, actual_status 200, stub_path empty, owned_by empty, affected_count 1.

comprehend-batch-detect-suite#task#6, BatchDetectTargetedSentiment:
  $.ResultList[0].Entities[0].Mentions[0].Text: value_mismatch (expected 'staff', got 'flight')
  $.ResultList[0].Entities[0].Mentions[0].Type: value_mismatch (expected 'PERSON', got 'OTHER')
  $.ResultList[0].Entities[0].Mentions[0].BeginOffset: value_mismatch (expected 31, got 4)
  $.ResultList[0].Entities[0].Mentions[0].EndOffset: value_mismatch (expected 36, got 10)
  $.ResultList[0].Entities[0].Mentions[0].MentionSentiment.Sentiment: value_mismatch (expected 'POSITIVE', got 'NEGATIVE')
  $.ResultList[0].Entities[1]: extra (expected None, got the 'staff'/PERSON/POSITIVE group at offsets 31-36)
  $.ResultList[1].Entities[0].Mentions[0].MentionSentiment.Sentiment: value_mismatch (expected 'NEUTRAL', got 'NEGATIVE')
  $.ResultList[1].Entities[1].Mentions[0].Text: value_mismatch (expected 'product', got 'product quality')
  $.ResultList[1].Entities[1].Mentions[0].EndOffset: value_mismatch (expected 44, got 52)
  $.ResultList[1].Entities[2]: missing (expected the 'quality'/ATTRIBUTE group at offsets 45-52, got None)
  $.ResultList[2].Entities[1].Mentions[0].Text: value_mismatch (expected 'next Friday', got 'Friday')
  $.ResultList[2].Entities[1].Mentions[0].BeginOffset: value_mismatch (expected 28, got 33)

Model grounding (Smithy, com.amazonaws.comprehend#Comprehend_20171127): BatchDetectTargetedSentiment input TextList (required, @length min 1, sensitive) + LanguageCode (required), output ResultList + ErrorList (both required); TargetedSentimentEntity.Mentions = "an array of mentions of the entity in the document ... a co-reference group"; DescriptiveMentionIndex = "one or more index into the Mentions array"; TargetedSentimentMention.Text = "the text in the document that identifies the entity", BeginOffset/EndOffset = "the offset into the document text where the mention begins/ends"; TargetedSentimentEntityType enum includes both PERSON and OTHER and ATTRIBUTE as distinct members; MentionSentiment.Sentiment -> SentimentType. The Entities ordering is recorded behavior only — the model states no sort key.

## Steps to Reproduce
1. git clone the repository and boot the emulator built from that checkout (/__admin/health answers 200).
2. Replay the wire fixture corpus for trace set simparity-wire-aws-v1.
3. Replay fixture comprehend-batch-detect-suite, step task#6 — BatchDetectTargetedSentiment over the fixture's three-document TextList with the recorded LanguageCode.
4. The call answers HTTP 200. Compare the response body against the recording:
   a. $.ResultList[0].Entities — the groups are permuted into ascending first-mention BeginOffset order and one extra group is appended, so Entities[0] holds a different entity (Text/Type/offsets all shifted together) than AWS returns there.
   b. $.ResultList[1].Entities — the emulator merges the 'product' entity with the following ATTRIBUTE entity into one mention spanning both (EndOffset extended), and the separate ATTRIBUTE group at Entities[2] is absent.
   c. $.ResultList[2].Entities[1].Mentions[0] — the DATE mention's span starts after its modifier, so Text is the bare noun instead of the full mention and BeginOffset is later than AWS's.
   d. $.ResultList[*].Entities[*].Mentions[*].MentionSentiment.Sentiment — mentions AWS labels POSITIVE and NEUTRAL come back NEGATIVE.
5. No error is raised at any point; the divergence is entirely in the 200 response body.

## Resolution

Three of the four faults the cause bundles are fixed in the analyser the batch fans out
over (`DetectTargetedSentiment::analyse`); the fourth is declined and recorded here so it
stays visible.

Fixed:

- Merged groups. `ATTRIBUTE` is the modelled class of a property OF something rather than
  a thing, and English writes such a property as a compound whose head names it and whose
  nouns in front of it name what HAS it, so the compound identifies two entities: the
  property and its bearer are each reported over their own characters, in their own
  `Entities` element. A compound whose head names a thing stays one mention.
- Under-extended spans. A mention is reported over the whole of what identifies the
  entity, including the modifier this service's own entity recogniser read into the name,
  so the span is the recognition's own rather than the capitalised run's.
- Mention sentiment. A predicate built on a form of `be` and an attitude word states what
  its subject FEELS, and what the feeling is about is the predicate's complement, so those
  words no longer bear on the one holding the attitude; a predicate that evaluates its
  subject still does. The parts of one attribute expression are described by the same
  words, so neither cuts the other's span.

Also checked and NOT changed: the report's claim that the `Entities` list must be emitted
in an order other than ascending first-mention offset. The model states no sort key, and
the recording's other two documents are in ascending first-mention order, so the document's
own order is kept; the permutation the report sees in document 0 is the extra group.

Declined: WHICH spans of a document are entity groups — the same part of the cluster the
earlier resolved report
`20261215T021913Z-comprehend-batchdetecttargetedsentiment-fan-out-returns-a-different-entity.md`
declined, for the same reason. The recording's model places no entity on document 0's
`the flight` and one on document 2's `the quarterly report`, and nothing in the model
tells the two apart: both are a determiner and a common noun whose word no named
`TargetedSentimentEntityType` member holds. The model constrains the shape, the offsets,
the type set and the distribution and says nothing about which spans a document holds as
entities; AWS decides it with a learned model this emulator has no weights for. The only
change that reproduces document 0's count — suppressing a mention whose head no named
class holds — contradicts the residual-class rule this crate implements and its suites
pin, and would remove document 2's own group by it.
