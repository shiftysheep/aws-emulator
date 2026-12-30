Issue-Source: trace-sweep-divergence
Issue-Trace: sso-admin-account-assignment-principal-id-length
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sso-admin-account-assignment-principal-id-length sso-admin-permission-set-attachment-and-status-validation sso-admin-permission-set-policy-operations-validation
Issue-Shape-Id: com.amazonaws.ssoadmin#SWBExternalService
Issue-Key: sso-admin|CreateAccountAssignment|4xx->4xx|$.Message
Issue-Key: sso-admin|CreateAccountAssignment|4xx->4xx|$.__type
Issue-Key: sso-admin|AttachManagedPolicyToPermissionSet|4xx->4xx|$.Message
Issue-Key: sso-admin|AttachManagedPolicyToPermissionSet|4xx->4xx|$.__type
Issue-Key: sso-admin|DeleteInlinePolicyFromPermissionSet|4xx->4xx|$.Message
Issue-Key: sso-admin|DeleteInlinePolicyFromPermissionSet|4xx->4xx|$.__type
Issue-Key: sso-admin|ListCustomerManagedPolicyReferencesInPermissionSet|4xx->4xx|$.Message
Issue-Key: sso-admin|ListCustomerManagedPolicyReferencesInPermissionSet|4xx->4xx|$.__type
Issue-Key: sso-admin|DetachCustomerManagedPolicyReferenceFromPermissionSet|4xx->4xx|$.Message
Issue-Key: sso-admin|DetachCustomerManagedPolicyReferenceFromPermissionSet|4xx->4xx|$.__type
Issue-Key: sso-admin|DetachManagedPolicyFromPermissionSet|4xx->4xx|$.Message
Issue-Key: sso-admin|DetachManagedPolicyFromPermissionSet|4xx->4xx|$.__type
Issue-Key: sso-admin|DescribePermissionSet|4xx->4xx|$.Message
Issue-Key: sso-admin|DescribePermissionSet|4xx->4xx|$.__type
Issue-Key: sso-admin|UpdatePermissionSet|4xx->4xx|$.Message
Issue-Key: sso-admin|UpdatePermissionSet|4xx->4xx|$.__type
Issue-Key: sso-admin|ListManagedPoliciesInPermissionSet|4xx->4xx|$.Message
Issue-Key: sso-admin|ListManagedPoliciesInPermissionSet|4xx->4xx|$.__type
Issue-Key: sso-admin|ListAccountAssignmentCreationStatus|4xx->4xx|$.Message
Issue-Key: sso-admin|ListAccountAssignmentCreationStatus|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.ssoadmin#SWBExternalService
Issue-Trace-Services: com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: 30a91ed268d3f709d49de21b35bec091b3d36ad0

# sso-admin refuses an absent instance as ResourceNotFoundException instead of AccessDeniedException

