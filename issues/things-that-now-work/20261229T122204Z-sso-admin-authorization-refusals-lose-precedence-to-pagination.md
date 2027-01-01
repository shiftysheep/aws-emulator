Issue-Source: trace-sweep-divergence
Issue-Trace: sso-admin-permission-set-policy-operations-validation
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sso-admin-permission-set-policy-operations-validation sso-admin-permissions-boundary-managed-policy-arn-length sso-admin-provisioned-accounts-status-filter-enum sso-admin-permission-set-attachment-and-status-validation list-account-assignment-creation-status-next-token-pattern sso-admin-list-applications-filter-account-length-bounds sso-admin-update-application-name-whitespace-and-unicode-kept
Issue-Shape-Id: com.amazonaws.ssoadmin#SWBExternalService
Issue-Key: sso-admin|AttachCustomerManagedPolicyReferenceToPermissionSet|4xx->4xx|$.Message
Issue-Key: sso-admin|AttachCustomerManagedPolicyReferenceToPermissionSet|4xx->4xx|$.__type
Issue-Key: sso-admin|PutPermissionsBoundaryToPermissionSet|4xx->4xx|$.Message
Issue-Key: sso-admin|PutPermissionsBoundaryToPermissionSet|4xx->4xx|$.__type
Issue-Key: sso-admin|ListAccountsForProvisionedPermissionSet|4xx->4xx|$.Message
Issue-Key: sso-admin|ListAccountsForProvisionedPermissionSet|4xx->4xx|$.__type
Issue-Key: sso-admin|ListAccountAssignmentDeletionStatus|4xx->4xx|$.Message
Issue-Key: sso-admin|ListAccountAssignmentDeletionStatus|4xx->4xx|$.__type
Issue-Key: sso-admin|DescribeInstance|4xx->4xx|status
Issue-Related: 20261229T122204Z-sso-admin-refuses-an-absent-instance-as-resourcenotfoundexception.md
Issue-Finder-Service: com.amazonaws.ssoadmin#SWBExternalService
Issue-Trace-Services: com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: 30a91ed268d3f709d49de21b35bec091b3d36ad0

# sso-admin authorization refusals lose precedence to pagination and carry 403

