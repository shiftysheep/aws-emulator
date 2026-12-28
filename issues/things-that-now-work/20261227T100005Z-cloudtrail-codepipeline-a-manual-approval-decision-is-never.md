Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__codepipeline.a-manual-approval-decision-is-audited-with-the-reviewer-role-not-the-pipeline
Issue-Key: cloudtrail__codepipeline.a-manual-approval-decision-is-audited-with-the-reviewer-role-not-the-pipeline|_await_approval_token#19|Timeout|time.sleep(_POLL_INTERVAL_S)
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 6c8816ffbb935e75796a2d5388980c12514f78f2

# cloudtrail__codepipeline: a manual-approval decision is never audited — the check never observes a PutApprovalResult event and times out

> _Note: this issue was identified against the code base at commit `6c8816ffbb935e75796a2d5388980c12514f78f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutApprovalResult

## Description
This issue carries ONE net-new root cause under the `cloudtrail__codepipeline` heading, grounded in the failing check in trace_ids. The replay marked it neither ALREADY FILED nor OWNED.

Cause 1 of 1: a manual-approval decision never produces the CloudTrail management event that attributes it to the reviewer's identity, so the check times out after 60.0 s with no verdict.
AWS: Smithy (codepipeline-2015-07-09): PutApprovalResult(pipelineName, stageName, actionName, result, token @pattern uuid) returns approvedAt and is a management event: CloudTrail LookupEvents/the delivered trail record it with eventSource 'codepipeline.amazonaws.com', eventName 'PutApprovalResult', the requestParameters naming the pipeline/stage/action, and userIdentity describing the caller that submitted the decision — the reviewer's role — NOT the pipeline's own service role.
Emulator: no such event is ever observed; the check is cut off after 60.0 s with no response recorded. In this same replay no pipeline ever reaches an approval state at all: every S3-source execution ends 'Failed' at the Source action with errorDetails.code 'RevisionUnavailable' and the message "the source object s3://<bucket>/<key> could not be read: AuthorizationHeaderMalformed: The authorization header is malformed; the region '<signed region>' is wrong; expecting '<endpoint region>'", and every approval check reports 'timed out waiting for the approval token ...; last read {}'. So there is no approval decision for CloudTrail to audit. Hypothesis: the S3 request-authentication path validates the credential-scope region against a hard-wired/default us-east-1 instead of the region the emulator serves; whether the CloudTrail side records PutApprovalResult with the correct userIdentity once an approval happens is untested by this run.
Why: an auditor cannot tell who approved a release — the decision is attributed to nobody because no event is emitted at all — and an approval-gated pipeline cannot be audited end to end.
Fix: the CodePipeline source-action S3 read / the S3 SigV4 credential-scope region validation (so a pipeline can reach its approval stage), then the CloudTrail event emission for PutApprovalResult and the userIdentity it records (the calling principal, not the pipeline role).
Traces: the check id in trace_ids. This check carries no captured response beyond the timeout; it is grounded in the timeout itself.

## Evidence
cloudtrail__codepipeline.a-manual-approval-decision-is-audited-with-the-reviewer-role-not-the-pipeline: Check timed out after 60.0s — no CloudTrail event with eventName 'PutApprovalResult' was ever observed. Expected one management event with eventSource 'codepipeline.amazonaws.com', eventName 'PutApprovalResult' and userIdentity naming the reviewer's assumed role. Corroborating evidence from the same replay: codepipeline.approval-summary-longer-than-512-characters-rejected — AssertionError: timed out waiting for the approval token of the Review stage; last read {}; codepipeline.approval-gate-withholds-the-artifact-until-it-is-approved — the control execution ends 'Failed' with statusSummary "action Source in stage Source failed: the source object s3://<bucket>/source.zip could not be read: AuthorizationHeaderMalformed: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'".

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids.
2. Create a pipeline with an S3 source and a Manual Approval action, start an execution and poll GetPipelineState for the approval action's latestExecution.token. AWS issues a token within seconds; the emulator reports {} indefinitely because the Source action failed.
3. Submit PutApprovalResult(pipelineName, stageName, actionName, result={summary, status: 'Approved'}, token) as a distinct reviewer role, then call CloudTrail LookupEvents filtered on EventName 'PutApprovalResult'. AWS returns one event whose userIdentity is the reviewer's role; the emulator returns none.