> _Note: this issue was identified against the code base at commit `30a91ed268d3f709d49de21b35bec091b3d36ad0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccountAssignment

## Description
10 causes. Every sso-admin operation that takes an `instanceArn` naming an IAM Identity Center instance that does not exist in the account answers with the WRONG error class. AWS treats an unresolvable instance ARN as an authorization outcome, not a lookup outcome, and refuses with AccessDeniedException; this emulator refuses with ResourceNotFoundException and a sentence of its own.

The shared shape of all ten causes:

AWS: Smithy (com.amazonaws.ssoadmin, awsJson1_1, sdkId "SSO Admin") binds AccessDeniedException to every one of these operations. For an instance ARN that resolves to nothing, the recorded responses carry `__type` = `AccessDeniedException` at HTTP 400 and one of two message forms.
  Long form — fixed text, with the caller principal ARN, the IAM action name and the instance ARN taken from the request and the caller identity:
    "User: <callerPrincipalArn> is not authorized to perform: sso:<ActionName> on resource: <instanceArn> because the resource does not exist in this Region, no resource-based policies allow access, or a resource-based policy explicitly denies access because no resource-based policy allows the sso:<ActionName> action"
  Short form — fixed text "User: " + " is not authorized to perform: sso:", with the caller principal ARN and the action name as its only variable parts:
    "User: <callerPrincipalArn> is not authorized to perform: sso:<ActionName>"
  The principal ARN, the instance ARN and the action name are REQUEST/identity-derived values that fill the template; they are not part of it.

Emulator: every one of these operations answers `__type` = `ResourceNotFoundException` with the invented message "No IAM Identity Center instance <instanceArn> exists in this account". No part of that sentence is AWS wording.

Why: a client cannot distinguish "you are not entitled to this instance" from "this instance is gone". SDK retry/error classification keys off the error code: AccessDeniedException is a terminal permission fault a caller surfaces to an operator, ResourceNotFoundException is a resource fault callers routinely treat as "create it and retry". Any caller that branches on the error shape of a bad instance ARN takes the wrong branch, and permission-probing code (the standard way to detect that Identity Center is not enabled for the account) reads the account as empty rather than unauthorized.

Fix: the shared instance-resolution guard the sso-admin operation handlers call before they touch state. It must raise AccessDeniedException (serialized at HTTP 400, with the message templates above, choosing the long form for the operations that AWS reports a resource clause for) instead of ResourceNotFoundException, for every operation below.

Cause 1 of 10: CreateAccountAssignment — long form, action sso:CreateAccountAssignment. Fixture sso-admin-account-assignment-principal-id-length, step task#2.
Cause 2 of 10: AttachManagedPolicyToPermissionSet — long form, action sso:AttachManagedPolicyToPermissionSet. Fixture sso-admin-permission-set-attachment-and-status-validation, step task#2.
Cause 3 of 10: DeleteInlinePolicyFromPermissionSet — long form, action sso:DeleteInlinePolicyFromPermissionSet. Fixture sso-admin-permission-set-attachment-and-status-validation, step task#4.
Cause 4 of 10: ListCustomerManagedPolicyReferencesInPermissionSet — short form, action sso:ListCustomerManagedPolicyReferencesInPermissionSet. Fixture sso-admin-permission-set-attachment-and-status-validation, step task#6.
Cause 5 of 10: DetachCustomerManagedPolicyReferenceFromPermissionSet — short form, action sso:DetachCustomerManagedPolicyReferenceFromPermissionSet. Fixture sso-admin-permission-set-attachment-and-status-validation, step task#10.
Cause 6 of 10: DetachManagedPolicyFromPermissionSet — long form, action sso:DetachManagedPolicyFromPermissionSet. Fixture sso-admin-permission-set-attachment-and-status-validation, step task#12.
Cause 7 of 10: DescribePermissionSet — long form, action sso:DescribePermissionSet. Fixture sso-admin-permission-set-policy-operations-validation, step task#2.
Cause 8 of 10: UpdatePermissionSet — short form, action sso:UpdatePermissionSet. Fixture sso-admin-permission-set-policy-operations-validation, step task#4.
Cause 9 of 10: ListManagedPoliciesInPermissionSet — long form, action sso:ListManagedPoliciesInPermissionSet. Fixture sso-admin-permission-set-policy-operations-validation, step task#6.
Cause 10 of 10: ListAccountAssignmentCreationStatus — short form, action sso:ListAccountAssignmentCreationStatus. Fixture sso-admin-permission-set-policy-operations-validation, step task#8.

Three further operations of the same family (AttachCustomerManagedPolicyReferenceToPermissionSet, PutPermissionsBoundaryToPermissionSet, ListAccountsForProvisionedPermissionSet) plus the HTTP status this error class is served at are carried by the companion issue "sso-admin authorization refusals lose precedence to pagination and carry 403"; no open issue covered either before this sweep.

## Evidence
Replay verdict `mismatch` on all ten clusters, expected_status 400 / actual_status 400, diverging keys `$.__type` and `$.Message`.

Representative (CreateAccountAssignment, sso-admin-account-assignment-principal-id-length#task#2):
  $.__type: expected 'AccessDeniedException', got 'ResourceNotFoundException'
  $.Message: expected 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: sso:CreateAccountAssignment on resource: arn:aws:sso:::instance/ssoins-0000000000000000 because the resource does not exist in this Region, no resource-based policies allow access, or a resource-based policy explicitly denies access because no resource-based policy allows the sso:CreateAccountAssignment action'
                 got 'No IAM Identity Center instance arn:aws:sso:::instance/ssoins-0000000000000000 exists in this account'

Short-form representative (UpdatePermissionSet, sso-admin-permission-set-policy-operations-validation#task#4):
  $.Message: expected 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: sso:UpdatePermissionSet'
                 got 'No IAM Identity Center instance arn:aws:sso:::instance/ssoins-0000000000000000 exists in this account'

The principal ARN (arn:aws:iam::000000000000:user/emulator) and instance ARN (arn:aws:sso:::instance/ssoins-0000000000000000) shown above are this environment's values filling the template; the requirement is the fixed text and the substitution of the caller's principal, the operation's sso: action name and the request's instanceArn.

## Steps to Reproduce
1. Boot the emulator and point an sso-admin client at it with no IAM Identity Center instance created.
2. Call any of the ten operations above with InstanceArn=arn:aws:sso:::instance/ssoins-0000000000000000 (a syntactically valid instance ARN that resolves to nothing) and otherwise valid input.
3. Observe HTTP 400 with `__type` ResourceNotFoundException and the message "No IAM Identity Center instance <arn> exists in this account".
4. AWS and the recorded fixtures answer `__type` AccessDeniedException with the "User: ... is not authorized to perform: sso:<Action> ..." message.
5. Replay fixture sso-admin-account-assignment-principal-id-length step task#2 (and the nine fixture#step bindings in trace_ids) to confirm.
