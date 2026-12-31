Issue-Source: trace-sweep-divergence
Issue-Trace: sso-admin-account-assignment-principal-id-length
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sso-admin-account-assignment-principal-id-length sso-admin-list-account-assignments-for-principal-account-id-length sso-admin-list-applications-filter-account-length-bounds sso-admin-put-inline-policy-over-length-refused sso-admin-trusted-token-issuer-arn-length-bounds-rejected sso-admin-attach-customer-managed-policy-path-off-pattern-refused sso-admin-create-instance-name-length sso-admin-provisioned-accounts-status-filter-enum
Issue-Shape-Id: com.amazonaws.ssoadmin#SWBExternalService
Issue-Key: sso-admin|ListAccountAssignmentsForPrincipal|4xx->4xx|$.Message
Issue-Key: sso-admin|ListApplications|4xx->4xx|$.Message
Issue-Key: sso-admin|PutInlinePolicyToPermissionSet|4xx->4xx|$.Message
Issue-Key: sso-admin|DeleteTrustedTokenIssuer|4xx->4xx|$.Message
Issue-Key: sso-admin|CreateInstance|4xx->4xx|$.Message
Issue-Related: 20261229T122204Z-sso-admin-authorization-refusals-lose-precedence-to-pagination.md
Issue-Related: 20261229T122204Z-sso-admin-refuses-an-absent-instance-as-resourcenotfoundexception.md
Issue-Finder-Service: com.amazonaws.ssoadmin#SWBExternalService
Issue-Trace-Services: com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: 30a91ed268d3f709d49de21b35bec091b3d36ad0

# sso-admin ValidationException emits clauses AWS omits and orders them wrongly

