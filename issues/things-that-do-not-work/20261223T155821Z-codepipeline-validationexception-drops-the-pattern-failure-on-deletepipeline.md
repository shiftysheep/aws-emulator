Issue-Source: trace-sweep-divergence
Issue-Trace: codepipeline-delete-pipeline-name-length-bounds
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codepipeline-delete-pipeline-name-length-bounds codepipeline-get-action-type-version-length-bound list-pipeline-executions-succeeded-in-stage-name-length
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|DeletePipeline|4xx->4xx|$.message
Issue-Key: codepipeline|GetActionType|4xx->4xx|$.message
Issue-Key: codepipeline|ListPipelineExecutions|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 674f05cf7a1c1d62a5e359175552ea5022173540

# codepipeline ValidationException drops the @pattern failure on DeletePipeline, GetActionType and ListPipelineExecutions (3 causes)

> _Note: this issue was identified against the code base at commit `674f05cf7a1c1d62a5e359175552ea5022173540`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeletePipeline

## Description
CodePipeline aggregates EVERY constraint a member violates into ONE ValidationException and counts them in the leading sentence ("<N> validation error detected: " for one failure, "<N> validation errors detected: " for more), with the individual failures joined by "; ". An empty string violates BOTH the member's @pattern (which requires one or more characters) and its @length minimum, so AWS reports two failures, pattern clause FIRST. The emulator's shared input-constraint validation stage evaluates only the @length bound on string members, so for every such member both the leading count and the clause list come back short. The three causes below are three different operations/members reached through that one validator. 3 causes.

This is a REOPEN of a resolved filing: the resolved issue 20261217T192330Z-codepipeline-validationexception-omits-the-pattern-violation-so-an.md named exactly these members (DeletePipeline.name, GetActionType.version, ListPipelineExecutions filter.succeededInStage.stageName) and is closed, and a resolved issue covers nothing — this replay still reports all three as unowned. The OPEN issue 20261218T131414Z-codepipeline-putactionrevision-validationexception-omits-the-actionname-pattern-violation.md describes the same renderer defect but its replay pointer names ONLY PutActionRevision.actionName, so none of the three steps below is exercised by it and they must be closed here.

