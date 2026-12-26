Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms.connect-custom-key-store-id-length-bounds kms.create-custom-key-store-cluster-id-length-bounds
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms.connect-custom-key-store-id-length-bounds|run#9|AssertionError|assert empty == (
Issue-Key: kms.create-custom-key-store-cluster-id-length-bounds|run#8|AssertionError|assert got == ("ValidationException", _pattern_and_length(short, "greater than or equal to 19")), (
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService
Issue-Commit: f837b5fb4f05511f5c5232286eaee7d79e22e997

# kms: the aggregate ValidationException message orders constraint violations length-then-pattern; AWS orders pattern-then-length

> _Note: this issue was identified against the code base at commit `f837b5fb4f05511f5c5232286eaee7d79e22e997`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ConnectCustomKeyStore

## Description
One net-new root cause in the shared builder that composes the `N validation errors detected: ...` aggregate text: when a single value breaks BOTH a pattern rule and a length rule, the emulator emits the length clause first and the pattern clause second, while AWS always emits the pattern clause first. Status (400) and error code (ValidationException) are correct; only the clause ORDER diverges.

Context: the resolved issue 20261209T092330Z-kms-custom-key-store-id-validation-messages-diverge.md filed two causes against these same two checks — the missing `^\p{ASCII}+$` rule on CustomKeyStoreId and the anchor spelling of the CloudHsmClusterId pattern. Both of those are now served correctly (the empty id now reports 2 violations including the ASCII pattern clause, and the cluster pattern is now printed without its `^`/`$` anchors). That fix did not change the ordering, which both checks still fail on, so this is filed as the remaining, still-open cause and NOT as a re-report of what was fixed. This is not a refusal regression: AWS refuses these calls too.

Cause 1 of 1: violations of one member are ordered length-before-pattern instead of pattern-before-length.
AWS: Smithy — `ConnectCustomKeyStore.CustomKeyStoreId` targets `com.amazonaws.kms#CustomKeyStoreIdType`, `@length(min: 1, max: 64)` and no `@pattern` (the `^\p{ASCII}+$` rule the front door adds is recorded behavior only); `CreateCustomKeyStore.CloudHsmClusterId` targets `com.amazonaws.kms#CloudHsmClusterIdType`, `@length(min: 19, max: 24)` and `@pattern("^cluster-[2-7a-zA-Z]{11,16}$")`. For a value that breaks both rules AWS answers 400 ValidationException with the two violations joined by `; `, PATTERN FIRST:
  `2 validation errors detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>; Value '<value>' at '<member>' failed to satisfy constraint: Member must have length <bound>`
Fixed text: `<n> validation error(s) detected: `, `Value '`, `' at '`, `' failed to satisfy constraint: Member must satisfy regular expression pattern: `, `Member must have length greater than or equal to ` / `less than or equal to `, and the `; ` separator, in that order. Variable parts, taken from the request and the member's model constraints: the violation count, the offending value, the member name (`customKeyStoreId`, `cloudHsmClusterId`), the pattern as AWS prints it (anchors stripped for a modelled `@pattern`) and the numeric bound. No single recording's value is part of the template.
Emulator: the same two violations in the opposite order — length clause first, pattern clause second — for every value that breaks both rules (both the minimum-length and the maximum-length variants).
Why: the aggregate message is a requirement, and a client that reports the FIRST violation to a user, or splits the message on `; ` and keys off clause position, names the wrong rule as the reason the value was refused.
Fix: the shared constraint-violation aggregate-message builder used by the KMS operation input validation (the same formatter the ConnectCustomKeyStore and CreateCustomKeyStore handlers' validation go through) — violations for one member must be ordered pattern-then-length. This is a cross-cutting formatter concern, not a per-operation one.
Traces: kms.connect-custom-key-store-id-length-bounds, kms.create-custom-key-store-cluster-id-length-bounds.

## Evidence
kms.connect-custom-key-store-id-length-bounds — ConnectCustomKeyStore(CustomKeyStoreId="") with botocore parameter validation disabled:
  expected: ("ValidationException", "2 validation errors detected: Value '' at 'customKeyStoreId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\\p{ASCII}+$; Value '' at 'customKeyStoreId' failed to satisfy constraint: Member must have length greater than or equal to 1")
  actual:   ("ValidationException", "2 validation errors detected: Value '' at 'customKeyStoreId' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'customKeyStoreId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\\p{ASCII}+$")
  Failing assertion (check line 53): "an empty id must fail the pattern and the minimum length, got (...)". The violation count is now right and the pattern clause is now present — only the order diverges.

kms.create-custom-key-store-cluster-id-length-bounds — CreateCustomKeyStore(CloudHsmClusterId="cluster-bcdefghjkm" (18 chars), plus name/anchor/password):
  expected: ("ValidationException", "2 validation errors detected: Value 'cluster-bcdefghjkm' at 'cloudHsmClusterId' failed to satisfy constraint: Member must satisfy regular expression pattern: cluster-[2-7a-zA-Z]{11,16}; Value 'cluster-bcdefghjkm' at 'cloudHsmClusterId' failed to satisfy constraint: Member must have length greater than or equal to 19")
  actual:   ("ValidationException", "2 validation errors detected: Value 'cluster-bcdefghjkm' at 'cloudHsmClusterId' failed to satisfy constraint: Member must have length greater than or equal to 19; Value 'cluster-bcdefghjkm' at 'cloudHsmClusterId' failed to satisfy constraint: Member must satisfy regular expression pattern: cluster-[2-7a-zA-Z]{11,16}")
  Failing assertion (check line 68). The anchors are now stripped as AWS prints them; the inversion remains, and the same inversion applies to the 25-character variant ("less than or equal to 24") the check reaches next.

Sibling cases in both checks that pass: a 64-character CustomKeyStoreId -> ("CustomKeyStoreNotFoundException", ""); a 65-character id -> the single "Member must have length less than or equal to 64" violation; 19- and 24-character cluster ids -> ("CloudHsmClusterNotFoundException", "").

Model facts used (smithy_query shape): CustomKeyStoreIdType -> {length: {min: 1, max: 64}} (no pattern in the model); CloudHsmClusterIdType -> {length: {min: 19, max: 24}, pattern: "^cluster-[2-7a-zA-Z]{11,16}$"}.

## Steps to Reproduce
1. Build a KMS client with botocore parameter validation disabled so out-of-constraint values reach the wire.
2. kms:ConnectCustomKeyStore(CustomKeyStoreId="") and read Error.Message: the length clause is printed before the `^\p{ASCII}+$` pattern clause; AWS prints the pattern clause first.
3. kms:CreateCustomKeyStore(CustomKeyStoreName=<any unused name>, CloudHsmClusterId="cluster-bcdefghjkm" (18 chars), TrustAnchorCertificate=<any PEM>, KeyStorePassword="kmsuser7pw") and read Error.Message: again the length clause precedes the pattern clause; AWS puts the pattern clause first.
4. Repeat step 3 with CloudHsmClusterId="cluster-bcdefghjkmnpqrstu" (25 chars) for the maximum-length variant of the same inversion.
