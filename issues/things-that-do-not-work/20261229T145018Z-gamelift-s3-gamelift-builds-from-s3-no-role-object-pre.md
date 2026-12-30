Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: gamelift__s3.build-from-s3-with-role-lacking-object-read-rejected gamelift__s3.build-storage-location-object-version-selects-retrieved-bytes gamelift__s3.build-upload-to-minted-location-lands-encrypted-and-readies-build gamelift__s3.request-upload-credentials-after-upload-ready-rejected gamelift__s3.upload-credentials-refused-beyond-their-own-build-key
Issue-Key: gamelift__s3.build-from-s3-with-role-lacking-object-read-rejected|_refused#20|AssertionError|raise AssertionError(f"expected CreateBuild to be refused, but it succeeded: {result!r}")
Issue-Key: gamelift__s3.build-storage-location-object-version-selects-retrieved-bytes|run#22|AssertionError|assert seen == ("READY", size), (
Issue-Key: gamelift__s3.build-upload-to-minted-location-lands-encrypted-and-readies-build|run#21|AssertionError|assert time.monotonic() < end, "the uploaded build never reached READY"
Issue-Key: gamelift__s3.request-upload-credentials-after-upload-ready-rejected|_until_not_initialized#16|AssertionError|assert time.monotonic() < deadline, f"build still INITIALIZED after {cap:.0f}s"
Issue-Key: gamelift__s3.upload-credentials-refused-beyond-their-own-build-key|run#17|AssertionError|assert got == want, f"listing the upload bucket: expected {want!r}, got {got!r}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.gamelift#GameLift com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# GameLift builds from S3: no role/object pre-flight, ObjectVersion ignored, uploaded builds never become READY, and the session-policy denial is worded wrongly

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBuild

## Description
Five net-new root causes in the GameLift build/S3 path.

Cause 1 of 5: CreateBuild accepts a StorageLocation whose RoleArn cannot read the object.
AWS: CreateBuild assumes the StorageLocation.RoleArn and reads the named object, refusing with a 400 InvalidRequestException when the role lacks s3:GetObject on it. Smithy: CreateBuild declares InvalidRequestException/UnauthorizedException; the pre-flight is recorded behavior only.
Emulator: the call returns HTTP 200 with a Build in status INITIALIZED and the StorageLocation echoed back.
Why: a client gets a build that can never be fetched, and a negative test of the role pre-flight passes vacuously.
Fix: the CreateBuild handler's StorageLocation pre-flight.
Traces: gamelift__s3.build-from-s3-with-role-lacking-object-read-rejected.

Cause 2 of 5: StorageLocation.ObjectVersion is ignored when the build is fetched.
AWS: when ObjectVersion is set, GameLift retrieves exactly that version of the object, so the build's size reflects the pinned version's bytes.
Emulator: the pinned build reads back 2251 bytes where the pinned version holds 551 — the current version was fetched.
Why: a client pinning a build to an object version gets whatever the key holds now, so a later overwrite silently changes the deployed build.
Fix: the build-fetch path's S3 read — pass ObjectVersion through to GetObject.
Traces: gamelift__s3.build-storage-location-object-version-selects-retrieved-bytes.

Cause 3 of 5: a build uploaded to a minted upload location never reaches READY.
AWS: after RequestUploadCredentials and a successful upload to the minted StorageLocation, the build transitions INITIALIZED -> READY and its SizeOnDisk reflects the uploaded bytes.
Emulator: the build never leaves INITIALIZED (one check times out waiting for READY, another reports 'build still INITIALIZED after 5s').
Why: every workflow that waits for a build to become READY before creating a fleet blocks forever.
Fix: the gamelift build state machine — observe the upload into the minted location and advance the build's status.
Traces: gamelift__s3.build-upload-to-minted-location-lands-encrypted-and-readies-build, gamelift__s3.request-upload-credentials-after-upload-ready-rejected.

Cause 4 of 5: RequestUploadCredentials after the build is READY is not refused.
AWS: once a build is READY, RequestUploadCredentials for it is refused with a 400 InvalidRequestException; fresh upload credentials are only vended while the build is INITIALIZED.
Emulator: the precondition cannot even be reached because the build stays INITIALIZED (cause 3), and no refusal path exists.
Why: a client can keep re-uploading over a released build.
Fix: the RequestUploadCredentials handler's status guard, once cause 3 is fixed.
Traces: gamelift__s3.request-upload-credentials-after-upload-ready-rejected.

Cause 5 of 5: the upload credentials' session-policy denial is worded as a missing allow instead of an explicit deny.
AWS: the scoped-down session policy on the vended federated-user credentials denies everything outside the build's own key, and S3's refusal reads "User: arn:aws:sts::<account>:federated-user/<build id> is not authorized to perform: s3:ListBucket on resource: \"arn:aws:s3:::<bucket>\" with an explicit deny in a session policy" — fixed text with the principal, action, resource taken from the request.
Emulator: the same call answers "... because no session policy allows the s3:ListBucket action", i.e. the implicit-deny wording.
Why: a client (or an operator) distinguishing an explicit session-policy deny from a missing grant reads the wrong cause and cannot tell a scoped credential from an unscoped one.
Fix: the session-policy evaluation in the credential-vending path / S3 authorization message selection.
Traces: gamelift__s3.upload-credentials-refused-beyond-their-own-build-key.

## Evidence
build-from-s3-with-role-lacking-object-read-rejected: AssertionError: expected CreateBuild to be refused, but it succeeded: {'Build': {... 'Status': 'INITIALIZED' ...}, 'StorageLocation': {...}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}.
build-storage-location-object-version-selects-retrieved-bytes: AssertionError: pinned build reads ('READY', 2251); the version it should fetch holds 551 bytes.
build-upload-to-minted-location-lands-encrypted-and-readies-build: AssertionError: the uploaded build never reached READY.
request-upload-credentials-after-upload-ready-rejected: AssertionError: build still INITIALIZED after 5s.
upload-credentials-refused-beyond-their-own-build-key: expected ('AccessDenied', "... with an explicit deny in a session policy"), got ('AccessDenied', "... because no session policy allows the s3:ListBucket action").

## Steps to Reproduce
1. Put a build zip in S3, create a role that is not granted s3:GetObject on it, and call CreateBuild with that StorageLocation; observe HTTP 200.
2. Write two versions of one key and call CreateBuild with ObjectVersion pinned to the first; compare the build size to that version's bytes.
3. Call CreateBuild without a StorageLocation, RequestUploadCredentials, upload to the minted location, and poll DescribeBuild; it stays INITIALIZED.
4. With the vended credentials, call ListBucket on the upload bucket and compare the AccessDenied message to the sentence above.
