Issue-Source: trace-sweep-divergence
Issue-Trace: create-alias-target-key-id-length-limit
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-alias-target-key-id-length-limit kms-get-key-policy-policy-name-length-bounds
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms|CreateAlias|4xx->4xx|$.message
Issue-Key: kms|GetKeyPolicy|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService
Issue-Commit: c5b481ad243a7cab61fbb153bed187ef2deac43b

# kms ValidationException orders multi-constraint violations pattern-then-length on CreateAlias and GetKeyPolicy

> _Note: this issue was identified against the code base at commit `c5b481ad243a7cab61fbb153bed187ef2deac43b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAlias

## Description
Two net-new root causes on the KMS wire, both the same cross-cutting defect in the aggregate constraint-violation message builder: when ONE input value breaks BOTH a length rule and a pattern rule, the emulator emits the PATTERN clause first and the LENGTH clause second. The recorded AWS behavior for these members is the opposite order — length clause first, pattern clause second. HTTP status (400) and error code (ValidationException) are correct in both causes; only the clause ORDER inside $.message diverges.

Context: the open issue 20261223T171029Z-kms-updatecustomkeystore-validationexception-orders-constraint-violations-length-then.md owns the UpdateCustomKeyStore cluster of this corpus (and asserts the inverse ordering, which is why the formatter now emits pattern-first), and 20261209T161030Z-kms-validation-messages-mis-render-the-offending-value.md owns the VerifyMac/CreateKey message clusters. Neither carries a replay key for the CreateAlias.TargetKeyId or GetKeyPolicy.PolicyName steps below, so these are filed as their own replay-gated causes and are NOT re-reports of either. Both causes below must be closed before submitting.

Cause 1 of 2: CreateAlias.TargetKeyId multi-violation message is ordered pattern-then-length.
AWS: Smithy (services/service-com-amazonaws-kms-trentservice) — CreateAlias.TargetKeyId targets com.amazonaws.kms#KeyIdType with @length(min: 1, max: 2048) and NO @pattern in the model, so the `^\p{ASCII}+$` printable-ASCII rule the front door adds is recorded behavior only; CreateAlias's modeled errors do not include ValidationException, so the 400 ValidationException aggregate is the service's common front-door refusal (recorded behavior). For a value that breaks both the length rule and the pattern rule, AWS answers 400 ValidationException with the violations joined by `; `, LENGTH FIRST:
  `<n> validation errors detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must have length greater than or equal to <min>; Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>`
Fixed text of the template, in this order: `<n> validation error(s) detected: `, `Value '`, `' at '`, `' failed to satisfy constraint: Member must have length greater than or equal to ` (or `less than or equal to `), the `; ` separator, and `Member must satisfy regular expression pattern: `. Variable parts, taken from the request and the member's constraints: the violation count, the offending value, the member name (`targetKeyId`), the numeric bound, and the pattern as AWS prints it. No single recording's value belongs to the template.
Emulator: the same two violations in the opposite order — pattern clause first, length clause second.
Why: the message is a requirement. A client that surfaces the FIRST violation to a user, or splits on `; ` and keys off clause position, names the wrong rule as the reason the value was refused, and a regression test asserting AWS's message text fails even though the refusal itself is right.
Fix: the shared constraint-violation aggregate-message builder that KMS operation input validation goes through (the formatter reached by the CreateAlias handler's validation) — violations of one member must be emitted length-then-pattern. This is a cross-cutting formatter concern in KMS request validation, not a per-operation one, so every KMS operation routed through it is fixed with it.
Traces: create-alias-target-key-id-length-limit#task#6 (representative, cluster affected_count 1).

Cause 2 of 2: GetKeyPolicy.PolicyName multi-violation message is ordered pattern-then-length.
AWS: Smithy (services/service-com-amazonaws-kms-trentservice) — GetKeyPolicy.PolicyName targets com.amazonaws.kms#PolicyNameType with @length(min: 1, max: 128) and @pattern("^[\\w]+$"); the pattern is printed without anchors as `[\w]+`; GetKeyPolicy's modeled errors do not include ValidationException, so the 400 ValidationException aggregate is the common front-door refusal (recorded behavior). For a PolicyName that breaks both rules, AWS answers 400 ValidationException with the length clause first and the pattern clause second, using the same fixed template text as Cause 1 and the variable parts (count, value, member name `policyName`, bound, printed pattern) taken from the request and the member's constraints.
Emulator: the clauses are transposed — pattern first, length second.
Why: same client impact as Cause 1; a caller reading the first violation of a two-violation refusal is told the value failed the character-class rule when AWS reports the length rule first.
Fix: same shared KMS validation message formatter, reached by the GetKeyPolicy handler's input validation.
Traces: kms-get-key-policy-policy-name-length-bounds#task#5 (representative, cluster affected_count 1).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 1321 steps, 1276 passed, 38 mismatched, score 96.6%, emulator_up true, bootstrap_signal false. Two clusters have an empty owned_by and an empty stub_path:

Cause 1 — fixture create-alias-target-key-id-length-limit, step task#6, divergence_key `service=kms|CreateAlias|status=400->400|keys=$.message`, affected_count 1. Expected status 400, actual 400; error code matches; only $.message diverges:
  expected: "2 validation errors detected: Value '' at 'targetKeyId' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'targetKeyId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\\p{ASCII}+$"
  actual:   "2 validation errors detected: Value '' at 'targetKeyId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\\p{ASCII}+$; Value '' at 'targetKeyId' failed to satisfy constraint: Member must have length greater than or equal to 1"
The count (2), the rendered value (''), the member name ('targetKeyId'), the printed pattern and the bound (1) all match; the two clauses are transposed. Fixed text here is the count prefix, `Value '`, `' at '`, `' failed to satisfy constraint: `, the two clause bodies and the `; ` separator; the variable parts are the count, the empty value, the member name, the bound and the pattern — all derived from the request and the member's model constraints, none specific to this recording.

Cause 2 — fixture kms-get-key-policy-policy-name-length-bounds, step task#5, divergence_key `service=kms|GetKeyPolicy|status=400->400|keys=$.message`, affected_count 1. Expected status 400, actual 400; only $.message diverges:
  expected: "2 validation errors detected: Value '' at 'policyName' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'policyName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w]+"
  actual:   "2 validation errors detected: Value '' at 'policyName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w]+; Value '' at 'policyName' failed to satisfy constraint: Member must have length greater than or equal to 1"
Same inversion, same member-independent template.

## Steps to Reproduce
1. Boot the emulator from this checkout and build a KMS client against it with botocore parameter validation disabled, so out-of-constraint values reach the wire.
2. Cause 1: call kms:CreateAlias(AliasName=<any valid alias>, TargetKeyId=""). Read Error.Code and Error.Message: the code is ValidationException with HTTP 400 as expected, but the `Member must satisfy regular expression pattern: ^\p{ASCII}+$` clause is printed BEFORE the `Member must have length greater than or equal to 1` clause. AWS prints the length clause first.
3. Cause 2: call kms:GetKeyPolicy(KeyId=<any existing key id>, PolicyName=""). Same inversion on 'policyName' with the printed pattern [\w]+.
4. Replay fixture create-alias-target-key-id-length-limit step task#6 and fixture kms-get-key-policy-policy-name-length-bounds step task#5 to confirm; both diverge only on $.message clause order.
5. Re-replay BOTH fixtures/steps after the fix: in each message the clauses must appear length-then-pattern, with the violation count, the rendered value, the member name, the bound and the printed pattern unchanged.
