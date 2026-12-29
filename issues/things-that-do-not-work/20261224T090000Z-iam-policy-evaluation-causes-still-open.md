Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.condition-key-presence-per-service-through-null-session-policies iam.bucket-policy-grant-to-role-session-or-account-under-a-boundary-or-session-policy iam.deny-not-principal-levels-in-queue-and-bucket-policies iam.op-contract-resync-mfa-device iam.principal-arn-of-a-role-under-a-path-in-trust-and-resource-conditions iam.session-of-a-deleted-role-against-resource-policies iam.unqualified-operator-on-multivalued-key-never-matches
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam.condition-key-presence-per-service-through-null-session-policies|run#50|AssertionError|assert not wrong, text.replace(account, "<account>")
Issue-Key: iam.bucket-policy-grant-to-role-session-or-account-under-a-boundary-or-session-policy|_await_marker#19|AssertionError|raise AssertionError(
Issue-Key: iam.deny-not-principal-levels-in-queue-and-bucket-policies|_await_version#21|AssertionError|raise AssertionError(
Issue-Key: iam.op-contract-resync-mfa-device|_wait_past_totp_window#15|Timeout|time.sleep(1)
Issue-Key: iam.principal-arn-of-a-role-under-a-path-in-trust-and-resource-conditions|_await#27|Timeout|raise AssertionError(f"{what}: not reached within {_WAIT_S}s")
Issue-Key: iam.session-of-a-deleted-role-against-resource-policies|_make_role#37|Timeout|ctx.on_cleanup(_teardown(lambda: iam.delete_role_policy(RoleName=name, PolicyName=_POLICY),
Issue-Key: iam.unqualified-operator-on-multivalued-key-never-matches|_until_allowed#19|TimeoutError|raise TimeoutError("an allowed TagQueue: the run budget ended first; not graded")
Issue-Commit: cc8c6d4514b1c20009096c9d1c08086c7dabca5f

# iam: the policy-evaluation causes still open — the organization MEMBERSHIP the recorded account has, the account-root bucket-policy leg under an UNREADABLE boundary, one graded call of the NotPrincipal matrix, and four propagation polls that never settle

> _Provenance: these are the causes of
> `20261216T090000Z-iam-policy-evaluation-causes-still-open.md` that its fix did NOT close.
> That fix closed the PUBLICATION half of cause 1 — Amazon DynamoDB's, Amazon S3's and AWS KMS's
> authorization gates now answer `aws:PrincipalOrgID` and `aws:ResourceOrgID` from AWS
> Organizations' own store and publish both keys, pinned by a new
> `tests/all/organization_condition_keys.rs` suite in each of those three crates — and it
> established, by reading the Organizations store and its suites rather than by trusting the
> previous report, that the CORRECTION in that report is wrong: this emulator's account belongs
> to no organization until a request puts it in one. Its report has moved to
> `issues/things-that-now-work/`. The seven keys above are re-filed here unchanged so a later
> scan still owns them. Nothing below is fixed._

## Operation
AssumeRole

## Description

