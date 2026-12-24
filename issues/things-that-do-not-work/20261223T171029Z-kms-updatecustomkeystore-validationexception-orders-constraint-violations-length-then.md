Issue-Source: trace-sweep-divergence
Issue-Trace: kms-update-custom-key-store-name-length-bound
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kms-update-custom-key-store-name-length-bound update-custom-key-store-cluster-id-bounds
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms|UpdateCustomKeyStore|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService
Issue-Commit: 5ffd8c967b013eb523ae1dc6cb017754a79844bc

# kms UpdateCustomKeyStore ValidationException orders constraint violations length-then-pattern instead of pattern-then-length

> _Note: this issue was identified against the code base at commit `5ffd8c967b013eb523ae1dc6cb017754a79844bc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateCustomKeyStore

## Description
One net-new root cause on the KMS wire: when a single UpdateCustomKeyStore input value breaks BOTH a pattern rule and a length rule, the aggregate `N validation errors detected: ...` message lists the LENGTH clause first and the PATTERN clause second. AWS always lists the pattern clause first. The HTTP status (400) and the error code (ValidationException) are correct; only the clause ORDER inside the message diverges.

Context: the open issue 20261223T002948Z-kms-the-aggregate-validationexception-message-orders-constraint-violations.md files this same inversion as a BEHAVIORAL finding, but only for ConnectCustomKeyStore.CustomKeyStoreId and CreateCustomKeyStore.CloudHsmClusterId, and it carries no replay key for any UpdateCustomKeyStore step. The open issue 20261209T161030Z-kms-validation-messages-mis-render-the-offending-value.md owns the CancelKeyDeletion/VerifyMac/CreateKey message clusters of this corpus. Neither covers the UpdateCustomKeyStore wire steps below, so this is filed as its own, replay-gated cause and is NOT a re-report of either.

Cause 1 of 1: UpdateCustomKeyStore multi-violation messages are ordered length-before-pattern.
AWS: Smithy (services/service-com-amazonaws-kms-trentservice) — UpdateCustomKeyStore.NewCustomKeyStoreName targets com.amazonaws.kms#CustomKeyStoreNameType with @length(min: 1, max: 256) and NO @pattern in the model, so the `[ -~]+` printable-ASCII rule the front door adds is recorded behavior only; UpdateCustomKeyStore.CloudHsmClusterId targets CloudHsmClusterIdType with @length(min: 19, max: 24) and @pattern("^cluster-[2-7a-zA-Z]{11,16}$"); the operation's modeled errors do not include ValidationException, so the 400 ValidationException aggregate is the service's common front-door refusal (recorded behavior). For a value that breaks both a pattern rule and a length rule, AWS answers 400 ValidationException with the violations joined by `; `, PATTERN FIRST:
  `<n> validation errors detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>; Value '<value>' at '<member>' failed to satisfy constraint: Member must have length greater than or equal to <min>`
Fixed text of the template, in this order: `<n> validation error(s) detected: `, `Value '`, `' at '`, `' failed to satisfy constraint: Member must satisfy regular expression pattern: `, the `; ` separator, and `Member must have length greater than or equal to ` / `less than or equal to `. Variable parts, taken from the request and the member's constraints: the violation count, the offending value, the member name (e.g. `newCustomKeyStoreName`, `cloudHsmClusterId`), the pattern as AWS prints it, and the numeric bound. No single recording's value belongs to the template.
Emulator: the same two violations in the opposite order — the length clause first, the pattern clause second — for every UpdateCustomKeyStore value that breaks both rules.
Why: the message is a requirement. A client that surfaces the FIRST violation to a user, or splits on `; ` and keys off clause position, names the wrong rule as the reason the value was refused, and a regression test asserting AWS's message text fails against the emulator even though the refusal itself is right.
Fix: the shared constraint-violation aggregate-message builder that the KMS operation input validation goes through (the formatter reached by the UpdateCustomKeyStore handler's validation) — violations of one member must be emitted pattern-then-length. This is a cross-cutting formatter concern in KMS request validation, not a per-operation one, so the sibling members above and the other KMS operations routed through it are fixed with it.
Traces: kms-update-custom-key-store-name-length-bound#task#3 (representative) and update-custom-key-store-cluster-id-bounds#task#1, the two replayed steps in this cluster.

## Evidence
Fixture kms-update-custom-key-store-name-length-bound, step task#3 — UpdateCustomKeyStore with an empty NewCustomKeyStoreName (botocore parameter validation disabled so the value reaches the wire). Expected status 400, actual status 400; error code ValidationException matches. Only $.message diverges:

  expected: "2 validation errors detected: Value '' at 'newCustomKeyStoreName' failed to satisfy constraint: Member must satisfy regular expression pattern: [ -~]+; Value '' at 'newCustomKeyStoreName' failed to satisfy constraint: Member must have length greater than or equal to 1"
  actual:   "2 validation errors detected: Value '' at 'newCustomKeyStoreName' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'newCustomKeyStoreName' failed to satisfy constraint: Member must satisfy regular expression pattern: [ -~]+"

The violation count (2), the rendered value (''), the member name ('newCustomKeyStoreName'), the printed pattern ([ -~]+) and the bound (1) all match; the two clauses are transposed. In this template the fixed text is the count prefix, `Value '`, `' at '`, `' failed to satisfy constraint: Member must satisfy regular expression pattern: `, `Member must have length greater than or equal to `, and the `; ` separator; the variable parts are the count, the empty value, the member name, the pattern and the bound — all taken from the request and the member's model constraints, none of them specific to this recording.

The same cluster (divergence_key service=kms|UpdateCustomKeyStore|status=400->400|keys=$.message) also covers fixture update-custom-key-store-cluster-id-bounds, step task#1, which fails on the identical inversion. Replay summary: 1321 steps, 1278 passed, 36 mismatched, score 96.7%; this cluster's affected_count is 2 and its owned_by list is empty.

## Steps to Reproduce
1. Boot the emulator from this checkout and build a KMS client against it with botocore parameter validation disabled, so out-of-constraint values are sent on the wire.
2. Call kms:UpdateCustomKeyStore(CustomKeyStoreId=<any id>, NewCustomKeyStoreName="").
3. Read Error.Code and Error.Message: the code is ValidationException with HTTP 400 as expected, but the `Member must have length greater than or equal to 1` clause is printed BEFORE the `Member must satisfy regular expression pattern: [ -~]+` clause. AWS prints the pattern clause first.
4. Replay fixture kms-update-custom-key-store-name-length-bound step task#3 and fixture update-custom-key-store-cluster-id-bounds step task#1 to confirm; both diverge only on $.message clause order.
5. Re-run both fixtures after the fix: the two clauses must appear pattern-then-length, with the count, value, member name, pattern and bound unchanged.
