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

# iam: the policy-evaluation causes still open — the two ORGANIZATION condition keys, the account-root bucket-policy leg under an UNREADABLE boundary, one graded call of the NotPrincipal matrix, and four propagation polls that never settle

> _Provenance: these are the causes of
> `20261129T090000Z-iam-four-policy-evaluation-causes-still-open.md` that its fix did NOT close.
> That fix closed two legs of cause 2 and the write-side defect of cause 3 (both pinned by new
> suites, see below); its report has moved to `issues/things-that-now-work/`. The seven keys
> above are re-filed here unchanged so a later scan still owns them. The findings below are what
> that fix ESTABLISHED by probing the assembled emulator rather than by reading code; nothing
> below is fixed._
>
> _RESOLUTION of this report: the PUBLICATION half of cause 1 is closed — Amazon DynamoDB's,
> Amazon S3's and AWS KMS's authorization gates now answer `aws:PrincipalOrgID` and
> `aws:ResourceOrgID` from AWS Organizations' own store and publish both keys, pinned by a new
> `tests/all/organization_condition_keys.rs` suite in each of those three crates. Its CORRECTION
> paragraph below is WRONG and was disproved by reading the Organizations store and its suites:
> mounting that control plane records NO membership
> (`services/service-com-amazonaws-organizations-awsorganizationsv20161128/tests/all/mount_records_no_membership.rs`),
> so the account belongs to no organization until a request puts it in one and both keys
> correctly carry no value. The seven keys above, cause 1's remaining MEMBERSHIP half and causes
> 2, 3 and 4 are NOT closed and are re-filed, with what has since been established about each, in
> `issues/things-that-do-not-work/20261224T090000Z-iam-policy-evaluation-causes-still-open.md`,
> so a later scan still owns them._

## Operation
AssumeRole

## Description

=== Cause 1 of 4: the two ORGANIZATION condition keys are absent from every per-service request context ===
AWS: `aws:PrincipalOrgID` and `aws:ResourceOrgID` are "included in the request context only if the
principal is a member of an organization" (IAM User Guide, "AWS global condition context keys"), so
in the recorded account — which belongs to one — a session policy of the form
`{Effect: Deny, Action: "*", Resource: "*", Condition: {Null: {<key>: "true"}}}` does NOT match and
every probe (`dynamodb:DescribeTable`, `s3:ListBucket`, …) succeeds.
Emulator: every probe is refused — `('AccessDeniedException', 'User: <role>/… is not authorized to
perform: dynamodb:DescribeTable on resource: <table> with an explicit deny in a session policy')`.
CORRECTION to the previous report, which this fix established by reading the store rather than the
gates: the premise that "the emulator's account belongs to no organization" is WRONG. Mounting AWS
Organizations PRESENTS the account this emulator serves as a MEMBER of an organization another
account manages (`services/service-com-amazonaws-organizations-awsorganizationsv20161128/src/state.rs`,
the environment the control plane records, which is why
`services/service-com-amazonaws-sqs-amazonsqs/tests/all/queue_policy_authorization.rs` has to CLEAR
that membership before its own cases), so `caller_organization()` answers with an organization on
the assembled emulator and `aws:PrincipalOrgID` has a value to carry. Nothing about organization
membership has to be decided.
What is left is therefore the SAME mechanical gap the previous fix closed for the other four keys of
this matrix: the gates do not PUBLISH the two keys, so a `Null` clause over them is left undecided
and the `Deny` wins fail-closed. The gate to copy is
`services/service-com-amazonaws-sqs-amazonsqs/src/state/authorization.rs`
(`organization_context` / `resource_owner_context`, reading AWS Organizations' own store through
`caller_organization`, both keys in `PUBLISHED_CONDITION_KEYS`); the gates that need it are
`services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/state/authorization.rs`,
`services/service-com-amazonaws-s3-amazons3/src/service/authorization.rs`
(`PUBLISHED_CONDITION_KEYS` carries `aws:ResourceAccount` but neither organization key) and the KMS
and Lambda gates the original matrix also probes. Each needs that service crate to take the
Organizations crate as a dependency, as SQS's does. Watch the rows that currently rely on the keys
being UNMODELLED — `services/service-com-amazonaws-s3-amazons3/tests/all/connection_condition_keys.rs`
names `aws:PrincipalOrgID` as "a key this service does not model" and
`tests/all/identity_authorization.rs` has a `StringLike`/`o-*` row over it — which have to be
re-pointed at a key those gates really do not answer.
Traces: iam.condition-key-presence-per-service-through-null-session-policies.

=== Cause 2 of 4: the `account` leg of the bucket-policy matrix, under a boundary this emulator cannot read ===
AWS: a bucket policy naming the caller's ACCOUNT (`arn:aws:iam::<account>:root`) delegates to the
account, so the identity-based policy still has to allow the action and the caps on the credential
still bound it; the read is refused `AccessDenied`. When the bucket policy names the ROLE the
refusal names the withholding policy type (`permissions boundary` / `session policy`), and when it
names the SESSION the read succeeds.
What the previous fix established and closed: the whole matrix was measured on the assembled
emulator (S3 beside IAM and STS on one engine), which answered — before that fix — `session`
(boundary OK, session policy AccessDenied), `role` (boundary OK, session policy AccessDenied),
`account` (boundary AccessDenied, session policy AccessDenied). Two of those six legs were wrong
and are now right: a grant naming the SESSION escapes both caps, and a grant naming the ROLE is
bounded by the boundary as well as by the scope
(`services/service-com-amazonaws-s3-amazons3/src/service/request_authorization.rs`'s `denial`,
pinned by `tests/all/bucket_policy_grant_against_the_caps_on_a_session.rs`).
Emulator, still: the check's `account` form does not settle — 150 s of polling, last observation
`('AccessDenied', 'OK')`, UNCHANGED by the fix above, so the leg answering `OK` is one the measured
matrix does not reproduce with a boundary this emulator HOLDS. The remaining candidate, and the
next thing to test, is a boundary naming an AWS-MANAGED policy: `permissions_boundary_document`
resolves no document for one, and `Caller::boundary` is then `None` — "a ceiling it cannot read,
which caps nothing" — so the account-root leg is served where AWS refuses it. That is the same gap
as `issues/things-that-do-not-work/20261211T194948Z-iam-aws-managed-policy-catalog-and-service-last-accessed.md`:
until the catalog carries those documents, a boundary naming one withholds nothing.
Traces: iam.bucket-policy-grant-to-role-session-or-account-under-a-boundary-or-session-policy.