=== Cause 1 of 4: the emulated account belongs to no organization, so both ORGANIZATION keys are absent ===
AWS: `aws:PrincipalOrgID` and `aws:ResourceOrgID` are "included in the request context only if the
principal is a member of an organization" (IAM User Guide, "AWS global condition context keys").
The recorded account belongs to one, so a session policy of the form
`{Effect: Deny, Action: "*", Resource: "*", Condition: {Null: {<key>: "true"}}}` does NOT match and
every probe (`dynamodb:DescribeTable`, `sqs:GetQueueAttributes`, `sqs:ListQueues`, `s3:ListBucket`,
`kms:DescribeKey`, `lambda:GetAccountSettings`) succeeds.
Emulator: every probe is still refused — `('AccessDeniedException', 'User: <role>/… is not
authorized to perform: dynamodb:DescribeTable on resource: <table> with an explicit deny in a
session policy')`.
What is now established, and what is left. The GATES are no longer the gap: Amazon SQS's gate
already answered both keys, and `services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/state/authorization.rs`,
`services/service-com-amazonaws-s3-amazons3/src/service/authorization.rs` (with
`src/service/request_authorization.rs`) and
`services/service-com-amazonaws-kms-trentservice/src/state/authorization.rs` now do too, each
reading `caller_organization()` out of the AWS Organizations store on the same engine; with the
account made a member by `organizations:CreateOrganization`, a grant or a `Null` clause over either
key is decided end to end at all four services (the three new suites measure exactly that). AWS
Lambda's control-plane gate publishes no `aws:` global condition key at all
(`services/service-com-amazonaws-lambda-awsgirapiservice/src/state/caller_authorization.rs`), which
is a separate gap: no global key is decided there, and that gate also never consults the session
policies this check's probes are written as.
What remains is the ENVIRONMENT, and it belongs to AWS Organizations' own records rather than to any
gate: on the assembled emulator the account belongs to NO organization, so both keys correctly carry
no value and the `Null` deny holds. `services/service-com-amazonaws-organizations-awsorganizationsv20161128/tests/all/mount_records_no_membership.rs`
and `tests/all/default_organization_membership.rs` pin that as that service's rule — "an account
belongs to an organization only once a REQUEST has put it in one" — a mount records
`organization: None` and `member_organization: None` and leaves one standing INVITATION the account
may accept, and no production code in the tree calls `join_member_organization`. (The comment above
the `clear_membership()` call in
`services/service-com-amazonaws-sqs-amazonsqs/tests/all/queue_policy_authorization.rs` describes a
default that service has since changed; that call is now a no-op.) Closing this cause therefore
means deciding whether the one account this emulator serves is a MEMBER of an organization another
account manages by default, which changes what `organizations:DescribeOrganization`,
`organizations:CreateOrganization`, `AcceptHandshake`, `LeaveOrganization` and Account Management's
standalone-account refusals answer, and what those two suites assert.
Traces: iam.condition-key-presence-per-service-through-null-session-policies.

=== Cause 2 of 4: the `account` leg of the bucket-policy matrix, under a boundary this emulator cannot read ===
AWS: a bucket policy naming the caller's ACCOUNT (`arn:aws:iam::<account>:root`) delegates to the
account, so the identity-based policy still has to allow the action and the caps on the credential
still bound it; the read is refused `AccessDenied`. When the bucket policy names the ROLE the
refusal names the withholding policy type (`permissions boundary` / `session policy`), and when it
names the SESSION the read succeeds.
Emulator, still: the check's `account` form does not settle — 150 s of polling, last observation
`('AccessDenied', 'OK')`.
What is ruled out: `services/service-com-amazonaws-s3-amazons3/src/service/request_authorization.rs`'s
`denial` is correct for every cap it can READ. The account spellings are not in `Caller::principals`,
so for a bucket policy naming the account root neither `names_the_signer` nor `granted` holds, and
both legs settle `AccessDenied` naming whichever cap withheld the identity's grant — which is what
`tests/all/bucket_policy_grant_against_the_caps_on_a_session.rs` pins for the role and the session
forms. The one configuration that still answers `OK` is a cap whose DOCUMENT this emulator does not
hold: `permissions_boundary_document` resolves none for an AWS-managed policy the catalog carries no
text for, `Caller::boundary` is then `None`, and a ceiling it cannot read caps nothing. That is the
same gap as
`issues/things-that-do-not-work/20261211T194948Z-iam-aws-managed-policy-catalog-and-service-last-accessed.md`:
until the catalog carries those documents, a boundary naming one withholds nothing.
Traces: iam.bucket-policy-grant-to-role-session-or-account-under-a-boundary-or-session-policy.

=== Cause 3 of 4: one of the four graded calls of the NotPrincipal matrix stays denied ===
AWS: `NotPrincipal` with `Effect: Deny` in an SQS queue policy or an S3 bucket policy denies
everyone EXCEPT the listed principals, matched at each principal level (account root, role ARN,
assumed-role session ARN).
Emulator: one of the four graded calls stays denied for 180 s — last observation
`('OK', 'OK', 'AccessDenied', 'OK')`.
What is ruled out, by probing rather than by reading: `::service_common::iam_authorization`'s
`NotPrincipal` reading is right at all three levels; the write of the document is no longer refused
by Amazon SQS (`names_an_action`, pinned by `tests/all/queue_policy_every_action_wildcard.rs`); and
S3 answers `GetObject`, `HeadObject`, `ListObjectsV2`, `PutObject`, `DeleteObject`,
`GetBucketTagging` and `ListBuckets` correctly under
`{Deny, NotPrincipal: [account root, role arn], Action: "*", Resource: "*"}`, while Amazon SQS
answers `SendMessage`, `GetQueueAttributes`, `TagQueue` and `ReceiveMessage` correctly under the same
document at all three exception levels. So the denied call is an operation neither probe covers, and
the replay reports only the check's own harness frame and the last observation: WHICH four calls the
check grades cannot be established from this repository, which is what the next attempt needs.
Traces: iam.deny-not-principal-levels-in-queue-and-bucket-policies.

