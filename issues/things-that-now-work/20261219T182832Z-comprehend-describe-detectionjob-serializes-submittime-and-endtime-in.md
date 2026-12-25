Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-dominant-language-job-stop-lifecycle
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-dominant-language-job-stop-lifecycle comprehend-entities-job-stop-lifecycle comprehend-kp-detection-job-start-stop-describe comprehend-pii-detection-job-start-stop-describe comprehend-sentiment-job-tag-stop-lifecycle comprehend-targeted-sentiment-job-stopped-before-completion
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend|DescribeDominantLanguageDetectionJob|2xx->2xx|$.DominantLanguageDetectionJobProperties.EndTime
Issue-Key: comprehend|DescribeDominantLanguageDetectionJob|2xx->2xx|$.DominantLanguageDetectionJobProperties.SubmitTime
Issue-Key: comprehend|DescribeEntitiesDetectionJob|2xx->2xx|$.EntitiesDetectionJobProperties.EndTime
Issue-Key: comprehend|DescribeEntitiesDetectionJob|2xx->2xx|$.EntitiesDetectionJobProperties.SubmitTime
Issue-Key: comprehend|DescribeKeyPhrasesDetectionJob|2xx->2xx|$.KeyPhrasesDetectionJobProperties.EndTime
Issue-Key: comprehend|DescribeKeyPhrasesDetectionJob|2xx->2xx|$.KeyPhrasesDetectionJobProperties.SubmitTime
Issue-Key: comprehend|DescribePiiEntitiesDetectionJob|2xx->2xx|$.PiiEntitiesDetectionJobProperties.EndTime
Issue-Key: comprehend|DescribePiiEntitiesDetectionJob|2xx->2xx|$.PiiEntitiesDetectionJobProperties.SubmitTime
Issue-Key: comprehend|DescribeSentimentDetectionJob|2xx->2xx|$.SentimentDetectionJobProperties.EndTime
Issue-Key: comprehend|DescribeSentimentDetectionJob|2xx->2xx|$.SentimentDetectionJobProperties.SubmitTime
Issue-Key: comprehend|DescribeTargetedSentimentDetectionJob|2xx->2xx|$.TargetedSentimentDetectionJobProperties.EndTime
Issue-Key: comprehend|DescribeTargetedSentimentDetectionJob|2xx->2xx|$.TargetedSentimentDetectionJobProperties.SubmitTime
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: c3854fd526f8c4276ebbe709dc922a6d256cfadd

# Comprehend Describe*DetectionJob serializes SubmitTime and EndTime in a non-AWS timestamp shape

