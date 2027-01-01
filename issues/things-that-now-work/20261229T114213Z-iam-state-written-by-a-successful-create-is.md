Issue-Source: trace-sweep-divergence
Issue-Trace: iam-acquire-role-replacement-values-list-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-acquire-role-replacement-values-list-bounds iam-create-login-profile-password-length-bounds login-profile-password-length-bounds
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|AcquireRole|2xx->4xx|$.AcquireRoleResponse
Issue-Key: iam|AcquireRole|2xx->4xx|status
Issue-Key: iam|GetRolePolicy|2xx->4xx|$
Issue-Key: iam|GetRolePolicy|2xx->4xx|$.GetRolePolicyResponse
Issue-Key: iam|GetRolePolicy|2xx->4xx|status
Issue-Key: iam|DeleteRole|2xx->4xx|status
Issue-Key: iam|GetLoginProfile|2xx->2xx|$.GetLoginProfileResponse.GetLoginProfileResult.LoginProfile.MaxSigninSessionDuration
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 1153b5df512c3c95c5b10cc883246fcd85e2148a

# IAM state written by a successful create is not visible to the next read

> _Note: this issue was identified against the code base at commit `1153b5df512c3c95c5b10cc883246fcd85e2148a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcquireRole

## Description
Four net-new causes with one shape: a create succeeds, and the read that follows it either cannot find the resource at all or drops a member the create set.

Cause 1 of 4 — AcquireRole answers 404 for a role that exists.
AWS: Smithy: AcquireRole returns an AcquireRoleResult carrying the full Role structure (AssumeRolePolicyDocument URL-encoded, RoleId, Path, RoleName, Arn, CreateDate) with HTTP 200; NoSuchEntityException (NoSuchEntity, 404) is reserved for a role that does not exist. In the recording the role was created earlier in the same fixture and AWS answers 200 with its Role, Path "/service-role/" and an ARN of the form arn:aws:iam::<account>:role<path><roleName>.
Emulator: 404 with no AcquireRoleResponse body.
Why: the operation is unusable — a caller that creates a role and immediately acquires it (the only sensible sequence) is told the role is absent, so no downstream step can run.
Fix: the AcquireRole handler's role resolution against the IAM role state — it is not finding roles that CreateRole stored (a path-qualified role in this case, "/service-role/", which suggests the lookup key omits the path).
Traces: iam-acquire-role-replacement-values-list-bounds#task#3.

Cause 2 of 4 — GetRolePolicy answers 404 for an inline policy that was just put.
AWS: GetRolePolicy returns 200 with GetRolePolicyResult.PolicyDocument URL-encoded, for any (RoleName, PolicyName) pair PutRolePolicy accepted; NoSuchEntityException (404) is for a pair that was never written. The recording returns the submitted document verbatim after URL-encoding.
Emulator: 404 with no GetRolePolicyResponse body.
Why: inline role policies cannot be read back, so every permissions-inspection flow (and any read-modify-write of an inline policy) fails against a role that really does carry the policy.
Fix: the GetRolePolicy handler's lookup in the role's inline-policy state — same keying problem as cause 1.
Traces: iam-acquire-role-replacement-values-list-bounds#task#4.

Cause 3 of 4 — DeleteRole answers 404 for an existing role.
AWS: DeleteRole returns 200 with an empty body for a role that exists and has no remaining attachments; NoSuchEntityException (404) only when the role is gone. The recording returns 200.
Emulator: 404.
Why: teardown cannot complete, so a role AWS would have deleted is left in state and the next run of the same flow collides on the role name. A caller treating 404 as "already deleted" silently leaks the role.
Fix: the DeleteRole handler's role resolution (shared with cause 1).
Traces: iam-acquire-role-replacement-values-list-bounds#teardown#6.

Cause 4 of 4 — GetLoginProfile omits MaxSigninSessionDuration.
AWS: Smithy: LoginProfile.MaxSigninSessionDuration targets maxSigninSessionDurationType with @range min 3600 max 7776000, documented as "The maximum duration (in seconds) of an Amazon Web Services Sign-In session that uses this login profile". When CreateLoginProfile/UpdateLoginProfile set it, GetLoginProfile returns it; the recording shows the value the profile was created with.
Emulator: 200 with LoginProfile present but the MaxSigninSessionDuration member absent.
Why: the documented contract is that an unset value means "existing sign-in session behavior applies", so omitting a value that WAS configured makes a configured profile indistinguishable from an unconfigured one — a caller auditing session duration reads it as not set.
Fix: the login-profile state plus the GetLoginProfile serializer — persist MaxSigninSessionDuration on create/update and emit it on read.
Traces: iam-create-login-profile-password-length-bounds#task#6 (also login-profile-password-length-bounds#task#5 and #task#8).

## Evidence
Cause 1 — AcquireRole: status expected 200, got 404; $.AcquireRoleResponse expected {AcquireRoleResult: {Role: {AssumeRolePolicyDocument: <url-encoded trust policy>, RoleId, Path: '/service-role/', RoleName: <name>, Arn: arn:aws:iam::<account>:role/service-role/<name>, CreateDate}}, ResponseMetadata: {RequestId}}, got None.
Cause 2 — GetRolePolicy: status expected 200, got 404; $.GetRolePolicyResponse expected {GetRolePolicyResult: {PolicyDocument: <url-encoded inline policy>}}, got None.
Cause 3 — DeleteRole: status expected 200, got 404.
Cause 4 — GetLoginProfile 200/200: $.GetLoginProfileResponse.GetLoginProfileResult.LoginProfile.MaxSigninSessionDuration expected the configured duration in seconds, got None.

## Steps to Reproduce
1. Replay iam-acquire-role-replacement-values-list-bounds: step task#3 acquires the role created earlier in the fixture (expect 200, observe 404); step task#4 reads the inline role policy put earlier (expect 200, observe 404); step teardown#6 deletes the role (expect 200, observe 404).
2. Replay iam-create-login-profile-password-length-bounds step task#6 — GetLoginProfile for a profile created with a MaxSigninSessionDuration and inspect LoginProfile.MaxSigninSessionDuration.
