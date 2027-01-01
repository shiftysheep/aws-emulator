Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms.create-custom-key-store-cluster-id-length-bounds
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms.create-custom-key-store-cluster-id-length-bounds|run#11|AssertionError|assert got == ("ValidationException", _pattern_and_length(long, "less than or equal to 24")), (
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService
Issue-Commit: edcf8e6c84c95973629e17fa23e50107e6d39f0b

# CreateCustomKeyStore's CloudHsmClusterId aggregate message still orders length before pattern for the MAXIMUM-length violation

> _Note: this issue was identified against the code base at commit `edcf8e6c84c95973629e17fa23e50107e6d39f0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCustomKeyStore

## Description
REOPENS 20261209T092330Z-kms-custom-key-store-id-validation-messages-diverge.md: its fix left the call refused. That issue's cause 2 claimed CreateCustomKeyStore's CloudHsmClusterId aggregate ValidationException message, and its minimum-length half is now served correctly (the 18-character case the old issue failed on passes); the MAXIMUM-length half of the same formatter is still inverted, so the same check still fails, one assertion later. This is not a new defect — it is the unfixed remainder of that cause.

Cause 1 of 1: when a CloudHsmClusterId breaks BOTH the @pattern and the UPPER @length bound, the two violation clauses are emitted length-first instead of pattern-first.
AWS: Smithy — CreateCustomKeyStore.CloudHsmClusterId targets com.amazonaws.kms#CloudHsmClusterIdType with @length(min: 19, max: 24) and @pattern("^cluster-[2-7a-zA-Z]{11,16}$"). The aggregate-message ordering is recorded behavior only: AWS reports both violations with the PATTERN clause first and the length clause second, and prints the pattern without its ^/$ anchors — HTTP 400, Error.Code "ValidationException", message
  "2 validation errors detected: Value '<value>' at 'cloudHsmClusterId' failed to satisfy constraint: Member must satisfy regular expression pattern: cluster-[2-7a-zA-Z]{11,16}; Value '<value>' at 'cloudHsmClusterId' failed to satisfy constraint: Member must have length less than or equal to 24".
Fixed text: "<n> validation errors detected: ", "Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ", "Member must have length less than or equal to ", and the "; " separator. Variable parts, taken from the request and the member's modeled constraints: the violation count, the offending value, the member name cloudHsmClusterId, the quoted pattern and the bound. (The same check's sibling cases pass: 19- and 24-character ids reach the cluster lookup and are answered CloudHsmClusterNotFoundException with an empty message, and the 18-character id now produces the pattern-then-"greater than or equal to 19" ordering AWS produces.)
Emulator: for a 25-character id the two clauses come back in the opposite order — length first, pattern second — while the code (ValidationException), the count (2) and the anchor-stripped pattern are all correct. So the inversion that was fixed for the minimum bound was not fixed for the maximum bound; the ordering is evidently decided per-bound rather than by a single pattern-before-length rule.
Why: a client that reports the FIRST violation to a user, or matches the message prefix to decide which rule a value broke, names the wrong rule for every over-long cluster id; byte-for-byte message comparisons against AWS fail for that whole class of value.
Fix: the shared aggregate constraint-violation message builder used by the CreateCustomKeyStore handler's input validation — violations must be ordered pattern-then-length for BOTH the minimum and the maximum length bound, not only the minimum.
Traces: kms.create-custom-key-store-cluster-id-length-bounds (fails on the 25-character case).

## Evidence
CreateCustomKeyStore(CustomKeyStoreName=<unused name>, CloudHsmClusterId="cluster-bcdefghjkmnpqrstu" (25 chars), TrustAnchorCertificate=<any PEM>, KeyStorePassword=<pw>), client-side parameter validation disabled:
  expected (AWS): ("ValidationException", "2 validation errors detected: Value 'cluster-bcdefghjkmnpqrstu' at 'cloudHsmClusterId' failed to satisfy constraint: Member must satisfy regular expression pattern: cluster-[2-7a-zA-Z]{11,16}; Value 'cluster-bcdefghjkmnpqrstu' at 'cloudHsmClusterId' failed to satisfy constraint: Member must have length less than or equal to 24")
  actual (emulator): ("ValidationException", "2 validation errors detected: Value 'cluster-bcdefghjkmnpqrstu' at 'cloudHsmClusterId' failed to satisfy constraint: Member must have length less than or equal to 24; Value 'cluster-bcdefghjkmnpqrstu' at 'cloudHsmClusterId' failed to satisfy constraint: Member must satisfy regular expression pattern: cluster-[2-7a-zA-Z]{11,16}")
  (The quoted value above is this run's probe value; the requirement is the clause ORDER for any value breaking both rules.)
Failing assertion: "a 25-character cluster id must fail its pattern and maximum length, got ('ValidationException', \"2 validation errors detected: ... Member must have length less than or equal to 24; ... Member must satisfy regular expression pattern: cluster-[2-7a-zA-Z]{11,16}\")".
Previously-failing sibling now passing: the 18-character id is answered pattern-first with "Member must have length greater than or equal to 19" second, i.e. the min-bound half of 20261209T092330Z cause 2 is fixed and the max-bound half is not.
Model facts used: smithy_query shape CloudHsmClusterIdType -> {length: {min: 19, max: 24}, pattern: "^cluster-[2-7a-zA-Z]{11,16}$"}.

## Steps to Reproduce
1. Build a KMS client with botocore parameter_validation disabled so the out-of-range id reaches the wire.
2. kms:CreateCustomKeyStore(CustomKeyStoreName=<any unused name>, CloudHsmClusterId="cluster-bcdefghjkmnpqrstu" (25 characters), TrustAnchorCertificate=<any PEM>, KeyStorePassword="kmsuser7pw").
3. Read Error.Message: the length clause precedes the pattern clause; AWS puts the pattern clause first.
4. Repeat with CloudHsmClusterId="cluster-bcdefghjkm" (18 characters) — that case is already ordered pattern-first, which is what makes this the maximum-bound half of the same formatter bug.
