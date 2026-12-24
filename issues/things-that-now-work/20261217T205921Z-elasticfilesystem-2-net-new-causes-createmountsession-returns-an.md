Issue-Source: trace-sweep-divergence
Issue-Trace: efs-mount-session-endpoints
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: efs-mount-session-endpoints efs-mount-target-security-groups-id-validation
Issue-Shape-Id: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Key: elasticfilesystem|CreateMountSession|2xx->2xx|$.Endpoints[*]
Issue-Key: elasticfilesystem|DescribeMountTargetSecurityGroups|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Trace-Services: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# elasticfilesystem: 2 net-new causes — CreateMountSession returns an empty Endpoints list, and DescribeMountTargetSecurityGroups emits its two validation errors in the wrong order

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMountSession

## Description
Two net-new root causes in the emulator's Amazon EFS (elasticfilesystem) surface. Both are reached on a healthy, bootstrapped emulator; neither is covered by any open issue (the open EFS issues cover pagination tokens, mount-target NetworkInterfaceId/DUAL_STACK, CloudFormation EFS resources and backup jobs — none of them touch CreateMountSession or the ordering of restJson validation errors).

Cause 1 of 2: CreateMountSession returns 200 with no mount endpoints at all.
AWS: Smithy (com.amazonaws.efs) — CreateMountSession, POST /2015-02-01/file-systems/{FileSystemId}/mount-sessions, success code 200, output CreateMountSessionResponse with members FileSystemId, PreferredAvailabilityZoneId and Endpoints -> MountSessionEndpoints (list of MountSessionEndpoint). MountSessionEndpoint members: AvailabilityZoneId, Ipv4Address (IpAddress, @length 7..15, pattern ^[0-9]{1,3}\\.[0-9]{1,3}\\.[0-9]{1,3}\\.[0-9]{1,3}$), Ipv6Address (@length 3..39), Port (MountSessionPort, default 0), MountToken (@length 0..4096, @sensitive — documented as "an opaque token that the client presents when it connects to this endpoint to mount the file system") and IssuedAt (timestamp). A successful CreateMountSession on an available file system therefore returns at least one endpoint describing where and how to mount: an availability-zone id, an address, the NFS port (443 for a mount session), a mount token and an issue time. The recording confirms this: the response carries Endpoints[0] with AvailabilityZoneId, Ipv4Address, Ipv6Address, IssuedAt, MountToken and Port = 443 (the per-run address/token/timestamp values are environment-specific and are not themselves the requirement; the presence and shape of the member are).
Emulator: answers 200 but the body has no Endpoints entries — replay reports "$.Endpoints[0]: missing (expected {'AvailabilityZoneId': ..., 'Ipv4Address': ..., 'Ipv6Address': ..., 'IssuedAt': ..., 'MountToken': ..., 'Port': 443}, got None)". The list is absent or empty, so no endpoint is ever issued.
Why: a client that calls CreateMountSession to obtain a mount endpoint gets a success with nothing to connect to. The mount token is the credential for the mount, so every downstream mount attempt fails with no error to explain it; SDK callers that index Endpoints[0] raise an index/None error on a 200 response.
Fix: the CreateMountSession handler and its state — it must materialize a mount-session endpoint per eligible availability zone from the file system's mount targets (AvailabilityZoneId, Ipv4Address, Ipv6Address, Port 443, a generated opaque MountToken, IssuedAt = now) and the serializer must emit the Endpoints list.
Traces: efs-mount-session-endpoints#task#3.