--- Cause 1 of 3: DeletePipeline, empty name (fixture codepipeline-delete-pipeline-name-length-bounds, step task#1) ---
AWS: Smithy (services/service-com-amazonaws-codepipeline-codepipeline-20150709/smithy-model/com-amazonaws-codepipeline-codepipeline-20150709.json): DeletePipeline.name is required and targets PipelineName @length(min 1, max 100) @pattern "^[A-Za-z0-9.@\\-_]+$"; the operation models ValidationException (client error, HTTP 400). An empty name is refused HTTP 400 ValidationException with "2 validation errors detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9.@\\-_]+; Value at 'name' failed to satisfy constraint: Member must have length greater than or equal to 1". FIXED text: the "<N> validation error(s) detected: " prefix, the per-failure frame "Value at '<member>' failed to satisfy constraint: ", the clause "Member must satisfy regular expression pattern: <pattern>", the clause "Member must have length greater than or equal to <min>", and the "; " join. VARIABLE parts, taken from the request and the model: the member path ('name'), the pattern exactly as the model states it but rendered WITHOUT its ^ and $ anchors, the length minimum (1) and the resulting failure count. Pattern precedes length.
Emulator: HTTP 400 ValidationException with "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must have length greater than or equal to 1" — the @pattern failure is never evaluated, so the count reads 1 instead of 2 and the pattern clause is absent.
Why: status (400) and error code (ValidationException) are right, but the message is a requirement. A client that surfaces every rejected constraint to a user, or a test asserting AWS's failure count, sees one constraint where AWS reports two and never learns that the member is pattern-constrained at all.
Fix: the shared input-constraint validation stage of the request walk (the validate step each operation is driven through) — it must evaluate @pattern as well as @length on string members and emit every failure in AWS's order (pattern before length) with a matching leading count and singular/plural noun.
Traces: codepipeline-delete-pipeline-name-length-bounds#task#1.

--- Cause 2 of 3: GetActionType, empty version (fixture codepipeline-get-action-type-version-length-bound, step task#3) ---
AWS: Smithy: GetActionType.version is required and targets Version @length(min 1, max 9) @pattern "^[0-9A-Za-z_-]+$"; the operation models ValidationException (400) and ActionTypeNotFoundException (400). An empty version is refused HTTP 400 ValidationException with "2 validation errors detected: Value at 'version' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9A-Za-z_-]+; Value at 'version' failed to satisfy constraint: Member must have length greater than or equal to 1". Fixed text as in cause 1; variable parts here are the member path ('version'), the Version pattern without anchors, and the minimum 1.
Emulator: HTTP 400 ValidationException with "1 validation error detected: Value at 'version' failed to satisfy constraint: Member must have length greater than or equal to 1" — pattern clause missing, count 1 instead of 2.
Why: same as cause 1; additionally, because the pattern is never evaluated, a non-empty but pattern-violating version (e.g. containing '/') is not refused on the pattern at all on this path.
Fix: same validation stage; the member's @pattern on Version must be enforced and reported.
Traces: codepipeline-get-action-type-version-length-bound#task#3.

--- Cause 3 of 3: ListPipelineExecutions, empty filter.succeededInStage.stageName (fixture list-pipeline-executions-succeeded-in-stage-name-length, step task#11) ---
AWS: Smithy: ListPipelineExecutions.filter targets PipelineExecutionFilter, whose succeededInStage.stageName targets StageName @length(min 1, max 100) @pattern "^[A-Za-z0-9.@\\-_]+$"; the operation models ValidationException (400). An empty nested stageName is refused HTTP 400 ValidationException with "2 validation errors detected: Value at 'filter.succeededInStage.stageName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9.@\\-_]+; Value at 'filter.succeededInStage.stageName' failed to satisfy constraint: Member must have length greater than or equal to 1". The variable member path is the DOTTED path to the nested member, which the emulator already renders correctly.
Emulator: HTTP 400 ValidationException with "1 validation error detected: Value at 'filter.succeededInStage.stageName' failed to satisfy constraint: Member must have length greater than or equal to 1" — pattern clause missing, count 1 instead of 2.
Why: same as cause 1, on a nested filter member, confirming the omission is in the shared validator rather than in any one operation's handler.
Fix: same validation stage; the fix must apply to members reached through nested structures, not only to top-level input members.
Traces: list-pipeline-executions-succeeded-in-stage-name-length#task#11.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 117 fixtures, 746 steps, 706 passed, 40 mismatched, score 94.6%, 22 divergence clusters, every cluster service=codepipeline. The three clusters below carry an empty owned_by and an empty stub_path.

Cause 1 — fixture codepipeline-delete-pipeline-name-length-bounds, step task#1, operation DeletePipeline, verdict mismatch, expected status 400 / actual status 400 (error code ValidationException in both):
  $.message: value_mismatch — expected "2 validation errors detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9.@\\-_]+; Value at 'name' failed to satisfy constraint: Member must have length greater than or equal to 1"; got "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must have length greater than or equal to 1".

Cause 2 — fixture codepipeline-get-action-type-version-length-bound, step task#3, operation GetActionType, verdict mismatch, 400 vs 400:
  $.message: value_mismatch — expected "2 validation errors detected: Value at 'version' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9A-Za-z_-]+; Value at 'version' failed to satisfy constraint: Member must have length greater than or equal to 1"; got "1 validation error detected: Value at 'version' failed to satisfy constraint: Member must have length greater than or equal to 1".

Cause 3 — fixture list-pipeline-executions-succeeded-in-stage-name-length, step task#11, operation ListPipelineExecutions, verdict mismatch, 400 vs 400:
  $.message: value_mismatch — expected "2 validation errors detected: Value at 'filter.succeededInStage.stageName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9.@\\-_]+; Value at 'filter.succeededInStage.stageName' failed to satisfy constraint: Member must have length greater than or equal to 1"; got "1 validation error detected: Value at 'filter.succeededInStage.stageName' failed to satisfy constraint: Member must have length greater than or equal to 1".

In all three the ONLY divergence is the leading failure count and the set of constraint clauses — the status, the error code, the member path, the length minimum and the message frame are already right. The member names, patterns and minimums quoted above come from the Smithy model (PipelineName @length 1..100 @pattern ^[A-Za-z0-9.@\\-_]+$; Version @length 1..9 @pattern ^[0-9A-Za-z_-]+$; StageName @length 1..100 @pattern ^[A-Za-z0-9.@\\-_]+$), not from one recording. Each operation's doc header in src/ops/<op>.rs restates the same constraints (e.g. src/ops/delete_pipeline.rs line 53: "name (PipelineName, len 1..100, pattern ^[A-Za-z0-9.@\\-_]+$) required"), so the constraint is present in the service and simply not evaluated by the validate stage.

## Steps to Reproduce
1. git_clone() and boot the emulator built from this checkout.
2. replay_wire_corpus(). All three steps already answer HTTP 400 with __type ValidationException, so compare $.message, not the status.
3. Cause 1: replay codepipeline-delete-pipeline-name-length-bounds to task#1 — it calls DeletePipeline with name="". Read $.message and compare its leading "<N> validation error(s) detected" count and clause list with AWS's two-failure aggregate (pattern clause first, then the length-minimum clause).
4. Cause 2: replay codepipeline-get-action-type-version-length-bound to task#3 — GetActionType with a valid category/owner/provider and version="". Same comparison on 'version' with pattern [0-9A-Za-z_-]+.
5. Cause 3: replay list-pipeline-executions-succeeded-in-stage-name-length to task#11 — ListPipelineExecutions with filter.succeededInStage.stageName="". Same comparison on the dotted member path.
6. Re-replay all three steps after the fix; also confirm no previously passing validation step regressed (the count noun must stay "error" for one failure and "errors" for more).
