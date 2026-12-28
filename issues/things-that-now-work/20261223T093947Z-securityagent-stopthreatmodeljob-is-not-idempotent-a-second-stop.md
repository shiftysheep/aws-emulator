Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: securityagent.threat-model-job-stop-reaches-stopped
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|StopThreatModelJob|ConflictException
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: 2d69199d3d4668643cf7796be21fe6d1f02eb13b

# securityagent StopThreatModelJob is not idempotent: a second stop of an already-STOPPED job is refused 409 ConflictException instead of accepted with an empty body

> _Note: this issue was identified against the code base at commit `2d69199d3d4668643cf7796be21fe6d1f02eb13b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopThreatModelJob

## Description
REOPENS 20261217T090110Z-securityagent-stopthreatmodeljob-stub.md: its fix left the call refused.

Cause 1 of 1: StopThreatModelJob refuses a repeat stop of a job that has already reached a stopped state, instead of accepting it. Failing check id: securityagent.threat-model-job-stop-reaches-stopped.

AWS: recorded behavior only — the Smithy model for com.amazonaws.securityagent#StopThreatModelJob declares NO errors at all (`errors: []`), an empty output shape (StopThreatModelJobOutput has no members) and HTTP 200, and documents the operation only as "Stops a running threat model job." The recording shows AWS accepting StopThreatModelJob a second time on a job that is already STOPPED: HTTP 200 with an empty body (no members besides response metadata), and the job stays STOPPED — status STOPPED, errorInformation.code STOPPED_BY_USER — on the following BatchGetThreatModelJobs read. In other words the stop is idempotent against a job the user already stopped; it is not a state-conflict.

Emulator: the second StopThreatModelJob call for the same agentSpaceId/threatModelJobId is refused with HTTP 409 ConflictException and the message "The threat model job <threatModelJobId> cannot be stopped because its status is <status>." (replay: `botocore.errorfactory.ConflictException: An error occurred (ConflictException) when calling the StopThreatModelJob operation: The threat model job tj-… cannot be stopped because its status is STOPPED.`). In that message the fixed text is "The threat model job " … " cannot be stopped because its status is " … "." and the variable parts are the job id from the request and the stored status; the job id and status values in the replay line are one run's values, not part of the requirement. ConflictException is not even a modeled error of this operation — the handler widens it in via `extra_errors`. The handler gates the stop on `ThreatModelJobRecord::is_stoppable()`, which admits only a running job, so any terminal status (including STOPPED, i.e. a job this same API already stopped) is turned into a 409 rather than a no-op 200.

Why: a client that retries a stop — the normal reaction to a timeout, a lost response, or a convergence loop that calls stop until the job reads terminal — gets a hard 409 from the emulator where AWS returns 200 and leaves the job STOPPED. Botocore raises ConflictException, so retry/cleanup code written against AWS aborts; teardown helpers that stop-then-wait break, and any "stop until terminal" loop turns a successful stop into a failure.

Fix: the StopThreatModelJob handler, in its status gate — services/service-com-amazonaws-securityagent-securityagent/src/ops/stop_threat_model_job.rs. A job whose status is already the result of a user stop (STOPPED, and a stop already in flight) must return the empty 200 output and leave the record unchanged, instead of raising ConflictException; only a status that genuinely has nothing to do with a user stop should keep whatever refusal the recording supports.

Traces: securityagent.threat-model-job-stop-reaches-stopped (the check completes the start → list → stop → settle-to-STOPPED sequence and then fails on the repeat stop asserted at "stopping a stopped job should be accepted with an empty output").

## Evidence
Check securityagent.threat-model-job-stop-reaches-stopped, behavioral suite replay (37/46 passed; securityagent 32/35).

Expected (AWS, as recorded by the check):
  stop_threat_model_job(agentSpaceId=<as-…>, threatModelJobId=<tj-…>)  -> HTTP 200, body {} (empty output shape)
  batch_get_threat_model_jobs(...)                                     -> job status still "STOPPED"

Actual (emulator):
  stop_threat_model_job(agentSpaceId=<as-…>, threatModelJobId=<tj-…>)  -> HTTP 409
    code:    ConflictException
    message: "The threat model job <threatModelJobId> cannot be stopped because its status is <status>."
  replayed line: botocore.errorfactory.ConflictException: An error occurred (ConflictException) when calling the StopThreatModelJob operation: The threat model job tj-42a62657-1616-4017-8a56-2da0d566666c cannot be stopped because its status is STOPPED.

First stop in the same check is accepted ({} / 200) and the job settles to STOPPED with errorInformation.code STOPPED_BY_USER, so only the repeat stop diverges.

Smithy (services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json): StopThreatModelJob input {agentSpaceId required, threatModelJobId required}, output StopThreatModelJobOutput with no members, errors [] (none modeled), http POST /StopThreatModelJob 200.

Emulator source: services/service-com-amazonaws-securityagent-securityagent/src/ops/stop_threat_model_job.rs lines 73-81 widen ConflictException in via extra_errors; lines 194-204 return it whenever `!job.is_stoppable()`.

## Steps to Reproduce
1. Boot the securityagent emulator.
2. CreateAgentSpace, then CreateThreatModel in that space (serviceRole + scopeDocs as the check does).
3. StartThreatModelJob(agentSpaceId, threatModelId) -> note threatModelJobId.
4. StopThreatModelJob(agentSpaceId, threatModelJobId) -> accepted, empty output.
5. Poll BatchGetThreatModelJobs until the job reports status STOPPED.
6. Call StopThreatModelJob(agentSpaceId, threatModelJobId) again.
   Expected: HTTP 200 with an empty output; the job stays STOPPED.
   Observed: HTTP 409 ConflictException "The threat model job <id> cannot be stopped because its status is STOPPED."
Or replay the check directly: securityagent.threat-model-job-stop-reaches-stopped.
