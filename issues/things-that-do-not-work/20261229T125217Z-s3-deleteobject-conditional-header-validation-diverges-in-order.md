Issue-Source: trace-sweep-divergence
Issue-Trace: s3-directory-bucket-conditional-deletes-remaining-branches
Issue-Step: task#37
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-directory-bucket-conditional-deletes-remaining-branches s3-directory-bucket-size-and-time-conditioned-deletes s3-directory-bucket-conditional-deletes-signed-size-and-null-version s3-delete-conditions-in-pairs-and-per-object-delete-conditions
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|DeleteObject|4xx->4xx|$.Error.Message
Issue-Key: s3|DeleteObject|4xx->4xx|$.Error.Code
Issue-Key: s3|DeleteObject|4xx->4xx|status
Issue-Key: s3|DeleteObject|2xx->2xx|$
Issue-Key: s3|DeleteObject|4xx->4xx|$.Error.Condition
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.Contents[Key="c9.txt"]
Issue-Key: s3|DeleteObject|4xx->5xx|$.Error.Code
Issue-Key: s3|DeleteObject|4xx->5xx|$.Error.Message
Issue-Key: s3|DeleteObject|4xx->5xx|status
Issue-Related: 20261225T220311Z-s3-5-net-new-wire-causes-browser-origin.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: ad06bd777a4b36a63018d4fbd947fd9ebaa969f2

# s3 DeleteObject conditional-header validation diverges in order message and body

