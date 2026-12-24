Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ebs.missing-permission-put-snapshot-block-rejected
Issue-Shape-Id: com.amazonaws.ebs#Ebs
Issue-Key: ebs.missing-permission-put-snapshot-block-rejected|run#24|AssertionError|assert msg == (
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Trace-Services: com.amazonaws.ebs#Ebs
Issue-Commit: 13c6b13b154b7bb758a8888d1c844db07719aa0a

# ebs PutSnapshotBlock: the AccessDeniedException message elides the caller's principal ARN to fit ErrorMessage @length 0..256, so the denial does not carry AWS's sentence

> _Note: this issue was identified against the code base at commit `13c6b13b154b7bb758a8888d1c844db07719aa0a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSnapshotBlock

## Description
Cause 1 of 1: a PutSnapshotBlock refused by an explicit identity-based Deny is answered with the right class and the right code, but the MESSAGE is mangled: the principal ARN inside it is truncated to a prefix and replaced with the crate's elision marker, because the sentence is squeezed into the modelled ErrorMessage @length. Failing check: ebs.missing-permission-put-snapshot-block-rejected.

AWS: for a caller whose identity-based policy carries an explicit Deny on the action, EBS answers HTTP 403 AccessDeniedException (Smithy: com.amazonaws.ebs#AccessDeniedException, errorKind client, @httpError 403, members Message -> ErrorMessage and required Reason -> AccessDeniedExceptionReason) and the Message is IAM's whole sentence, with no truncation and no byte-count marker:
  "User: <principal-arn> is not authorized to perform: <action> on resource: <resource-arn> with an explicit deny in an identity-based policy"
Its FIXED text is "User: ", " is not authorized to perform: ", " on resource: " and " with an explicit deny in an identity-based policy"; its VARIABLE parts come from the request and from state — the principal the presented credential speaks for (for an AssumeRole session, sts:GetCallerIdentity's assumed-role ARN, arn:aws:sts::<account>:assumed-role/<RoleName>/<RoleSessionName>, named in full), the action ebs:PutSnapshotBlock, and the snapshot resource ARN arn:aws:ec2:<region>::snapshot/<snapshot-id>. For a typical role name and session name this sentence is ~270 characters, i.e. LONGER than the 256 the on-disk model puts on ErrorMessage (Smithy: com.amazonaws.ebs#ErrorMessage @length 0..256) — AWS does not hold this message to that bound, and the recording shows the full, unelided principal.

Emulator: the code and status are right (AccessDeniedException), and the action and resource segments match, but the principal segment is cut. The replayed message is:
  'User: arn:aws:sts::000000000000:assumed-role/sim2real-ebs-deny-role-ff339... [97 bytes] is not authorized to perform: ebs:PutSnapshotBlock on resource: arn:aws:ec2:us-west-2::snapshot/snap-e4a76833aa797def6 with an explicit deny in an identity-based policy'
The '... [<N> bytes]' run is the crate's own elision convention, not the harness's: crate::state::unauthorized_action_message divides ERROR_MESSAGE_MAX_LENGTH (256) between the two echoes (principal, resource) via service_common::validation::echoes_held_within, keeping a prefix of each and naming the whole value's byte count. The assumed-role ARN here is 97 bytes, so only its first ~67 characters survive and the rest becomes the marker; the rendered message lands at ~255 characters, exactly the budget the fit targets. Any denial whose principal plus resource exceed the share leaves the principal (and, with a longer snapshot id/region, the resource) permanently unreadable. Hypothesis: this fit was applied to the IAM sentence to satisfy ErrorMessage's modelled @length — note the resolved issue 20261215T063326Z-ebs-listsnapshotblocks-error-response.md, which required exactly this AccessDeniedException Message to be put through the fit; the recording says the real service does not shorten it, so the IAM sentence is the one message of this crate that must be emitted whole.

Why: a client that reads the denial to learn WHICH principal was refused — a test asserting the IAM sentence, an operator reading the log, any tool extracting the role/session from the ARN to point at the policy to fix — gets a value that is not an ARN at all and cannot be compared to any principal it knows. The emulator's own elision marker also leaks an internal convention into a message AWS words, so a client matching the documented sentence never matches.

Fix: in the EBS crate's authorization-refusal wording — crate::state::unauthorized_action_message (services/service-com-amazonaws-ebs-ebs/src/state.rs) and the gate that calls it (services/service-com-amazonaws-ebs-ebs/src/service/authorization.rs, Caller::refusal), which crate::ops::put_snapshot_block's authorize() raises as AccessDeniedException. The IAM sentence must be rendered with both echoes whole, like the service it emulates, rather than divided into shares of ERROR_MESSAGE_MAX_LENGTH; every operation of this crate that takes the same decision (GetSnapshotBlock, ListSnapshotBlocks, ListChangedBlocks, StartSnapshot, CompleteSnapshot) is worded by that one function and inherits the same defect.

Traces: ebs.missing-permission-put-snapshot-block-rejected — an IAM role holding {Allow ec2:DescribeSnapshots, Deny ebs:PutSnapshotBlock} writes a block to a pending snapshot; the check accepts the code AccessDeniedException and fails on the Message.

## Evidence
Check ebs.missing-permission-put-snapshot-block-rejected (file check_ebs_missing_permission_put_snapshot_block_rejected.py, line 82).

Expected (what the check asserts, and what AWS sends — fixed text with request/state values filled in):
  User: arn:aws:sts::<account>:assumed-role/<RoleName>/<RoleSessionName> is not authorized to perform: ebs:PutSnapshotBlock on resource: arn:aws:ec2:<region>::snapshot/<snapshot-id> with an explicit deny in an identity-based policy

Actual (emulator, as replayed):
  User: arn:aws:sts::000000000000:assumed-role/sim2real-ebs-deny-role-ff339... [97 bytes] is not authorized to perform: ebs:PutSnapshotBlock on resource: arn:aws:ec2:us-west-2::snapshot/snap-e4a76833aa797def6 with an explicit deny in an identity-based policy
  AssertionError: got msg='User: arn:aws:sts::000000000000:assumed-role/sim2real-ebs-deny-role-ff339... [97 bytes] is not authorized to perform: ebs:PutSnapshotBlock on resource: arn:aws:ec2:us-west-2::snapshot/snap-e4a76833aa797def6 with an explicit deny in an identity-based policy'

Status/code agree (HTTP 403, AccessDeniedException); the divergence is confined to the principal echo: the assumed-role ARN (97 bytes in this run) is replaced by a ~67-character prefix plus the crate's '... [97 bytes]' elision marker. The account id, role-name suffix, session name, region and snapshot id above are this run's values filling the template, not part of it.

Source of the elision: services/service-com-amazonaws-ebs-ebs/src/state.rs — ERROR_MESSAGE_MAX_LENGTH = 256 (line ~893) and unauthorized_action_message (lines ~987-1009), which passes [principal, resource] through service_common::validation::echoes_held_within; services/service-com-amazonaws-ebs-ebs/src/service/authorization.rs lines ~277-284 call it for every refusal. Model: com.amazonaws.ebs#ErrorMessage @length 0..256; com.amazonaws.ebs#AccessDeniedException @httpError 403.

## Steps to Reproduce
1. Create an IAM role with a trust policy allowing the account root to assume it.
2. Put an inline role policy on it: Allow ec2:DescribeSnapshots on '*', Deny ebs:PutSnapshotBlock on '*'.
3. sts:AssumeRole into it with a RoleSessionName (e.g. sim2real-ebs-deny-test) and build an ebs client from the returned credentials.
4. With admin credentials, ebs:StartSnapshot(VolumeSize=1) to get a pending snapshot id.
5. With the restricted credentials, call PutSnapshotBlock(SnapshotId=<id>, BlockIndex=0, BlockData=<524288 random bytes>, DataLength=524288, Checksum=<base64 SHA256>, ChecksumAlgorithm='SHA256').
6. Read Error.Code and Error.Message from the ClientError. Code is AccessDeniedException as expected; Message carries a truncated principal ARN followed by '... [<N> bytes]' instead of the full arn:aws:sts::<account>:assumed-role/<RoleName>/<RoleSessionName>.
