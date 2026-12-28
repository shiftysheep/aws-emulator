Issue-Source: trace-sweep-divergence
Issue-Trace: glue-job-bookmark-after-tracked-run-and-reset
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-job-bookmark-after-tracked-run-and-reset glue-data-quality-profile-operations-unknown-profile
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetJobBookmark|2xx->2xx|$.JobBookmarkEntry.JobBookmark
Issue-Key: glue|GetDataQualityModel|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 04ace6c593aefa595ffd0dbffb585eb6f96da542

# glue job-bookmark and data-quality-model reads publish emulator-authored values instead of AWS's (2 causes)

> _Note: this issue was identified against the code base at commit `04ace6c593aefa595ffd0dbffb585eb6f96da542`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetJobBookmark

## Description
Two causes outside the connection-type catalog, both the same shape of defect: a read answers with a value the emulator authored for itself rather than the one AWS publishes.

Cause 1 of 2: GetJobBookmark publishes the emulator's internal bookmark state (fixture glue-job-bookmark-after-tracked-run-and-reset, step task#9).
AWS: Smithy: GetJobBookmark -> GetJobBookmarkResponse.JobBookmarkEntry; JobBookmarkEntry.JobBookmark is a service-authored bookmark document the client is expected to treat as opaque (the model states no structure for it, so: recorded behavior only). The recording asserts that value by shape rather than literally, and the emulator's value does not satisfy that shape.
Emulator: returns the raw state object it keeps for the run, keyed by the job's source name with plaintext members, e.g. '{"orders_source": {"key": "orders/part-1.csv", "modified": <epoch>}}'. Hypothesis: the handler serializes its own bookmark map straight into the member instead of producing the bookmark document AWS publishes.
Why: a client that reads JobBookmark after a tracked run, stores it and compares or re-submits it sees emulator-internal structure instead of AWS's bookmark document, so bookmark handling written against the emulator does not transfer; the same divergence repeats after the reset step in the same fixture.
Fix: the GetJobBookmark handler's projection of job-bookmark state onto JobBookmarkEntry.JobBookmark.
Traces: glue-job-bookmark-after-tracked-run-and-reset#task#9 (the cluster also covers task#11 and task#13 of that fixture).

Cause 2 of 2: GetDataQualityModel refuses an unknown ProfileId with emulator wording (fixture glue-data-quality-profile-operations-unknown-profile, step task#1).
AWS: Smithy: GetDataQualityModel takes a required ProfileId (HashString, @length 1..255) and models EntityNotFoundException / InvalidInputException / OperationTimeoutException / InternalServiceException. Recorded behavior: an unrecognised ProfileId is refused HTTP 400 with the message 'Unable to find Model Result' - fixed text with no variable part, so the request's ProfileId is never echoed.
Emulator: answers HTTP 400 with its own sentence 'No data profile found with profileId <profileId>', interpolating the requested id.
Why: a client that matches on AWS's refusal text (or that must not leak the requested id back) sees a message AWS never produces.
Fix: the GetDataQualityModel handler's not-found refusal message.
Traces: glue-data-quality-profile-operations-unknown-profile#task#1. The open issue 20261228T012020Z-glue-the-data-quality-profile-reads-refuse-an.md reports the same wording defect for the data-quality profile reads, but the replay reports this cluster as unowned, so the step is filed here with its own replay key.

## Evidence
Cause 1 (glue-job-bookmark-after-tracked-run-and-reset#task#9, status 200 expected / 200 served): $.JobBookmarkEntry.JobBookmark value_mismatch - expected the recorded bookmark document (asserted by shape), got '{"orders_source": {"key": "orders/part-1.csv", "modified": 1798447463}}'. Cluster affects task#9, task#11 and task#13 of the same fixture.
Cause 2 (glue-data-quality-profile-operations-unknown-profile#task#1, status 400 expected / 400 served): $.Message value_mismatch - expected 'Unable to find Model Result', got 'No data profile found with profileId dqprofile-sim2real-probe-glue-cd333f4a'. The expected message is entirely fixed text; the emulator's message appends a value taken from the request.

## Steps to Reproduce
1. Boot the emulator and replay fixture glue-job-bookmark-after-tracked-run-and-reset: run the tracked job, then call GetJobBookmark (step task#9, repeated at task#11 and task#13 around the reset) and compare JobBookmarkEntry.JobBookmark with the recording.
2. Replay fixture glue-data-quality-profile-operations-unknown-profile step task#1: call GetDataQualityModel with a ProfileId that was never created and compare the 400 body's Message with 'Unable to find Model Result'.