> _Note: this issue was identified against the code base at commit `ad06bd777a4b36a63018d4fbd947fd9ebaa969f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteObject

## Description
DeleteObject's conditional headers (x-amz-if-match-size, x-amz-if-match-last-modified-time, If-Match) and the MFA header are validated in the wrong order, reported with the emulator's own wording, and the success response carries a body AWS does not send. 8 causes.

Cause 1 of 8: malformed x-amz-if-match-size value.
  AWS: recorded behavior only (the conditional delete headers are not constrained in the Smithy model). Recording: 400 with Error.Message 'Invalid Size' - fixed text, no variable part.
  Emulator: 400 with Error.Message 'Value for x-amz-if-match-size header is invalid.' - the emulator's generic bad-header wording.
  Why: a client matching on the documented message text does not recognise the refusal.
  Fix: the DeleteObject conditional-header validation's message for the size condition.
  Traces: s3-directory-bucket-conditional-deletes-remaining-branches#task#37 (6 affected steps)

Cause 2 of 8: malformed x-amz-if-match-last-modified-time value.
  AWS: recorded behavior only. Recording: 400 Error.Code 'InvalidRequest', Error.Message 'Invalid Date' - fixed text.
  Emulator: 412 Error.Code 'PreconditionFailed', Error.Message 'At least one of the pre-conditions you specified did not hold' - the unparsable timestamp is treated as a failed condition instead of a malformed request.
  Why: 412 tells the client the object changed; 400/InvalidRequest tells it the header is wrong. Retry behaviour differs.
  Fix: parse-then-evaluate ordering in the DeleteObject conditional-header validation.
  Traces: s3-directory-bucket-conditional-deletes-remaining-branches#task#50 (2 affected steps)

Cause 3 of 8: successful conditional delete returns a VersionId.
  AWS: recorded behavior only. Recording: 204 with an EMPTY body for a delete in a bucket with no versioning.
  Emulator: 204 with a body carrying {'VersionId': 'null'}.
  Why: SDKs surface a DeleteObject VersionId that AWS never returned, so callers record a version id of 'null' against an unversioned object.
  Fix: the DeleteObject serializer - omit VersionId entirely when the bucket is not versioned.
  Traces: s3-directory-bucket-conditional-deletes-remaining-branches#task#62 (5 affected steps)

Cause 4 of 8: 412 refusal names the wrong failing condition.
  AWS: recorded behavior only. Recording: 412 PreconditionFailed whose Error.Condition member names 'If-Match' - the condition AWS evaluated and failed first.
  Emulator: Error.Condition 'x-amz-if-match-size' - it reports the size condition instead.
  Why: the Condition member is the only machine-readable hint of which precondition failed; naming the wrong one sends the client to re-read the wrong attribute.
  Fix: the precedence order of conditional-header evaluation in the DeleteObject handler (If-Match before the size condition) and the Condition member it reports.
  Traces: s3-directory-bucket-size-and-time-conditioned-deletes#task#27 (2 affected steps)

Cause 5 of 8: an object a conditional delete should NOT have removed is missing from the bucket afterwards.
  AWS: recorded behavior only. Recording: ListObjectsV2 after the conditional-delete sequence reports KeyCount '7' and includes the key whose condition did not hold, with its ChecksumAlgorithm, ETag, LastModified, Size, StorageClass and ChecksumType.
  Emulator: KeyCount '6'; that key is absent - a delete whose precondition failed still removed the object.
  Why: data loss: the client is told the delete was refused but the object is gone.
  Fix: the DeleteObject handler must not mutate state on the condition-failure path.
  Traces: s3-directory-bucket-size-and-time-conditioned-deletes#task#34 (2 affected steps)

Cause 6 of 8: x-amz-mfa is not validated before the conditional headers (failing condition path).
  AWS: recorded behavior only. Recording: 403 Error.Code 'NotDeviceOwnerError', Error.Message 'The device with serial number <serial> that generated token <token> is not owned by the authenticated user' - fixed text 'The device with serial number ', ' that generated token ', ' is not owned by the authenticated user', with the serial and token taken verbatim from the x-amz-mfa header of the request.
  Emulator: 412 PreconditionFailed 'At least one of the pre-conditions you specified did not hold' - the MFA header is ignored and the conditional header decides.
  Why: an unauthenticated MFA device is reported as a stale-object condition, so the caller retries with a fresh ETag instead of a valid token.
  Fix: validate x-amz-mfa in the DeleteObject handler before evaluating conditional headers.
  Traces: s3-delete-conditions-in-pairs-and-per-object-delete-conditions#task#5

Cause 7 of 8: x-amz-mfa not validated before an empty If-Match query/header check.
  AWS: recorded behavior only. Recording: 403 NotDeviceOwnerError with the same message template.
  Emulator: 400 InvalidArgument 'The value provided for the If-Match query parameter cannot be empty for this API.'
  Why: as cause 6, with a different wrong refusal class.
  Fix: same ordering.
  Traces: s3-delete-conditions-in-pairs-and-per-object-delete-conditions#task#7

Cause 8 of 8: x-amz-mfa not validated before the not-implemented header gate.
  AWS: recorded behavior only. Recording: 403 NotDeviceOwnerError with the same message template.
  Emulator: 501 NotImplemented 'A header you provided implies functionality that is not implemented'.
  Why: the caller is told the feature is unavailable when AWS refuses the MFA device.
  Fix: same ordering - the MFA check precedes the unimplemented-header gate.
  Traces: s3-delete-conditions-in-pairs-and-per-object-delete-conditions#task#10 (3 affected steps)

## Evidence
Replay clusters index 68,69,71,74,76,63,64,65 (service 's3', verdict 'mismatch', owned_by empty, stub_path empty).

DeleteObject, s3-directory-bucket-conditional-deletes-remaining-branches#task#37: $.Error.Message expected 'Invalid Size', got 'Value for x-amz-if-match-size header is invalid.'
DeleteObject, ...#task#50: status expected 400, got 412; Code expected 'InvalidRequest', got 'PreconditionFailed'; Message expected 'Invalid Date', got 'At least one of the pre-conditions you specified did not hold'.
DeleteObject, ...#task#62: $ expected {}, got {'VersionId': 'null'}.
DeleteObject, s3-directory-bucket-size-and-time-conditioned-deletes#task#27: $.Error.Condition expected 'If-Match', got 'x-amz-if-match-size'.
ListObjectsV2, s3-directory-bucket-size-and-time-conditioned-deletes#task#34: KeyCount expected '7', got '6'; Contents[Key="c9.txt"] missing.
DeleteObject, s3-delete-conditions-in-pairs-and-per-object-delete-conditions#task#5: expected 403 NotDeviceOwnerError, got 412 PreconditionFailed.
DeleteObject, ...#task#7: expected 403 NotDeviceOwnerError, got 400 InvalidArgument 'The value provided for the If-Match query parameter cannot be empty for this API.'
DeleteObject, ...#task#10: expected 403 NotDeviceOwnerError, got 501 NotImplemented 'A header you provided implies functionality that is not implemented'.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay s3-directory-bucket-conditional-deletes-remaining-branches and compare steps task#37, task#50, task#62.
3. Replay s3-directory-bucket-size-and-time-conditioned-deletes and compare steps task#27 and task#34 (the latter lists the bucket after the conditional deletes).
4. Replay s3-delete-conditions-in-pairs-and-per-object-delete-conditions and compare steps task#5, task#7, task#10 - each sends x-amz-mfa together with a conditional header.
