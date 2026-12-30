Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__iam.list-foundation-models-after-identity-policy-removed-rejected
Issue-Key: bedrock__iam.list-foundation-models-after-identity-policy-removed-rejected|run#14|AssertionError|assert (code, message) == (
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 95575a83040054b9aaf991f1bdac476cfbb5d186

# The Bedrock AccessDeniedException for ListFoundationModels adds an "on resource: ...foundation-model/*" clause AWS does not emit for the catalog read

> _Note: this issue was identified against the code base at commit `95575a83040054b9aaf991f1bdac476cfbb5d186`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFoundationModels

## Description
Cause 1 of 1: when a caller's identity policy does not allow bedrock:ListFoundationModels, Bedrock does refuse the catalog read, but the refusal message carries an extra `on resource: <arn>` clause that AWS's message for this action does not contain.

AWS: ListFoundationModels is refused with HTTP 403 and error code AccessDeniedException (Smithy: ListFoundationModels models AccessDeniedException @httpError 403) and the message `User: <caller-arn> is not authorized to perform: bedrock:ListFoundationModels because no identity-based policy allows the bedrock:ListFoundationModels action`. The fixed text is `User: ` / ` is not authorized to perform: ` / ` because no identity-based policy allows the ` / ` action`; the variable parts are the caller's ARN (here the assumed-role session ARN from STS) and the action name — and, for this action, there is no `on resource:` clause at all, because the catalog read is not evaluated against a resource ARN. Recorded behavior only for the absence of the clause; the code and status are modeled.
Emulator: the code (AccessDeniedException) and status are right, but the message is `User: <session-arn> is not authorized to perform: bedrock:ListFoundationModels on resource: arn:aws:bedrock:<region>:<account>:foundation-model/* because no identity-based policy allows the bedrock:ListFoundationModels action` — an `on resource:` clause naming a synthesised account-scoped `foundation-model/*` ARN is inserted between the action and the `because` clause. (That ARN is also not the form the catalog uses: foundation-model ARNs carry an empty account field.)
Why: a client or test that matches the denial text — the standard way an IAM-denial assertion is written, since only the message says which action and resource were evaluated — sees a sentence that never occurs in AWS, and the invented resource ARN misleads an operator into scoping an allow statement to a resource that this action does not take.
Fix: the authorization-denial message construction for the bedrock ListFoundationModels handler (omit the resource clause for actions evaluated without a resource).
Traces: bedrock__iam.list-foundation-models-after-identity-policy-removed-rejected.

## Evidence
Setup: a role trusting the account root with an inline policy allowing bedrock:ListFoundationModels on *, assumed via sts:AssumeRole with session name 'catalog-reader'; the session lists models successfully, then the inline policy is deleted.
Expected (AWS): the next ListFoundationModels -> ('AccessDeniedException', "User: arn:aws:sts::<account>:assumed-role/<role>/catalog-reader is not authorized to perform: bedrock:ListFoundationModels because no identity-based policy allows the bedrock:ListFoundationModels action").
Actual (emulator): ('AccessDeniedException', 'User: arn:aws:sts::000000000000:assumed-role/sim2real-xsvc-fmcat-e91528bf9651/catalog-reader is not authorized to perform: bedrock:ListFoundationModels on resource: arn:aws:bedrock:us-west-2:000000000000:foundation-model/* because no identity-based policy allows the bedrock:ListFoundationModels action').
The account id, Region and generated role name are this run's values; the divergence is the inserted ` on resource: ...foundation-model/*` clause.
Check assertion: AssertionError: the session without its policy got 'AccessDeniedException': '<the message above>' (check_bedrock__iam_list_foundation_models_after_identity_policy_removed_rejected.py line 164).

## Steps to Reproduce
1. iam:CreateRole with a trust policy allowing sts:AssumeRole to arn:aws:iam::<account>:root; put an inline policy allowing bedrock:ListFoundationModels on "*".
2. sts:AssumeRole with RoleSessionName 'catalog-reader' and build a bedrock client on the returned credentials; call ListFoundationModels (it succeeds).
3. iam:DeleteRolePolicy to remove the allow statement.
4. Call ListFoundationModels again with the same session and read Error.Message: the emulator inserts ' on resource: arn:aws:bedrock:<region>:<account>:foundation-model/*' that AWS's message for this action does not contain.
