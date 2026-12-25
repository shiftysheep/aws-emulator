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
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].MentionSentiment.SentimentScore.Mixed
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].MentionSentiment.SentimentScore.Negative
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].MentionSentiment.SentimentScore.Neutral
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].MentionSentiment.SentimentScore.Positive
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].Score
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].Text
Issue-Key: comprehend|BatchDetectTargetedSentiment|2xx->2xx|$.ResultList[*].Entities[*].Mentions[*].Type
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 771217e3716f0eceaf3cd38ff6f86104c26aff69

# Comprehend BatchDetectTargetedSentiment fan-out returns a different entity and mention set than the submitted document

> _Note: this issue was identified against the code base at commit `771217e3716f0eceaf3cd38ff6f86104c26aff69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDetectTargetedSentiment

## Description
ONE net-new root cause (one divergence cluster, reported by replay with stub_path EMPTY and owned_by EMPTY) in the comprehend crate's BatchDetectTargetedSentiment fan-out: the per-document targeted-sentiment analyzer builds its entity/mention list and its mention sentiment from a per-type table and a token heuristic instead of from the document that was submitted.

  AWS: Smithy: BatchDetectTargetedSentiment(TextList required: CustomerInputStringList @length min 1, sensitive; LanguageCode required) -> ResultList: ListOfDetectTargetedSentimentResult (required) + ErrorList: BatchItemErrorList (required); errors BatchSizeLimitExceededException / InvalidRequestException / TextSizeLimitExceededException / UnsupportedLanguageException (400), InternalServerException (500). TargetedSentimentEntity = {DescriptiveMentionIndex 'One or more index into the Mentions array that provides the best name for the entity group', Mentions 'An array of mentions of the entity in the document. The array represents a co-reference group'}; TargetedSentimentMention = {Score 'Model confidence that the entity is relevant. Value range is zero to one', GroupScore 'The confidence that all the entities mentioned in the group relate to the same entity', Text 'The text in the document that identifies the entity', Type: TargetedSentimentEntityType, MentionSentiment {Sentiment, SentimentScore}, BeginOffset/EndOffset 'the offset into the document text where the mention begins/ends'}. Each mention therefore names one specific substring of the submitted document, at that substring's offsets, with the type and the sentiment of that mention; the batch form is a fan-out, so document i's entity list must be what single-document DetectTargetedSentiment would report for that text.
  Emulator: HTTP 200 and the ResultList/ErrorList/Index envelope are correct, but the entity list for each document is a different list. Three distinct defects travel together in this one cluster and all three come from the same extractor: (a) the mention chosen for an entity group names a different substring of the same document - the first document's first entity is returned with mention Text 'flight' / Type OTHER at offsets 4..10 where the recording reports mention Text 'staff' / Type PERSON at offsets 31..36; (b) the entity COUNT differs because the extractor emits an additional co-reference group - $.ResultList[0].Entities[1] and $.ResultList[1].Entities[2] are present on the emulator side only, and the extra first-document group is the very 'staff'/PERSON mention the recording reports as Entities[0], so the same text is split across two groups instead of being the group AWS reports; (c) MentionSentiment is inverted or flattened for mentions whose Text does match - a mention the recording reports as POSITIVE (SentimentScore.Positive 1.0) is returned NEGATIVE with Negative ~0.989, and a mention recorded NEUTRAL is returned NEGATIVE - and every mention's Score / GroupScore / SentimentScore member is drawn from the same near-1.0 and floor literals the other inference paths return (a mention recorded at ~0.99998 comes back at ~0.380).
  Why: targeted-sentiment clients key on the mention's Text and offsets to attribute sentiment to a named target ('how do customers feel about <entity>') and on DescriptiveMentionIndex/GroupScore to name the group. A mention list that names different substrings attributes the sentiment to the wrong target, an extra co-reference group double-counts one entity, and an inverted MentionSentiment reports the opposite opinion about the target - all served with HTTP 200 and no signal that the content was synthesized. This is the unsafe direction for any reputation or CSAT pipeline validated against the emulator.
  Fix: the BatchDetectTargetedSentiment handler's entity/mention extractor, its co-reference grouper and its mention scorer in the comprehend crate - fan out to the same analyzer the single-document DetectTargetedSentiment path uses, build the mention list from the submitted text (one mention per occurrence, with that occurrence's offsets and type, grouped by co-reference, one group per entity), and derive each mention's Sentiment/SentimentScore/Score/GroupScore from that mention rather than from a per-type table.
  Traces: comprehend-batch-detect-suite#task#6.

The entity strings, offsets and float values quoted under Evidence are THIS recording's values for ITS own input documents and are NOT themselves the requirement; the requirement is the convention above - mentions read off the submitted text, one co-reference group per entity, and sentiment and confidence computed from the mention being reported.

PRIOR ART (named, NOT covering): 20261212T191417Z-comprehend-batchdetect-fan-out-and-detecttargetedsentiment-synthesize-annotations.md is OPEN and owns the SINGLE-DOCUMENT DetectTargetedSentiment step (comprehend-detect-suite-single-document#task#7) plus the BatchDetectDominantLanguage/KeyPhrases/Sentiment/Syntax steps; replay reports owned_by EMPTY for the BATCH targeted-sentiment step filed here, so that issue does not cover it. 20261204T143807Z-comprehend-batchdetecttargetedsentiment-fan-out-returns-a-different-entity-set.md and 20261206T002929Z-comprehend-batch-targeted-sentiment-co-reference-groups-mention.md are RESOLVED and therefore cover nothing.

## Evidence
Cluster: service=comprehend|BatchDetectTargetedSentiment|status=200->200, fixture comprehend-batch-detect-suite step task#6, verdict 'mismatch', expected HTTP 200 and got HTTP 200, no error code or message, stub_path EMPTY, owned_by EMPTY, affected_count 1. 38 keys diverge; the envelope (ResultList/ErrorList/Index) matches.

Document 0 - first entity names a different substring:
  $.ResultList[0].Entities[0].Mentions[0].Text:        expected 'staff',    got 'flight'
  $.ResultList[0].Entities[0].Mentions[0].Type:        expected 'PERSON',   got 'OTHER'
  $.ResultList[0].Entities[0].Mentions[0].BeginOffset: expected 31, got 4
  $.ResultList[0].Entities[0].Mentions[0].EndOffset:   expected 36, got 10
  $.ResultList[0].Entities[0].Mentions[0].MentionSentiment.Sentiment: expected 'POSITIVE', got 'NEGATIVE'
  $.ResultList[0].Entities[0].Mentions[0].MentionSentiment.SentimentScore.Positive: expected 1.0, got 1.4099491636443418e-05
  $.ResultList[0].Entities[0].Mentions[0].MentionSentiment.SentimentScore.Negative: expected 0.0, got 0.9888158440589905
  $.ResultList[0].Entities[0].Mentions[0].MentionSentiment.SentimentScore.Neutral:  expected 0.0, got 0.011170048266649246
  $.ResultList[0].Entities[0].Mentions[0].Score:       expected 0.9999759793281556, got 0.3800559639930725

Document 0 - extra co-reference group (entity COUNT differs):
  $.ResultList[0].Entities[1]: extra (expected None, got {'DescriptiveMentionIndex': [0], 'Mentions': [{'Score': 0.7649804353713989, 'GroupScore': 1.0, 'Text': 'staff', 'Type': 'PERSON', 'MentionSentiment': {'Sentiment': 'POSITIVE', 'SentimentScore': {'Positive': 0.9988296627998352, 'Negative': 7.894786904216744e-06, 'Neutral': 0.0011624438920989633, 'Mixed': 0.0}}, 'BeginOffset': 31, 'EndOffset': 36}]})
  -> the 'staff'/PERSON mention the recording reports as Entities[0] is emitted as a SECOND group instead, with GroupScore pinned to exactly 1.0.

Document 1 - inverted mention sentiment, shifted mention and another extra group:
  $.ResultList[1].Entities[0].Mentions[0].MentionSentiment.Sentiment: expected 'NEUTRAL', got 'NEGATIVE'
  $.ResultList[1].Entities[0].Mentions[0].MentionSentiment.SentimentScore.Neutral:  expected 1.0, got 0.007409933488816023
  $.ResultList[1].Entities[0].Mentions[0].MentionSentiment.SentimentScore.Negative: expected 0.0, got 0.9925767779350281
  $.ResultList[1].Entities[0].Mentions[0].MentionSentiment.SentimentScore.Positive: expected 0.0, got 1.328224334429251e-05
  $.ResultList[1].Entities[1].Mentions[0].Text / .BeginOffset / .EndOffset / .Score and its SentimentScore members: all diverge
  $.ResultList[1].Entities[2]: present on the emulator side only

Document 2 - shifted mention and pooled confidences:
  $.ResultList[2].Entities[1].Mentions[0].BeginOffset and .Text: diverge
  $.ResultList[2].Entities[0..2].Mentions[0].Score and their MentionSentiment.SentimentScore.{Positive,Negative,Neutral,Mixed}: diverge

Signature: the returned confidences re-use the same literal set the other comprehend inference paths return (exactly 1.0 for GroupScore, near-1.0 Score literals, ~0.011 floor residuals), and where the heuristic also chooses WHAT was annotated it picks a different substring, a different Type and an extra co-reference group. These are properties of the emulator's table and tokenizer, not of the submitted documents.

## Steps to Reproduce
1. Clone the repo, boot the emulator from the checkout and replay the wire corpus (replay_wire_corpus). Fixture comprehend-batch-detect-suite replays with no blocked and no errored step; replay reports stub_path EMPTY and owned_by EMPTY for step task#6.
2. At step task#6 call BatchDetectTargetedSentiment with the fixture's three-document TextList and its LanguageCode. Confirm HTTP 200, three ResultList entries with correct Index and an empty ErrorList.
3. Read $.ResultList[0].Entities: the first group's Mentions[0] names 'flight'/OTHER at offsets 4..10 instead of the recorded 'staff'/PERSON at 31..36, and its MentionSentiment is NEGATIVE where the recording reports POSITIVE. Slice the submitted document with the returned BeginOffset/EndOffset and confirm the substring is not the entity the recording reports.
4. Count the entity groups of document 0: the emulator returns an extra group ($.ResultList[0].Entities[1]) carrying the recorded 'staff'/PERSON mention, with GroupScore exactly 1.0 - so one entity is split across two co-reference groups.
5. Read $.ResultList[1].Entities[0].Mentions[0].MentionSentiment: Sentiment NEGATIVE with Negative ~0.993 where the recording reports NEUTRAL with Neutral 1.0; and confirm $.ResultList[1].Entities[2] exists only on the emulator side.
6. Read every mention's Score, GroupScore and MentionSentiment.SentimentScore across the three documents and confirm they are drawn from the recurring near-1.0 / floor literal set rather than varying per mention (e.g. a mention recorded at ~0.99998 returned at ~0.380).
7. After the fix, re-replay comprehend-batch-detect-suite#task#6: every entity group count, DescriptiveMentionIndex, mention Text/Type/BeginOffset/EndOffset, MentionSentiment.Sentiment and its SentimentScore distribution, and every Score/GroupScore must match the fan-out of the single-document analyzer for the same text, with HTTP 200, no error and the envelope unchanged.

## Resolution

Fixed, with one part of the cluster declined and recorded here so it stays visible.

Fixed: a mention is read off the submitted text over the characters that identify the entity - the whole nominal the noun phrase's head closes, not that head alone (`customer service`, not `service`), with that span's own offsets and the type its head denotes; every mention of one entity is in ONE co-reference group; and each mention's Sentiment, SentimentScore, Score and GroupScore are computed from that mention and the words of its clause that bear on it. Replay reports this issue's Score and SentimentScore keys as fixed, and where the compared mention agrees the emulator answers the recorded label and distribution.

Declined: WHICH spans of a document are entity groups. The recording's model placed one entity in document 0 - the common noun its own word classifies (`staff`) - and none over the unclassified common noun the same clause writes (`flight`), so $.ResultList[0].Entities[0] and the entity count still diverge, and the Text/Type/BeginOffset/EndOffset/MentionSentiment.Sentiment keys diverge at that index because a different mention is lined up there. The Smithy model constrains the shape, the offsets, the type set and the distribution, and says nothing about which spans a document holds as entities; this emulator holds no model weights and places a mention only where a deterministic rule finds evidence for one, so it reports both nouns, in document order. Suppressing mentions whose head no named class holds is the only way to reproduce that one document's count; it would contradict the rule this crate implements and its suites pin (`OTHER` is the residual class a span none of the named classes holds falls back to), and document 2 of the same fixture, whose group count already agrees, would lose a group by it.