Cause 2 of 2: DescribeMountTargetSecurityGroups reports its two MountTargetId constraint violations in the wrong order, so the combined validation message text differs from AWS's.
AWS: Smithy — DescribeMountTargetSecurityGroups.MountTargetId is an @httpLabel on MountTargetId with @length min 13 max 45 and @pattern ^fsmt-[0-9a-f]{8,40}$. A label value that violates both constraints produces one 400 whose message aggregates both failures, with the pattern violation reported FIRST and the length violation second: "2 validation errors detected: Value '<value>' at 'mountTargetId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^fsmt-[0-9a-f]{8,40}$; Value '<value>' at 'mountTargetId' failed to satisfy constraint: Member must have length greater than or equal to 13". Fixed text: "N validation errors detected: ", "Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ", "Member must have length greater than or equal to ", and the "; " separator; variable parts: the rejected value, the member path (mountTargetId), the pattern and the minimum from the model, and the error count.
Emulator: returns the same 400 and the same two clauses in the REVERSE order — length first, pattern second: "2 validation errors detected: Value 'fsmt-0000000' at 'mountTargetId' failed to satisfy constraint: Member must have length greater than or equal to 13; Value 'fsmt-0000000' at 'mountTargetId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^fsmt-[0-9a-f]{8,40}$".
Why: the aggregated message is a single string on the wire; clients, tests and log scrapers that compare or regex the message against AWS's text (and anything asserting which constraint is reported first) see a mismatch even though the status and both clauses are right.
Fix: the shared restJson input-validation component that aggregates per-member constraint failures — it must evaluate and emit constraints in AWS's order (pattern before length) when a single member violates several.
Traces: efs-mount-target-security-groups-id-validation#task#3, efs-mount-target-security-groups-id-validation#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200): 208 steps, 202 passed, 6 mismatched, score 97.1%.

Cause 1 — fixture efs-mount-session-endpoints, step task#3, service elasticfilesystem, operation CreateMountSession, verdict mismatch, expected 200 / actual 200.
  detail: $.Endpoints[0]: missing (expected {'AvailabilityZoneId': '<shaped-not-asserted>', 'Ipv4Address': '<shaped-not-asserted>', 'Ipv6Address': '<shaped-not-asserted>', 'IssuedAt': '<shaped-not-asserted>', 'MountToken': '<shaped-not-asserted>', 'Port': 443}, got None)
  Expected: Endpoints is a non-empty list whose first entry carries AvailabilityZoneId, Ipv4Address, Ipv6Address, IssuedAt, MountToken and Port 443.
  Actual: Endpoints absent/empty on an HTTP 200.

Cause 2 — fixture efs-mount-target-security-groups-id-validation, steps task#3 and task#5, service elasticfilesystem, operation DescribeMountTargetSecurityGroups, verdict mismatch, expected 400 / actual 400.
  Expected $.message: "2 validation errors detected: Value 'fsmt-0000000' at 'mountTargetId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^fsmt-[0-9a-f]{8,40}$; Value 'fsmt-0000000' at 'mountTargetId' failed to satisfy constraint: Member must have length greater than or equal to 13"
  Actual   $.message: "2 validation errors detected: Value 'fsmt-0000000' at 'mountTargetId' failed to satisfy constraint: Member must have length greater than or equal to 13; Value 'fsmt-0000000' at 'mountTargetId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^fsmt-[0-9a-f]{8,40}$"
  (same clauses, reversed order; status and error class match)

Model evidence: smithy_query on services/service-com-amazonaws-efs-magnolioapiservice-v20150201/smithy-model/com-amazonaws-efs-magnolioapiservice-v20150201.json — CreateMountSession output member Endpoints -> MountSessionEndpoints (list of MountSessionEndpoint{AvailabilityZoneId, Ipv4Address, Ipv6Address, Port, MountToken, IssuedAt}); DescribeMountTargetSecurityGroups input MountTargetId @length 13..45, @pattern ^fsmt-[0-9a-f]{8,40}$.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture efs-mount-session-endpoints, step task#3 — POST /2015-02-01/file-systems/{FileSystemId}/mount-sessions for an available file system that has mount targets, and inspect the 200 body: Endpoints is empty/absent instead of containing an endpoint with AvailabilityZoneId, Ipv4Address, Ipv6Address, Port 443, MountToken and IssuedAt.
4. Cause 2: replay fixture efs-mount-target-security-groups-id-validation, steps task#3 and task#5 — GET /2015-02-01/mount-targets/fsmt-0000000/security-groups (a MountTargetId that is both too short and pattern-invalid) and compare $.message: the emulator reports the length violation before the pattern violation; AWS reports the pattern violation first.