> _Note: this issue was identified against the code base at commit `c3854fd526f8c4276ebbe709dc922a6d256cfadd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDominantLanguageDetectionJob

## Description
SIX net-new root causes (six distinct divergence clusters, one per asynchronous analysis-job family, every one reported by replay with stub_path EMPTY and owned_by EMPTY) in the comprehend crate's Describe*DetectionJob job-properties projection / timestamp serializer. A fixer must close all SIX causes before submitting.

Shared fault: in every Describe<Family>DetectionJob response the two job timestamps - SubmitTime and EndTime - are emitted in a shape the replay comparator does not accept as a timestamp at all. The comparator records both members as '<shaped-not-asserted>', i.e. the recording's CLOCK VALUE is deliberately not compared, only the serialized SHAPE is; the emulator's value fails that shape check. This issue is therefore NOT about the clock reading (that value differs every run and is not a requirement) - it is about how the member is serialized.
  AWS: Smithy (com.amazonaws.comprehend#Comprehend_20171127): each Describe<Family>DetectionJob takes JobId (required, @length 1..32, pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-%@]*)$) and returns a single <Family>DetectionJobProperties member; modeled errors InvalidRequestException (400), JobNotFoundException (404), TooManyRequestsException (429), InternalServerException (500) - none of which is involved here, the recorded and actual status are both 200. Within <Family>DetectionJobProperties, SubmitTime ('The time that the ... job was submitted for processing') and EndTime ('The time that the ... job ended') both target com.amazonaws.comprehend#Timestamp, and Comprehend speaks awsJson1_1, so both members serialize as epoch-seconds numbers. Recorded behavior only for the precise form: the recording carries, for both members, a value the harness accepts as a correctly shaped job timestamp. Hypothesis (stated by neither the Smithy model nor the recording): AWS emits epoch seconds at millisecond resolution (at most three fractional digits) while the emulator emits the raw floating-point clock reading with seven fractional digits, and that extra sub-millisecond precision is what fails the shape check.
  Emulator: every Describe*DetectionJob response returns $.<Family>DetectionJobProperties.SubmitTime and .EndTime as a bare high-precision float; HTTP status is 200 as recorded, there is no error code and no error message, and every other job property on the object - JobId, JobArn, JobName, JobStatus, Message, InputDataConfig, OutputDataConfig, DataAccessRoleArn, LanguageCode - matches. These two members are the ONLY diverging keys in all six clusters.
  Why: a client deserializes these members into its own date type and then reports or compares them (job duration = EndTime - SubmitTime, 'has this job been running longer than N minutes', polling a Describe call until EndTime appears, rendering a submission time in a console). A timestamp serialized in a shape AWS never emits is parsed differently - or rejected outright - by a strict SDK/date deserializer, so describe-and-wait loops that work against AWS fail or mis-measure against the emulator, and the defect is completely invisible in the 200 response.
  Fix: the shared timestamp serializer behind the Describe*DetectionJob job-properties projection in the comprehend crate (the same projection the List* path uses) - emit SubmitTime/EndTime in the awsJson1_1 epoch-seconds form AWS emits, at AWS's resolution, rather than the raw clock float.

The epoch readings quoted under Evidence are THIS run's clock values and are NOT the requirement; only the serialized shape is.

PRIOR ART (named, NOT covering): 20261215T021913Z-comprehend-list-detectionjobs-serialize-submittime-and-endtime-in.md is OPEN and describes the identical serialization fault, but its scope and its replay keys are the List*DetectionJobs projections only (Issue-Key lines: comprehend|List<Family>DetectionJobs|2xx->2xx|$.<Family>DetectionJobPropertiesList[*].SubmitTime/.EndTime) and its Issue-Step binds comprehend-dominant-language-job-stop-lifecycle#task#8, the List step. Replay reports owned_by EMPTY for all six Describe* steps below, so none of them is covered by it; if the two projections turn out to share one serializer, fixing that serializer closes both, but the six Describe* steps here still have to be re-replayed. 20261210T023323Z-comprehend-describe-detectionjob-reports-the-request-s-s3.md is RESOLVED (it fixed the Describe* OutputDataConfig.S3Uri member only - S3Uri no longer diverges in these clusters, the two timestamps still do) and therefore covers nothing.

Cause 1 of 6: DescribeDominantLanguageDetectionJob serializes the job timestamps in a non-AWS shape. Fixture comprehend-dominant-language-job-stop-lifecycle, step task#7.
  AWS: Smithy: DescribeDominantLanguageDetectionJob(JobId required, @length 1..32) -> DominantLanguageDetectionJobProperties; errors InvalidRequestException 400 / JobNotFoundException 404 / TooManyRequestsException 429 / InternalServerException 500. DominantLanguageDetectionJobProperties.SubmitTime/.EndTime target Timestamp, serialized as epoch seconds over awsJson1_1.
  Emulator: $.DominantLanguageDetectionJobProperties.SubmitTime and .EndTime are returned as raw high-precision clock floats and fail the recorded timestamp shape; the rest of the object matches, status 200 as recorded.
  Why / Fix: as the shared fault above, in the DescribeDominantLanguageDetectionJob job-properties projection.
  Traces: comprehend-dominant-language-job-stop-lifecycle#task#7.

Cause 2 of 6: DescribeEntitiesDetectionJob serializes the job timestamps in a non-AWS shape. Fixture comprehend-entities-job-stop-lifecycle, step task#7.
  AWS: Smithy: DescribeEntitiesDetectionJob(JobId required, @length 1..32) -> EntitiesDetectionJobProperties, same error set; EntitiesDetectionJobProperties.SubmitTime/.EndTime target Timestamp.
  Emulator: $.EntitiesDetectionJobProperties.SubmitTime and .EndTime fail the recorded timestamp shape the same way; all other properties match, status 200.
  Why / Fix: as the shared fault above, in the DescribeEntitiesDetectionJob projection.
  Traces: comprehend-entities-job-stop-lifecycle#task#7.

Cause 3 of 6: DescribeKeyPhrasesDetectionJob serializes the job timestamps in a non-AWS shape. Fixture comprehend-kp-detection-job-start-stop-describe, step task#7.
  AWS: Smithy: DescribeKeyPhrasesDetectionJob(JobId required, @length 1..32) -> KeyPhrasesDetectionJobProperties, same error set.
  Emulator: $.KeyPhrasesDetectionJobProperties.SubmitTime and .EndTime fail the recorded timestamp shape; all other properties match, status 200.
  Why / Fix: as the shared fault above, in the DescribeKeyPhrasesDetectionJob projection.
  Traces: comprehend-kp-detection-job-start-stop-describe#task#7.

Cause 4 of 6: DescribePiiEntitiesDetectionJob serializes the job timestamps in a non-AWS shape. Fixture comprehend-pii-detection-job-start-stop-describe, step task#7. This is the PII family, whose List* counterpart is still an unimplemented stub (20261217T102103Z-comprehend-listpiientitiesdetectionjobs-stub.md), so the open List* timestamp issue has no PII cluster at all and this cause is reachable only through the Describe path.
  AWS: Smithy: DescribePiiEntitiesDetectionJob(JobId required, @length 1..32) -> PiiEntitiesDetectionJobProperties, same error set; PiiEntitiesDetectionJobProperties.SubmitTime/.EndTime target Timestamp.
  Emulator: $.PiiEntitiesDetectionJobProperties.SubmitTime and .EndTime fail the recorded timestamp shape; all other properties match, status 200.
  Why / Fix: as the shared fault above, in the DescribePiiEntitiesDetectionJob projection.
  Traces: comprehend-pii-detection-job-start-stop-describe#task#7.

Cause 5 of 6: DescribeSentimentDetectionJob serializes the job timestamps in a non-AWS shape. Fixture comprehend-sentiment-job-tag-stop-lifecycle, step task#13.
  AWS: Smithy: DescribeSentimentDetectionJob(JobId required, @length 1..32) -> SentimentDetectionJobProperties, same error set; SentimentDetectionJobProperties.SubmitTime/.EndTime target Timestamp.
  Emulator: $.SentimentDetectionJobProperties.SubmitTime and .EndTime fail the recorded timestamp shape; all other properties match, status 200.
  Why / Fix: as the shared fault above, in the DescribeSentimentDetectionJob projection.
  Traces: comprehend-sentiment-job-tag-stop-lifecycle#task#13.

Cause 6 of 6: DescribeTargetedSentimentDetectionJob serializes the job timestamps in a non-AWS shape, including for a job stopped before completion. Fixture comprehend-targeted-sentiment-job-stopped-before-completion, step task#7.
  AWS: Smithy: DescribeTargetedSentimentDetectionJob(JobId required, @length 1..32) -> TargetedSentimentDetectionJobProperties, same error set. The recording shows both timestamps are reported for a job that was STOPPED rather than COMPLETED, so EndTime is a property of the job's termination, not of its success.
  Emulator: $.TargetedSentimentDetectionJobProperties.SubmitTime and .EndTime fail the recorded timestamp shape while JobStatus (STOPPED) and the rest of the object match, status 200.
  Why / Fix: as the shared fault above, in the DescribeTargetedSentimentDetectionJob projection.
  Traces: comprehend-targeted-sentiment-job-stopped-before-completion#task#7.

## Evidence
All six clusters: replay verdict 'mismatch', expected HTTP 200 and got HTTP 200, no error code and no error message involved, stub_path EMPTY and owned_by EMPTY, affected_count 1 each. Cluster keys are service=comprehend|Describe<Family>DetectionJob|status=200->200|keys=$.<Family>DetectionJobProperties.EndTime,$.<Family>DetectionJobProperties.SubmitTime - the OutputDataConfig.S3Uri member that used to accompany them no longer diverges, these two members are all that remains. 'Expected <shaped-not-asserted>' means the recording's clock reading is not compared, only the serialized shape; the epoch readings below are THIS run's values and are NOT the requirement.

Cause 1 - comprehend-dominant-language-job-stop-lifecycle#task#7, DescribeDominantLanguageDetectionJob:
  $.DominantLanguageDetectionJobProperties.SubmitTime: expected '<shaped-not-asserted>', got 1797704727.3738708
  $.DominantLanguageDetectionJobProperties.EndTime:    expected '<shaped-not-asserted>', got 1797704730.5372243

Cause 2 - comprehend-entities-job-stop-lifecycle#task#7, DescribeEntitiesDetectionJob:
  $.EntitiesDetectionJobProperties.SubmitTime: expected '<shaped-not-asserted>', got 1797704765.0014741
  $.EntitiesDetectionJobProperties.EndTime:    expected '<shaped-not-asserted>', got 1797704768.2107635

Cause 3 - comprehend-kp-detection-job-start-stop-describe#task#7, DescribeKeyPhrasesDetectionJob:
  $.KeyPhrasesDetectionJobProperties.SubmitTime: expected '<shaped-not-asserted>', got 1797704639.0832982
  $.KeyPhrasesDetectionJobProperties.EndTime:    expected '<shaped-not-asserted>', got 1797704642.1655307

Cause 4 - comprehend-pii-detection-job-start-stop-describe#task#7, DescribePiiEntitiesDetectionJob:
  $.PiiEntitiesDetectionJobProperties.SubmitTime: expected '<shaped-not-asserted>', got 1797704605.2767081
  $.PiiEntitiesDetectionJobProperties.EndTime:    expected '<shaped-not-asserted>', got 1797704608.6854904

Cause 5 - comprehend-sentiment-job-tag-stop-lifecycle#task#13, DescribeSentimentDetectionJob:
  $.SentimentDetectionJobProperties.SubmitTime: expected '<shaped-not-asserted>', got 1797704805.0263739
  $.SentimentDetectionJobProperties.EndTime:    expected '<shaped-not-asserted>', got 1797704808.1393993

Cause 6 - comprehend-targeted-sentiment-job-stopped-before-completion#task#7, DescribeTargetedSentimentDetectionJob (job STOPPED, not COMPLETED):
  $.TargetedSentimentDetectionJobProperties.SubmitTime: expected '<shaped-not-asserted>', got 1797704690.5417905
  $.TargetedSentimentDetectionJobProperties.EndTime:    expected '<shaped-not-asserted>', got 1797704693.7687626

Signature across the bundle: in all six families the two timestamp members are the ONLY diverging keys, and every returned value is a float carrying seven fractional digits - the raw clock reading of the process - whereas the recorded member is accepted as a correctly shaped job timestamp. The defect is in the serializer shared by the six Describe* projections, not in any one family. The same signature appears on the List* path under the open issue 20261215T021913Z-comprehend-list-detectionjobs-serialize-submittime-and-endtime-in.md, which binds only the List* steps.

## Steps to Reproduce
1. Clone the repo, boot the emulator from the checkout and replay the wire corpus (replay_wire_corpus). All six fixtures replay with no blocked and no errored step; replay reports stub_path EMPTY and owned_by EMPTY for all six steps below.
2. Cause 1: fixture comprehend-dominant-language-job-stop-lifecycle - start a dominant-language detection job, stop it, then at step task#7 call DescribeDominantLanguageDetectionJob with the returned JobId. Confirm HTTP 200 and that JobId/JobArn/JobName/JobStatus/InputDataConfig/OutputDataConfig match, then read $.DominantLanguageDetectionJobProperties.SubmitTime and .EndTime: both come back as a bare float carrying seven fractional digits (the process's raw clock reading) instead of the epoch-seconds form AWS emits at millisecond resolution, and the replay comparator rejects the shape.
3. Cause 2: fixture comprehend-entities-job-stop-lifecycle step task#7 - same check on $.EntitiesDetectionJobProperties.SubmitTime/.EndTime.
4. Cause 3: fixture comprehend-kp-detection-job-start-stop-describe step task#7 - same check on $.KeyPhrasesDetectionJobProperties.SubmitTime/.EndTime.
5. Cause 4: fixture comprehend-pii-detection-job-start-stop-describe step task#7 - same check on $.PiiEntitiesDetectionJobProperties.SubmitTime/.EndTime.
6. Cause 5: fixture comprehend-sentiment-job-tag-stop-lifecycle step task#13 - same check on $.SentimentDetectionJobProperties.SubmitTime/.EndTime.
7. Cause 6: fixture comprehend-targeted-sentiment-job-stopped-before-completion step task#7 - stop the job before completion, then describe it; $.TargetedSentimentDetectionJobProperties.SubmitTime/.EndTime diverge the same way while JobStatus is STOPPED as recorded.
8. Cross-check: feed each returned value to a strict awsJson1_1 timestamp parser (or an AWS SDK's date deserializer for these members) and confirm it does not round-trip to the same instant the recording's value does.
9. After the fix, re-replay ALL SIX steps - comprehend-dominant-language-job-stop-lifecycle#task#7, comprehend-entities-job-stop-lifecycle#task#7, comprehend-kp-detection-job-start-stop-describe#task#7, comprehend-pii-detection-job-start-stop-describe#task#7, comprehend-sentiment-job-tag-stop-lifecycle#task#13 and comprehend-targeted-sentiment-job-stopped-before-completion#task#7 - not just the representative. Both SubmitTime and EndTime must serialize in the shape the recording carries (the clock reading itself is not asserted), with HTTP 200 and every other job property unchanged. If the fix touches a serializer shared with the List* projections, also re-replay the five List* steps named in the open List* issue.
