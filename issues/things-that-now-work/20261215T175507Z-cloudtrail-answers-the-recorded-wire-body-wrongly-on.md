Issue-Source: trace-sweep-divergence
Issue-Trace: cloudtrail-create-trail-malformed-kms-key-id
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudtrail-create-trail-malformed-kms-key-id cloudtrail-lookup-events-and-public-keys
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail|CreateTrail|4xx->4xx|$.Message
Issue-Key: cloudtrail|ListPublicKeys|2xx->2xx|$.PublicKeyList[*]
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 4224fd5d00d05bf79bc2acb1eff3ea9f8d6d810e

# CloudTrail answers the recorded wire body wrongly on two paths: CreateTrail KmsKeyId refusal text and the ListPublicKeys key set

> _Note: this issue was identified against the code base at commit `4224fd5d00d05bf79bc2acb1eff3ea9f8d6d810e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTrail

## Description
Two net-new wire divergences of the cloudtrail service, both bodies the emulator serves with the right HTTP status but the wrong payload. 2 causes; both must be closed.

Cause 1 of 2: CreateTrail refuses a KmsKeyId that is no key identifier with a Message that is not the one AWS words that refusal with. Fixture cloudtrail-create-trail-malformed-kms-key-id, step task#3.
  AWS: CreateTrail models InvalidKmsKeyIdException, "thrown when the KMS key ARN is not valid", HTTP 400, awsQueryError code InvalidKmsKeyId (Smithy: CreateTrail errors -> InvalidKmsKeyIdException, httpError 400; InvalidKmsKeyIdException$Message target ErrorMessage, @length min 4 max 1000, pattern ".*"). The recorded response for a KmsKeyId that cannot be a key identifier is 400 with Message whose FIXED text is "KMS key ID " ... " is not valid." and whose ONE VARIABLE part is the KmsKeyId the request sent, echoed verbatim and not expanded into an ARN (in this recording that value is a long run of the letter 'k' — the run length is the request's, not part of the requirement).
  Emulator: same status (400) but a different body — the replay reports the single key `$.Message: value_mismatch`, expected 'KMS key ID <the request's KmsKeyId> is not valid.' against an emulator Message that is not that sentence. Nothing else in the response diverges (expected_status 400 == actual_status 400, divergence_key keys=$.Message).
  Hypothesis (neither the model nor the recording states which branch is taken): the identifier-length gate in the shared reference resolution is strictly greater-than (`key_id.chars().count() > KEY_IDENTIFIER_MAX_LEN`, KEY_IDENTIFIER_MAX_LEN = 2048), so an identifier at the boundary falls past EncryptionKeyVerdict::Malformed into the key lookup and is answered with the KmsKeyNotFound sentence instead — "KMS key ID <fully specified key ARN> does not exist, or s3 bucket <S3BucketName> and key are not in the same region." — whose fixed text and whose variable part (an ARN-expanded key, plus the bucket) are both different from the invalid-identifier sentence. Whichever branch produces it, the sentence served is not the recorded one.
  Why: a client that keys off the refusal text (or a human reading it) is told to fix the account's keys or the bucket/key Region pairing when what is actually wrong is the KmsKeyId value in the request; AWS's text names the value to correct and echoes it verbatim.
  Fix: CreateTrail's KmsKeyId validation — the referenced-resource verdict and the message it selects for it (the Malformed arm and its message helper), so a KmsKeyId no KMS endpoint could resolve yields InvalidKmsKeyId with "KMS key ID <KmsKeyId> is not valid." and the boundary length is classified the way KMS classifies it.
  Traces: cloudtrail-create-trail-malformed-kms-key-id#task#3. Code paths: services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/create_trail.rs:656-701 (the KmsKeyId verdict dispatch), src/state/referenced_resources.rs:304-346 (encryption_key_verdict, length gate at :314), :729-745 (kms_key_not_found_message / invalid_kms_key_id_message).

Cause 2 of 2: ListPublicKeys answers 200 with an entirely different set of public keys from the one recorded for the requested window — every reported entry diverges. Fixture cloudtrail-lookup-events-and-public-keys, step task#2.
  AWS: ListPublicKeys "returns all public keys whose private keys were used to sign the digest files within the specified time range", and "the returned public keys may have validity time ranges that overlap" (Smithy: ListPublicKeys, output PublicKeyList of PublicKey{Value: blob "DER encoded public key value in PKCS#1 format", ValidityStartTime, ValidityEndTime, Fingerprint}). Recorded behavior: a listing of the requested window answers four PublicKey entries whose ValidityStartTime/ValidityEndTime are 30-day ranges anchored on the instants the keys were actually minted (the recorded entries' starts differ from one another by a second, e.g. 1703797626 and 1703797625, each with its end one 30-day span later) and whose ranges cover the window the request asked about, with each entry's Fingerprint being the fingerprint of the Value beside it.
  Emulator: HTTP 200, but the replay reports every element of PublicKeyList diverging (divergence_key keys=$.PublicKeyList[0],[1],[2],[3]). Each returned entry carries the SAME synthetic range 1702080000 -> 1704672000 — exactly one rotation of a schedule anchored at the service's API-version date (SCHEDULE_START_MILLIS = 1383264000000 = 2013-11-01) stepped in 30-day spans, so the reported validity ranges are a function of that fixed anchor rather than of the keys the window asks about; and the Value/Fingerprint pairs are freshly minted local RSA material rather than the keys recorded for that window.
  Why: the public key is "needed to validate digest files that were signed with its corresponding private key", and a client resolves it by the fingerprint a digest file records. A client that asks for the keys covering a window is handed keys stamped with a validity range that does not match the keys of that window, so digest validation against a recorded digest finds no key for its fingerprint and the validity range it does see is wrong for the period.
  Fix: the ListPublicKeys handler's key selection and the digest-signing-key store that stamps the reported ranges — the rotation schedule and the validity range each reported PublicKey carries, so the entries a window selects are the keys that cover that window with their own ranges rather than one synthetic epoch-anchored rotation. Note for the fixer: the DER body itself is locally generated key material and cannot be byte-identical to a live recording, but ValidityStartTime/ValidityEndTime, the number of entries and the Fingerprint-matches-Value relation are deterministic and are what diverge structurally here.
  Traces: cloudtrail-lookup-events-and-public-keys#task#2. Code paths: services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/list_public_keys.rs:169-269, src/state/digest_signing_keys.rs:38-47 (SCHEDULE_START_MILLIS/VALIDITY_SPAN_MILLIS/KEYS_PER_ROTATION), :230-279 (rotations_overlapping / rotation_start_millis), :338-352 (mint_rotation stamps one range per rotation).

No open cloudtrail issue covers either cause: the open cloudtrail issues concern audit-record delivery, EventBridge routing, cloudtrail-data PutAuditEvents, DescribeTrails identifier handling and CloudFormation provisioning — none names CreateTrail's KmsKeyId refusal text or ListPublicKeys.

## Evidence
Replay of trace set simparity-wire-aws-v1 (68 fixtures, 463 steps, 461 passed, 2 mismatched, score 99.6%, emulator_up=true, bootstrap_signal=false).

Cause 1 — fixture cloudtrail-create-trail-malformed-kms-key-id step task#3, operation CreateTrail, verdict mismatch, expected_status 400, actual_status 400, divergence_key "service=cloudtrail|CreateTrail|status=400->400|keys=$.Message".
  detail: "$.Message: value_mismatch (expected 'KMS key ID kkkk…kkkk' …)" — expected is the fixed text "KMS key ID " + the request's KmsKeyId verbatim + " is not valid."; the emulator's Message is not that sentence. Status and error code match; only $.Message diverges.

Cause 2 — fixture cloudtrail-lookup-events-and-public-keys step task#2, operation ListPublicKeys, verdict mismatch, expected_status 200, actual_status 200, divergence_key "service=cloudtrail|ListPublicKeys|status=200->200|keys=$.PublicKeyList[0],$.PublicKeyList[1],$.PublicKeyList[2],$.PublicKeyList[3]".
  detail (element 0): expected {'Fingerprint': 'b55a1d48a635eaf6fe19e86747f1c8af', 'ValidityStartTime': 1703797626.0, 'ValidityEndTime': 1706389626.0, 'Value': 'MIIBCgKCAQEA2M1Y4jLocveQPbp3tCJbj3qbOUxmmLnYoDrK5QQbSSIw…'}, got {'Fingerprint': '7b04e0531a847c2a5ebc786571baf96a', 'ValidityStartTime': 1702080000, 'ValidityEndTime': 1704672000, 'Value': 'MIIBCgKCAQEApL2Das+V8fN8mTzAec5dPdBMRl+jwwr0tv8OseSkLkDh…'}.
  detail (element 1): expected ValidityStartTime 1703797625 / ValidityEndTime 1706389625; got the same 1702080000 / 1704672000 as element 0. 1702080000000 - 1383264000000 = 318816000000 = 123 x 2592000000, i.e. exactly rotation 123 of the emulator's epoch-anchored 30-day schedule, confirming the ranges come from that fixed anchor and not from the requested window. (The recorded epoch seconds above are one recording's values; the requirement is that each reported key carries its own 30-day range covering the requested window, not these literal instants.)

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: fixture cloudtrail-create-trail-malformed-kms-key-id, step task#3 — CreateTrail with a KmsKeyId that is no KMS key identifier (a run of 'k' at/over the 2048-character identifier bound). Observe 400 with an error Message that is not "KMS key ID <the KmsKeyId sent> is not valid.".
4. Cause 2: fixture cloudtrail-lookup-events-and-public-keys, step task#2 — ListPublicKeys over the fixture's StartTime/EndTime window. Observe 200 whose PublicKeyList entries all carry the same validity range 1702080000 -> 1704672000 (rotation 123 of the schedule anchored at 2013-11-01) instead of per-key 30-day ranges covering the requested window, with locally minted Value/Fingerprint pairs.
