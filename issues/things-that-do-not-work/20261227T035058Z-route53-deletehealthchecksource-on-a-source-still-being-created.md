Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53.delete-health-check-source-while-creating-rejected
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53.delete-health-check-source-while-creating-rejected|_refusal#8|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {answer!r}")
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 7818a3406c13cc652eb6e174187af43038671619

# route53: DeleteHealthCheckSource on a source still being created is still accepted (200 DELETE_PENDING) — the provisioning span (3 s) completes inside the client's PriorRequestNotComplete retry window

> _Note: this issue was identified against the code base at commit `7818a3406c13cc652eb6e174187af43038671619`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteHealthCheckSource

## Description
Cause 1 of 1: a health check source created by CreateHealthCheckSource reaches CREATE_COMPLETED so quickly that a DeleteHealthCheckSource issued immediately after the create is ACCEPTED rather than refused, so the PriorRequestNotComplete path of DeleteHealthCheckSource is never surfaced to a client. Failing check: route53.delete-health-check-source-while-creating-rejected.

Note on prior work: issue 20261221T092000Z-route53-deletehealthchecksource-issued-while-the-source-is-still.md is marked FIXED for exactly this check, but the check still fails in the same direction — the call is still ACCEPTED with HTTP 200, not refused — so that fix did not take. This is not a REOPENS of a call left refused; it is the original acceptance defect, unchanged in effect. The lifecycle span it blamed was in fact shortened rather than lengthened (SOURCE_PROVISIONING is now 3 s, previously 5 s), which makes the window the refusal must survive strictly smaller.

AWS: Smithy (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json) models DeleteHealthCheckSource (DELETE /2013-04-01/healthchecksource/{HealthCheckSourceId}, success code 200) with errors InvalidInput (400), NoSuchHealthCheckSource (404) and PriorRequestNotComplete (400), and documents that the request fails if the status of the health check source is CREATE_PENDING or CREATE_IN_PROGRESS — "Wait until the status is CREATE_COMPLETED or CREATE_FAILED, and then try again." CreateHealthCheckSource is asynchronous (initial HealthCheckSourceStatus CREATE_PENDING) and provisions network interfaces across two or three Availability Zones, so on AWS a source stays in CREATE_PENDING/CREATE_IN_PROGRESS for minutes — long enough that a delete sent right after the create is refused, and the refusal survives the SDK's own retries (botocore classifies PriorRequestNotComplete as retryable for Route 53, so the refusal must still hold after the default retry window of several seconds and be raised to the caller). Recorded behavior for the refusal: HTTP 400, Error.Code PriorRequestNotComplete, Error.Message "DeleteHealthCheckSource is not allowed for health check source <HealthCheckSourceId> in status <HealthCheckSourceStatus>." — the FIXED text is "DeleteHealthCheckSource is not allowed for health check source ", " in status " and the trailing period; the VARIABLE parts are the HealthCheckSourceId taken from the request and the source's current status taken from emulator state (CREATE_PENDING or CREATE_IN_PROGRESS). The refused delete must leave the create untouched, so the source still settles at CREATE_COMPLETED, and only then does an identical delete succeed with DELETE_PENDING.

Emulator: the delete issued immediately after the create answers HTTP 200 with {HealthCheckSourceId: <id>, HealthCheckSourceStatus: "DELETE_PENDING"}; the replay shows RetryAttempts 3 / MaxAttemptsReached true, i.e. the first attempts were refused and a later retry was accepted. The refusal gate in the handler is therefore implemented and does fire — the defect is the lifecycle clock: the source's status is derived from a provisioning span of 3 seconds, split into a CREATE_PENDING half and a CREATE_IN_PROGRESS half, so the source has reached CREATE_COMPLETED before botocore has exhausted its retries of PriorRequestNotComplete, and the caller never observes the refusal at all.

Why: a client that must wait out an in-flight create cannot see the condition it is supposed to wait for — the documented refusal it codes against is never raised to it, and instead a source AWS would still be building is silently scheduled for deletion. Any caller that distinguishes "source still creating, retry later" from "delete accepted" takes the wrong branch, and error handling for the documented CREATE_PENDING/CREATE_IN_PROGRESS case cannot be exercised against the emulator.

Fix: the health check source lifecycle state — the provisioning span and the derived phases that drive HealthCheckSourceStatus — must keep a newly created source in CREATE_PENDING/CREATE_IN_PROGRESS long enough that an immediate delete stays refused across a client's default retries of PriorRequestNotComplete, instead of completing within a few seconds. The DeleteHealthCheckSource handler's status gate and its message need no change.

Traces: route53.delete-health-check-source-while-creating-rejected; file/line citations under Evidence.

## Evidence
Check route53.delete-health-check-source-while-creating-rejected, after CreateHealthCheckSource over a fresh VPC with three subnets in three Availability Zones and one security group, calls DeleteHealthCheckSource(HealthCheckSourceId=<id>) at once and expects a refusal.

Expected (AWS, per the modeled error set and the operation's documentation): HTTP 400, Error.Code = "PriorRequestNotComplete", Error.Message = "DeleteHealthCheckSource is not allowed for health check source <HealthCheckSourceId> in status <status>." with <status> in {CREATE_PENDING, CREATE_IN_PROGRESS}; the source then still settles at CREATE_COMPLETED and only a later, identical delete answers DELETE_PENDING.

Actual (emulator): HTTP 200 with HealthCheckSourceStatus "DELETE_PENDING" for the immediate delete. Replay assertion:
  File "check_route53_delete_health_check_source_while_creating_rejected.py", line 134, in run
    code, message = _refusal(lambda: r53.delete_health_check_source(HealthCheckSourceId=source_id))
  AssertionError: the call was expected to be refused but answered {'ResponseMetadata': {'HTTPStatusCode': 200, ..., 'MaxAttemptsReached': True, 'RetryAttempts': 3}, 'HealthCheckSourceId': '<id>', 'HealthCheckSourceStatus': 'DELETE_PENDING'}

Root cause in the checkout: services/service-com-amazonaws-route53-awsdnsv20130401/src/state/health_check_source.rs:44 sets SOURCE_PROVISIONING = Duration::from_secs(3) (reduced from the 5 s cited by the earlier, now-"fixed" issue), and the phase derivation in the same file reports CREATE_PENDING for the first half of that span and CREATE_IN_PROGRESS for the second half, so a source is CREATE_COMPLETED roughly 3 s after CreateHealthCheckSource. The refusal branch in src/ops/delete_health_check_source.rs is correct and fires on the first attempts, but the create completes before botocore's retries of PriorRequestNotComplete are exhausted, so the last retry is accepted and a 200 is what the caller sees.

## Steps to Reproduce
1. Create a VPC with three subnets in three distinct Availability Zones and a security group (ec2).
2. route53 CreateHealthCheckSource(CallerReference=<uuid>, HealthCheckSourceConfig={VpcId, SubnetConfigurationList of the three subnets}).
3. Immediately call route53 DeleteHealthCheckSource(HealthCheckSourceId=<id from step 2>) with a default botocore client (which retries PriorRequestNotComplete up to 3 times).
4. Observe the emulator answers HTTP 200 with HealthCheckSourceStatus "DELETE_PENDING"; AWS answers HTTP 400 PriorRequestNotComplete with "DeleteHealthCheckSource is not allowed for health check source <id> in status CREATE_PENDING." (or CREATE_IN_PROGRESS) and leaves the create to settle at CREATE_COMPLETED, after which an identical delete answers DELETE_PENDING.
5. Re-replay: route53.delete-health-check-source-while-creating-rejected.
