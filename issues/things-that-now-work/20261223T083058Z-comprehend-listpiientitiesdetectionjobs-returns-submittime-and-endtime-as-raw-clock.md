Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-pii-detection-job-start-stop-describe
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-pii-detection-job-start-stop-describe
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend|ListPiiEntitiesDetectionJobs|2xx->2xx|$.PiiEntitiesDetectionJobPropertiesList[*].EndTime
Issue-Key: comprehend|ListPiiEntitiesDetectionJobs|2xx->2xx|$.PiiEntitiesDetectionJobPropertiesList[*].SubmitTime
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 71ad5f8c5080ee1426adeccfcbaf7f308d9794d7

# ListPiiEntitiesDetectionJobs returns SubmitTime and EndTime as raw clock floats, not AWS's timestamp shape

> _Note: this issue was identified against the code base at commit `71ad5f8c5080ee1426adeccfcbaf7f308d9794d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPiiEntitiesDetectionJobs

## Description
ONE net-new root cause (one divergence cluster, reported by replay with stub_path EMPTY and owned_by EMPTY) in the comprehend crate's ListPiiEntitiesDetectionJobs job-properties projection / timestamp serializer. A fixer must close this ONE cause before submitting.

Cause 1 of 1: ListPiiEntitiesDetectionJobs serializes the job timestamps SubmitTime and EndTime in a shape AWS never emits. Fixture comprehend-pii-detection-job-start-stop-describe, step task#8.
  AWS: Smithy (services/service-com-amazonaws-comprehend-comprehend-20171127): ListPiiEntitiesDetectionJobs(Filter: PiiEntitiesDetectionJobFilter, NextToken @length min 1, MaxResults @range 1..500) -> PiiEntitiesDetectionJobPropertiesList + NextToken; errors InvalidFilterException / InvalidRequestException (400), TooManyRequestsException (429), InternalServerException (500); paginated(items=PiiEntitiesDetectionJobPropertiesList). PiiEntitiesDetectionJobProperties.SubmitTime ('The time that the PII entities detection job was submitted for processing') and .EndTime ('The time that the PII entities detection job completed') both target com.amazonaws.comprehend#Timestamp, and Comprehend speaks awsJson1_1, so both members are serialized as epoch-seconds numbers. Recorded behavior only for the precise form: the recording carries, for both members, a value the replay comparator accepts as a correctly shaped job timestamp, and the comparator records the recorded value as '<shaped-not-asserted>' - the recording's CLOCK READING is deliberately not compared, only the serialized SHAPE. Status is 200 with no error code and no error message. Hypothesis (stated by neither the model nor the recording): AWS emits epoch seconds at millisecond resolution (at most three fractional digits), while the emulator emits the raw floating-point process clock reading with seven fractional digits, and that extra sub-millisecond precision is what fails the shape check.
  Emulator: the ListPiiEntitiesDetectionJobs response returns $.PiiEntitiesDetectionJobPropertiesList[0].SubmitTime and .EndTime as bare high-precision floats carrying seven fractional digits, which the recorded timestamp shape rejects. HTTP status is 200 as recorded, there is no error, and every other property of the list entry - JobId, JobArn, JobName, JobStatus, Message, InputDataConfig, OutputDataConfig, RedactionConfig, LanguageCode, DataAccessRoleArn, Mode - matches.
  Why: a client deserializes these members into its own date type and then reports or compares them (job duration = EndTime - SubmitTime, 'PII jobs submitted since T', sorting a job list by submission time). A timestamp serialized in a shape AWS never emits is parsed differently - or rejected outright - by a strict SDK/date deserializer, so PII job listings that work against AWS fail or mis-order against the emulator, and the defect is invisible in the 200 response.
  Fix: the timestamp serializer behind the ListPiiEntitiesDetectionJobs job-properties projection in the comprehend crate (the same projection the Describe* path uses) - emit SubmitTime/EndTime in the awsJson1_1 epoch-seconds form AWS emits, at AWS's resolution, rather than the raw clock float.
  Traces: comprehend-pii-detection-job-start-stop-describe#task#8.

The epoch readings quoted under Evidence are THIS run's clock values and are NOT the requirement; only the serialized shape is.

PRIOR ART (named, NOT covering): 20261215T021913Z-comprehend-list-detectionjobs-serialize-submittime-and-endtime-in.md is OPEN and describes the SAME shared fault, but it bundles exactly five families - ListDominantLanguageDetectionJobs, ListEntitiesDetectionJobs, ListKeyPhrasesDetectionJobs, ListSentimentDetectionJobs, ListTargetedSentimentDetectionJobs - and neither its Issue-Trace/Issue-Step nor its Issue-Trace-Ids names comprehend-pii-detection-job-start-stop-describe, so its replay pointer never exercises the PII family; replay reports owned_by EMPTY for this cluster. 20261219T182832Z-comprehend-describe-detectionjob-serializes-submittime-and-endtime-in.md owns the Describe*DetectionJob steps (including DescribePiiEntitiesDetectionJob#task#7) and not this List* step. A fix to either does not close this cluster unless the PII List* projection is fixed and this step re-replayed.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, 43 fixtures replayed, 0 blocked, 0 errored).

Cluster: service=comprehend|ListPiiEntitiesDetectionJobs|status=200->200|keys=$.PiiEntitiesDetectionJobPropertiesList[0].EndTime,$.PiiEntitiesDetectionJobPropertiesList[0].SubmitTime
  verdict: mismatch; expected HTTP 200, got HTTP 200; no error code, no error message; stub_path EMPTY, owned_by EMPTY; affected_count 1.
  fixture_id comprehend-pii-detection-job-start-stop-describe, step_key task#8.

Diverging members (expected value is '<shaped-not-asserted>', i.e. the recorded clock reading is not compared - only the serialized shape):
  $.PiiEntitiesDetectionJobPropertiesList[0].SubmitTime: expected '<shaped-not-asserted>', got 1798014091.378697
  $.PiiEntitiesDetectionJobPropertiesList[0].EndTime:    expected '<shaped-not-asserted>', got 1798014094.7859745

Those two members are the ONLY diverging keys in the cluster; both returned values are floats with seven fractional digits - the raw clock reading of the emulator process - whereas the recorded member is accepted as a correctly shaped job timestamp. The two figures above are THIS run's clock values and are NOT part of the requirement.

Corroboration that the fault is the shared serializer and not the PII family alone: the same two keys diverge the same way in the Describe path for this fixture (comprehend-pii-detection-job-start-stop-describe#task#7, DescribePiiEntitiesDetectionJob, $.PiiEntitiesDetectionJobProperties.SubmitTime/.EndTime) - that cluster is owned by an existing open issue and is NOT re-filed here.

## Steps to Reproduce
1. Clone the repo, boot the emulator from the checkout and replay the wire corpus (replay_wire_corpus). Fixture comprehend-pii-detection-job-start-stop-describe replays with no blocked and no errored step; replay reports stub_path EMPTY and owned_by EMPTY for the step below.
2. Cause 1: fixture comprehend-pii-detection-job-start-stop-describe - start a PII entities detection job, stop it, describe it, then at step task#8 call ListPiiEntitiesDetectionJobs.
3. Confirm HTTP 200 and that JobId/JobArn/JobName/JobStatus/Message/InputDataConfig/OutputDataConfig/RedactionConfig/LanguageCode/DataAccessRoleArn/Mode all match the recording.
4. Read $.PiiEntitiesDetectionJobPropertiesList[0].SubmitTime and .EndTime: both come back as a bare float carrying seven fractional digits (the process's raw clock reading) instead of the epoch-seconds form AWS emits at millisecond resolution, and the replay comparator rejects the shape while not asserting the clock value itself.
5. Cross-check: feed each returned value to a strict awsJson1_1 timestamp parser (or an AWS SDK's date deserializer for these members) and confirm it does not round-trip to the same instant the recording's value does.
6. After the fix, re-replay comprehend-pii-detection-job-start-stop-describe#task#8. Both SubmitTime and EndTime must serialize in the shape the recording carries (the clock reading itself is not asserted), with HTTP 200 and every other job property unchanged.
