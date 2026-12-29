Issue-Source: trace-sweep-divergence
Issue-Trace: cloudtrail-create-trail-malformed-kms-key-id
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudtrail-create-trail-malformed-kms-key-id
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail|CreateTrail|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 2e79004496ee783fff7dc2c1ad831470627fd006

# CreateTrail InvalidKmsKeyIdException message text diverges from AWS

> _Note: this issue was identified against the code base at commit `2e79004496ee783fff7dc2c1ad831470627fd006`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTrail

## Description
Cause 1 of 1: CreateTrail refuses a KmsKeyId that cannot be a KMS key identifier with the right status and the right error shape, but with the emulator's own sentence rather than the one AWS words that refusal with.

AWS: Smithy (services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/smithy-model/com-amazonaws-cloudtrail-cloudtrail-20131101.json) binds InvalidKmsKeyIdException to CreateTrail as a client error with httpError 400 — "This exception is thrown when the KMS key ARN is not valid" — and CreateTrailRequest$KmsKeyId is an unconstrained String that accepts four spellings of one key (alias name, alias ARN, key ARN, key id). The recorded response for a KmsKeyId too long to be any key identifier is HTTP 400 carrying that error shape and a Message whose fixed lead-in is "KMS key ID " followed by the KmsKeyId echoed VERBATIM from the request (in this recording an over-long run of repeated 'k' characters), followed by AWS's fixed tail for this error class. Fixed text = everything around the identifier; the one variable part = the KmsKeyId as the request spelt it (no ARN expansion, no truncation). Status and error code are not in dispute: the replayed step matched both (expected_status 400, actual_status 400) and the comparator reports exactly one diverging key, $.Message.

Emulator: the EncryptionKeyVerdict::Malformed branch of CreateTrail's handler answers 400 InvalidKmsKeyIdException whose Message is built by invalid_kms_key_id_message(), i.e. the template "KMS key ID {KmsKeyId} is not valid." — the emulator's own wording, as that function's own doc comment concedes (it cites only the model's one-line error doc, not a recorded message). Replay verdict: mismatch, "$.Message: value_mismatch". Both strings share the recorded lead-in "KMS key ID " and the echoed identifier, so the text that diverges is the emulator's fixed tail around that identifier (the replay detail stops inside the echoed identifier, so the recorded tail is not printed in the divergence record; what the record does establish is that the emulator's full Message is not the recorded one while status and error code are).

Why: a client reading the refusal — an operator at a console, a log scraper, a wrapper that maps CloudTrail error text to user guidance, or a test asserting the documented sentence — is told something AWS never says for this error class, so the same request yields a different diagnosis against the emulator than against AWS even though the status and error code line up.

Fix: CreateTrail's KmsKeyId validation message builder — the InvalidKmsKeyIdException arm of the trail's referenced-resource resolution, not the handler's control flow (the branch selection, the 400 and the error shape are already right). The fixed text must be AWS's wording for InvalidKmsKeyIdException on a trail's KmsKeyId, with the KmsKeyId the only interpolated part, taken verbatim from the request; UpdateTrail shares the same builder and must not be allowed to drift from it.

Traces: cloudtrail-create-trail-malformed-kms-key-id#task#3 (CreateTrail, expected 400 / actual 400, $.Message value_mismatch, divergence_key service=cloudtrail|CreateTrail|status=400->400|keys=$.Message). Code: services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/state/referenced_resources.rs lines 736-745 (invalid_kms_key_id_message) and lines 304-316 (encryption_key_verdict's length gate, KEY_IDENTIFIER_MAX_LEN = 2048); services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/create_trail.rs lines 686-699 (the Malformed arm that emits it).

## Evidence
Replayed step cloudtrail-create-trail-malformed-kms-key-id#task#3, verdict=mismatch.
Expected: HTTP 400, InvalidKmsKeyIdException, Message = "KMS key ID <the KmsKeyId exactly as the request sent it>" + AWS's fixed tail for this error class (the recorded Message's leading fixed text is "KMS key ID "; the replay detail truncates inside the echoed identifier).
Actual: HTTP 400, InvalidKmsKeyIdException, Message = "KMS key ID <KmsKeyId> is not valid." (format! in invalid_kms_key_id_message, src/state/referenced_resources.rs:743-745).
Comparator detail: "$.Message: value_mismatch"; no other key, header or status diverged (expected_status 400 == actual_status 400, affected_count 1).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture cloudtrail-create-trail-malformed-kms-key-id, step task#3 (replay_wire_corpus).
2. Equivalently by hand: POST a CreateTrail request (X-Amz-Target CloudTrail_20131101.CreateTrail) with a valid Name and S3BucketName and a KmsKeyId longer than 2048 characters (e.g. 'k' repeated 4096 times).
3. Observe HTTP 400 with __type InvalidKmsKeyIdException and Message "KMS key ID <the 4096 k's> is not valid." — the status and error code the recording has, but not the recorded Message text.