=== Cause 4 of 4: ResyncMFADevice and three propagation polls never settle ===
AWS: `ResyncMFADevice` takes two consecutive TOTP codes for the device and either resynchronises it
(200) or is refused `InvalidAuthenticationCode` with `Authentication code for device is not
valid.`; and a trust-policy or identity-policy change becomes effective within seconds, which is all
the three polls below absorb. (a) A trust policy naming a role under a PATH as the principal admits
`AssumeRole` for that role's sessions; (b) a session minted from a role that is then DELETED stops
being honoured against resource policies; (c) a policy that allows `sqs:TagQueue` makes `TagQueue`
succeed.
Emulator: none reaches a verdict — the MFA check and (a) and (b) end `Check timed out after 60.0s`,
and (c) ends `TimeoutError: an allowed TagQueue: the run budget ended first; not graded`.
What is ruled out by PROBING the assembled emulator: a role created under `/sim2real/behav/` carries
its path into the ARN `CreateRole` reports, and an identity policy on it grants a session of it
immediately; a second role whose trust policy names that path-bearing ARN admits `AssumeRole` by a
session of the first role, immediately, both at the default path and under the path.
`ResyncMFADevice` is implemented
(`services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/resync_mfa_device.rs`),
authenticates a PAIR of codes over a wider resync span than an enable
(`PASS_CODE_RESYNC_DRIFT_STEPS`), records nothing until a pair is accepted and refuses a pair at or
before the step the last synchronisation recorded, and `EnableMFADevice` records no synchronised
step — so the first resync after an enable is accepted with the pair the current step emits and no
window has to pass for it. None of the four therefore waits on a propagation this emulator delays;
the replay reports only the checks' own harness frames and the last observation, so the next step is
the check sources.
Traces: iam.op-contract-resync-mfa-device,
iam.principal-arn-of-a-role-under-a-path-in-trust-and-resource-conditions,
iam.session-of-a-deleted-role-against-resource-policies,
iam.unqualified-operator-on-multivalued-key-never-matches.

## Steps to Reproduce
1. Cause 1: CreateRole, AssumeRole with a session policy
   `[{Allow *}, {Deny *, Condition: {Null: {<key>: "true"}}}]` for aws:PrincipalOrgID and
   aws:ResourceOrgID. With that session call dynamodb:DescribeTable and s3:ListBucket; both must
   succeed, and observed both are denied with the explicit-session-policy-deny message. The gates
   now answer both keys — send `organizations:CreateOrganization` first and the same probes succeed
   (`services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/organization_condition_keys.rs`
   and its counterparts in the S3 and KMS crates drive exactly that) — so what is left is whether
   the account is a member of one without that call.
2. Cause 2: put an identity policy on a role allowing s3:GetObject but withhold it with a
   permissions boundary and, separately, with a session policy; PutBucketPolicy naming
   `arn:aws:iam::<account>:root` as Principal; GetObject as that session and poll — both legs must
   settle (AccessDenied); observed the account form never settles within 150 s, one leg answering
   OK. Use an AWS-MANAGED policy as the boundary to reproduce what remains: with a boundary whose
   document the account's own store holds, both legs settle correctly.
3. Cause 3: put an SQS queue policy and an S3 bucket policy each with
   `{Effect: Deny, NotPrincipal: {AWS: [<account root>, <role arn>]}, Action: *, Resource: *}`;
   call both services as that role; observed one of the four graded calls stays AccessDenied for
   180 s. The documents are stored by both services and every operation both suites probe is
   answered correctly, so identify the four graded calls first.
4. Cause 4: (a) CreateVirtualMFADevice + EnableMFADevice, then ResyncMFADevice with two
   consecutive TOTP codes and with a bad code — both must answer promptly (200 /
   InvalidAuthenticationCode 'Authentication code for device is not valid.'); (b) CreateRole under
   `/sim2real/behav/` and a second role whose trust policy names it, then AssumeRole and poll;
   (c) AssumeRole a role, DeleteRole it, then use the session against a resource policy and poll;
   (d) attach a policy allowing sqs:TagQueue and poll TagQueue until allowed. All must settle
   within seconds; observed none does.
