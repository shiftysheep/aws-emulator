Issue-Source: trace-sweep-divergence
Issue-Trace: datasync-fsx-create-location-validation
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datasync-fsx-create-location-validation
Issue-Shape-Id: com.amazonaws.datasync#FmrsService
Issue-Key: datasync|CreateLocationFsxLustre|4xx->2xx|$.__type
Issue-Key: datasync|CreateLocationFsxLustre|4xx->2xx|$.datasyncErrorCode
Issue-Key: datasync|CreateLocationFsxLustre|4xx->2xx|$.errorCode
Issue-Key: datasync|CreateLocationFsxLustre|4xx->2xx|$.message
Issue-Key: datasync|CreateLocationFsxLustre|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.datasync#FmrsService
Issue-Trace-Services: com.amazonaws.datasync#FmrsService
Issue-Commit: 2519082a768c685f361b5ff9c5b2e885e7dc84c4

# DataSync CreateLocationFsxLustre accepts a nonexistent FSx filesystem ARN instead of refusing with FsxFilesystemInvalid

> _Note: this issue was identified against the code base at commit `2519082a768c685f361b5ff9c5b2e885e7dc84c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLocationFsxLustre

## Description
Cause 1 of 1: CreateLocationFsxLustre never checks that the referenced Amazon FSx file system actually exists, so it creates a location for a filesystem ARN that resolves to nothing.

AWS: CreateLocationFsxLustre takes a required FsxFilesystemArn (Smithy: CreateLocationFsxLustre.FsxFilesystemArn, required, @length max 128, @pattern ^arn:(aws|aws-cn|aws-us-gov|aws-eusc|aws-iso|aws-iso-b):fsx:[a-z\-0-9]+:[0-9]{12}:file-system/fs-[0-9a-f]+$) and is modeled with errors InternalException (500) and InvalidRequestException (400, members message/errorCode/datasyncErrorCode; doc: "This exception is thrown when the client submits a malformed request"). The ARN in the recorded request is syntactically valid, so it passes the modeled pattern; AWS then resolves it against FSx and, when no such file system exists, refuses the call. Recorded behavior: HTTP 400 with __type "InvalidRequestException", errorCode "FsxFilesystemInvalid", datasyncErrorCode "FsxFilesystemInvalid" and message "Invalid FSx filesystem, ARN: <fsxFilesystemArn>, reason: Fsx filesystem doesn't exist". In that message the fixed text is "Invalid FSx filesystem, ARN: ", ", reason: " and the reason clause "Fsx filesystem doesn't exist"; the only variable part is the FsxFilesystemArn echoed verbatim from the request (the recording's arn:aws:fsx:us-west-2:000000000000:file-system/fs-07a3a816e0fd5b9d0 is that request's value filling the template, not part of it). Note both errorCode and datasyncErrorCode carry the same token FsxFilesystemInvalid.

Emulator: answers HTTP 200 with a CreateLocationFsxLustreResponse and a freshly minted LocationArn. The replay reports "status: expected 400, got 200" and all four error members missing: $.__type, $.errorCode, $.datasyncErrorCode and $.message are None. There is no existence check on FsxFilesystemArn at all — the handler only needs the ARN to be well formed.

Why: a client that provisions a DataSync location from an FSx filesystem id it got wrong (typo, wrong account, deleted filesystem, wrong region) gets a success and a location ARN back instead of InvalidRequestException/FsxFilesystemInvalid. Code that branches on that error to re-resolve the filesystem or surface a setup error to the user never runs; the bad location is instead persisted and only fails later, at task creation or execution time, with an unrelated error — so the failure is reported in the wrong place and the ARN that caused it is no longer in hand. Negative-path tests asserting the FsxFilesystemInvalid refusal pass against AWS and fail against the emulator.

Fix: the CreateLocationFsxLustre handler's validation in the datasync service crate — after the ARN pattern check, resolve FsxFilesystemArn against the emulator's FSx filesystem state and, when it names no existing filesystem, return InvalidRequestException with HTTP 400, __type InvalidRequestException, errorCode and datasyncErrorCode both "FsxFilesystemInvalid", and the message template above with the request's ARN interpolated. The sibling CreateLocationFsx* operations take the same FSx filesystem reference and should share that resolution step.

Traces: datasync-fsx-create-location-validation#task#1 (CreateLocationFsxLustre, expected 400 FsxFilesystemInvalid, got 200).

Related but not covering this: open issue 20261220T065500Z-datasync-ec2-fsx-datasync-task-executions-through-an-fsx-for-lustre.md concerns task executions through an FSx for Lustre location reporting SUCCESS while moving no data — a dataplane defect on an already-created location, not the missing create-time filesystem existence check reported here.

## Evidence
Fixture datasync-fsx-create-location-validation, step task#1, operation CreateLocationFsxLustre.

Expected (recorded AWS response): HTTP 400
  $.__type             = "InvalidRequestException"
  $.errorCode          = "FsxFilesystemInvalid"
  $.datasyncErrorCode  = "FsxFilesystemInvalid"
  $.message            = "Invalid FSx filesystem, ARN: arn:aws:fsx:us-west-2:000000000000:file-system/fs-07a3a816e0fd5b9d0, reason: Fsx filesystem doesn't exist"
                         (fixed text: "Invalid FSx filesystem, ARN: " + <request FsxFilesystemArn> + ", reason: Fsx filesystem doesn't exist")

Actual (emulator): HTTP 200, CreateLocationFsxLustreResponse with a generated LocationArn; $.__type, $.errorCode, $.datasyncErrorCode and $.message all absent.

Replay detail verbatim:
  status: expected 400, got 200
  $.__type: missing (expected 'InvalidRequestException', got None)
  $.datasyncErrorCode: missing (expected 'FsxFilesystemInvalid', got None)
  $.errorCode: missing (expected 'FsxFilesystemInvalid', got None)
  $.message: missing (expected "Invalid FSx filesystem, ARN: arn:aws:fsx:us-west-2:000000000000:file-system/fs-07a3a816e0fd5b9d0, reason: Fsx filesystem doesn't exist", got None)

Model basis: Smithy CreateLocationFsxLustre — input FsxFilesystemArn required, @length max 128, @pattern ^arn:(aws|aws-cn|aws-us-gov|aws-eusc|aws-iso|aws-iso-b):fsx:[a-z\-0-9]+:[0-9]{12}:file-system/fs-[0-9a-f]+$; errors InternalException (500), InvalidRequestException (400) whose members are message, errorCode, datasyncErrorCode. The recorded ARN satisfies the pattern, so the refusal is a filesystem-existence check, not a syntax check.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Replay fixture datasync-fsx-create-location-validation, step task#1: call DataSync CreateLocationFsxLustre with a syntactically valid FsxFilesystemArn (matching ^arn:aws:fsx:<region>:<12-digit-account>:file-system/fs-[0-9a-f]+$) that names no FSx file system in the emulator's state, together with a valid one-element SecurityGroupArns list.
3. Observe the emulator answers HTTP 200 with a CreateLocationFsxLustreResponse containing a new LocationArn.
4. Expected: HTTP 400 with __type "InvalidRequestException", errorCode "FsxFilesystemInvalid", datasyncErrorCode "FsxFilesystemInvalid" and message "Invalid FSx filesystem, ARN: <the ARN sent>, reason: Fsx filesystem doesn't exist", and no location created.
