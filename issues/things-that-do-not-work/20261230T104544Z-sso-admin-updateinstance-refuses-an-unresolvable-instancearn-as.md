Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sso-admin.update-instance-allow-source-ip-length-out-of-bounds-rejected
Issue-Shape-Id: com.amazonaws.ssoadmin#SWBExternalService
Issue-Key: sso-admin.update-instance-allow-source-ip-length-out-of-bounds-rejected|run#14|AssertionError|assert got == _absent_instance_refusal(caller, absent), f"AllowSourceIps [{entry!r}] on an absent instance: {got!r}"
Issue-Finder-Service: com.amazonaws.ssoadmin#SWBExternalService
Issue-Trace-Services: com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: cec88c6a4b6aabb1455f245a76b74f3bfef57b76

# sso-admin UpdateInstance refuses an unresolvable InstanceArn as ResourceNotFoundException instead of AccessDeniedException once AllowSourceIps validation passes (1 cause)

> _Note: this issue was identified against the code base at commit `cec88c6a4b6aabb1455f245a76b74f3bfef57b76`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateInstance

## Description
1 net-new root cause in the sso-admin control plane, grounded in a failing behavioral check of the sso-admin service. The check is NOT marked owned by any open issue: the open issue 20261229T130929Z-sso-admin-updateinstance-createpermissionset-createapplicationassignment-refusals-diverge-unresolved.md carries this check only under its Cause 4 replay key (the per-element AllowSourceIps ValidationException wording, whose assertion now PASSES after 20261229T122204Z-sso-admin-reports-collection-constraint-violations-per-element.md was fixed). The check has advanced past that assertion and now fails on a different assertion and a different call, so this cause is filed here; the Cause-5 family text of that open issue describes the same defect for OTHER AllowSourceIps/RestrictSourceVpcs cases and does not carry this check's current replay key.

Cause 1 of 1: UpdateInstance refuses an InstanceArn that is well formed but names no instance in the account with the wrong error class, on the boundary-legal AllowSourceIps entries.
Failing check: sso-admin.update-instance-allow-source-ip-length-out-of-bounds-rejected

