Issue-Source: trace-sweep-divergence
Issue-Trace: start-query-execution-additional-config-key-length
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: start-query-execution-additional-config-key-length start-query-execution-spark-property-key-length
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|StartQueryExecution|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: cfd2e1b66a56a076458ce6393d97cf9ceb4e3cb8

# athena StartQueryExecution interpolates the offending map into ParametersMap key-constraint validation messages

> _Note: this issue was identified against the code base at commit `cfd2e1b66a56a076458ce6393d97cf9ceb4e3cb8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQueryExecution

## Description
Cause 1 of 1: StartQueryExecution rejects an EngineConfiguration ParametersMap (AdditionalConfigs / SparkProperties) whose MAP KEY violates the key constraints with the right status and the right constraint list, but with the wrong message template: it splices a rendering of the offending map entry into the message where AWS emits no value at all for a map-key violation.

AWS: Smithy (services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json) models EngineConfiguration$AdditionalConfigs and EngineConfiguration$SparkProperties as com.amazonaws.athena#ParametersMap, whose key target KeyString carries @length(min:1, max:255) and @pattern "^[\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*$"; StartQueryExecution models InvalidRequestException (client, httpError 400). The recorded response is HTTP 400 with the standard constraint-violation body. For a violation of a MAP KEY constraint AWS words the message as the fixed text "<n> validation error detected: Value at '<path>' failed to satisfy constraint: Map keys must satisfy constraint: [<constraint list>]" — i.e. "Value at '" immediately followed by the member path, with NO quoted offending value interpolated, because the thing that failed is a key of the map rather than a scalar member value. The variable parts are the error count, the member path taken from the request ('engineConfiguration.additionalConfigs' or 'engineConfiguration.sparkProperties'), and the constraint list rendered from the key shape's traits ("Member must have length less than or equal to 255, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [...]").

Emulator: the emulator returns HTTP 400 and the same constraint list, but renders the message as "1 validation error detected: Value '{<key>=<value>}' at 'engineConfiguration.additionalConfigs' failed to satisfy constraint: Map keys must satisfy constraint: [...]" — it inserts "Value '" + a Java-style map rendering of the offending entry (the oversized key, '=', and its value) + "' at". Replay reports the mismatch on $.Message alone (expected status 400, actual status 400), so the whole divergence is this interpolated value prefix. The same wrong template is used for both AdditionalConfigs and SparkProperties.

Why: clients and test suites assert on the exact validation text AWS returns (SDK smoke tests, contract tests, log scrapers that key off the message). A client gets a message that does not match AWS's map-key wording, and because the offending map entry is echoed back, an oversized or sensitive configuration key/value is reflected into the error body and into any log that records it — the opposite of AWS's behavior, which deliberately omits the value for map-key failures.

Fix: the input-validation/error-rendering component of the StartQueryExecution handler — the routine that formats constraint violations for the EngineConfiguration ParametersMap members. For a key-constraint violation it must emit the "Value at '<path>' failed to satisfy constraint: Map keys must satisfy constraint: [...]" form with no value interpolation; the value-interpolating form ("Value '<v>' at '<path>' ...") belongs only to scalar-member violations.

Traces: start-query-execution-additional-config-key-length#task#4 and #task#5; start-query-execution-spark-property-key-length#task#4 and #task#5 (4 steps, one cluster, divergence_key service=athena|StartQueryExecution|status=400->400|keys=$.Message). No open athena issue covers StartQueryExecution map-key validation wording; the nearest, "athena: StartQueryExecution refuses a ResultReuseByAgeConfiguration that omits the @default'ed Enabled member...", is about a different member and a different verdict.

## Evidence
Step start-query-execution-additional-config-key-length#task#4 (StartQueryExecution, POST /query-executions), expected status 400, actual status 400, diverging field $.Message:

Expected (AWS): "1 validation error detected: Value at 'engineConfiguration.additionalConfigs' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*]"

Actual (emulator): "1 validation error detected: Value '{kkkk...kkk=on}' at 'engineConfiguration.additionalConfigs' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*]"

Fixed text of the requirement: "<n> validation error detected: Value at '" / "' failed to satisfy constraint: Map keys must satisfy constraint: [" / "]". Values taken from the request/model: the error count, the member path ('engineConfiguration.additionalConfigs', 'engineConfiguration.sparkProperties'), and the constraint list derived from ParametersMap's key traits. The literal oversized key and the value "on" shown above are this recording's data filling the template, not part of it — the defect is the extra "Value '<map entry>' " segment, which must not appear at all.

## Steps to Reproduce
1. Replay fixture start-query-execution-additional-config-key-length, step task#4 (and task#5) against the emulator: POST /query-executions with a StartQueryExecution body whose EngineConfiguration.AdditionalConfigs contains one entry whose KEY is longer than 255 characters.
2. Observe HTTP 400 with an InvalidRequestException-style body; compare $.Message with the recorded AWS message.
3. The emulator's message carries an extra "Value '{<key>=<value>}' " segment before "at 'engineConfiguration.additionalConfigs'"; AWS's message has no value segment for a map-key violation.
4. Repeat with fixture start-query-execution-spark-property-key-length steps task#4/task#5 (same defect via EngineConfiguration.SparkProperties, path 'engineConfiguration.sparkProperties').
