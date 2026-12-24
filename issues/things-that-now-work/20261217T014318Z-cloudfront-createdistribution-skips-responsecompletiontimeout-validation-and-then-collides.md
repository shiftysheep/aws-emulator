Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-distribution-response-completion-timeout-below-read-timeout-refused
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-distribution-response-completion-timeout-below-read-timeout-refused cloudfront-distribution-origin-shield-enabled-without-region-refused cloudfront-create-distribution-origin-config-bounds-rejected
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|CreateDistribution|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|CreateDistribution|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|CreateDistribution|4xx->4xx|status
Issue-Key: cloudfront|CreateDistribution|2xx->4xx|$.Distribution
Issue-Key: cloudfront|CreateDistribution|2xx->4xx|$headers.etag
Issue-Key: cloudfront|CreateDistribution|2xx->4xx|$headers.location
Issue-Key: cloudfront|CreateDistribution|2xx->4xx|status
Issue-Key: cloudfront|CreateDistribution|2xx->2xx|$.Distribution.DistributionConfig
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: f505a4f5087a7113b3837e23ea265afd6823d384

# CloudFront CreateDistribution skips ResponseCompletionTimeout validation and then collides on caller reference

> _Note: this issue was identified against the code base at commit `f505a4f5087a7113b3837e23ea265afd6823d384`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
Three further CreateDistribution divergences beyond the already-open 20261022T025800Z-cloudfront-createdistribution-accepts-configurations-aws-rejects.md (which owns the 400->201 cluster for the origin-shield / response-completion-timeout probes): one more unimplemented config validation, and the state damage that the unrejected creates leave behind.

Cause 1 of 3: a DistributionConfig whose ResponseCompletionTimeout is below the origin's OriginReadTimeout is not refused.
AWS: Smithy CreateDistribution models InvalidArgument (httpError 400, 'An argument is invalid.'). The recording is 400 with Error.Code 'InvalidArgument', Type 'Sender' and the fixed message 'The value for ResponseCompletionTimeout must be equal or greater than the value for OriginReadTimeout.' (no variable parts).
Emulator: answers 409 with Code 'DistributionAlreadyExists' and the caller-reference message instead — it never reaches the timeout-ordering check, because a prior step of the same fixture (a config AWS rejects) was wrongly created under the same CallerReference.
Why: a client relying on CloudFront to reject an inconsistent timeout pair is handed either a live distribution or an unrelated conflict error, and the modeled InvalidArgument it catches never arrives.
Fix: validation in the CreateDistribution handler of the cloudfront service crate — reject ResponseCompletionTimeout < the origin's OriginReadTimeout with InvalidArgument and that message, before the caller-reference lookup.
Traces: cloudfront-distribution-response-completion-timeout-below-read-timeout-refused#task#2.

Cause 2 of 3: a create that AWS refused leaves a distribution holding the CallerReference, so the follow-up create of the corrected config is refused 409 instead of 201.
AWS: CreateDistribution is idempotent on CallerReference only for a distribution that actually exists; a refused create creates nothing, so re-submitting the corrected config with the same CallerReference succeeds with 201 and the full Distribution payload (Status 'InProgress', InProgressInvalidationBatches 0).
Emulator: 409 DistributionAlreadyExists with 'The caller reference that you are using to create a distribution is associated with another distribution. Already exists: <distributionId>' — the whole $.Distribution payload, ETag and Location are missing. Two steps across the two fixtures.
Why: the real-world retry pattern (submit, get refused, fix the config, resubmit with the same CallerReference) is impossible against the emulator; every such client is permanently blocked on a distribution it never meant to create.
Fix: the CreateDistribution handler must validate the config before it registers the CallerReference / inserts state, so a refusal leaves no record behind.
Traces: cloudfront-distribution-origin-shield-enabled-without-region-refused#task#2 and cloudfront-distribution-response-completion-timeout-below-read-timeout-refused#task#3 (same cluster).

Cause 3 of 3: the DistributionConfig echoed back by a successful CreateDistribution is not the configuration that was submitted.
AWS: CreateDistribution returns 201 with Distribution.DistributionConfig echoing the submitted configuration, with server-applied defaults filled in — for a two-origin config with an origin group, that includes every submitted Origin in the submitted order with its CustomHeaders/CustomOriginConfig/ConnectionAttempts/ConnectionTimeout, and the OriginGroup with its FailoverCriteria StatusCodes, Members and SelectionCriteria 'default'.
Emulator: the replay flags the whole $.Distribution.DistributionConfig element as mismatched on an otherwise-accepted 201, so the echoed config is not a faithful round-trip of the request. Hypothesis: the handler normalizes or re-derives parts of the config (member ordering and/or server-defaulted sub-structures) rather than storing and echoing what was submitted.
Why: a client that reads back the config it just submitted — the documented way to obtain the ETag+config pair for a subsequent UpdateDistribution — gets a document it did not send, and writing it back changes the distribution.
Fix: CreateDistribution's state write and config serializer must round-trip the submitted DistributionConfig.
Traces: cloudfront-create-distribution-origin-config-bounds-rejected#task#6.

## Evidence
Cluster service=cloudfront|CreateDistribution|status=400->409 (cloudfront-distribution-response-completion-timeout-below-read-timeout-refused#task#2): "status: expected 400, got 409", "$.ErrorResponse.Error.Code: value_mismatch (expected 'InvalidArgument', got 'DistributionAlreadyExists')", "$.ErrorResponse.Error.Message: value_mismatch (expected 'The value for ResponseCompletionTimeout must be equal or greater than the value for OriginReadTimeout.', got 'The caller reference that you are using to create a distribution is associated with another distribution. Already exists: ET9V9FNEB8T940')". Cluster service=cloudfront|CreateDistribution|status=201->409 (representative cloudfront-distribution-origin-shield-enabled-without-region-refused#task#2, affected_count 2): "status: expected 201, got 409" and "$.Distribution: missing (expected {Id, ARN, Status 'InProgress', LastModifiedTime, InProgressInvalidationBatches '0', DomainName, ... DistributionConfig{...}}, got None)", keys also $headers.etag and $headers.location. Cluster service=cloudfront|CreateDistribution|status=201->201|keys=$.Distribution.DistributionConfig (cloudfront-create-distribution-origin-config-bounds-rejected#task#6): the echoed DistributionConfig (two origins 'secondary'/'primary' plus OriginGroup 'origin-group-1' with SelectionCriteria 'default') does not match the submitted one.

## Steps to Reproduce
1. Replay cloudfront-distribution-response-completion-timeout-below-read-timeout-refused step task#2: POST /2020-05-31/distribution with ResponseCompletionTimeout < OriginReadTimeout — expect 400 InvalidArgument 'The value for ResponseCompletionTimeout must be equal or greater than the value for OriginReadTimeout.', observe 409 DistributionAlreadyExists. 2. Replay cloudfront-distribution-origin-shield-enabled-without-region-refused#task#1 (a config AWS refuses) and then #task#2 (the corrected config with the same CallerReference) — task#2 must be 201 with the Distribution payload, ETag and Location; observe 409. 3. Replay cloudfront-create-distribution-origin-config-bounds-rejected#task#6 and compare the echoed Distribution.DistributionConfig with the submitted body.
