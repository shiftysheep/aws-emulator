Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-import-document-format-outside-enum-refused
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-import-document-format-outside-enum-refused
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|ImportSecurityRequirements|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: 1c36643e469fe700180d0b6289719d3c76459f11

# ImportSecurityRequirements enum ValidationException lists format values in wrong order

> _Note: this issue was identified against the code base at commit `1c36643e469fe700180d0b6289719d3c76459f11`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportSecurityRequirements

## Description
Cause 1 of 1: ImportSecurityRequirements renders the enum value set inside its ValidationException message in a different order than AWS does, so the error message text does not match the real service byte-for-byte.

AWS: Smithy: ImportSecurityRequirements input `input` -> ImportSource union, member `documents` -> SecurityRequirementArtifactList -> SecurityRequirementArtifact.format, required, targets the enum SecurityRequirementArtifactFormat; the operation models ValidationException (errorKind client, httpError 400, defaulted). When a member bound to that enum carries an off-enum value, AWS rejects the request with HTTP 400 and error code ValidationException whose message is the standard AWS constraint-violation template:

  "<N> validation error detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must satisfy enum value set: [<v1>, <v2>, ...]"

Fixed text of that template: "validation error detected: Value ", " at ", " failed to satisfy constraint: Member must satisfy enum value set: ". Variable parts taken from the request: the violation count <N>, the rejected value <value> (here the supplied format string), and the member path <memberPath> (here the JSON path of the offending list element's `format` member). The bracketed value set is NOT request-derived — it is fixed per enum, and the recorded AWS response emits it in the order `[DOCX, TXT, PDF, MD, DOC]`, consistently across all three recorded steps of this fixture (task#2, task#3, task#5). That ordering is recorded behavior only: the Smithy model declares the enum as [MD, PDF, TXT, DOCX, DOC], so the wire order is service-defined and does not follow model declaration order.

Emulator: returns the correct status (400) and the correct template with the correct count, value and member path, but emits the value set in Smithy declaration order: "1 validation error detected: Value 'RTF' at 'input.documents.1.member.format' failed to satisfy constraint: Member must satisfy enum value set: [MD, PDF, TXT, DOCX, DOC]" where AWS returns "... enum value set: [DOCX, TXT, PDF, MD, DOC]". Status and error code agree; only the message text diverges.

Why: the error message is a requirement, not a cosmetic detail. Clients and test suites that assert on the exact ValidationException message for an off-enum document format — including recorded-response comparisons, snapshot tests and support tooling that parses the permitted value list out of the message — see a message that never appears from the real service, so a client that passes against AWS fails against the emulator (and vice versa) with no behavioral difference to explain it.

Fix: belongs in the shared enum-constraint validation/error-message formatting for securityagent — the component that builds the "Member must satisfy enum value set: [...]" clause for SecurityRequirementArtifactFormat. It must emit the service's own fixed ordering for this enum rather than iterating the model's declared variant order. The count, offending value and member path it already produces are correct and must not change.

Traces: securityagent-import-document-format-outside-enum-refused#task#2 (representative), plus the same cluster's task#3 and task#5, all three asserting the identical `$.message` text.

## Evidence
Fixture securityagent-import-document-format-outside-enum-refused, step task#2 (cluster also covers task#3 and task#5), operation ImportSecurityRequirements, verdict mismatch.

Expected status: 400. Actual status: 400 (status and error code ValidationException agree).

Divergent field $.message — value_mismatch:
  expected: "1 validation error detected: Value 'RTF' at 'input.documents.1.member.format' failed to satisfy constraint: Member must satisfy enum value set: [DOCX, TXT, PDF, MD, DOC]"
  actual:   "1 validation error detected: Value 'RTF' at 'input.documents.1.member.format' failed to satisfy constraint: Member must satisfy enum value set: [MD, PDF, TXT, DOCX, DOC]"

The only difference is the ordering of the bracketed enum value set. The emulator's order is exactly the Smithy declaration order of com.amazonaws.securityagent#SecurityRequirementArtifactFormat (values: MD, PDF, TXT, DOCX, DOC, per smithy_query query=closure on ImportSecurityRequirements); AWS's recorded order is DOCX, TXT, PDF, MD, DOC and is stable across all three recorded steps, so it is deterministic service behavior and not a per-run value.

## Steps to Reproduce
1. Replay fixture securityagent-import-document-format-outside-enum-refused against the emulator (steps task#2, task#3, task#5).
2. Each step calls ImportSecurityRequirements (POST /ImportSecurityRequirements) with a required `input` ImportSource union whose `documents` list contains an artifact at index 1 whose required `format` member is set to a string outside SecurityRequirementArtifactFormat (the recording uses 'RTF'), together with the artifact's required `name` and `content`.
3. Observe the 400 ValidationException body and compare $.message to the recorded response: the message matches the AWS template in every part except the bracketed enum value set, which the emulator orders [MD, PDF, TXT, DOCX, DOC] instead of AWS's [DOCX, TXT, PDF, MD, DOC].
