Issue-Source: trace-sweep-divergence
Issue-Trace: put-action-revision-action-name-length
Issue-Step: task#13
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: put-action-revision-action-name-length
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|PutActionRevision|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 45ac5e5342598784795728d1d9b3dc3cfe169110

# codepipeline PutActionRevision ValidationException omits the actionName pattern violation

> _Note: this issue was identified against the code base at commit `45ac5e5342598784795728d1d9b3dc3cfe169110`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutActionRevision

## Description
CodePipeline aggregates every constraint a member violates into ONE ValidationException and counts them in the leading sentence ("<N> validation error(s) detected: ", with the individual failures joined by "; "). An empty string violates BOTH the member's @pattern (which requires one or more characters) and its @length minimum, so AWS reports two failures with the pattern clause first. The emulator's input validator evaluates only the length bound on PutActionRevision.actionName, so both the leading count and the clause list come back short. 1 cause.

Cause 1 of 1 - PutActionRevision, empty actionName.
AWS: Smithy (services/service-com-amazonaws-codepipeline-codepipeline-20150709): PutActionRevision.actionName is required and targets ActionName @length(min 1, max 100) @pattern "^[A-Za-z0-9.@\\-_]+$"; the operation models ValidationException (client error, HTTP 400). An empty actionName is refused HTTP 400 ValidationException with "2 validation errors detected: Value at 'actionName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9.@\\-_]+; Value at 'actionName' failed to satisfy constraint: Member must have length greater than or equal to 1". Fixed text: the "<N> validation error(s) detected: " prefix, the per-failure frame "Value at '<member>' failed to satisfy constraint: ", the clause "Member must satisfy regular expression pattern: <pattern>" and the clause "Member must have length greater than or equal to <min>", joined by "; ". Variable parts taken from the request and the model: the member path ('actionName'), the pattern as the model states it rendered WITHOUT its ^$ anchors, the length minimum (1) and the resulting failure count. Pattern precedes length in the aggregate.
Emulator: HTTP 400 ValidationException with "1 validation error detected: Value at 'actionName' failed to satisfy constraint: Member must have length greater than or equal to 1" - the @pattern failure is never evaluated, so the count reads 1 instead of 2 and the pattern clause is absent.
Why: the status (400) and the error code (ValidationException) are right, but the message is a requirement. A client that parses the aggregate to show a user every rejected constraint, or a test asserting AWS's error count, sees one constraint where AWS reports two and never learns that actionName is pattern-constrained; retry logic keyed on the clause set behaves differently against the emulator than against AWS.
Fix: the shared input-constraint validator reached from PutActionRevision's input validation - it must evaluate @pattern as well as @length on string members and emit every failure in AWS's order (pattern before length) with a matching leading count.
Traces: put-action-revision-action-name-length#task#13.

No open issue covers this step: 20261217T192330Z-codepipeline-validationexception-omits-the-pattern-violation-so-an.md describes the same renderer defect but its replay pointer names only DeletePipeline.name, GetActionType.version, ListPipelineExecutions filter.succeededInStage.stageName and RetryStageExecution.retryMode, and this replay reports PutActionRevision#task#13 as unowned - so PutActionRevision's input validation is not exercised by that issue's replay and must be closed here.

## Evidence
Fixture put-action-revision-action-name-length, step task#13, operation PutActionRevision, status 400 vs 400 (status and error code ValidationException both correct).
$.message: value_mismatch - expected "2 validation errors detected: Value at 'actionName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9.@\\-_]+; Value at 'actionName' failed to satisfy constraint: Member must have length greater than or equal to 1"; got "1 validation error detected: Value at 'actionName' failed to satisfy constraint: Member must have length greater than or equal to 1".
Only the leading failure count and the set of constraint clauses diverge. The member name, the pattern and the length minimum quoted above come from the Smithy model (ActionName: @length(min 1, max 100), @pattern "^[A-Za-z0-9.@\\-_]+$"), not from one recording.

## Steps to Reproduce
1. Replay fixture put-action-revision-action-name-length against the emulator and stop at step task#13.
2. That step calls PutActionRevision with a valid pipelineName and stageName and actionName="" (plus a well-formed actionRevision).
3. Read the 400 response body: compare $.message's leading "<N> validation error(s) detected" count and the constraint clauses against AWS's two-failure aggregate (pattern clause first, then the length-minimum clause).
