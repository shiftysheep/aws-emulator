Issue-Source: trace-sweep-divergence
Issue-Trace: acm-pca-describe-audit-report-length-edges
Issue-Step: task#3
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-pca-describe-audit-report-length-edges
Issue-Shape-Id: com.amazonaws.acmpca#ACMPrivateCA
Issue-Key: acm-pca|DescribeCertificateAuthorityAuditReport|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA
Issue-Commit: fa928a1b582664ac99f002185bed03081e6f04ab

# acm-pca: constraint violations in the validation-error message are ordered length-before-pattern instead of AWS's pattern-before-length

> _Note: this issue was identified against the code base at commit `fa928a1b582664ac99f002185bed03081e6f04ab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCertificateAuthorityAuditReport

## Description
One cause.

Cause 1 of 1: when a single input member violates BOTH its @pattern and its @length constraint, the emulator emits the two violation clauses of the aggregated validation-error message in the wrong order (fixture acm-pca-describe-audit-report-length-edges, step task#3, operation DescribeCertificateAuthorityAuditReport, member auditReportId).

AWS: AWS Private CA rejects a malformed AuditReportId with HTTP 400 and the framework's aggregated constraint-violation message, whose fixed text is "<N> validation errors detected: " followed by one clause per violation joined with "; ", each clause reading "Value at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" or "Value at '<memberName>' failed to satisfy constraint: Member must have length less than or equal to <max>". The variable parts are N (the number of violations), the member name taken from the request shape, the regex taken from the member's @pattern trait and the limit taken from its @length trait; the offending value itself does not appear. Smithy (services/service-com-amazonaws-acmpca-acmprivateca/smithy-model/com-amazonaws-acmpca-acmprivateca.json): DescribeCertificateAuthorityAuditReport.AuditReportId is @required with @length min 36 / max 36 and @pattern ^[a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}$; modeled errors are InvalidArgsException, InvalidArnException, ResourceNotFoundException (all HTTP 400). The model does not state the ORDER the clauses are emitted in, so that part is recorded behavior only: the recording shows AWS emitting the pattern clause BEFORE the length clause for the same member.

Emulator: for the same request the emulator returns the correct status (400) and the correct clause count ("2 validation errors detected: "), but emits the length clause first and the pattern clause second — got "2 validation errors detected: Value at 'auditReportId' failed to satisfy constraint: Member must have length less than or equal to 36; Value at 'auditReportId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}" where AWS returns "2 validation errors detected: Value at 'auditReportId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}; Value at 'auditReportId' failed to satisfy constraint: Member must have length less than or equal to 36". The divergence is confined to $.message; the HTTP status and the response shape match.

Why: the aggregated message is the only machine-readable account of WHICH constraints failed, and clients, test fixtures and golden-file assertions compare it as a whole string. A caller that asserts on, logs, or diffs the full message — or that parses it positionally to report the first failed constraint back to a user — sees a different first constraint than AWS reports for the identical request, so the emulator's message is not substitutable for AWS's and such assertions fail against the emulator while passing against AWS.

Fix: belongs in the input-validation/constraint-violation collection for acm-pca's DescribeCertificateAuthorityAuditReport input (the component that walks a member's constraint traits and concatenates the clauses into the aggregated message), not in the handler or the state: the per-member clause emission must apply the pattern constraint before the length constraint so the joined order matches AWS, and the rule is general — it applies to any member carrying both @pattern and @length, in every acm-pca operation, not only to auditReportId.

Traces: acm-pca-describe-audit-report-length-edges#task#3 (and its cluster member acm-pca-describe-audit-report-length-edges#task#3).

No open issue covers this: the four open acm-pca issues all concern audit-report content (requestedByServicePrincipal) or CreateCertificateAuthorityAuditReport's S3 bucket-policy authorization, none of them the ordering of constraint-violation clauses in a validation message.

## Evidence
Fixture acm-pca-describe-audit-report-length-edges, step task#3, operation DescribeCertificateAuthorityAuditReport, verdict mismatch, divergence_key service=acm-pca|DescribeCertificateAuthorityAuditReport|status=400->400|keys=$.message.

Expected status 400, actual status 400 — the only diverging key is $.message (value_mismatch):

Expected (AWS): "2 validation errors detected: Value at 'auditReportId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}; Value at 'auditReportId' failed to satisfy constraint: Member must have length less than or equal to 36"

Actual (emulator): "2 validation errors detected: Value at 'auditReportId' failed to satisfy constraint: Member must have length less than or equal to 36; Value at 'auditReportId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}"

Fixed text of the message: "<N> validation errors detected: ", the clause prefix "Value at '<member>' failed to satisfy constraint: ", and the clause bodies "Member must satisfy regular expression pattern: <pattern>" and "Member must have length less than or equal to <max>", joined with "; ". Values taken from the request and the model: N=2 (violation count), member name auditReportId, pattern [a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12} and max 36 from the AuditReportId shape's @pattern/@length traits. Nothing in the message is per-run. Only the ORDER of the two clauses differs.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture acm-pca-describe-audit-report-length-edges up to step task#3, which calls DescribeCertificateAuthorityAuditReport with a valid CertificateAuthorityArn and an AuditReportId that is both longer than 36 characters and not a match for ^[a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}$, so that the pattern and length constraints are violated simultaneously.
3. Read the 400 response body's `message` field.
4. Observe the clause order: the emulator puts "Member must have length less than or equal to 36" first and the regular-expression-pattern clause second; AWS puts the regular-expression-pattern clause first and the length clause second. Status (400) and clause count (2) already match, so the whole divergence is the clause order within $.message.
