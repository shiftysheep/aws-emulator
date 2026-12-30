Issue-Source: trace-sweep-divergence
Issue-Trace: sso-admin-create-account-assignment-principal-type-enum
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sso-admin-create-account-assignment-principal-type-enum sso-admin-list-account-assignments-for-principal-account-id-length sso-admin-list-application-assignments-for-principal-filter-arn-pattern
Issue-Shape-Id: com.amazonaws.ssoadmin#SWBExternalService
Issue-Key: iam|GetRole|4xx->2xx|$
Issue-Key: iam|GetRole|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.ssoadmin#SWBExternalService
Issue-Trace-Services: com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: 30a91ed268d3f709d49de21b35bec091b3d36ad0

# iam GetRole serves a pre-seeded AWSServiceRoleForSSO where AWS answers NoSuchEntity

> _Note: this issue was identified against the code base at commit `30a91ed268d3f709d49de21b35bec091b3d36ad0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRole

## Description
1 cause. The IAM emulator ships the IAM Identity Center service-linked role already created, so GetRole for it succeeds in an account where no Identity Center instance has ever been enabled.

AWS: recorded behavior only for the seeding — the recorded step asserts HTTP 404 with the IAM error code `NoSuchEntity` for GetRole(RoleName=AWSServiceRoleForSSO) in a fresh account. AWS creates `AWSServiceRoleForSSO` under path /aws-service-role/sso.amazonaws.com/ only when IAM Identity Center is enabled; before that the role does not exist and GetRole refuses with NoSuchEntity. AWS words that refusal "The role with name <RoleName> cannot be found." — fixed text "The role with name " and " cannot be found.", with RoleName taken from the request.

Emulator: answers HTTP 200 with a fully-formed role — Path /aws-service-role/sso.amazonaws.com/, RoleName AWSServiceRoleForSSO, an AROA... RoleId, the sso.amazonaws.com sts:AssumeRole trust policy, and CreateDate 1970-01-01T00:00:00Z (the epoch, which is itself the tell that the record was seeded rather than created). It never returns NoSuchEntity, so the fixture's poll for that code ran 37 attempts and was capped at 180s.

Why: callers use GetRole on a service-linked role as the canonical "is this service enabled / has its SLR been provisioned yet" probe. Against this emulator the probe always says "provisioned", so (a) code that waits for the SLR to appear after enabling Identity Center cannot observe the transition, (b) code that waits for it to disappear after disabling never terminates — here it burned the whole 180s poll budget — and (c) CreateServiceLinkedRole flows that branch on NoSuchEntity skip creation entirely. It also makes a clean-account assertion impossible: the account is never clean.

Fix: the IAM crate's state seeding — AWSServiceRoleForSSO must not pre-exist. It should be created only by CreateServiceLinkedRole (or by the sso-admin instance-enable path) and removed when that role is deleted, with GetRole refusing NoSuchEntity 404 ("The role with name AWSServiceRoleForSSO cannot be found.") until then.

Traces: fixture sso-admin-create-account-assignment-principal-type-enum, step setup#1; the same cluster covers that fixture's teardown#9, sso-admin-list-account-assignments-for-principal-account-id-length setup#1 and teardown#9, and sso-admin-list-application-assignments-for-principal-filter-arn-pattern setup#1 and teardown#15.

No open issue covered this before this sweep.

## Evidence
Replay cluster: service iam, operation GetRole, verdict `mismatch`, expected_status 404 / actual_status 200, diverging keys `status` and `$`, affected_count 6.

  status: expected 404, got 200
  $: poll: error code None not in ['NoSuchEntity'] after 37 attempt(s)
  $: poll capped at 180s
  actual body: {'GetRoleResponse': {'GetRoleResult': {'Role': {'Path': '/aws-service-role/sso.amazonaws.com/', 'RoleName': 'AWSServiceRoleForSSO', 'RoleId': 'AROA...', 'Arn': 'arn:aws:iam::<account>:role/aws-service-role/sso.amazonaws.com/AWSServiceRoleForSSO', 'CreateDate': '1970-01-01T00:00:00Z', 'AssumeRolePolicyDocument': <url-encoded sts:AssumeRole policy for Service sso.amazonaws.com>, 'MaxSessionDuration': '3600', ...}}}}

The account id, RoleId and RequestId in the recorded actual body are this environment's values; the finding is that the role is served at all, and that its CreateDate is the epoch.

## Steps to Reproduce
1. Boot the emulator fresh, with no IAM Identity Center instance ever created and no CreateServiceLinkedRole call made.
2. Call iam GetRole with RoleName=AWSServiceRoleForSSO.
3. Observe HTTP 200 and a complete role record at path /aws-service-role/sso.amazonaws.com/ with CreateDate 1970-01-01T00:00:00Z.
4. AWS and the recorded fixture answer HTTP 404 with error code NoSuchEntity and the message "The role with name AWSServiceRoleForSSO cannot be found."; a client polling for NoSuchEntity never terminates (37 attempts, capped at 180s).
5. Replay fixture sso-admin-create-account-assignment-principal-type-enum step setup#1.
