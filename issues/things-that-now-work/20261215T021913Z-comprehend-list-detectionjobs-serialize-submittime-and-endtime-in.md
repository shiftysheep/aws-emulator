Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-dominant-language-job-stop-lifecycle
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-dominant-language-job-stop-lifecycle comprehend-entities-job-stop-lifecycle comprehend-kp-detection-job-start-stop-describe comprehend-sentiment-job-tag-stop-lifecycle comprehend-targeted-sentiment-job-stopped-before-completion
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend|ListDominantLanguageDetectionJobs|2xx->2xx|$.DominantLanguageDetectionJobPropertiesList[*].EndTime
Issue-Key: comprehend|ListDominantLanguageDetectionJobs|2xx->2xx|$.DominantLanguageDetectionJobPropertiesList[*].SubmitTime
Issue-Key: comprehend|ListEntitiesDetectionJobs|2xx->2xx|$.EntitiesDetectionJobPropertiesList[*].EndTime
Issue-Key: comprehend|ListEntitiesDetectionJobs|2xx->2xx|$.EntitiesDetectionJobPropertiesList[*].SubmitTime
Issue-Key: comprehend|ListKeyPhrasesDetectionJobs|2xx->2xx|$.KeyPhrasesDetectionJobPropertiesList[*].EndTime
Issue-Key: comprehend|ListKeyPhrasesDetectionJobs|2xx->2xx|$.KeyPhrasesDetectionJobPropertiesList[*].SubmitTime
Issue-Key: comprehend|ListSentimentDetectionJobs|2xx->2xx|$.SentimentDetectionJobPropertiesList[*].EndTime
Issue-Key: comprehend|ListSentimentDetectionJobs|2xx->2xx|$.SentimentDetectionJobPropertiesList[*].SubmitTime
Issue-Key: comprehend|ListTargetedSentimentDetectionJobs|2xx->2xx|$.TargetedSentimentDetectionJobPropertiesList[*].EndTime
Issue-Key: comprehend|ListTargetedSentimentDetectionJobs|2xx->2xx|$.TargetedSentimentDetectionJobPropertiesList[*].SubmitTime
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 771217e3716f0eceaf3cd38ff6f86104c26aff69

# Comprehend List*DetectionJobs serialize SubmitTime and EndTime in a non-AWS timestamp shape