=== Cause 3 of 4: one of the four graded calls of the NotPrincipal matrix stays denied ===
AWS: `NotPrincipal` with `Effect: Deny` in an SQS queue policy or an S3 bucket policy denies
everyone EXCEPT the listed principals, matched at each principal level (account root, role ARN,
assumed-role session ARN).
Emulator: one of the four graded calls stays denied for 180 s — last observation
`('OK', 'OK', 'AccessDenied', 'OK')`.
What the previous fix established and closed: the WRITE of the document that matrix is written in
was refused by Amazon SQS, because `Action: "*"` — IAM's bare wildcard, which the data-perimeter
shape states because it is about every action of every service — was held to this service's
published action NAMES and refused `InvalidParameterValue`; a refused write leaves the queue
carrying the policy it had, so no version of the document ever decided anything. That is fixed
(`services/service-com-amazonaws-sqs-amazonsqs/src/state/authorization.rs`'s `names_an_action`,
pinned by `tests/all/queue_policy_every_action_wildcard.rs`), and the replay's last observation is
unchanged by it, so the denied call is elsewhere.
What else was ruled out, by probing rather than by reading: `::service_common::iam_authorization`'s
`NotPrincipal` reading is right at all three levels, and S3 answers `GetObject`, `HeadObject`,
`ListObjectsV2`, `PutObject`, `DeleteObject`, `GetBucketTagging` and `ListBuckets` correctly under
`{Deny, NotPrincipal: [account root, role arn], Action: "*", Resource: "*"}`; Amazon SQS answers
`SendMessage`, `GetQueueAttributes`, `TagQueue` and `ReceiveMessage` correctly under the same
document at all three exception levels. So the denied call is an operation neither probe covers —
the next step is WHICH four calls the check grades, not more code reading.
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
What was ruled out by PROBING the assembled emulator (S3 beside IAM and STS on one engine): a role
created under `/sim2real/behav/` carries its path into the ARN `CreateRole` reports, and an
identity policy on it grants a session of it immediately; a second role whose trust policy names
that path-bearing ARN admits `AssumeRole` by a session of the first role, immediately, both at the
default path and under the path. `ResyncMFADevice` records nothing until a pair is accepted, and
`EnableMFADevice` records no synchronised step, so the first resync after an enable is accepted
with the pair the current step emits — no window has to pass for it. None of the four therefore
waits on a propagation this emulator delays; the replay reports only the checks' own harness frames
and the last observation, so the next step is the check sources.
Traces: iam.op-contract-resync-mfa-device,
iam.principal-arn-of-a-role-under-a-path-in-trust-and-resource-conditions,
iam.session-of-a-deleted-role-against-resource-policies,
iam.unqualified-operator-on-multivalued-key-never-matches.

## Steps to Reproduce
1. Cause 1: CreateRole, AssumeRole with a session policy
   `[{Allow *}, {Deny *, Condition: {Null: {<key>: "true"}}}]` for aws:PrincipalOrgID and
   aws:ResourceOrgID. With that session call dynamodb:DescribeTable and s3:ListBucket; both must
   succeed, and observed both are denied with the explicit-session-policy-deny message.
2. Cause 2: put an identity policy on a role allowing s3:GetObject but withhold it with a
   permissions boundary and, separately, with a session policy; PutBucketPolicy naming
   `arn:aws:iam::<account>:root` as Principal; GetObject as that session and poll — both legs must
   settle (AccessDenied); observed the account form never settles within 150 s, one leg answering
   OK. The legs the role and the session forms answer are pinned by
   `services/service-com-amazonaws-s3-amazons3/tests/all/bucket_policy_grant_against_the_caps_on_a_session.rs`;
   use an AWS-MANAGED policy as the boundary to reproduce what remains.
3. Cause 3: put an SQS queue policy and an S3 bucket policy each with
   `{Effect: Deny, NotPrincipal: {AWS: [<account root>, <role arn>]}, Action: *, Resource: *}`;
   call both services as that role; observed one of the four graded calls stays AccessDenied for
   180 s. The documents are now stored by both services, and the operations both suites probe are
   answered correctly, so identify the four graded calls first.
4. Cause 4: (a) CreateVirtualMFADevice + EnableMFADevice, then ResyncMFADevice with two
   consecutive TOTP codes and with a bad code — both must answer promptly (200 /
   InvalidAuthenticationCode 'Authentication code for device is not valid.'); (b) CreateRole under
   `/sim2real/behav/` and a second role whose trust policy names it, then AssumeRole and poll;
   (c) AssumeRole a role, DeleteRole it, then use the session against a resource policy and poll;
   (d) attach a policy allowing sqs:TagQueue and poll TagQueue until allowed. All must settle
   within seconds; observed none does.
