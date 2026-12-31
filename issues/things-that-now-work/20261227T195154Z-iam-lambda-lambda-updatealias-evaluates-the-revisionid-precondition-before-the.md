Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__lambda.cfnuf-update-alias-to-a-missing-version-rejected
Issue-Key: iam__lambda.cfnuf-update-alias-to-a-missing-version-rejected|run#18|AssertionError|assert (code, msg) == ("ResourceNotFoundException", expected_msg), (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: eef9a6b7aa3d08eafe0adeee25cf93b381f561d0

# lambda UpdateAlias evaluates the RevisionId precondition before the target FunctionVersion exists, so a never-published version is refused 412 PreconditionFailedException instead of 404 ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `eef9a6b7aa3d08eafe0adeee25cf93b381f561d0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAlias

## Description
Cause 1 of 1: UpdateAlias decides the RevisionId precondition ahead of resolving the version the alias is to invoke, so the refusal for a version that was never published depends on whether the caller supplied a RevisionId.

AWS: UpdateAlias resolves the target FunctionVersion before it judges the optional RevisionId precondition. A FunctionVersion the function never published is refused with HTTP 404 ResourceNotFoundException and the message `Function not found: arn:aws:lambda:<region>:<account>:function:<function-name>:<version>` — identically whether RevisionId is omitted, stale (the alias has moved on since the caller read it), or current. The fixed text is `Function not found: `; the region, account, function name and version number are values taken from the request and from the caller's own account/region, never literals. The alias is left untouched (its FunctionVersion and RevisionId do not move). Smithy (com.amazonaws.lambda#UpdateAlias, PUT /2015-03-31/functions/{FunctionName}/aliases/{Name}, success 200): RevisionId is an OPTIONAL input member documented as "Only update the alias if the revision ID matches the ID that's specified"; the modelled errors include ResourceNotFoundException (httpError 404) and PreconditionFailedException (httpError 412). The precedence between the two for this request is recorded behavior: the recording shows the same ResourceNotFoundException/`Function not found: ...:<version>` answer for the no-RevisionId, the stale-RevisionId and the current-RevisionId forms of the same call.

Emulator: with no RevisionId the emulator answers the correct 404 ResourceNotFoundException `Function not found: <function arn>:<version>` (that leg of the check passes). With a RevisionId that no longer matches, the same request — same function, same alias, same never-published FunctionVersion — is answered HTTP 412 `PreconditionFailedException` with `The Revision Id provided does not match the latest Revision Id. Call the GetFunction/GetAlias API to retrieve the latest Revision Id`. The version is never looked up, so the permanent error is masked by a conditional-write error.

Why: a client relying on AWS's behavior mis-classifies a permanent failure as a concurrency conflict. Deployment and traffic-shifting tooling (CloudFormation/CDK, CodeDeploy, and any optimistic-concurrency wrapper) passes RevisionId on every UpdateAlias; AWS tells it the version does not exist (404, terminal — fail fast and surface the bad version), while the emulator tells it the revision is stale (412), whose documented remedy is "call GetAlias to retrieve the latest RevisionId" and retry. Such a client re-reads the alias and retries forever against an alias it can never update, and error-type dispatch on ResourceNotFoundException never fires. It also makes the refusal depend on an unrelated input: the same bad version is reported two different ways depending on whether the caller used the optimistic-concurrency option.

Fix: the validation ordering in the UpdateAlias handler — resolve/validate the requested FunctionVersion (and the routing-config versions) against the function's published versions BEFORE evaluating the request's RevisionId precondition over the alias. The handler's own doc comment states the opposite ordering as intentional ("The precondition is decided as soon as the alias it is a conditional over has been resolved, ahead of every judgement of what the request itself carries"), so the comment has to move with the code.

Traces: iam__lambda.cfnuf-update-alias-to-a-missing-version-rejected (the stale-RevisionId leg; the current-RevisionId leg of the same loop is never reached because the stale leg asserts first). No open issue carries this check: the nearest lambda-alias issues (20261226T192230Z-lambda-reopens-lambda-control-plane-8-causes-still-diverge.md, 20261218T091530Z-lambda-a-weighted-alias-accepted-with-additionalversionweights-routes-every.md, 20261025T022656Z-lambda-six-further-causes-aws-lambda-capacityprovider-unknown.md) are about oversize refusals, DLQ-pairing wording and weighted routing, not about version-vs-precondition ordering.

## Evidence
From this replay of simparity-behavioral-aws-v1, check iam__lambda.cfnuf-update-alias-to-a-missing-version-rejected (verdict: mismatch; not marked ALREADY FILED and not OWNED):

  AssertionError: UpdateAlias to version 593 with a stale RevisionId was answered 'PreconditionFailedException': 'The Revision Id provided does not match the latest Revision Id. Call the GetFunction/GetAlias API to retrieve the latest Revision Id'

Expected (and what the same call WITHOUT RevisionId already produces in this emulator): ('ResourceNotFoundException', 'Function not found: arn:aws:lambda:<region>:<account>:function:<function-name>:593') with HTTP 404, and GetAlias still reporting the alias at version 2 with its unchanged RevisionId.

Fixed vs variable: the HTTP status (404), the error code (ResourceNotFoundException) and the fixed text `Function not found: ` are the requirement. The function name, the region, the account id, the version number 593 and the revision ids in these lines are values from the request and from emulator state that merely fill the template.

Source confirmation in the checkout: services/service-com-amazonaws-lambda-awsgirapiservice/src/ops/update_alias.rs lines 288-313 return PreconditionFailedException on a RevisionId mismatch, and only afterwards (lines 315-324) does `record.config_of(requested)` produce the `Function not found: <versioned arn>` 404 for an unresolvable FunctionVersion.

## Steps to Reproduce
1. CreateFunction (zip package, python3.11) and wait for State=Active; PublishVersion -> version "1"; CreateAlias(Name="LATEST", FunctionVersion="1").
2. GetAlias and keep its RevisionId (call it R1).
3. UpdateAlias(FunctionName=<fn>, Name="LATEST", FunctionVersion="593") with NO RevisionId — AWS and the emulator both answer 404 ResourceNotFoundException `Function not found: arn:aws:lambda:<region>:<account>:function:<fn>:593`.
4. UpdateFunctionConfiguration(Description=...) then PublishVersion -> "2"; UpdateAlias(Name="LATEST", FunctionVersion="2") so the alias's RevisionId advances past R1 (call the new one R2).
5. UpdateAlias(FunctionName=<fn>, Name="LATEST", FunctionVersion="593", RevisionId=R1) — AWS: 404 ResourceNotFoundException `Function not found: ...:593`. Emulator: 412 PreconditionFailedException `The Revision Id provided does not match the latest Revision Id. Call the GetFunction/GetAlias API to retrieve the latest Revision Id`.
6. Repeat step 5 with RevisionId=R2 (the CURRENT revision) — AWS: the same 404 ResourceNotFoundException. In both cases GetAlias must still report FunctionVersion "2" and RevisionId R2.