> _Note: this issue was identified against the code base at commit `771217e3716f0eceaf3cd38ff6f86104c26aff69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDominantLanguageDetectionJobs

## Description
FIVE net-new root causes (five distinct divergence clusters, one per asynchronous analysis-job family, every one reported by replay with stub_path EMPTY and owned_by EMPTY) in the comprehend crate's List*DetectionJobs job-properties projection / timestamp serializer. A fixer must close all FIVE causes before submitting.

Shared fault: in every List*DetectionJobs response the two job timestamps - SubmitTime and EndTime - are emitted in a shape the replay comparator does not accept as a timestamp at all. The comparator records both members as '<shaped-not-asserted>', i.e. the recording's CLOCK VALUE is deliberately not compared, only the serialized SHAPE is; the emulator's value fails that shape check. So this issue is NOT about the clock reading (that value differs every run and is not a requirement) - it is about how the member is serialized.
  AWS: Smithy: each <Family>DetectionJobProperties declares SubmitTime 'The time that the <...> job was submitted for processing' and EndTime 'The time that the <...> job ended', both targeting com.amazonaws.comprehend#Timestamp, and Comprehend speaks awsJson1_1, so both members are serialized as epoch-seconds numbers. Recorded behavior only for the precise form: the recording carries, for both members, a value the harness accepts as a correctly shaped job timestamp. Hypothesis (stated by neither the Smithy model nor the recording): AWS emits epoch seconds at millisecond resolution (at most three fractional digits), while the emulator emits the raw floating-point clock reading with seven fractional digits (e.g. 1797300765.9291732), and that extra sub-millisecond precision is what fails the shape check.
  Emulator: every List*DetectionJobs response returns $.<Family>DetectionJobPropertiesList[0].SubmitTime and .EndTime as a bare high-precision float; HTTP status is 200 as recorded, there is no error code or message, and every other job property in the list entry - JobId, JobArn, JobName, JobStatus, Message, InputDataConfig, OutputDataConfig, DataAccessRoleArn, LanguageCode - matches.
  Why: a client deserializes these members into its own date type and then reports or compares them (job duration = EndTime - SubmitTime, 'jobs submitted since T', sorting a job list by submission time). A timestamp serialized in a shape AWS never emits is parsed differently - or rejected - by a strict SDK/date parser, so job listings that work against AWS fail or mis-order against the emulator, and the defect is invisible in the 200 response.
  Fix: the shared timestamp serializer behind the List*DetectionJobs job-properties projection in the comprehend crate (the same projection the Describe* path uses) - emit SubmitTime/EndTime in the awsJson1_1 epoch-seconds form AWS emits, at AWS's resolution, rather than the raw clock float.

The epoch readings quoted under Evidence are THIS run's clock values and are NOT the requirement; only the serialized shape is.

PRIOR ART (named, NOT covering): 20261210T023323Z-comprehend-describe-detectionjob-reports-the-request-s-s3.md is OPEN and owns the Describe*DetectionJob steps, where the SAME two timestamp keys appear in its clusters - but that issue explicitly declares SubmitTime/EndTime out of scope ('recorded as <shaped-not-asserted> (per-run clock values) and are NOT part of what this issue asks to change') and is about OutputDataConfig.S3Uri, so it neither covers nor will close the five List* clusters here; replay reports owned_by EMPTY for all five. 20261210T023323Z-comprehend-list-detectionjobs-reports-the-request-s-s3.md is RESOLVED (it fixed the List* S3Uri member only - S3Uri no longer diverges in these clusters, the timestamps still do) and therefore covers nothing.

Cause 1 of 5: ListDominantLanguageDetectionJobs serializes the job timestamps in a non-AWS shape. Fixture comprehend-dominant-language-job-stop-lifecycle, step task#8.
  AWS: Smithy: ListDominantLanguageDetectionJobs(Filter: DominantLanguageDetectionJobFilter, NextToken @length min 1, MaxResults @range 1..500) -> DominantLanguageDetectionJobPropertiesList + NextToken; errors InvalidFilterException / InvalidRequestException (400), TooManyRequestsException (429), InternalServerException (500). DominantLanguageDetectionJobProperties.SubmitTime/.EndTime target Timestamp, serialized as epoch seconds over awsJson1_1.
  Emulator: $.DominantLanguageDetectionJobPropertiesList[0].SubmitTime and .EndTime are returned as raw high-precision clock floats and fail the recorded timestamp shape; the rest of the list entry matches.
  Why / Fix: as the shared fault above, in the ListDominantLanguageDetectionJobs projection.
  Traces: comprehend-dominant-language-job-stop-lifecycle#task#8.

Cause 2 of 5: ListEntitiesDetectionJobs serializes the job timestamps in a non-AWS shape. Fixture comprehend-entities-job-stop-lifecycle, step task#8.
  AWS: Smithy: ListEntitiesDetectionJobs(Filter: EntitiesDetectionJobFilter, NextToken, MaxResults @range 1..500) -> EntitiesDetectionJobPropertiesList + NextToken, same error set; EntitiesDetectionJobProperties.SubmitTime/.EndTime target Timestamp.
  Emulator: $.EntitiesDetectionJobPropertiesList[0].SubmitTime and .EndTime fail the recorded timestamp shape the same way; all other properties match.
  Why / Fix: as the shared fault above, in the ListEntitiesDetectionJobs projection.
  Traces: comprehend-entities-job-stop-lifecycle#task#8.

Cause 3 of 5: ListKeyPhrasesDetectionJobs serializes the job timestamps in a non-AWS shape. Fixture comprehend-kp-detection-job-start-stop-describe, step task#8.
  AWS: Smithy: ListKeyPhrasesDetectionJobs(Filter: KeyPhrasesDetectionJobFilter, NextToken, MaxResults @range 1..500) -> KeyPhrasesDetectionJobPropertiesList + NextToken, same error set.
  Emulator: $.KeyPhrasesDetectionJobPropertiesList[0].SubmitTime and .EndTime fail the recorded timestamp shape; all other properties match.
  Why / Fix: as the shared fault above, in the ListKeyPhrasesDetectionJobs projection.
  Traces: comprehend-kp-detection-job-start-stop-describe#task#8.

Cause 4 of 5: ListSentimentDetectionJobs serializes the job timestamps in a non-AWS shape. Fixture comprehend-sentiment-job-tag-stop-lifecycle, step task#14.
  AWS: Smithy: ListSentimentDetectionJobs(Filter: SentimentDetectionJobFilter, NextToken, MaxResults @range 1..500) -> SentimentDetectionJobPropertiesList + NextToken, same error set; SentimentDetectionJobProperties.SubmitTime/.EndTime target Timestamp.
  Emulator: $.SentimentDetectionJobPropertiesList[0].SubmitTime and .EndTime fail the recorded timestamp shape; all other properties match.
  Why / Fix: as the shared fault above, in the ListSentimentDetectionJobs projection.
  Traces: comprehend-sentiment-job-tag-stop-lifecycle#task#14.

Cause 5 of 5: ListTargetedSentimentDetectionJobs serializes the job timestamps in a non-AWS shape, including for a job stopped before completion. Fixture comprehend-targeted-sentiment-job-stopped-before-completion, step task#9.
  AWS: Smithy: ListTargetedSentimentDetectionJobs(Filter: TargetedSentimentDetectionJobFilter, NextToken, MaxResults @range 1..500) -> TargetedSentimentDetectionJobPropertiesList + NextToken, same error set. The recording shows both timestamps are reported for a job that was STOPPED rather than COMPLETED, so EndTime is a property of the job's termination, not of success.
  Emulator: $.TargetedSentimentDetectionJobPropertiesList[0].SubmitTime and .EndTime fail the recorded timestamp shape while JobStatus (STOPPED) and the rest of the entry match.
  Why / Fix: as the shared fault above, in the ListTargetedSentimentDetectionJobs projection.
  Traces: comprehend-targeted-sentiment-job-stopped-before-completion#task#9.

## Evidence
All five clusters: replay verdict 'mismatch', expected HTTP 200 and got HTTP 200, no error code and no error message involved, stub_path EMPTY and owned_by EMPTY, affected_count 1 each. Cluster keys are service=comprehend|List<Family>DetectionJobs|status=200->200|keys=$.<Family>DetectionJobPropertiesList[0].EndTime,$.<Family>DetectionJobPropertiesList[0].SubmitTime - the OutputDataConfig.S3Uri member that used to accompany them no longer diverges, these two members are all that remains. 'Expected <shaped-not-asserted>' means the recording's clock reading is not compared, only the serialized shape; the epoch readings below are THIS run's values and are not the requirement.

Cause 1 - comprehend-dominant-language-job-stop-lifecycle#task#8, ListDominantLanguageDetectionJobs:
  $.DominantLanguageDetectionJobPropertiesList[0].SubmitTime: expected '<shaped-not-asserted>', got 1797300762.7689047
  $.DominantLanguageDetectionJobPropertiesList[0].EndTime:    expected '<shaped-not-asserted>', got 1797300765.9291732

Cause 2 - comprehend-entities-job-stop-lifecycle#task#8, ListEntitiesDetectionJobs:
  $.EntitiesDetectionJobPropertiesList[0].SubmitTime: expected '<shaped-not-asserted>', got 1797300799.7088704
  $.EntitiesDetectionJobPropertiesList[0].EndTime:    expected '<shaped-not-asserted>', got 1797300802.9113805

Cause 3 - comprehend-kp-detection-job-start-stop-describe#task#8, ListKeyPhrasesDetectionJobs:
  $.KeyPhrasesDetectionJobPropertiesList[0].SubmitTime: expected '<shaped-not-asserted>', got 1797300677.1209302
  $.KeyPhrasesDetectionJobPropertiesList[0].EndTime:    expected '<shaped-not-asserted>', got 1797300680.2002637

Cause 4 - comprehend-sentiment-job-tag-stop-lifecycle#task#14, ListSentimentDetectionJobs:
  $.SentimentDetectionJobPropertiesList[0].SubmitTime: expected '<shaped-not-asserted>', got 1797300838.7354589
  $.SentimentDetectionJobPropertiesList[0].EndTime:    expected '<shaped-not-asserted>', got 1797300841.8396661

Cause 5 - comprehend-targeted-sentiment-job-stopped-before-completion#task#9, ListTargetedSentimentDetectionJobs (job STOPPED, not COMPLETED):
  $.TargetedSentimentDetectionJobPropertiesList[0].SubmitTime: expected '<shaped-not-asserted>', got 1797300726.4940116
  $.TargetedSentimentDetectionJobPropertiesList[0].EndTime:    expected '<shaped-not-asserted>', got 1797300729.7161033

Signature across the bundle: in all five families the two timestamp members are the ONLY diverging keys, and every returned value is a float carrying seven fractional digits - the raw clock reading of the process - whereas the recorded member is accepted as a correctly shaped job timestamp. The defect is in the serializer shared by the five List* projections, not in any one family.

## Steps to Reproduce
1. Clone the repo, boot the emulator from the checkout and replay the wire corpus (replay_wire_corpus). All five fixtures replay with no blocked and no errored step; replay reports stub_path EMPTY and owned_by EMPTY for all five steps below.
2. Cause 1: fixture comprehend-dominant-language-job-stop-lifecycle - start a dominant-language detection job, stop it, then at step task#8 call ListDominantLanguageDetectionJobs. Confirm HTTP 200 and that JobId/JobArn/JobName/JobStatus/InputDataConfig/OutputDataConfig match, then read $.DominantLanguageDetectionJobPropertiesList[0].SubmitTime and .EndTime: both come back as a bare float carrying seven fractional digits (the process's raw clock reading) instead of the epoch-seconds form AWS emits at millisecond resolution, and the replay comparator rejects the shape.
3. Cause 2: fixture comprehend-entities-job-stop-lifecycle step task#8 - same check on $.EntitiesDetectionJobPropertiesList[0].SubmitTime/.EndTime.
4. Cause 3: fixture comprehend-kp-detection-job-start-stop-describe step task#8 - same check on $.KeyPhrasesDetectionJobPropertiesList[0].SubmitTime/.EndTime.
5. Cause 4: fixture comprehend-sentiment-job-tag-stop-lifecycle step task#14 - same check on $.SentimentDetectionJobPropertiesList[0].SubmitTime/.EndTime.
6. Cause 5: fixture comprehend-targeted-sentiment-job-stopped-before-completion step task#9 - stop the job before completion, then list the jobs; $.TargetedSentimentDetectionJobPropertiesList[0].SubmitTime/.EndTime diverge the same way while JobStatus is STOPPED as recorded.
7. Cross-check: feed each returned value to a strict awsJson1_1 timestamp parser (or an AWS SDK's date deserializer for these members) and confirm it does not round-trip to the same instant the recording's value does.
8. After the fix, re-replay ALL FIVE steps - comprehend-dominant-language-job-stop-lifecycle#task#8, comprehend-entities-job-stop-lifecycle#task#8, comprehend-kp-detection-job-start-stop-describe#task#8, comprehend-sentiment-job-tag-stop-lifecycle#task#14 and comprehend-targeted-sentiment-job-stopped-before-completion#task#9 - not just the representative. Both SubmitTime and EndTime must serialize in the shape the recording carries (the clock reading itself is not asserted), with HTTP 200 and every other job property unchanged.
