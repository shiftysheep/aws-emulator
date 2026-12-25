Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: customer-profiles.segment-snapshot-exports-the-member-profile-to-the-destination
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles.segment-snapshot-exports-the-member-profile-to-the-destination|run#32|AssertionError|assert seen == want, f"GetSegmentSnapshot answered {seen!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 7d53d86bca50e441f58a17dd5d021d9dedd0ebca

# customer-profiles GetSegmentSnapshot echoes DestinationUri verbatim instead of the normalized destination AWS stores (trailing '/' not stripped)

> _Note: this issue was identified against the code base at commit `7d53d86bca50e441f58a17dd5d021d9dedd0ebca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSegmentSnapshot

## Description
Cause 1 of 1: the segment-snapshot destination is echoed back exactly as the caller spelled it, instead of the normalized S3 prefix AWS records for the snapshot job. Failing check: customer-profiles.segment-snapshot-exports-the-member-profile-to-the-destination.

AWS: recorded behavior only. The Smithy model (CreateSegmentSnapshot.DestinationUri -> string1To255, @length 1..255; GetSegmentSnapshot output DestinationUri -> string1To255) states no normalization rule, so the requirement comes from the recording: a CreateSegmentSnapshot whose DestinationUri names an S3 prefix with a trailing slash (`s3://<bucket>/<prefix>/`) is read back by GetSegmentSnapshot with that trailing slash removed (`s3://<bucket>/<prefix>`). The destination AWS reports is the canonical prefix it writes under, not the literal request string. Every other member of the same read (SnapshotId, Status=COMPLETED, DataFormat, RoleArn) matched, so the divergence is isolated to DestinationUri. Hypothesis: Customer Profiles canonicalizes the S3 URI (strips the trailing key separator) when it persists the snapshot job, and serves the persisted value.

Emulator: GetSegmentSnapshot answers DestinationUri with the request string unchanged, including the trailing slash. Replay output: GetSegmentSnapshot answered {'SnapshotId': '<32 hex>', 'Status': 'COMPLETED', 'DataFormat': 'JSONL', 'RoleArn': 'arn:aws:iam::<account>:role/<role>', 'DestinationUri': 's3://<bucket>/exports/'}, expected the same record with 'DestinationUri': 's3://<bucket>/exports'. (Bucket name, role name, account id and snapshot id in that line are per-run values from the request and the emulator's state; the requirement is only that the trailing '/' of the requested prefix is absent from the read-back value.)

Why: a client that reads the snapshot's destination back from GetSegmentSnapshot — to build the S3 prefix it then lists or to compare it against the destination it configured — gets a value that differs from AWS's by a trailing separator. Code that concatenates the returned URI with a key produces a doubled separator ('exports//file.jsonl'), and code that compares the returned destination with its own canonical form (as this check does) reports a mismatch against a snapshot that in fact completed correctly.

Fix: the destination belongs normalized in the snapshot record written by the CreateSegmentSnapshot handler (strip a trailing '/' from DestinationUri before storing it in the segment-snapshot state), so that the GetSegmentSnapshot handler's serializer echoes the canonical prefix; alternatively normalize on the read path in the GetSegmentSnapshot handler. Both handlers are implemented, so this is a projection defect, not a stub.

Traces: customer-profiles.segment-snapshot-exports-the-member-profile-to-the-destination (assertion at line 124 of the check: `assert seen == want`). Handler files: services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/create_segment_snapshot.rs and .../src/ops/get_segment_snapshot.rs.

Note: this is not covered by any open customer-profiles issue; the nearest, 20261212T232723Z-customer-profiles-getsegmentmembership-invents-a-lastcomputedat-and-rewords.md, is about GetSegmentMembership, and 20261213T131433Z-customer-profiles-listsegmentdefinitions-omits-aws-default-segment-definitions.md is about ListSegmentDefinitions.

## Evidence
Check customer-profiles.segment-snapshot-exports-the-member-profile-to-the-destination, mismatch at check line 124.
Request: CreateSegmentSnapshot(DomainName=<domain>, SegmentDefinitionName=<segment>, DataFormat='JSONL', RoleArn=<role arn>, DestinationUri='s3://<bucket>/exports/')
Expected (AWS, from the recording): GetSegmentSnapshot -> {'SnapshotId': <same 32-hex id>, 'Status': 'COMPLETED', 'DataFormat': 'JSONL', 'RoleArn': <same role arn>, 'DestinationUri': 's3://<bucket>/exports'}
Actual (emulator): GetSegmentSnapshot -> {'SnapshotId': <same 32-hex id>, 'Status': 'COMPLETED', 'DataFormat': 'JSONL', 'RoleArn': <same role arn>, 'DestinationUri': 's3://<bucket>/exports/'}
AssertionError: GetSegmentSnapshot answered {... 'DestinationUri': 's3://sim2real-behav-cpsnap-<id>/exports/'}, expected {... 'DestinationUri': 's3://sim2real-behav-cpsnap-<id>/exports'}
Only DestinationUri diverges; status, data format, role ARN and snapshot id all match. HTTP status was 200 on both sides (no error code involved).

## Steps to Reproduce
1. CreateDomain with any name, DefaultExpirationDays=1.
2. CreateProfile twice in that domain (one with FirstName='Jane', one with FirstName='John'); keep the first ProfileId.
3. CreateSegmentDefinition with SegmentGroups selecting FirstName INCLUSIVE ['Jane'].
4. CreateSegmentSnapshot(DomainName=<domain>, SegmentDefinitionName=<segment>, DataFormat='JSONL', RoleArn=<an IAM role the profile service can assume>, DestinationUri='s3://<bucket>/exports/') — note the trailing slash on the prefix.
5. Poll GetSegmentSnapshot(DomainName, SegmentDefinitionName, SnapshotId) until Status leaves IN_PROGRESS.
6. Inspect DestinationUri in the answer: the emulator returns 's3://<bucket>/exports/'; AWS returns 's3://<bucket>/exports'.