AWS: Smithy (com.amazonaws.ssoadmin#SWBExternalService, awsJson1_1, sdkId "SSO Admin") models UpdateInstance with InstanceArn @required @length 10..1224 @pattern ^arn:aws(-[a-z]{1,5}){0,3}:sso:::instance/(sso)?ins-[a-zA-Z0-9-.]{16}$ and binds AccessDeniedException (@httpError 403) as well as ResourceNotFoundException (@httpError 404). NetworkConfigurationInfo.AllowSourceIps -> IpCidrList whose element IpCidrType carries @length 2..43 and the IPv4/IPv6-CIDR @pattern, so a 2-character entry ("::") and a 43-character entry (the longest legal IPv6 CIDR) are both INSIDE the element constraints and clear request validation. Once validation passes, AWS treats an instance ARN that resolves to nothing as an AUTHORIZATION outcome, not a lookup outcome, and refuses with error code AccessDeniedException carrying the long message form — fixed text "User: ", " is not authorized to perform: sso:", " on resource: ", " because the resource does not exist in this Region, no resource-based policies allow access, or a resource-based policy explicitly denies access because no resource-based policy allows the sso:", " action"; variable parts the CALLER's principal ARN (from the caller identity), the action name sso:UpdateInstance and the instanceArn taken from the request:
  "User: <callerPrincipalArn> is not authorized to perform: sso:UpdateInstance on resource: <instanceArn> because the resource does not exist in this Region, no resource-based policies allow access, or a resource-based policy explicitly denies access because no resource-based policy allows the sso:UpdateInstance action"
The principal ARN and the instance ARN are request/identity-derived values filling that template; they are not part of it.

Emulator: answers error code ResourceNotFoundException with the invented sentence "No IAM Identity Center instance <instanceArn> exists in this account" — no part of that sentence is AWS wording, and the error class reports a lookup fault where AWS reports a permission fault.

Why: a client cannot distinguish "you are not entitled to this instance" from "this instance is gone". SDK error classification keys off the code: AccessDeniedException is a terminal permission fault a caller surfaces to an operator, while ResourceNotFoundException is routinely treated as "create it and retry", so a caller that sent a network configuration whose entries are all within their modelled bounds loops on the same request or reports the account as empty rather than unauthorized. Permission-probing code (the standard way to detect that Identity Center is not enabled for an account) takes the wrong branch.

Fix: the shared instance-resolution guard the sso-admin operation handlers call before they touch state, as reached from UpdateInstance's handler — raise AccessDeniedException with the long message form above instead of ResourceNotFoundException for an InstanceArn that resolves to nothing.

Traces: sso-admin.update-instance-allow-source-ip-length-out-of-bounds-rejected.

## Evidence
Verdict `mismatch` in suite simparity-behavioral-aws-v1, check sso-admin.update-instance-allow-source-ip-length-out-of-bounds-rejected:

```
File "check_sso_admin_update_instance_allow_source_ip_length_out_of_bounds_rejected.py", line 152, in run
    assert got == _absent_instance_refusal(caller, absent), f"AllowSourceIps [{entry!r}] on an absent instance: {got!r}"
AssertionError: AllowSourceIps ['::'] on an absent instance: ('ResourceNotFoundException', 'No IAM Identity Center instance arn:aws:sso:::instance/ssoins-0000000000000000 exists in this account')
```

Expected: ('AccessDeniedException', "User: <callerPrincipalArn> is not authorized to perform: sso:UpdateInstance on resource: <instanceArn> because the resource does not exist in this Region, no resource-based policies allow access, or a resource-based policy explicitly denies access because no resource-based policy allows the sso:UpdateInstance action").
Actual: ('ResourceNotFoundException', 'No IAM Identity Center instance <instanceArn> exists in this account').

The instance ARN shown (arn:aws:sso:::instance/ssoins-0000000000000000) is this run's chosen unresolvable id filling the template, and the caller principal ARN likewise comes from sts:GetCallerIdentity; neither value is part of the requirement.

Isolation: the two earlier assertions of the same check (the 44-character entry '2001:0db8:0000:0000:0000:0000:0000:0001/1280' and the 1-character entry '0', both expected to draw the collection-form ValidationException) now PASS, so the surviving divergence is only the refusal class of the absent-instance call made with the boundary-legal entries '::' (2 characters) and the 43-character CIDR.

## Steps to Reproduce
1. Boot the emulator and point an sso-admin client at it (botocore Config(parameter_validation=False)) plus an sts client.
2. CreateInstance and poll DescribeInstance until Status=ACTIVE (the check needs a live instance only for its earlier assertions).
3. Call UpdateInstance(InstanceArn=arn:aws:sso:::instance/ssoins-0000000000000000 — a syntactically valid instance ARN that resolves to nothing, NetworkConfiguration={VpceAccessRequired: false, AllowSourceIps: ["::"]}) and again with AllowSourceIps set to a 43-character IPv6 CIDR (e.g. "2001:0db8:0000:0000:0000:0000:0000:0001/128"). Both entries are inside the modelled 2..43 element length bound and match the CIDR pattern, so request validation passes.
4. Observe error code ResourceNotFoundException with message "No IAM Identity Center instance arn:aws:sso:::instance/ssoins-0000000000000000 exists in this account".
5. AWS answers error code AccessDeniedException with "User: <arn from sts:GetCallerIdentity> is not authorized to perform: sso:UpdateInstance on resource: arn:aws:sso:::instance/ssoins-0000000000000000 because the resource does not exist in this Region, no resource-based policies allow access, or a resource-based policy explicitly denies access because no resource-based policy allows the sso:UpdateInstance action".
6. Re-replay behavioral check sso-admin.update-instance-allow-source-ip-length-out-of-bounds-rejected to confirm the fix (it must also keep DescribeInstance free of NetworkConfigurationDetails afterwards).
