Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3files.create-mount-session-issues-endpoints-for-file-system s3files.create-mount-session-unknown-file-system-rejected
Issue-Shape-Id: com.amazonaws.s3files#S3Files
Issue-Key: s3files|CreateMountSession|ConflictException
Issue-Finder-Service: com.amazonaws.s3files#S3Files
Issue-Trace-Services: com.amazonaws.s3files#S3Files
Issue-Commit: 44ecfae3a6eb01d713005d3cb4d3f468073a72cd

# s3files: CreateMountSession refuses every available file system with 409 ConflictException "no available mount target" — endpoints are only derived from explicitly created mount targets

> _Note: this issue was identified against the code base at commit `44ecfae3a6eb01d713005d3cb4d3f468073a72cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMountSession

## Description
One root cause behind both failing CreateMountSession checks of this suite.

--- Cause 1 of 1: CreateMountSession treats an explicitly created mount target as a precondition, so an `available` file system that has none can never be mounted ---

AWS: Smithy (services/service-com-amazonaws-s3files-s3files/smithy-model/com-amazonaws-s3files-s3files.json) — CreateMountSession POST /file-systems/{fileSystemId}/mount-sessions, success 200, output CreateMountSessionResponse{fileSystemId, preferredAvailabilityZoneId, endpoints: MountSessionEndpoints of MountSessionEndpoint{availabilityZoneId, ipv4Address (@length 7..15, @pattern ^[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}$), ipv6Address, port, mountToken (@sensitive, @length ..4096), issuedAt}}; modeled errors ConflictException (409), ResourceNotFoundException (404), ValidationException (400), ThrottlingException (429), InternalServerException (500). Operation doc: "Creates a mount session for an S3 File System and returns a set of endpoints that you can use to mount the file system." The doc for `preferredAvailabilityZoneId` states the preference is best effort and that "if an endpoint in the preferred Availability Zone isn't available, endpoints in another Availability Zone are returned instead of failing the request" — i.e. the service has endpoints to return for an available file system independently of the request. Recorded behavior: a file system created with CreateFileSystem over a versioned bucket and a service role, polled until GetFileSystem reports status 'available', and with NO CreateMountTarget call of any kind, answers CreateMountSession 200 with a non-empty `endpoints` list — distinct IPv4 addresses, zones drawn from the Region's availability zones, a port, a mount token and an issuedAt no earlier than the file system's creationTime; the same request with no preferredAvailabilityZoneId also returns endpoints and omits preferredAvailabilityZoneId from the response. The only ConflictException the recording shows on this path is the transient one while provisioning finishes, with the fixed message "The file system is still being configured. Please try again later." — the recorded checks retry exactly that message and no other. Hypothesis (neither the model nor the recording states the mechanism): AWS provisions the file system's mountable endpoints as part of bringing it to 'available', so a caller never has to create a mount target first.

Emulator: every CreateMountSession against a file system this suite brought to 'available' is refused 409 ConflictException with the message "The file system '<fileSystemId>' cannot be mounted because it has no available mount target. You must create a mount target, and then try again." (fixed text is that sentence; the only variable part is the file system id taken from the request/state). The handler computes the response's endpoints purely from mount-target records held in state (crate::state::mount_session_placements) and converts an empty placement list into the 409, so with no CreateMountTarget call there is no endpoint source at all and the operation's whole success path is unreachable. The status/code/message are self-consistent, but the precondition itself does not exist on AWS.

Why: a client that follows the documented flow — create a file system, wait for 'available', create a mount session, mount at the returned endpoints — is refused with a retryable-looking 409 that never clears, and the message instructs it to call CreateMountTarget, an operation the recorded flow never calls. Because the refusal fires before any other check in the operation, the modeled 404 path is also unreachable: a request naming a file-system id that does not exist cannot be distinguished, since the available-file-system control call in front of it already fails. Every downstream mount, token and endpoint behavior is dead code for a caller.

Fix: CreateMountSession's handler and the file-system state it reads from (services/service-com-amazonaws-s3files-s3files/src/ops/create_mount_session.rs and the mount-session placement rules in crate::state) must have endpoints for an 'available' file system without an explicit CreateMountTarget — i.e. the file-system lifecycle should materialize the service-provisioned endpoints when it settles to 'available', and the 409 should be reserved for the states AWS refuses with (the still-being-configured case), not for "no mount target record".

Traces: s3files.create-mount-session-issues-endpoints-for-file-system (happy path: endpoints, zones, ports, tokens, issue times, and the no-preference variant), s3files.create-mount-session-unknown-file-system-rejected (its available-file-system control call is refused the same way, before the unknown-id refusal it exists to assert).

Note: the open issue 20261022T204614Z-s3files-six-control-plane-fidelity-defects-missing-nested.md covers six other s3files control-plane defects (nested-member validation, clientToken dedupe, roleArn lifecycle, GetFileSystemPolicy stub, not-found message text, collection constraint-message rendering). None of them names CreateMountSession or the mount-session endpoint source, so this cause is not covered by it.

## Evidence
Suite: simparity-behavioral-aws-v1. s3files 21/26 passed; 2 of the 5 failures are these CreateMountSession ones (the other 3 are OWNED by an existing issue and were skipped).

[error] s3files.create-mount-session-issues-endpoints-for-file-system
  Setup (all succeeded): create versioned bucket + IAM role trusting the service, CreateFileSystem, poll GetFileSystem until status == 'available' (it did reach 'available'), ec2 DescribeAvailabilityZones for the Region's zone ids.
  Call: create_mount_session(fileSystemId=<available fs>, preferredAvailabilityZoneId=<first zone id>, networkOrigin='AWS_NETWORK').
  Expected: HTTP 200 with endpoints[] non-empty, each endpoint carrying a distinct ipv4Address, an availabilityZoneId inside the Region, a port in 1..65535, a mountToken of 1..4096 chars and an issuedAt >= creationTime - 5s; fileSystemId echoed; preferredAvailabilityZoneId echoed.
  Actual: botocore.errorfactory.ConflictException: An error occurred (ConflictException) when calling the CreateMountSession operation: The file system 'fs-71de8974b922cbbbc' cannot be mounted because it has no available mount target. You must create a mount target, and then try again.
  The check's retry loop only tolerates ConflictException whose message is "The file system is still being configured. Please try again later."; this different message is raised immediately.

[error] s3files.create-mount-session-unknown-file-system-rejected
  Expected: the control call on the available file system returns 200 with endpoints, then create_mount_session on a well-formed but nonexistent fs id is refused 404 ResourceNotFoundException with message "File system does not exist."
  Actual: the control call itself raised botocore.errorfactory.ConflictException: An error occurred (ConflictException) when calling the CreateMountSession operation: The file system 'fs-97eae930458c11791' cannot be mounted because it has no available mount target. You must create a mount target, and then try again. The 404 assertion was never reached.

Source: services/service-com-amazonaws-s3files-s3files/src/ops/create_mount_session.rs lines 203-220 — endpoints are read from store.mount_session_placements(&file_system_id, ...) and `if placements.is_empty()` returns ConflictException crate::state::file_system_not_mountable(&file_system_id). Module doc lines 8-15 state the design explicitly: "An endpoint is not minted here. The place a file system is reachable at is its mount target ... A file system reachable at none has no session to issue, which is the modelled 409."

Model references used: smithy_query closure CreateMountSession and doc CreateMountSession on services/service-com-amazonaws-s3files-s3files/smithy-model/com-amazonaws-s3files-s3files.json.

## Steps to Reproduce
Boot the emulator and run the s3files behavioral checks, or by hand with the s3files client:

1. s3 create_bucket(<unique name>, LocationConstraint=<region> outside us-east-1) and put_bucket_versioning(Status='Enabled').
2. iam create_role(<unique name>) trusting the file-system service principal, plus an inline policy granting s3:ListBucket/GetObject*/PutObject*/DeleteObject*/AbortMultipartUpload on the bucket and its objects.
3. s3files create_file_system(bucket=<bucket arn>, roleArn=<role arn>) -> note fileSystemId.
4. Poll s3files get_file_system(fileSystemId=...) until status != 'creating'; it settles at 'available'.
5. WITHOUT calling create_mount_target, call s3files create_mount_session(fileSystemId=<that id>, networkOrigin='AWS_NETWORK') -> observe HTTP 409 ConflictException "The file system '<id>' cannot be mounted because it has no available mount target. You must create a mount target, and then try again." Expect HTTP 200 with a non-empty endpoints list (ipv4Address, availabilityZoneId in the Region, port, mountToken, issuedAt).
6. Repeat step 5 with preferredAvailabilityZoneId=<a zone id from ec2 describe_availability_zones> -> same 409; expect 200 with the preference echoed and the endpoints ordered by it, never removed by it.
7. With the same setup, call s3files create_mount_session(fileSystemId='fs-' + <34 hex digits that name no file system>, networkOrigin='AWS_NETWORK') -> expect 404 ResourceNotFoundException "File system does not exist."; today this path cannot even be reached because step 5's control call fails first.
