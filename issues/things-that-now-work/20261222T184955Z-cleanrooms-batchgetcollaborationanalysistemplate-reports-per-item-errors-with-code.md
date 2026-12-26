Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-analysis-template-membership-and-collaboration-views
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-analysis-template-membership-and-collaboration-views cleanrooms-batch-get-collaboration-analysis-template-found-and-missing
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|BatchGetCollaborationAnalysisTemplate|2xx->2xx|$.errors[*].code
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: 392c1ba7bc952c596bec10031aa5373f1b4eb2c4

# cleanrooms BatchGetCollaborationAnalysisTemplate reports per-item errors with code RESOURCE_NOT_FOUND instead of the HTTP-status code 404

> _Note: this issue was identified against the code base at commit `392c1ba7bc952c596bec10031aa5373f1b4eb2c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetCollaborationAnalysisTemplate

## Description
Cause 1 of 1: the per-item error code in BatchGetCollaborationAnalysisTemplate's `errors` list uses a symbolic enum-style token rather than the HTTP-status string AWS emits (fixture cleanrooms-analysis-template-membership-and-collaboration-views, step task#11).

AWS: BatchGetCollaborationAnalysisTemplate is a partial-success batch read: it answers HTTP 200 and splits the result into `collaborationAnalysisTemplates` (the ARNs that resolved) and `errors` (one BatchGetCollaborationAnalysisTemplateError per ARN that did not). Smithy: BatchGetCollaborationAnalysisTemplate (POST /collaborations/{collaborationIdentifier}/batch-analysistemplates, http code 200); output members `collaborationAnalysisTemplates` and `errors` both @required, each @length(max: 10); BatchGetCollaborationAnalysisTemplateError members arn/code/message all @required, with `code` targeting the plain `String` shape ("An error code for the error.") — so the model constrains neither the value nor a vocabulary, and the value is recorded behavior only. The recording shows AWS filling `code` with the stringified HTTP status of the per-item failure, i.e. "404" for an analysis-template ARN that is not visible in the named collaboration. Fixed text of the code is the status digits themselves; the per-item `arn` and `message` are the variable parts, taken from the request's analysisTemplateArns entry and the emulator's state.

Emulator: the step is answered 200 with the ARN correctly routed into `errors` (the partial-success split itself is right), but `$.errors[0].code` is "RESOURCE_NOT_FOUND" where the recording has "404". The same substitution appears across the cluster: cleanrooms-batch-get-collaboration-analysis-template-found-and-missing steps task#5 and task#9 diverge on the identical key, so this is the operation's error-item construction, not one fixture's data.

Why: a client that branches on a batch item's error code — retry/ignore a 404 miss, surface a 403 or escalate a 500 — matches on the status string AWS documents and records. Against the emulator that match never fires, so a merely-missing template is treated as an unrecognised failure: SDK-level batch helpers that classify misses as benign instead propagate them, and callers that key a resolution map by error code see an unexpected bucket. Because the HTTP status is 200 and the item is otherwise shaped correctly, the mismatch is invisible to every generic error path and only shows up as wrong business logic.

Fix: belongs in the BatchGetCollaborationAnalysisTemplate handler's error-item construction (the code that builds BatchGetCollaborationAnalysisTemplateError when an ARN does not resolve in the collaboration) — emit the HTTP-status string for the per-item failure class ("404" for not-found) rather than the internal symbolic name of the emulator's not-found condition. No other open cleanrooms issue covers this: the nearest neighbours (20261209T181751Z-cleanrooms-deletes-are-not-applied-removed-tables-associations.md and 20261216T194915Z-cleanrooms-protected-job-reads-and-collaboration-privacy-budget.md) are about state retention and dropped output members, not batch per-item error codes.

Traces: cleanrooms-analysis-template-membership-and-collaboration-views#task#11 (representative); also cleanrooms-batch-get-collaboration-analysis-template-found-and-missing#task#5 and #task#9.

## Evidence
Fixture cleanrooms-analysis-template-membership-and-collaboration-views, step task#11, operation BatchGetCollaborationAnalysisTemplate.
Expected (recorded AWS): HTTP 200, $.errors[0].code == "404".
Actual (emulator):       HTTP 200, $.errors[0].code == "RESOURCE_NOT_FOUND".
Replay detail: "$.errors[0].code: value_mismatch (expected '404', got 'RESOURCE_NOT_FOUND')"
Cluster key: service=cleanrooms|BatchGetCollaborationAnalysisTemplate|status=200->200|keys=$.errors[0].code, affected_count=3.
Same divergence at cleanrooms-batch-get-collaboration-analysis-template-found-and-missing#task#5 and #task#9.
Smithy (com.amazonaws.cleanrooms): BatchGetCollaborationAnalysisTemplateError.code -> String, @required, doc "An error code for the error."; operation http {method: POST, uri: /collaborations/{collaborationIdentifier}/batch-analysistemplates, code: 200}; modeled operation errors include ResourceNotFoundException (httpError 404) — the per-item code mirrors that status as a string.

## Steps to Reproduce
1. Replay fixture cleanrooms-analysis-template-membership-and-collaboration-views against the emulator (or cleanrooms-batch-get-collaboration-analysis-template-found-and-missing).
2. Run up to step task#11: POST /collaborations/{collaborationIdentifier}/batch-analysistemplates with analysisTemplateArns containing at least one analysis-template ARN that is not visible in that collaboration.
3. Observe HTTP 200 and inspect the response body's errors[0].
4. errors[0].code is "RESOURCE_NOT_FOUND"; the recorded AWS response has "404" for the same ARN.
