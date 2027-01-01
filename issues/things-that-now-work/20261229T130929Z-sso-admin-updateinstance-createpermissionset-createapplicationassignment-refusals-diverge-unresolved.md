Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sso-admin.application-assignment-for-unknown-principal-rejected sso-admin.create-permission-set-session-duration-off-pattern-rejected sso-admin.describe-permission-set-provisioning-status-request-id-length-rejected sso-admin.update-instance-allow-source-ip-length-out-of-bounds-rejected sso-admin.update-instance-allow-source-ips-over-fifty-entries-rejected sso-admin.update-instance-restrict-source-vpcs-over-50-rejected
Issue-Shape-Id: com.amazonaws.ssoadmin#SWBExternalService
Issue-Key: sso-admin.application-assignment-for-unknown-principal-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: sso-admin.create-permission-set-session-duration-off-pattern-rejected|run#5|AssertionError|assert got == ("ValidationException", _OFF_PATTERN), f"SessionDuration {bad!r}: {got!r}"
Issue-Key: sso-admin.describe-permission-set-provisioning-status-request-id-length-rejected|run#10|AssertionError|assert long_ == ("ValidationException", _TOO_LONG), f"a 37-character request id drew {long_!r}"
Issue-Key: sso-admin.update-instance-allow-source-ip-length-out-of-bounds-rejected|run#8|AssertionError|assert got == ("ValidationException", _ENTRY_REFUSED), f"AllowSourceIps [{entry!r}]: {got!r}"
Issue-Key: sso-admin.update-instance-allow-source-ips-over-fifty-entries-rejected|run#14|AssertionError|assert got == _absent_instance_refusal(caller, absent), f"50 AllowSourceIps entries on an absent instance: {got!r}"
Issue-Key: sso-admin.update-instance-restrict-source-vpcs-over-50-rejected|run#7|AssertionError|assert at_limit[0] == "AccessDeniedException", (
Issue-Finder-Service: com.amazonaws.ssoadmin#SWBExternalService
Issue-Trace-Services: com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# sso-admin UpdateInstance/CreatePermissionSet/CreateApplicationAssignment refusals diverge: unresolved principals accepted, absent instance misclassified, and three ValidationException messages wrong (5 causes)

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Resolution: all five causes are implemented and the six recorded checks replay green. Causes 2 and 5 landed with this record: CreatePermissionSet/UpdatePermissionSet now hold `SessionDuration` to the ISO-8601 expression its member declares — which the framework's validating walk cannot apply, its engine having no look-around — and state the service's own constraint clause for it ahead of every semantic rule (`src/service/declared_patterns.rs`); `UpdateInstance` now answers an `InstanceArn` this account holds no instance under with the modelled `AccessDeniedException` and the shared authorization sentence (`crate::state::instance_access_denied_message`) instead of reporting a missing resource. Causes 1, 3 and 4 had already been settled by earlier landings and were left untouched: the principal of an application assignment is resolved in the identity store of the application's instance (`src/ops/create_application_assignment.rs`), a member past its `@length` maximum states that bound alone (`src/service/refusal.rs`), and a constraint an element of a collection broke is stated at the collection member over the element shape's whole set (`src/service/refusal/element_sets.rs`)._

## Operation
CreateApplicationAssignment

## Description
5 net-new root causes in the sso-admin control plane, all grounded in failing behavioral checks of the sso-admin service. None of them is covered by an open issue; the related open issues named under each cause describe the same defect FAMILY for OTHER operations/members and do not carry these operations.

