Issue-Source: trace-sweep-divergence
Issue-Trace: secretsmanager-put-resource-policy-principal-not-an-arn
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: secretsmanager-put-resource-policy-principal-not-an-arn secretsmanager-put-resource-policy-statement-without-principal
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager|ValidateResourcePolicy|4xx->4xx|$.Message
Issue-Key: secretsmanager|PutResourcePolicy|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: a300498405c9eeed4fc13c1cad56e26d053b15da

# secretsmanager: resource-policy principal refusals report a syntax error instead of the unsupported-principal message

> _Note: this issue was identified against the code base at commit `a300498405c9eeed4fc13c1cad56e26d053b15da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidateResourcePolicy

## Description
The emulator's Secrets Manager resource-policy validator collapses every policy defect onto one generic 'syntax error' message. A policy whose Principal is not a usable principal (not an ARN, or a statement that carries no Principal at all) is a DISTINCT defect class in AWS and carries its own fixed message; the emulator answers the correct HTTP status and the correct error code (MalformedPolicyDocumentException) but the wrong message text, on both the read-only validator and the mutating writer. 2 causes, both the same root cause in the shared policy-validation path.

Cause 1 of 2: ValidateResourcePolicy -- a resource policy whose statement Principal is not a principal ARN.
  AWS: Smithy: ValidateResourcePolicy.ResourcePolicy (NonEmptyResourcePolicyType, @length 1..20480, required); modeled error MalformedPolicyDocumentException (client, HTTP 400), documented as 'The resource policy has syntax errors.' The message text for the principal class is recorded behavior only: AWS answers HTTP 400 with __type 'MalformedPolicyDocumentException' and Message exactly 'This resource policy contains an unsupported principal.' That whole string is FIXED text -- it interpolates nothing from the request and no state (no principal value, no statement index, no secret name/ARN).
  Emulator: HTTP 400 with the right code but Message 'This resource policy contains a syntax error.' (also entirely fixed text), so the principal class is indistinguishable from a genuinely unparsable document.
  Why: a client that branches on the refusal message -- a policy linter, a CDK/Terraform diagnostic, or an operator reading the failure -- is told the document is malformed JSON/IAM syntax when the document parses fine and the real problem is the principal it names. Callers go looking for a quoting bug instead of fixing the Principal, and any test asserting AWS's wording fails against the emulator.
  Fix: ValidateResourcePolicy's validation component -- the resource-policy validator must classify the principal defect separately from the parse/syntax defect and emit the unsupported-principal message for it, rather than returning one catch-all message for all failures.
  Traces: secretsmanager-put-resource-policy-principal-not-an-arn#task#2.

Cause 2 of 2: PutResourcePolicy -- the same mis-classification on the write path, for a non-ARN principal AND for a statement with no Principal member at all.
  AWS: Smithy: PutResourcePolicy.SecretId/ResourcePolicy both required; modeled errors MalformedPolicyDocumentException (client, HTTP 400) and PublicPolicyException. Recorded behavior only for the message: AWS refuses with HTTP 400, __type 'MalformedPolicyDocumentException', Message exactly 'This resource policy contains an unsupported principal.' -- again wholly fixed text with no request- or state-derived parts. A statement that omits Principal entirely falls in the same class and gets the same message; the policy is NOT stored.
  Emulator: HTTP 400, correct code, Message 'This resource policy contains a syntax error.' for both shapes of the defect.
  Why: PutResourcePolicy is the call real clients make, so the mis-worded refusal is what surfaces in application logs and in retry/branch logic; a caller cannot tell 'fix your Principal' from 'fix your JSON', and the no-Principal case is reported as a parse failure for a document that parses.
  Fix: PutResourcePolicy's handler/validation -- it must share the corrected classification from Cause 1 so both the validator and the writer agree on the defect class and its message.
  Traces: secretsmanager-put-resource-policy-principal-not-an-arn#task#3, secretsmanager-put-resource-policy-statement-without-principal#task#3.

No open issue covers this: the only open secretsmanager replay-key issue nearby, 20261217T030607Z-secretsmanager-replication-replica-region-refusals-are-emulator-authored.md, owns the ReplicateSecretToRegions/RemoveRegionsFromReplication replica-region clusters (which this pass skipped) and says nothing about resource-policy validation. 20261221T063649Z-secretsmanager-2-causes-getrandompassword-all-excluded-refusal-uses.md concerns GetRandomPassword and ListSecretVersionIds.

## Evidence
Cause 1 -- fixture secretsmanager-put-resource-policy-principal-not-an-arn, step task#2, ValidateResourcePolicy:
  expected status 400, actual status 400 (status agrees)
  $.Message: value_mismatch -- expected 'This resource policy contains an unsupported principal.', got 'This resource policy contains a syntax error.'
  $.__type agrees: MalformedPolicyDocumentException
  cluster divergence_key: service=secretsmanager|ValidateResourcePolicy|status=400->400|keys=$.Message (affected_count 1)

Cause 2 -- fixture secretsmanager-put-resource-policy-principal-not-an-arn, step task#3, PutResourcePolicy:
  expected status 400, actual status 400 (status agrees)
  $.Message: value_mismatch -- expected 'This resource policy contains an unsupported principal.', got 'This resource policy contains a syntax error.'
  cluster divergence_key: service=secretsmanager|PutResourcePolicy|status=400->400|keys=$.Message (affected_count 2)
  other cluster member: secretsmanager-put-resource-policy-statement-without-principal#task#3 -- a statement with no Principal member, same expected vs actual message.

Fixed vs variable text: in both causes the expected message is 100% fixed text. Nothing in it is taken from the request or from emulator state, so there is no per-run value (no id, timestamp or generated name) involved in this divergence -- the strings simply differ.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. replay_wire_corpus().
3. Cause 1: replay fixture 'secretsmanager-put-resource-policy-principal-not-an-arn' step 'task#2' -- CreateSecret a secret, then call ValidateResourcePolicy on it with a ResourcePolicy whose statement Principal is a plain string that is not a principal ARN. Observe HTTP 400 / MalformedPolicyDocumentException with Message 'This resource policy contains a syntax error.' where AWS returns Message 'This resource policy contains an unsupported principal.'
4. Cause 2: replay the same fixture's step 'task#3' -- call PutResourcePolicy on that secret with the same policy. Observe the same wrong Message. Then replay 'secretsmanager-put-resource-policy-statement-without-principal' step 'task#3', whose policy statement omits Principal entirely, and observe the same wrong Message.
5. In every case the HTTP status (400) and the error code (MalformedPolicyDocumentException) already match; only the Message diverges.
