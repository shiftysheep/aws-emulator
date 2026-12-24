Issue-Source: trace-sweep-divergence
Issue-Trace: codepipeline-put-job-failure-result-failure-type-enum
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codepipeline-put-job-failure-result-failure-type-enum codepipeline-list-rule-executions-input-constraints-validation codepipeline-override-stage-condition-type-enum codepipeline-override-stage-condition-type-enum-edge disable-stage-transition-type-outside-enum enable-stage-transition-type-outside-enum
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|PutJobFailureResult|4xx->4xx|$.message
Issue-Key: codepipeline|PutJobFailureResult|4xx->4xx|$.__type
Issue-Key: codepipeline|ListRuleExecutions|4xx->4xx|$.message
Issue-Key: codepipeline|OverrideStageCondition|4xx->4xx|$.message
Issue-Key: codepipeline|DisableStageTransition|4xx->4xx|$.message
Issue-Key: codepipeline|EnableStageTransition|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 3fc16546bb1dfd03785222d4b13124fe8172652b

# codepipeline ValidationException enum value sets are listed in the wrong order and PutJobFailureResult's accepted set is incomplete

> _Note: this issue was identified against the code base at commit `3fc16546bb1dfd03785222d4b13124fe8172652b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutJobFailureResult

## Description
When an input member typed as an enum carries a value outside the enum, CodePipeline refuses the call with HTTP 400 ValidationException whose message ends in `Member must satisfy enum value set: [<values>]`. The bracketed list is part of the fixed message contract: AWS emits a specific, stable value order per enum, and for FailureType it emits a larger set than the on-disk Smithy model declares. The emulator builds that list from its own declaration order and, for FailureType, from the short modeled set, so five enums report a value set AWS never emits and one of them additionally REFUSES values AWS accepts. 6 causes.

Cause 1 of 6 - PutJobFailureResult: failureDetails.type rejects values AWS accepts.
AWS: Smithy: PutJobFailureResult.failureDetails is required and FailureDetails.type targets FailureType; the on-disk model declares only [JobFailed, ConfigurationError, PermissionError, RevisionOutOfSync, RevisionUnavailable, SystemUnavailable], but the recorded AWS response enumerates eleven members in this order: [SystemUnavailable, RevisionOutOfSync, ReplicationFailed, InternalError, CancelInternalError, ConfigurationError, RevisionUnavailable, CancelFailed, CancelIgnored, PermissionError, JobFailed]. The recording is the requirement where it is wider than the model. For a type genuinely outside that set the message is "1 validation error detected: Value at 'failureDetails.type' failed to satisfy constraint: Member must satisfy enum value set: [<the eleven values in that order>]" - the fixed text is everything outside the brackets, and the member path 'failureDetails.type' comes from the request's member nesting.
Emulator: HTTP 400 ValidationException with the bracketed set "[JobFailed, ConfigurationError, PermissionError, RevisionOutOfSync, RevisionUnavailable, SystemUnavailable]" - six values, in a different order, with ReplicationFailed, InternalError, CancelInternalError, CancelFailed and CancelIgnored missing.
Why: a job worker reporting one of the five absent failure types (a cancellation or replication failure is normal traffic for a worker) has its well-formed call refused with a validation error instead of recorded, and a client matching the documented value set sees a list that is neither AWS's content nor AWS's order.
Fix: the PutJobFailureResult handler's failureDetails.type validation and the FailureType value set it validates against / renders into the message.
Traces: codepipeline-put-job-failure-result-failure-type-enum#task#2.

Cause 2 of 6 - PutJobFailureResult: a valid failure type is refused as a validation error instead of reaching the job lookup.
AWS: Smithy: PutJobFailureResult models JobNotFoundException (client error, HTTP 400). With a failureDetails.type that IS in AWS's set but absent from the emulator's, the call passes validation and is refused on the job id: HTTP 400 JobNotFoundException with message "Job with id '<jobId>' does not exist" - fixed text "Job with id '" and "' does not exist", the single variable part being the jobId copied from the request.
Emulator: HTTP 400 ValidationException with the cause-1 enum message, i.e. the wrong error code AND the wrong message, because the type never gets past the truncated value set.
Why: a client branching on the error code cannot tell "this job no longer exists" (stop polling) from "my request is malformed" (fix the call), so a worker retries a request that will never succeed.
Fix: same component as cause 1 - once the accepted set matches AWS, this path must fall through to the job lookup in the PutJobFailureResult handler.
Traces: codepipeline-put-job-failure-result-failure-type-enum#task#3.

Cause 3 of 6 - ListRuleExecutions: startTimeRange value set is reversed.
AWS: Smithy: StartTimeRange enum (values Latest, All); ListRuleExecutions' filter member path is 'filter.latestInPipelineExecution.startTimeRange'. AWS renders the set as "[All, Latest]" - message "1 validation error detected: Value at 'filter.latestInPipelineExecution.startTimeRange' failed to satisfy constraint: Member must satisfy enum value set: [All, Latest]".
Emulator: the same status, code, member path and fixed text, but the set rendered as "[Latest, All]" (the model's declaration order).
Why: the message is a requirement; a client or test asserting AWS's refusal text for a bad filter does not match.
Fix: the shared enum-validation message builder used by the ListRuleExecutions input validation - it must emit AWS's per-enum value order, not the model's declaration order.
Traces: codepipeline-list-rule-executions-input-constraints-validation#task#6.

Cause 4 of 6 - OverrideStageCondition: conditionType value set is reversed.
AWS: Smithy: ConditionType enum (values BEFORE_ENTRY, ON_SUCCESS); OverrideStageCondition.conditionType targets it. AWS renders "1 validation error detected: Value at 'conditionType' failed to satisfy constraint: Member must satisfy enum value set: [ON_SUCCESS, BEFORE_ENTRY]".
Emulator: same message with "[BEFORE_ENTRY, ON_SUCCESS]".
Why: as cause 3.
Fix: the same enum-message builder, reached from OverrideStageCondition's input validation.
Traces: codepipeline-override-stage-condition-type-enum#task#3 (the cluster also covers codepipeline-override-stage-condition-type-enum-edge#task#1).

Cause 5 of 6 - DisableStageTransition: transitionType value set is reversed.
AWS: Smithy: StageTransitionType enum (values Inbound, Outbound); DisableStageTransition.transitionType targets it. AWS renders "1 validation error detected: Value at 'transitionType' failed to satisfy constraint: Member must satisfy enum value set: [Outbound, Inbound]".
Emulator: same message with "[Inbound, Outbound]".
Why: as cause 3.
Fix: the same enum-message builder, reached from DisableStageTransition's input validation.
Traces: disable-stage-transition-type-outside-enum#task#1 (cluster also covers task#2).

Cause 6 of 6 - EnableStageTransition: transitionType value set is reversed.
AWS: as cause 5, for EnableStageTransition.transitionType - "[Outbound, Inbound]".
Emulator: "[Inbound, Outbound]".
Why: as cause 3.
Fix: the same enum-message builder, reached from EnableStageTransition's input validation. Causes 3-6 are one shared renderer; cause 1-2 additionally need the FailureType set widened.
Traces: enable-stage-transition-type-outside-enum#task#1 (cluster also covers task#2).

No open issue covers these: 20261210T030139Z-codepipeline-client-error-messages-are-reworded-so-three covers ListPipelines/RollbackStage/PutActionRevision not-found wording, 20261216T210933Z-codepipeline-refusal-wording-rule-execution-results-and-update covers other refusals, and 20261216T210933Z-codepipeline-job-worker-plane covers GetJobDetails - none mention enum value sets.

## Evidence
Cause 1 - codepipeline-put-job-failure-result-failure-type-enum#task#2, PutJobFailureResult, status 400 vs 400: $.message expected "1 validation error detected: Value at 'failureDetails.type' failed to satisfy constraint: Member must satisfy enum value set: [SystemUnavailable, RevisionOutOfSync, ReplicationFailed, InternalError, CancelInternalError, ConfigurationError, RevisionUnavailable, CancelFailed, CancelIgnored, PermissionError, JobFailed]", got "...: [JobFailed, ConfigurationError, PermissionError, RevisionOutOfSync, RevisionUnavailable, SystemUnavailable]".
Cause 2 - codepipeline-put-job-failure-result-failure-type-enum#task#3, PutJobFailureResult, status 400 vs 400: $.__type expected 'JobNotFoundException', got 'ValidationException'; $.message expected "Job with id '06960589-7010-406d-bc28-2e2e45043bbd' does not exist", got the cause-1 enum message. The job id is this recording's value substituted into the template.
Cause 3 - codepipeline-list-rule-executions-input-constraints-validation#task#6, ListRuleExecutions, status 400 vs 400: expected "...Value at 'filter.latestInPipelineExecution.startTimeRange' ... enum value set: [All, Latest]", got "... [Latest, All]".
Cause 4 - codepipeline-override-stage-condition-type-enum#task#3 (and -edge#task#1), OverrideStageCondition, 400 vs 400: expected "... 'conditionType' ... [ON_SUCCESS, BEFORE_ENTRY]", got "... [BEFORE_ENTRY, ON_SUCCESS]".
Cause 5 - disable-stage-transition-type-outside-enum#task#1 (and task#2), DisableStageTransition, 400 vs 400: expected "... 'transitionType' ... [Outbound, Inbound]", got "... [Inbound, Outbound]".
Cause 6 - enable-stage-transition-type-outside-enum#task#1 (and task#2), EnableStageTransition, 400 vs 400: expected "... 'transitionType' ... [Outbound, Inbound]", got "... [Inbound, Outbound]".
In every cause the status (400) and the error code are correct; only the bracketed value set (and, in cause 2, the error code it displaces) diverges.

## Steps to Reproduce
1. PutJobFailureResult with a well-formed jobId and failureDetails.type set to a string outside the enum (fixture codepipeline-put-job-failure-result-failure-type-enum, step task#2); compare the bracketed value set in $.message against AWS's eleven-value list and its order.
2. PutJobFailureResult with failureDetails.type set to a value AWS accepts but the emulator does not list (e.g. CancelInternalError or ReplicationFailed) and a jobId that does not exist (same fixture, step task#3); expect $.__type JobNotFoundException with "Job with id '<jobId>' does not exist", observe ValidationException.
3. ListRuleExecutions with filter.latestInPipelineExecution.startTimeRange outside the enum (fixture codepipeline-list-rule-executions-input-constraints-validation, step task#6); compare the bracketed set.
4. OverrideStageCondition with an out-of-enum conditionType (fixture codepipeline-override-stage-condition-type-enum, step task#3).
5. DisableStageTransition with an out-of-enum transitionType (fixture disable-stage-transition-type-outside-enum, step task#1).
6. EnableStageTransition with an out-of-enum transitionType (fixture enable-stage-transition-type-outside-enum, step task#1).