> _Note: this issue was identified against the code base at commit `30a91ed268d3f709d49de21b35bec091b3d36ad0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachCustomerManagedPolicyReferenceToPermissionSet

## Description
6 causes. Companion to "sso-admin refuses an absent instance as ResourceNotFoundException instead of AccessDeniedException": the remaining three operations of that family, plus two refusal-PRECEDENCE defects and one wrong HTTP status for the AccessDeniedException class itself. No open issue covered any of them before this sweep.

Cause 1 of 6: AttachCustomerManagedPolicyReferenceToPermissionSet on an instance ARN that resolves to nothing.
  AWS: recorded response is `__type` AccessDeniedException at HTTP 400 with the short message form — fixed text "User: " + " is not authorized to perform: sso:", variable parts the caller principal ARN and the action name: "User: <callerPrincipalArn> is not authorized to perform: sso:AttachCustomerManagedPolicyReferenceToPermissionSet". Smithy binds AccessDeniedException to this operation.
  Emulator: `__type` ResourceNotFoundException, message "No IAM Identity Center instance <instanceArn> exists in this account".
  Why: see Cause 2's rationale — a caller branching on the error code of an unresolvable instance ARN takes the resource-fault branch instead of the permission branch.
  Fix: the shared instance-resolution guard in the sso-admin operation handlers.
  Traces: fixture sso-admin-permission-set-policy-operations-validation, step task#10.

Cause 2 of 6: PutPermissionsBoundaryToPermissionSet on an instance ARN that resolves to nothing.
  AWS: `__type` AccessDeniedException at HTTP 400, short form, "User: <callerPrincipalArn> is not authorized to perform: sso:PutPermissionsBoundaryToPermissionSet".
  Emulator: `__type` ResourceNotFoundException, "No IAM Identity Center instance <instanceArn> exists in this account".
  Why: SDK error classification keys off the error code; AccessDeniedException is a terminal permission fault, ResourceNotFoundException is routinely treated as "create it and retry", so a client loops or mis-reports.
  Fix: the shared instance-resolution guard in the sso-admin operation handlers.
  Traces: fixture sso-admin-permissions-boundary-managed-policy-arn-length, step task#2.

Cause 3 of 6: ListAccountsForProvisionedPermissionSet on an instance ARN that resolves to nothing.
  AWS: `__type` AccessDeniedException at HTTP 400, long form — fixed text with the resource clause, variable parts the caller principal ARN, the instance ARN and the action name: "User: <callerPrincipalArn> is not authorized to perform: sso:ListAccountsForProvisionedPermissionSet on resource: <instanceArn> because the resource does not exist in this Region, no resource-based policies allow access, or a resource-based policy explicitly denies access because no resource-based policy allows the sso:ListAccountsForProvisionedPermissionSet action".
  Emulator: `__type` ResourceNotFoundException, "No IAM Identity Center instance <instanceArn> exists in this account".
  Why: as above.
  Fix: the shared instance-resolution guard in the sso-admin operation handlers.
  Traces: fixture sso-admin-provisioned-accounts-status-filter-enum, step task#2.

Cause 4 of 6: ListAccountAssignmentDeletionStatus decides a NextToken syntax refusal BEFORE the authorization refusal.
  AWS: when the request carries both an unresolvable instance ARN and a NextToken this service did not issue, the recorded response is the AUTHORIZATION refusal — `__type` AccessDeniedException at HTTP 400, "User: <callerPrincipalArn> is not authorized to perform: sso:ListAccountAssignmentDeletionStatus". The authorization decision outranks pagination-token validation.
  Emulator: `__type` ValidationException with the message "NextToken is not a pagination token issued by this service for this enumeration" — it validates the cursor first and never reaches the instance/authorization decision.
  Why: a caller that retries after re-minting its page cursor still gets a refusal and never learns the real cause, and a caller probing entitlement sees a validation fault instead of a permission fault.
  Fix: the refusal-ordering in the ListAccountAssignmentDeletionStatus handler — run the instance/authorization guard before the NextToken codec.
  Traces: fixture sso-admin-permission-set-attachment-and-status-validation, step task#8.

Cause 5 of 6: ListAccountAssignmentCreationStatus decides a NextToken syntax refusal BEFORE the account-instance refusal.
  AWS: for this request against an account instance of IAM Identity Center, the recorded refusal at HTTP 400 carries the fixed sentence, which has no variable part at all: "This operation is not supported for account instances of IAM Identity Center."
  Emulator: HTTP 400 with "NextToken is not a pagination token issued by this service for this enumeration" — again the cursor check wins.
  Why: the client is told its pagination state is corrupt when the real answer is that the operation is unavailable for this instance type, so it retries from page one forever instead of giving up.
  Fix: the refusal-ordering in the ListAccountAssignmentCreationStatus handler — the account-instance capability check must precede NextToken validation.
  Traces: fixture list-account-assignment-creation-status-next-token-pattern, step task#4.

Cause 6 of 6: AccessDeniedException is serialized at HTTP 403 where sso-admin serves it at HTTP 400.
  AWS: Smithy models AccessDeniedException with `@httpError 403`, but the recorded sso-admin responses serve this error class at HTTP 400 (DescribeInstance refusal body matched the recording exactly — only the status line diverged). Recorded behavior for this service therefore pins the status at 400 for AccessDeniedException.
  Emulator: HTTP 403.
  Why: a client that routes on status (proxy/gateway rules, retry policies that treat 403 as non-retryable-auth vs 400 as malformed-request) classifies the response differently from a real sso-admin endpoint, even though the body is right.
  Fix: the sso-admin error serializer's status mapping for AccessDeniedException (service-level status override, not the generic modeled @httpError).
  Traces: fixture sso-admin-list-applications-filter-account-length-bounds, step teardown#7 (same cluster also covers sso-admin-update-application-name-whitespace-and-unicode-kept#teardown#10).

## Evidence
All six clusters replayed with verdict `mismatch`.

Cause 1 (sso-admin-permission-set-policy-operations-validation#task#10), expected 400/actual 400:
  $.__type: expected 'AccessDeniedException', got 'ResourceNotFoundException'
  $.Message: expected 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: sso:AttachCustomerManagedPolicyReferenceToPermissionSet', got 'No IAM Identity Center instance arn:aws:sso:::instance/ssoins-0000000000000000 exists in this account'

Cause 2 (sso-admin-permissions-boundary-managed-policy-arn-length#task#2): same two keys, action sso:PutPermissionsBoundaryToPermissionSet.

Cause 3 (sso-admin-provisioned-accounts-status-filter-enum#task#2): same two keys, long-form message for sso:ListAccountsForProvisionedPermissionSet.

Cause 4 (sso-admin-permission-set-attachment-and-status-validation#task#8), expected 400/actual 400:
  $.__type: expected 'AccessDeniedException', got 'ValidationException'
  $.Message: expected 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: sso:ListAccountAssignmentDeletionStatus', got 'NextToken is not a pagination token issued by this service for this enumeration'

Cause 5 (list-account-assignment-creation-status-next-token-pattern#task#4), expected 400/actual 400:
  $.Message: expected 'This operation is not supported for account instances of IAM Identity Center.', got 'NextToken is not a pagination token issued by this service for this enumeration'
  (cluster also covers sso-admin-permission-set-policy-operations-validation#task#9)

Cause 6 (sso-admin-list-applications-filter-account-length-bounds#teardown#7), DescribeInstance:
  status: expected 400, got 403 — the only diverging key is `status`; the response body matched the recording.

Principal and instance ARNs quoted above are this environment's values filling the message template.

## Steps to Reproduce
1. Boot the emulator with no IAM Identity Center instance created.
2. Causes 1-3: call AttachCustomerManagedPolicyReferenceToPermissionSet / PutPermissionsBoundaryToPermissionSet / ListAccountsForProvisionedPermissionSet with InstanceArn=arn:aws:sso:::instance/ssoins-0000000000000000; observe ResourceNotFoundException instead of AccessDeniedException.
3. Cause 4/5: call ListAccountAssignmentDeletionStatus / ListAccountAssignmentCreationStatus with that same unresolvable InstanceArn AND a NextToken this emulator never issued; observe the NextToken ValidationException instead of the authorization / account-instance refusal.
4. Cause 6: trigger any sso-admin AccessDeniedException (e.g. DescribeInstance in the teardown of sso-admin-list-applications-filter-account-length-bounds) and observe HTTP 403 where the recording serves HTTP 400 with the identical body.
5. Replay fixture sso-admin-permission-set-policy-operations-validation step task#10 plus the five fixture#step bindings in trace_ids.
