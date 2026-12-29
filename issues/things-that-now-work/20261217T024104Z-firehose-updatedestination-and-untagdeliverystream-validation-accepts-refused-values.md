Issue-Source: trace-sweep-divergence
Issue-Trace: firehose-update-destination-http-endpoint-role-arn-length-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: firehose-update-destination-http-endpoint-role-arn-length-bounds firehose-update-destination-iceberg-s3-configuration-role-arn-length-bounds firehose-update-destination-s3-backup-buffer-interval-bounds firehose-splunk-backup-buffering-interval-range firehose-update-destination-s3-backup-bucket-arn-length-edge firehose-untag-delivery-stream-tag-key-character-class firehose-untag-delivery-stream-tag-key-length-edge
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose|UpdateDestination|4xx->4xx|$.__type
Issue-Key: firehose|UpdateDestination|4xx->4xx|$.message
Issue-Key: firehose|UpdateDestination|4xx->2xx|$
Issue-Key: firehose|UpdateDestination|4xx->2xx|status
Issue-Key: firehose|UpdateDestination|2xx->4xx|$
Issue-Key: firehose|UpdateDestination|2xx->4xx|status
Issue-Key: firehose|UntagDeliveryStream|4xx->4xx|$.message
Issue-Key: firehose|UntagDeliveryStream|4xx->2xx|$
Issue-Key: firehose|UntagDeliveryStream|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# firehose: UpdateDestination and UntagDeliveryStream validation accepts refused values, misclassifies the error and rewords the refusal (6 causes)

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDestination

## Description
Six net-new root causes in Firehose request validation and refusal reporting on UpdateDestination and UntagDeliveryStream: constrained members are accepted where AWS refuses them, refusals carry the wrong error type or AWS-unlike wording, and one refusal is raised that AWS does not raise. These are distinct from the open issues 20261216T210510Z-firehose-createdeliverystream-and-updatedestination-accept-destination-configurations-aws.md and 20261216T210510Z-firehose-updatedestination-refusal-wording-describedeliverystream-conversion-projection-listdeliverystreams.md, which cover other configurations and other refusal messages; neither covers the causes below. Each must be closed before submitting.

Cause 1 of 6: a destination-update role ARN that violates its modelled constraints is refused as the wrong error type, with the emulator's own sentence.
AWS: Smithy com.amazonaws.firehose#RoleARN @length min 1, max 512, @pattern ^arn:.*:iam::\d{12}:role/[a-zA-Z_0-9+=,.@\-_/]+$, reached through HttpEndpointDestinationUpdate.RoleARN, IcebergDestinationUpdate.S3Configuration.RoleARN and ExtendedS3DestinationUpdate.S3BackupUpdate.RoleARN. A value violating them is refused HTTP 400 with __type "ValidationException" and the standard constraint-report message: "<n> validation errors detected: " followed by one "Value at '<member path>' failed to satisfy constraint: Member must have length greater than or equal to 1" / "... Member must satisfy regular expression pattern: arn:.*:iam::\d{12}:role/[a-zA-Z_0-9+=,.@\-_/]+" clause per violation, joined by "; ". Fixed text: the "<n> validation error(s) detected:" prefix, the "Value at '...' failed to satisfy constraint: Member must ..." clauses and the constraint wording; variable parts taken from the request: the count and the lower-camel wire member path (e.g. httpEndpointDestinationUpdate.roleARN, icebergDestinationUpdate.s3Configuration.roleARN).
Emulator: refuses 400 but with __type "InvalidParameterValueException" and message "Invalid role ARN." — a different error class and a message carrying neither the member path nor the constraints violated.
Why: a client that branches on ValidationException (or parses the per-member constraint report to tell the user which field is wrong) sees an unrelated error code and an opaque sentence, and retry/validation logic written against AWS misfires.
Fix: the UpdateDestination input validation layer — constraint violations on modelled members must go through the shared ValidationException constraint reporter, not an ad-hoc InvalidParameterValueException.
Traces: firehose-update-destination-http-endpoint-role-arn-length-bounds#task#2, firehose-update-destination-iceberg-s3-configuration-role-arn-length-bounds#task#2 and #task#3, firehose-update-destination-s3-backup-buffer-interval-bounds#task#9.