--- Cause 1 of 5: CreateApplicationAssignment accepts a well-formed PrincipalId the identity store never held ---
Failing check: sso-admin.application-assignment-for-unknown-principal-rejected
AWS: Smithy (com.amazonaws.ssoadmin#SWBExternalService, awsJson1_1) models CreateApplicationAssignment with PrincipalId @length 1..47 @pattern ^([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$, PrincipalType enum, and binds ResourceNotFoundException (@httpError 404). AWS resolves the principal in the identity store attached to the application's instance BEFORE storing the assignment: a GroupId that satisfies the pattern but names no group in that store is refused with HTTP 404 ResourceNotFoundException and, per the recording, an EMPTY message (the error carries code only, Message == ""); DescribeApplicationAssignment for the same triple is then refused the same way, and ListApplicationAssignments never lists it.
Emulator: answers HTTP 200 with an empty body ({'ResponseMetadata': {'HTTPStatusCode': 200, 'content-length': '2'}}) and records the assignment for a principal that does not exist.
Why: the application ends up granting access to an identity that cannot be resolved, and ListApplicationAssignments reports a principal no identity-store read can describe. A client that relies on the 404 to validate a principal id before wiring up access believes a typo'd or stale group id is live, and the only signal that would have told it otherwise never arrives.
Fix: CreateApplicationAssignment's handler (and the matching guard in DescribeApplicationAssignment) — resolve PrincipalId/PrincipalType against the identity store of the application's instance and refuse on the operation's modelled ResourceNotFoundException channel before writing state.
Related open issue, NOT covering this: 20261229T114228Z-identitystore-sso-admin-sso-admin-application-assignments-do-not-resolve-the.md covers principals DELETED from the store; this cause is an id that was never in the store at all, in a store that does hold other groups.
Traces: sso-admin.application-assignment-for-unknown-principal-rejected.

--- Cause 2 of 5: CreatePermissionSet refuses an off-pattern SessionDuration with an invented range sentence instead of the modelled pattern constraint ---
Failing check: sso-admin.create-permission-set-session-duration-off-pattern-rejected
AWS: Smithy models CreatePermissionSet.SessionDuration -> Duration with @length 1..100 and @pattern ^(-?)P(?=\d|T\d)(?:(\d+)Y)?(?:(\d+)M)?(?:(\d+)([DW]))?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:(\d+(?:\.\d+)?)S)?)?$. A value off that ISO-8601 duration pattern is a REQUEST-VALIDATION refusal: HTTP 400 ValidationException with the service's standard clause — fixed text "Value of input '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: "; variable parts the member path (sessionDuration) and the modelled pattern rendered without its anchors:
  "Value of input 'sessionDuration' failed to satisfy constraint: Member must satisfy regular expression pattern: (-?)P(?=\d|T\d)(?:(\d+)Y)?(?:(\d+)M)?(?:(\d+)([DW]))?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:(\d+(?:\.\d+)?)S)?)?"