> _Note: this issue was identified against the code base at commit `30a91ed268d3f709d49de21b35bec091b3d36ad0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccountAssignment

## Description
8 causes, one defect family: the sso-admin input validator builds the ValidationException `Message` from the wrong SET of constraint clauses and in the wrong ORDER. The status (400) and error code (ValidationException) are right in every case; only the message diverges, and an error message is a requirement.

AWS's clause template (Smithy com.amazonaws.ssoadmin, awsJson1_1; the modelled @length/@pattern/enum constraints are the source of each clause) is:
  "Value of input '<memberPath>' failed to satisfy constraint: <constraint clause>"
multiple clauses joined by "; ". Fixed text: "Value of input '", "' failed to satisfy constraint: ", "Member must have length less than or equal to ", "Member must satisfy regular expression pattern: ", "Member must satisfy enum value set: ". Variable parts: the member path, the bound, the pattern and the enum value list — all taken from the request and the model.

Sub-family A (Causes 1-5): when ONE member violates its @length bound, AWS emits ONLY the length clause for that member; the emulator additionally emits a @pattern clause (and in one case a clause for a second member AWS does not report at all), and puts the extra clause FIRST.
Sub-family B (Causes 6-7): when two DIFFERENT members are violated, AWS orders the clauses by the members' declaration order in the input shape; the emulator reverses them.
Sub-family C (Cause 8): the enum value list inside an enum clause is sorted lexicographically by AWS; the emulator emits it in model-declaration order.

Cause 1 of 8: CreateAccountAssignment, over-long `principalId`.
  AWS: "Value of input 'principalId' failed to satisfy constraint: Member must have length less than or equal to 47" — the length clause alone.
  Emulator: prefixes a pattern clause for the same member ("Member must satisfy regular expression pattern: ([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-...") before the length clause.
  Why: a client that parses or displays the refusal reports a pattern problem that AWS does not report, and automated input-repair logic rewrites the value instead of shortening it.
  Fix: the sso-admin input validator's clause-selection rule — suppress the @pattern clause for a member whose @length bound is already violated.
  Traces: fixture sso-admin-account-assignment-principal-id-length, step task#3.

Cause 2 of 8: ListAccountAssignmentsForPrincipal, over-long `filter.accountId`.
  AWS: "Value of input 'filter.accountId' failed to satisfy constraint: Member must have length less than or equal to 12" only.
  Emulator: emits the \\d{12} pattern clause first, then the length clause.
  Why / Fix: as Cause 1.
  Traces: fixture sso-admin-list-account-assignments-for-principal-account-id-length, step task#5.

Cause 3 of 8: ListApplications, over-long `filter.applicationAccount`.
  AWS: "Value of input 'filter.applicationAccount' failed to satisfy constraint: Member must have length less than or equal to 12" only.
  Emulator: emits the \\d{12} pattern clause first, then the length clause.
  Why / Fix: as Cause 1.
  Traces: fixture sso-admin-list-applications-filter-account-length-bounds, step task#5.

Cause 4 of 8: DeleteTrustedTokenIssuer, over-long `trustedTokenIssuerArn`.
  AWS: "Value of input 'trustedTokenIssuerArn' failed to satisfy constraint: Member must have length less than or equal to 1224" only.
  Emulator: emits the trustedTokenIssuer ARN pattern clause first, then the length clause.
  Why / Fix: as Cause 1.
  Traces: fixture sso-admin-trusted-token-issuer-arn-length-bounds-rejected, step task#4.

Cause 5 of 8: PutInlinePolicyToPermissionSet, over-long `inlinePolicy`.
  AWS: "Value of input 'inlinePolicy' failed to satisfy constraint: Member must have length less than or equal to 32768" — the ONLY clause; AWS reports nothing about `instanceArn` for this request.
  Emulator: appends a second clause, "Value of input 'instanceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[a-z]{1,5}){0,3}:sso:::instance/(sso)?ins-[a-zA-Z0-9-.]{16}", for a member AWS accepts.
  Why: the caller is told two members are wrong when one is, and sees an instanceArn complaint for an ARN the real service accepts — it will "fix" a correct field.
  Fix: the sso-admin input validator's clause-selection rule (and the instanceArn pattern check it is applying too eagerly).
  Traces: fixture sso-admin-put-inline-policy-over-length-refused, step task#4.

Cause 6 of 8: AttachCustomerManagedPolicyReferenceToPermissionSet, off-pattern `instanceArn` AND off-pattern `customerManagedPolicyReference.path`.
  AWS: clauses in input-shape declaration order — `instanceArn` first, then `customerManagedPolicyReference.path`.
  Emulator: emits `customerManagedPolicyReference.path` first, then `instanceArn` — same two clauses, reversed.
  Why: the message is a requirement, so byte-comparing clients and golden-output tests diverge; the first clause is also what most SDK wrappers surface, so the caller is pointed at the wrong member.
  Fix: the sso-admin input validator's clause ordering — walk members in input-shape declaration order.
  Traces: fixture sso-admin-attach-customer-managed-policy-path-off-pattern-refused, step task#4.

Cause 7 of 8: CreateInstance, over-long `name` AND over-long tag key.
  AWS: `name` clause first, then `tags.1.member.key`.
  Emulator: `tags.1.member.key` first, then `name`.
  Why / Fix: as Cause 6.
  Traces: fixture sso-admin-create-instance-name-length, step task#2.

Cause 8 of 8: ListAccountsForProvisionedPermissionSet, off-enum `provisioningStatus`.
  AWS: "Value of input 'provisioningStatus' failed to satisfy constraint: Member must satisfy enum value set: [LATEST_PERMISSION_SET_NOT_PROVISIONED, LATEST_PERMISSION_SET_PROVISIONED]" — the enum members listed in lexicographic order inside the brackets.
  Emulator: lists them in model-declaration order, "[LATEST_PERMISSION_SET_PROVISIONED, LATEST_PERMISSION_SET_NOT_PROVISIONED]".
  Why: the message is a requirement and the bracketed set is the part a caller reads to learn the accepted values; it must match AWS byte for byte.
  Fix: the enum clause builder in the sso-admin input validator — sort the value set lexicographically.
  Traces: fixture sso-admin-provisioned-accounts-status-filter-enum, step task#3 (cluster also covers task#4).

No open issue covered any of these before this sweep; the closest filed analogues are in other services (e.g. the firehose and savingsplans constraint-wording issues), which do not cover sso-admin.

## Evidence
All eight clusters: verdict `mismatch`, expected_status 400 / actual_status 400, diverging key `$.Message` only.

Cause 1 (sso-admin-account-assignment-principal-id-length#task#3):
  expected "Value of input 'principalId' failed to satisfy constraint: Member must have length less than or equal to 47"
  got      "Value of input 'principalId' failed to satisfy constraint: Member must satisfy regular expression pattern: ([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}; Value of input 'principalId' failed to satisfy constraint: Member must have length less than or equal to 47"

Cause 2 (sso-admin-list-account-assignments-for-principal-account-id-length#task#5):
  expected "...'filter.accountId'... Member must have length less than or equal to 12"
  got      "...'filter.accountId'... Member must satisfy regular expression pattern: \\d{12}; ...'filter.accountId'... Member must have length less than or equal to 12"

Cause 3 (sso-admin-list-applications-filter-account-length-bounds#task#5): identical shape for 'filter.applicationAccount'.

Cause 4 (sso-admin-trusted-token-issuer-arn-length-bounds-rejected#task#4):
  expected "...'trustedTokenIssuerArn'... Member must have length less than or equal to 1224"
  got      the trustedTokenIssuer ARN pattern clause followed by "; " and the length clause.

Cause 5 (sso-admin-put-inline-policy-over-length-refused#task#4):
  expected "Value of input 'inlinePolicy' failed to satisfy constraint: Member must have length less than or equal to 32768"
  got      that clause plus "; Value of input 'instanceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[a-z]{1,5}){0,3}:sso:::instance/(sso)?ins-[a-zA-Z0-9-.]{16}"

Cause 6 (sso-admin-attach-customer-managed-policy-path-off-pattern-refused#task#4): expected order instanceArn then customerManagedPolicyReference.path; got the reverse.

Cause 7 (sso-admin-create-instance-name-length#task#2): expected order 'name' then 'tags.1.member.key'; got the reverse.

Cause 8 (sso-admin-provisioned-accounts-status-filter-enum#task#3):
  expected "...Member must satisfy enum value set: [LATEST_PERMISSION_SET_NOT_PROVISIONED, LATEST_PERMISSION_SET_PROVISIONED]"
  got      "...Member must satisfy enum value set: [LATEST_PERMISSION_SET_PROVISIONED, LATEST_PERMISSION_SET_NOT_PROVISIONED]"

## Steps to Reproduce
1. Boot the emulator and point an sso-admin client at it.
2. Cause 1: CreateAccountAssignment with a PrincipalId longer than 47 characters that is also not a UUID; observe the extra leading pattern clause.
3. Causes 2-4: ListAccountAssignmentsForPrincipal with Filter.AccountId longer than 12 chars / ListApplications with Filter.ApplicationAccount longer than 12 chars / DeleteTrustedTokenIssuer with a TrustedTokenIssuerArn longer than 1224 chars; observe the same extra pattern clause.
4. Cause 5: PutInlinePolicyToPermissionSet with an InlinePolicy over 32768 chars; observe the spurious second clause naming instanceArn.
5. Causes 6-7: AttachCustomerManagedPolicyReferenceToPermissionSet with both an off-pattern InstanceArn and an off-pattern CustomerManagedPolicyReference.Path, and CreateInstance with both an over-long Name and an over-long tag key; observe the clause order reversed relative to the input shape's declaration order.
6. Cause 8: ListAccountsForProvisionedPermissionSet with an off-enum ProvisioningStatus; observe the bracketed value set in declaration rather than lexicographic order.
7. Replay fixture sso-admin-account-assignment-principal-id-length step task#3 plus the seven fixture#step bindings in trace_ids.