Cause 2 of 6: an out-of-range S3-backup buffering interval is accepted instead of refused.
AWS: Smithy BufferingHints.IntervalInSeconds @range 0..900 and SizeInMBs @range 1..128, but an S3 *backup* destination is further restricted: an UpdateDestination whose S3 backup BufferingHints.IntervalInSeconds is below the 60 s floor (recorded 59) is refused HTTP 400 with __type "InvalidArgumentException" and message "S3 Backup destination configuration only supports BufferingHints.IntervalInSeconds ranging from 60-900 seconds and BufferingHints.SizeInMBs ranging from 1-128 MB" — entirely fixed text, no variable part.
Emulator: answers HTTP 200 with an empty body, accepting the update and committing the sub-floor interval to state (which is then read back by the companion describe issue).
Why: the client believes a buffering interval the service would never run was applied, and only discovers the difference when the same code is pointed at AWS.
Fix: the UpdateDestination handler's S3-backup buffering-hints range check (Splunk SplunkDestinationUpdate.S3Update and ExtendedS3DestinationUpdate.S3BackupUpdate alike).
Traces: firehose-splunk-backup-buffering-interval-range#task#9, firehose-update-destination-s3-backup-buffer-interval-bounds#task#8.

Cause 3 of 6: a follow-up UpdateDestination is refused ConcurrentModificationException because the emulator bumped VersionId on a call AWS refused.
AWS: Smithy UpdateDestination.CurrentDeliveryStreamVersionId is @required and DeliveryStreamDescription.VersionId is "changed" each time the destination is updated. A refused update does not change the stream's version, so the next UpdateDestination presenting the same CurrentDeliveryStreamVersionId succeeds with HTTP 200 and an empty body.
Emulator: answers HTTP 400 with __type "ConcurrentModificationException" and message "Cannot update firehose: <stream-name> since the current version id: <stored-version> and specified version id: <supplied-version> do not match" — i.e. it had already incremented the version on the preceding call it should have refused (Cause 2), so a correctly-sequenced client is told its version is stale.
Why: a client that follows the documented read-version/update protocol is locked out of its own stream after one rejected update, and must re-describe to recover from a conflict AWS never reports.
Fix: the UpdateDestination handler's version accounting — the version bump must happen only after validation accepts the update (same commit ordering as Cause 2).
Traces: firehose-splunk-backup-buffering-interval-range#task#10, firehose-update-destination-s3-backup-buffer-interval-bounds#task#10.

Cause 4 of 6: the missing-role-ARN refusal is worded with the emulator's own explanation.
AWS: an UpdateDestination that changes the destination type and omits the backup destination's RoleARN is refused HTTP 400 with the message "Role ARN is required for S3 destination" — fixed text, no variable part.
Emulator: refuses with the same status but the message "ExtendedS3DestinationUpdate.S3BackupUpdate.RoleARN must be specified when the destination type changes, because no parameter is merged in that case" — emulator-authored prose naming the wire member path and explaining its own merge rule.
Why: the message is part of the error class; a client or test matching AWS's refusal text does not match, and the wording leaks an implementation detail AWS never states.
Fix: the UpdateDestination handler's required-RoleARN refusal message template.
Traces: firehose-update-destination-s3-backup-bucket-arn-length-edge#task#7.

Cause 5 of 6: the UntagDeliveryStream tagKeys constraint report quotes the wrong regular expression.
AWS: Smithy com.amazonaws.firehose#TagKey @length 1..128, @pattern ^(?!aws:)[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$ reached through UntagDeliveryStream.TagKeys -> TagKeyList. A tagKeys member violating it is refused HTTP 400 with message "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ^[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$]" — all fixed text except the count and the member name 'tagKeys' taken from the request; note AWS renders the member pattern WITHOUT the (?!aws:) negative lookahead.
Emulator: same status and structure, but the quoted pattern is "^(?!aws:)[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$" — the lookahead is included.
Why: the message is a requirement of the error class; a client that surfaces or matches the constraint report shows a pattern AWS never sends, and a test asserting AWS's text fails.
Fix: the constraint-report renderer for TagKey in UntagDeliveryStream's input validation (strip the reserved-prefix lookahead when rendering the pattern clause).
Traces: firehose-untag-delivery-stream-tag-key-character-class#task#6, firehose-untag-delivery-stream-tag-key-character-class#task#7, firehose-untag-delivery-stream-tag-key-length-edge#task#6.

