Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__signer.profile-revocation-splits-packages-at-effective-time-rejected lambda__signer.revoked-job-signature-refused-by-enforce-config-rejected lambda__signer.revoked-layer-signature-refused-on-attach-rejected
Issue-Key: lambda__signer|GetRevocationStatus|ValidationException
Issue-Finder-Service: com.amazonaws.signer#WallabyService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.signer#WallabyService
Issue-Commit: 05aaaa0122cf385abf4ffa6548c83633477a5e21

# lambda__signer: GetRevocationStatus refuses a valid 64-hex-character (256-bit) certificateHashes entry with the ValidationException its own message says should be accepted

> _Note: this issue was identified against the code base at commit `05aaaa0122cf385abf4ffa6548c83633477a5e21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRevocationStatus

## Description
Cause 1 of 1: GetRevocationStatus rejects a certificateHashes entry that is 64 hexadecimal characters long — exactly 256 bits — as being outside the 128-to-256-bit range, so every revocation query is refused and no caller can ever read revokedEntities.
  AWS:      Smithy (com.amazonaws.signerdata#GetRevocationStatus) requires certificateHashes (httpQuery certificateHashes); its member CertificateHash carries only @length min 1 / max 2048 — the model states no bit-length rule, so this is recorded behavior only for the rule itself. AWS validates the entry as a hexadecimal certificate hash of 128 to 256 bits inclusive; a 64-hex-character value is 64 x 4 = 256 bits and is accepted, and GetRevocationStatus answers 200 with revokedEntities. The refusal AWS words for an out-of-range value is 400 ValidationException with `Certificate hash <value> must be hexadecimal and between 128 and 256 bits long` — fixed text `Certificate hash ` ... ` must be hexadecimal and between 128 and 256 bits long`, with <value> echoed from the offending certificateHashes entry — but it is not reachable for a 256-bit hash.
  Emulator: answers 400 ValidationException `Certificate hash <64-hex-chars> must be hexadecimal and between 128 and 256 bits long` for a 64-hex-character hash. The emulator's own message states the admissible range as 128-256 bits, and the submitted value sits exactly on its upper bound, so the decision contradicts the sentence it renders: the length check is measuring the wrong unit (counting hex characters as bits, 64 < 128) or applying an exclusive upper bound.
  Why:      GetRevocationStatus is the only way a client learns that a signing profile or signing job has been revoked. With every well-formed query refused, Lambda code-signing consumers cannot establish revocation state at all: the revocation-effective-time split, the enforce-mode refusal of a revoked job signature and the refusal of a revoked layer signature on attach are all unreachable, and a client that trusts the message would widen its hash to a length AWS rejects.
  Fix:      the signer-data GetRevocationStatus handler's certificateHashes validation — compute the bit length as 4 x the number of hex characters and treat both 128 and 256 bits as admissible (inclusive bounds), leaving the message template as-is.
  Traces:   lambda__signer.profile-revocation-splits-packages-at-effective-time-rejected, lambda__signer.revoked-job-signature-refused-by-enforce-config-rejected, lambda__signer.revoked-layer-signature-refused-on-attach-rejected — all three stop at the same first GetRevocationStatus call.

## Evidence
All three checks fail identically at their first GetRevocationStatus poll:

  botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the GetRevocationStatus operation: Certificate hash 0000000000000000000000000000000000000000000000000000000000000000 must be hexadecimal and between 128 and 256 bits long

The request sends certificateHashes=["0" * 64] alongside signatureTimestamp, platformId, profileVersionArn and jobArn. 64 hex characters = 256 bits, i.e. the upper bound the emulator's own message declares admissible, so the expected response is 200 with a revokedEntities list (empty until the revocation lands), not a 400.

expected: HTTP 200, body {"revokedEntities": [...]}
actual:   HTTP 400 ValidationException, message above.
(The literal all-zero hash is the check's fixture value; the requirement is that any 128-to-256-bit hexadecimal hash is accepted.)

## Steps to Reproduce
1. PutSigningProfile profileName=<p> platformId=AWSLambda-SHA384-ECDSA and run a StartSigningJob to completion to get <jobId> and the profile version ARN.
2. Call GetRevocationStatus with signatureTimestamp=<the job's completedAt>, platformId=AWSLambda-SHA384-ECDSA, profileVersionArn=<arn:aws:signer:<region>:<account>:/signing-profiles/<p>/<version>>, jobArn=arn:aws:signer:<region>:<account>:/signing-jobs/<jobId>, certificateHashes=["0000000000000000000000000000000000000000000000000000000000000000"] (any 64 hex characters).
3. Observe HTTP 400 ValidationException 'Certificate hash ... must be hexadecimal and between 128 and 256 bits long'; AWS answers 200 with revokedEntities.
4. The same refusal appears for any 32-to-64 hex-character value, so no revocation query can ever succeed.
