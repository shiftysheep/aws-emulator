Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr__iam.add-job-flow-steps-allow-scoped-to-another-cluster-denied emr__iam.add-job-flow-steps-execution-role-outside-condition-denied emr__iam.create-studio-with-tags-without-add-tags-permission-rejected emr__iam.create-studio-without-pass-role-on-service-role-rejected emr__iam.delete-studio-arn-scoped-deny-rejected emr__iam.get-cluster-session-credentials-denied-runtime-role-explicitly-denied
Issue-Key: emr__iam.add-job-flow-steps-allow-scoped-to-another-cluster-denied|run#28|AssertionError|assert got == ("AccessDeniedException",
Issue-Key: emr__iam.add-job-flow-steps-execution-role-outside-condition-denied|run#22|AssertionError|assert got == denied, f"a runtime role outside the condition must be denied, got {got!r}"
Issue-Key: emr__iam.create-studio-with-tags-without-add-tags-permission-rejected|run#43|AssertionError|assert accepted is None, f"tagged CreateStudio without AddTags was accepted: {accepted!r}"
Issue-Key: emr__iam.create-studio-without-pass-role-on-service-role-rejected|run#43|AssertionError|assert accepted is None, f"CreateStudio without iam:PassRole was accepted: {accepted!r}"
Issue-Key: emr__iam.delete-studio-arn-scoped-deny-rejected|run#35|AssertionError|assert ok is None, f"DeleteStudio of the studio the Deny names was accepted: {ok!r}"
Issue-Key: emr__iam.get-cluster-session-credentials-denied-runtime-role-explicitly-denied|_past_authorization#19|Timeout|time.sleep(min(2 ** attempt, 20))
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# EMR serves AddJobFlowSteps and Studio operations without IAM authorization

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddJobFlowSteps, CreateStudio, DeleteStudio, GetClusterSessionCredentials

## Description
Cause 1 of 3: AddJobFlowSteps is not authorized against the cluster ARN, so a request outside the Allow (or outside its runtime-role condition) falls through to the service's lookup.
AWS: recorded behavior only — IAM authorization is not in the Smithy model. AWS evaluates elasticmapreduce:AddJobFlowSteps against arn:aws:elasticmapreduce:<region>:<account>:cluster/<job-flow-id> (and the elasticmapreduce:ExecutionRoleArn condition key) BEFORE resolving the cluster, and refuses with AccessDeniedException 'User: <caller-arn> is not authorized to perform: elasticmapreduce:AddJobFlowSteps on resource: <cluster-arn> because no identity-based policy allows the elasticmapreduce:AddJobFlowSteps action' — fixed text with the caller, the action and the cluster ARN built from the request's JobFlowId. Only an authorized request reaches the service and may answer ValidationException 'Specified job flow ID not valid.'
Emulator: both requests answer ('ValidationException', 'Specified job flow ID not valid.'), i.e. the authorization decision never happens and a denial is reported as a bad id.
Why: a client cannot tell 'not permitted' from 'no such cluster'; cluster-scoped and runtime-role-scoped grants are inert.
Fix: the AddJobFlowSteps handler's authorization step, before the job-flow lookup.
Traces: emr__iam.add-job-flow-steps-allow-scoped-to-another-cluster-denied, emr__iam.add-job-flow-steps-execution-role-outside-condition-denied.

Cause 2 of 3: EMR Studio operations ignore IAM entirely — tag-on-create without elasticmapreduce:AddTags, CreateStudio without iam:PassRole on the service role, and DeleteStudio under an explicit Deny are all accepted.
AWS: recorded behavior only. Tag-on-create requires the tagging action as well as the create; passing a studio service/user role requires iam:PassRole on it; an explicit Deny naming the studio ARN overrides any Allow. Each of those is refused with AccessDeniedException naming the caller, the refused action and the studio/role ARN from the request, and the studio is not created or deleted.
Emulator: each call returns 200 — CreateStudio answers StudioId/Url, DeleteStudio answers an empty body.
Why: the studio least-privilege model does not exist: any caller that can reach EMR can create studios on any role and delete studios an explicit Deny protects.
Fix: the authorization step of the EMR studio handlers (CreateStudio, DeleteStudio and their siblings).
Traces: emr__iam.create-studio-with-tags-without-add-tags-permission-rejected, emr__iam.create-studio-without-pass-role-on-service-role-rejected, emr__iam.delete-studio-arn-scoped-deny-rejected.

Cause 3 of 3: GetClusterSessionCredentials with an explicitly denied runtime role never settles — the check exhausted its 60s budget with no graded answer from the emulator.
AWS: recorded behavior only. The call is refused promptly with AccessDeniedException naming elasticmapreduce:GetClusterSessionCredentials and the runtime role the Deny names.
Emulator: no answer was recorded within the budget (reported as 'Check timed out after 60.0s'); the response that AWS returns immediately is not observable.
Why: a client blocks instead of receiving a refusal.
Fix: the GetClusterSessionCredentials handler — it must reach a terminal answer (and that answer must be the IAM refusal).
Traces: emr__iam.get-cluster-session-credentials-denied-runtime-role-explicitly-denied.

## Evidence
Cause 1: "a cluster outside the Allow's resource must be denied, got ('ValidationException', 'Specified job flow ID not valid.')" and "a runtime role outside the condition must be denied, got ('ValidationException', 'Specified job flow ID not valid.')".
Cause 2: "tagged CreateStudio without AddTags was accepted: {'StudioId': 'es-...', 'Url': 'https://es-....emrstudio-prod.<region>.amazonaws.com'}"; "CreateStudio without iam:PassRole was accepted: {...}"; "DeleteStudio of the studio the Deny names was accepted: {... 200 ...}".
Cause 3: 'Error: Check timed out after 60.0s'.

## Steps to Reproduce
Cause 1: grant elasticmapreduce:AddJobFlowSteps on one cluster ARN and call it for another job-flow id.
Cause 2: call CreateStudio with Tags but without elasticmapreduce:AddTags; call CreateStudio without iam:PassRole on the ServiceRole; call DeleteStudio under an explicit Deny naming the studio ARN.
Cause 3: call GetClusterSessionCredentials with a runtime role an explicit Deny names.
