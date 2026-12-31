Issue-Source: trace-sweep-divergence
Issue-Trace: glue-job-upgrade-analysis-stop
Issue-Step: task#17
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-job-upgrade-analysis-stop
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|StopJobUpgradeAnalysis|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: d182550306fa0a57e21684f155ba4e69e494b348

# glue StopJobUpgradeAnalysis reports analysisId constraint violations in the wrong order

> _Note: this issue was identified against the code base at commit `d182550306fa0a57e21684f155ba4e69e494b348`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopJobUpgradeAnalysis

## Description
Cause 1 of 1: when StopJobUpgradeAnalysis is called with an analysisId that violates both of the member's constraints, the emulator returns the right status (400) and the right error, but lists the two constraint violations in the reverse of AWS's order, so the message text does not match.
AWS: Smithy (services/service-com-amazonaws-glue-awsglue) StopJobUpgradeAnalysisRequest.analysisId targets Id with @required, @length(min: 39, max: 39) and @pattern '^ja-[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'. The recorded response is HTTP 400 with the standard framework validation message, whose fixed text is 'N validation errors detected: ' followed by one 'Value '<value>' at '<member>' failed to satisfy constraint: Member must <constraint>' clause per violation, joined by '; '. The length clause ('Member must have length greater than or equal to 39') precedes the pattern clause ('Member must satisfy regular expression pattern: <pattern>'). The variable parts are the rejected value, the member name and the constraint bounds/pattern taken from the request and the model; the clause TEXT and its ORDER are fixed.
Emulator: returns 400 with the same two clauses emitted in the opposite order — pattern first, then length — so the message body differs from AWS's for every analysisId that breaks both constraints.
Why: a client or test that asserts on the validation message (or on the first reported violation, which is what most surfaces display) sees a different message from the one AWS produces, and a fixer comparing responses byte-for-byte reports a mismatch on an otherwise correct rejection.
Fix: the input-validation layer for StopJobUpgradeAnalysis — the order in which member constraint violations are appended to the validation message (length before pattern), not the rejection itself.
Traces: glue-job-upgrade-analysis-stop#task#17.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture glue-job-upgrade-analysis-stop step task#17, operation StopJobUpgradeAnalysis, verdict mismatch, expected_status 400 / actual_status 400. $.message: expected "2 validation errors detected: Value 'ja-1234' at 'analysisId' failed to satisfy constraint: Member must have length greater than or equal to 39; Value 'ja-1234' at 'analysisId' failed to satisfy constraint: Member must satisfy regular expression pattern: ja-[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}", got "2 validation errors detected: Value 'ja-1234' at 'analysisId' failed to satisfy constraint: Member must satisfy regular expression pattern: ja-[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}; Value 'ja-1234' at 'analysisId' failed to satisfy constraint: Member must have length greater than or equal to 39". The value 'ja-1234' is this recording's request input; the fixed text is the clause wording and the length-before-pattern ordering.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire fixture corpus (trace set simparity-wire-aws-v1).
2. Replay fixture glue-job-upgrade-analysis-stop step task#17: StopJobUpgradeAnalysis with an analysisId that is both shorter than 39 characters and does not match '^ja-[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'.
3. Compare $.message with the recorded response: the two 'failed to satisfy constraint' clauses are emitted pattern-first instead of length-first.