Cause 6 of 6: UntagDeliveryStream accepts a tag key containing characters outside the allowed charset.
AWS: beyond the modelled TagKey pattern, UntagDeliveryStream rejects a key with illegal characters HTTP 400 with __type "InvalidArgumentException" and message "Failed to untag hose <delivery-stream-arn> under account <account-id> because some tags contained illegal characters. The allowed characters are Unicode letters, white-spaces, '_',',','/','=','+','-','@'." — fixed text around two variable parts taken from the request and the emulator's state: the delivery stream's ARN and the account id.
Emulator: answers HTTP 200 with an empty body, so the untag call silently succeeds (and the illegal key is treated as a no-op).
Why: input that AWS refuses is accepted here, so a client never learns its tag key is invalid and the divergence only surfaces against real AWS.
Fix: the UntagDeliveryStream handler's tag-key charset validation, which must refuse before mutating tag state.
Traces: firehose-untag-delivery-stream-tag-key-character-class#task#8.

## Evidence
Cause 1 — firehose-update-destination-http-endpoint-role-arn-length-bounds#task#2 (UpdateDestination, 400 vs 400): $.__type value_mismatch (expected 'ValidationException', got 'InvalidParameterValueException'); $.message value_mismatch (expected "2 validation errors detected: Value at 'httpEndpointDestinationUpdate.roleARN' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'httpEndpointDestinationUpdate.roleARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:.*:iam::\d{12}:role/[a-zA-Z_0-9+=,.@\-_/]+", got 'Invalid role ARN.'). Cluster also covers firehose-update-destination-iceberg-s3-configuration-role-arn-length-bounds#task#2 and #task#3 and firehose-update-destination-s3-backup-buffer-interval-bounds#task#9.
Cause 2 — firehose-splunk-backup-buffering-interval-range#task#9 (UpdateDestination): status expected 400, got 200; body empty_body — expected {'__type': 'InvalidArgumentException', 'message': 'S3 Backup destination configuration only supports BufferingHints.IntervalInSeconds ranging from 60-900 seconds and BufferingHints.SizeInMBs ranging from 1-128 MB'}, got {}. Cluster also covers firehose-update-destination-s3-backup-buffer-interval-bounds#task#8.
Cause 3 — firehose-splunk-backup-buffering-interval-range#task#10 (UpdateDestination): status expected 200, got 400; body expected {} , got {'__type': 'ConcurrentModificationException', 'message': 'Cannot update firehose: <stream-name> since the current version id: 2 and specified version id: 1 do not match'}. Cluster also covers firehose-update-destination-s3-backup-buffer-interval-bounds#task#10.
Cause 4 — firehose-update-destination-s3-backup-bucket-arn-length-edge#task#7 (UpdateDestination, 400 vs 400): $.message value_mismatch (expected 'Role ARN is required for S3 destination', got 'ExtendedS3DestinationUpdate.S3BackupUpdate.RoleARN must be specified when the destination type changes, because no parameter is merged in that case').
Cause 5 — firehose-untag-delivery-stream-tag-key-character-class#task#6 (UntagDeliveryStream, 400 vs 400): $.message value_mismatch — expected pattern clause "^[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$", got "^(?!aws:)[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$" inside the otherwise identical "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [...]" report. Cluster also covers #task#7 and firehose-untag-delivery-stream-tag-key-length-edge#task#6.
Cause 6 — firehose-untag-delivery-stream-tag-key-character-class#task#8 (UntagDeliveryStream): status expected 400, got 200; body empty_body — expected {'__type': 'InvalidArgumentException', 'message': "Failed to untag hose arn:aws:firehose:<region>:<account-id>:deliverystream/<stream-name> under account <account-id> because some tags contained illegal characters. The allowed characters are Unicode letters, white-spaces, '_',',','/','=','+','-','@'."}, got {}.

## Steps to Reproduce
1. UpdateDestination on an HttpEndpoint (or Iceberg, or ExtendedS3 S3BackupUpdate) destination with RoleARN = "" -> compare __type and message against the ValidationException constraint report (Cause 1).
2. UpdateDestination on a Splunk stream with S3 backup BufferingHints.IntervalInSeconds = 59 -> expected 400 InvalidArgumentException, observed 200 (Cause 2).
3. Immediately re-issue a valid UpdateDestination with the SAME CurrentDeliveryStreamVersionId used in step 2 -> expected 200, observed 400 ConcurrentModificationException (Cause 3).
4. UpdateDestination changing the destination type with ExtendedS3DestinationUpdate.S3BackupUpdate present but no RoleARN -> compare the refusal message (Cause 4).
5. UntagDeliveryStream with a tagKeys member that violates the TagKey length/charset constraint -> compare the regular-expression clause in the validation report (Cause 5).
6. TagDeliveryStream a stream, then UntagDeliveryStream with a key containing illegal characters -> expected 400 InvalidArgumentException "Failed to untag hose ...", observed 200 with an empty body (Cause 6).