This refusal precedes every semantic decision — in particular, the account-instance refusal "This operation is not supported for account instances of IAM Identity Center." that a well-formed duration reaches on the same request.
Emulator: HTTP 400 ValidationException with the message "Invalid session duration 1H. Session duration must be between 1 hour and 12 hours." (the quoted value is the request's SessionDuration filling a template the emulator invented). No part of that sentence is AWS wording, and it reports a RANGE rule AWS does not evaluate at this point at all.
Why: the error message is a requirement. The caller is told the duration is out of a 1h..12h range when the real fault is that the string is not an ISO-8601 duration, so input-repair logic clamps the number instead of reformatting the value, and retries keep failing. It also hides the pattern, which is the only thing that tells a caller what shape to send.
Fix: CreatePermissionSet's input validation — run the modelled @pattern/@length check on SessionDuration and emit the standard "Value of input '...' failed to satisfy constraint: ..." clause, before any duration-range interpretation.
Traces: sso-admin.create-permission-set-session-duration-off-pattern-rejected.

--- Cause 3 of 5: DescribePermissionSetProvisioningStatus adds a spurious pattern clause to an OVER-LENGTH request id ---
Failing check: sso-admin.describe-permission-set-provisioning-status-request-id-length-rejected
AWS: Smithy models ProvisionPermissionSetRequestId -> UUId, @length min 36 max 36, @pattern ^\b[0-9a-f]{8}\b-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-\b[0-9a-f]{12}\b$. For a value LONGER than 36 characters the recorded refusal carries the max-length clause ALONE — HTTP 400 ValidationException, "Value of input 'provisionPermissionSetRequestId' failed to satisfy constraint: Member must have length less than or equal to 36" (fixed text plus the member path and the bound, both from the model). For a value SHORTER than 36 AWS does emit both the pattern clause and the min-length clause, joined by "; " — and the emulator gets that case right, so the rule being broken is specifically the suppression of the pattern clause once the MAX length is exceeded.
Emulator: emits the pattern clause FIRST and the max-length clause second: "Value of input 'provisionPermissionSetRequestId' failed to satisfy constraint: Member must satisfy regular expression pattern: \b[0-9a-f]{8}\b-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-\b[0-9a-f]{12}\b; Value of input 'provisionPermissionSetRequestId' failed to satisfy constraint: Member must have length less than or equal to 36".
Why: the message is a requirement; a caller parsing or displaying the refusal reports a format problem AWS does not report, and automated repair rewrites the id instead of truncating it. The first clause is also what most SDK wrappers surface, so the caller is pointed at the wrong fault.
Fix: the sso-admin input validator's clause-selection rule — suppress the @pattern clause for a member whose @length MAX bound is already violated (keep the current behaviour for the min-bound case).
Related open issue, NOT covering this: 20261229T122204Z-sso-admin-validationexception-emits-clauses-aws-omits-and.md describes the same sub-family for principalId/filter.accountId/filter.applicationAccount/trustedTokenIssuerArn/inlinePolicy; DescribePermissionSetProvisioningStatus and provisionPermissionSetRequestId are not among its causes.
Traces: sso-admin.describe-permission-set-provisioning-status-request-id-length-rejected.

--- Cause 4 of 5: UpdateInstance reports an AllowSourceIps element violation per element instead of per collection ---
Failing check: sso-admin.update-instance-allow-source-ip-length-out-of-bounds-rejected
AWS: Smithy models NetworkConfigurationInfo.AllowSourceIps -> IpCidrList (@length 0..50) whose member IpCidrType carries @length 2..43 and the IPv4/IPv6-CIDR @pattern. When an ENTRY violates its constraints, AWS names the COLLECTION member and collapses the element target's whole constraint set into one bracketed list — fixed text "Value of input '", "' failed to satisfy constraint: Member must satisfy constraint: [", the three inner clause prefixes, "]"; variable parts the collection member path, the bounds and the pattern, all from the model, with NO element index anywhere:
  "Value of input 'networkConfiguration.allowSourceIps' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 43, Member must have length greater than or equal to 2, Member must satisfy regular expression pattern: ((([0-9]|[1-9][0-9]|1[0-9]{2}|2[0-4][0-9]|25[0-5])\.){3}([0-9]|[1-9][0-9]|1[0-9]{2}|2[0-4][0-9]|25[0-5])(\/(3[0-2]|[1-2][0-9]|[0-9]))?|(([0-9a-fA-F]{1,4}:){7}[0-9a-fA-F]{1,4}|([0-9a-fA-F]{1,4}:){1,7}:|([0-9a-fA-F]{1,4}:){1,6}:[0-9a-fA-F]{1,4}|([0-9a-fA-F]{1,4}:){1,5}(:[0-9a-fA-F]{1,4}){1,2}|([0-9a-fA-F]{1,4}:){1,4}(:[0-9a-fA-F]{1,4}){1,3}|([0-9a-fA-F]{1,4}:){1,3}(:[0-9a-fA-F]{1,4}){1,4}|([0-9a-fA-F]{1,4}:){1,2}(:[0-9a-fA-F]{1,4}){1,5}|[0-9a-fA-F]{1,4}:(:[0-9a-fA-F]{1,4}){1,6}|:((:[0-9a-fA-F]{1,4}){1,7}|:))(\/(12[0-8]|1[0-1][0-9]|[1-9][0-9]|[0-9]))?)]"
The same single message is served whether the entry is over 43 characters or under 2.
Emulator: emits the per-element form against an indexed path and only the clauses it happened to evaluate: "Value of input 'networkConfiguration.allowSourceIps.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: <the same CIDR pattern>; Value of input 'networkConfiguration.allowSourceIps.1.member' failed to satisfy constraint: Member must have length less than or equal to 43".
Why: the message is a requirement. The ".1.member" index is a path AWS never emits, so clients and golden tests matching AWS's wording fail, and the caller never sees the bracketed set that states the element's full contract (2..43 plus the pattern). It also leaks the emulator's per-element iteration into the public contract.
Fix: the collection-member branch of the sso-admin input validator, as applied by UpdateInstance's NetworkConfiguration validation — report against the collection member path and render the element target's full constraint set as "Member must satisfy constraint: [...]", ordered max-length, min-length, pattern.
Related open issue, NOT covering this: 20261229T122204Z-sso-admin-reports-collection-constraint-violations-per-element.md covers tagKeys, accessControlAttributes[].value.source and networkConfiguration.excludeApplicationArns; networkConfiguration.allowSourceIps is not among its causes.
Traces: sso-admin.update-instance-allow-source-ip-length-out-of-bounds-rejected.

--- Cause 5 of 5: UpdateInstance refuses an instance ARN that resolves to nothing as ResourceNotFoundException instead of AccessDeniedException ---
Failing checks: sso-admin.update-instance-allow-source-ips-over-fifty-entries-rejected, sso-admin.update-instance-restrict-source-vpcs-over-50-rejected
AWS: Smithy binds AccessDeniedException to UpdateInstance. Once request validation passes (50 AllowSourceIps entries, or 50 RestrictSourceVpcs entries, are both within the modelled @length 0..50 list bounds), an InstanceArn that is well formed but names no instance in the account is refused as an AUTHORIZATION outcome, not a lookup outcome: error code AccessDeniedException with the long message form — fixed text "User: ", " is not authorized to perform: sso:", " on resource: ", " because the resource does not exist in this Region, no resource-based policies allow access, or a resource-based policy explicitly denies access because no resource-based policy allows the sso:", " action"; variable parts the CALLER's principal ARN (from the caller identity), the action name sso:UpdateInstance and the instanceArn from the request:
  "User: <callerPrincipalArn> is not authorized to perform: sso:UpdateInstance on resource: <instanceArn> because the resource does not exist in this Region, no resource-based policies allow access, or a resource-based policy explicitly denies access because no resource-based policy allows the sso:UpdateInstance action"
Emulator: error code ResourceNotFoundException with the invented sentence "No IAM Identity Center instance <instanceArn> exists in this account" — no part of which is AWS wording.
Why: a client cannot distinguish "you are not entitled to this instance" from "this instance is gone". SDK error classification keys off the code: AccessDeniedException is a terminal permission fault to surface to an operator, ResourceNotFoundException is routinely treated as "create it and retry", so callers loop or mis-report. It also means a caller that successfully passed the 50-entry list bound reads the result as a resource fault and retries the same network configuration.
Fix: the shared instance-resolution guard the sso-admin handlers call before touching state, as reached from UpdateInstance — raise AccessDeniedException with the long message form instead of ResourceNotFoundException.
Related open issues, NOT covering this: 20261229T122204Z-sso-admin-refuses-an-absent-instance-as-resourcenotfoundexception.md and 20261229T122204Z-sso-admin-authorization-refusals-lose-precedence-to-pagination.md enumerate 13 operations of this family (CreateAccountAssignment, the permission-set policy operations, the status listings); UpdateInstance is not one of them. The HTTP status this error class is served at (400, not the modelled 403) is Cause 6 of the second of those issues and is not re-filed here — these behavioral checks assert only the code and message.
Traces: sso-admin.update-instance-allow-source-ips-over-fifty-entries-rejected, sso-admin.update-instance-restrict-source-vpcs-over-50-rejected.

## Evidence
All five causes replayed with verdict `mismatch` in suite simparity-behavioral-aws-v1.

Cause 1 — sso-admin.application-assignment-for-unknown-principal-rejected:
```
File "check_sso_admin_application_assignment_for_unknown_principal_rejected.py", line 150, in run
    refused = _refusal(lambda: sso.create_application_assignment(
        ApplicationArn=app, PrincipalId=unknown, PrincipalType="GROUP"))
AssertionError: expected the call to be refused, but it succeeded:
  {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '2', ...}}}
```
The PrincipalId used differs from a REAL group of the same identity store only in its last 12 hex digits, so it satisfies the modelled pattern and is simply not present. Expected ('ResourceNotFoundException', '') at HTTP 404; actual HTTP 200 and the assignment stored.

Cause 2 — sso-admin.create-permission-set-session-duration-off-pattern-rejected:
```
assert got == ("ValidationException", _OFF_PATTERN), f"SessionDuration {bad!r}: {got!r}"
AssertionError: SessionDuration '1H': ('ValidationException',
  'Invalid session duration 1H. Session duration must be between 1 hour and 12 hours.')
```
expected ('ValidationException', "Value of input 'sessionDuration' failed to satisfy constraint: Member must satisfy regular expression pattern: (-?)P(?=\\d|T\\d)(?:(\\d+)Y)?(?:(\\d+)M)?(?:(\\d+)([DW]))?(?:T(?:(\\d+)H)?(?:(\\d+)M)?(?:(\\d+(?:\\.\\d+)?)S)?)?"). The check sends two off-pattern values, '1H' (no leading P) and 'PT' (T followed by no digit); both must draw that one message. '1H' above is the request's value filling the template, not part of it.

Cause 3 — sso-admin.describe-permission-set-provisioning-status-request-id-length-rejected:
```
assert long_ == ("ValidationException", _TOO_LONG), f"a 37-character request id drew {long_!r}"
AssertionError: a 37-character request id drew ('ValidationException',
  "Value of input 'provisionPermissionSetRequestId' failed to satisfy constraint: Member must satisfy regular expression pattern: \\b[0-9a-f]{8}\\b-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-\\b[0-9a-f]{12}\\b; Value of input 'provisionPermissionSetRequestId' failed to satisfy constraint: Member must have length less than or equal to 36")
```
expected the max-length clause alone. The 35-character assertion immediately before this one PASSED (pattern clause + "Member must have length greater than or equal to 36"), which isolates the defect to the max-bound case.

Cause 4 — sso-admin.update-instance-allow-source-ip-length-out-of-bounds-rejected:
```
assert got == ("ValidationException", _ENTRY_REFUSED), f"AllowSourceIps [{entry!r}]: {got!r}"
AssertionError: AllowSourceIps ['2001:0db8:0000:0000:0000:0000:0000:0001/1280']: ('ValidationException',
  "Value of input 'networkConfiguration.allowSourceIps.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: <CIDR pattern>; Value of input 'networkConfiguration.allowSourceIps.1.member' failed to satisfy constraint: Member must have length less than or equal to 43")
```
expected "Value of input 'networkConfiguration.allowSourceIps' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 43, Member must have length greater than or equal to 2, Member must satisfy regular expression pattern: <CIDR pattern>]". The 44-character entry shown is the check's chosen out-of-bounds value (the longest legal IPv6 CIDR plus one prefix digit); the check sends a 1-character entry "0" as well and expects the identical message.

Cause 5 — sso-admin.update-instance-allow-source-ips-over-fifty-entries-rejected:
```
assert got == _absent_instance_refusal(caller, absent), f"50 AllowSourceIps entries on an absent instance: {got!r}"
AssertionError: 50 AllowSourceIps entries on an absent instance: ('ResourceNotFoundException',
  'No IAM Identity Center instance arn:aws:sso:::instance/ssoins-0000000000000000 exists in this account')
```
and sso-admin.update-instance-restrict-source-vpcs-over-50-rejected:
```
assert at_limit[0] == "AccessDeniedException", ...
AssertionError: 50 RestrictSourceVpcs entries on an instance that does not exist: ('ResourceNotFoundException',
  'No IAM Identity Center instance arn:aws:sso:::instance/ssoins-b183ef3463f346d1 exists in this account')
```
expected code AccessDeniedException with "User: <callerPrincipalArn> is not authorized to perform: sso:UpdateInstance on resource: <instanceArn> because the resource does not exist in this Region, ... the sso:UpdateInstance action". The instance ARNs above (ssoins-0000000000000000, ssoins-b183ef3463f346d1) are each run's chosen unresolvable id filling the template. Note the preceding 51-entry list-bound assertion PASSED in both checks, so the list @length 0..50 refusal itself is correct.

## Steps to Reproduce
1. Boot the emulator and point sso-admin (and identitystore) clients at it.
2. Cause 1: CreateInstance and poll DescribeInstance until Status=ACTIVE, noting IdentityStoreId; CreateApplication on it with ApplicationProviderArn=arn:aws:sso::aws:applicationProvider/custom; identitystore CreateGroup in that store; derive a second, well-formed GroupId by replacing the real one's last 12 hex digits. Call CreateApplicationAssignment(ApplicationArn=<app>, PrincipalId=<derived id>, PrincipalType=GROUP) -> expect HTTP 404 ResourceNotFoundException with an empty message, and DescribeApplicationAssignment for the same triple likewise; the emulator answers HTTP 200 and ListApplicationAssignments then lists both the derived id and the real group.
3. Cause 2: with parameter validation disabled client-side, CreatePermissionSet(InstanceArn=<an ACTIVE instance>, Name=<32-char name>, SessionDuration="1H") and again with "PT" -> expect HTTP 400 ValidationException naming sessionDuration and the ISO-8601 duration pattern; the emulator answers the invented "Invalid session duration <value>. Session duration must be between 1 hour and 12 hours.". Repeat with "PT1H"/"PT12H" to confirm legal values clear validation.
4. Cause 3: with parameter validation disabled, DescribePermissionSetProvisioningStatus(InstanceArn=<instance>, ProvisionPermissionSetRequestId=<a 37-character string, e.g. a 36-char UUID plus one more hex digit>) -> expect the max-length clause alone; the emulator prefixes the UUId pattern clause. The 35-character case must keep its current (correct) pattern + min-length message.
5. Cause 4: with parameter validation disabled, UpdateInstance(InstanceArn=<an ACTIVE instance>, NetworkConfiguration={VpceAccessRequired: false, AllowSourceIps: ["<44-character CIDR>"]}) and again with AllowSourceIps: ["0"] -> expect the single collection-form message naming 'networkConfiguration.allowSourceIps' with the bracketed [max 43, min 2, pattern] set; the emulator emits the indexed '.1.member' path with only the clauses it evaluated. Confirm DescribeInstance still reports no NetworkConfigurationDetails afterwards.
6. Cause 5: UpdateInstance(InstanceArn=arn:aws:sso:::instance/ssoins-0000000000000000, NetworkConfiguration={VpceAccessRequired: false, AllowSourceIps: [<exactly 50 well-formed CIDRs>]}) and UpdateInstance(InstanceArn=<another unresolvable instance ARN>, NetworkConfiguration={VpceAccessRequired: true, RestrictSourceVpcs: [<exactly 50 well-formed VPC ARNs>]}) -> expect AccessDeniedException with the "User: ... is not authorized to perform: sso:UpdateInstance on resource: ... " long form; the emulator answers ResourceNotFoundException "No IAM Identity Center instance <arn> exists in this account".
7. Re-replay the six behavioral checks listed in trace_ids to confirm the fix.
