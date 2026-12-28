Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.exclusive-start-key-outside-range-and-missing-attribute-rejected dynamodb.ddb-gsi-select-count-scan-from-a-cursor-missing-its-sort-key-rejected dynamodb.malformed-n-in-expression-value-rejected-before-evaluation dynamodb.malformed-n-in-key-is-top-level-validation-not-cancellation
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.exclusive-start-key-outside-range-and-missing-attribute-rejected|run#24|AssertionError|assert message == 'The provided starting key is invalid', (
Issue-Key: dynamodb.ddb-gsi-select-count-scan-from-a-cursor-missing-its-sort-key-rejected|run#13|AssertionError|assert got == ("ValidationException", _TRUNCATED_EXPECTED), (
Issue-Key: dynamodb.malformed-n-in-expression-value-rejected-before-evaluation|run#13|AssertionError|assert message == expected, f"expected AWS's exact message, got {message!r}"
Issue-Key: dynamodb.malformed-n-in-key-is-top-level-validation-not-cancellation|run#10|AssertionError|assert message == expected, f"expected AWS's exact GetItem message, got {message!r}"
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9

# REOPENS 20261213T055745Z-dynamodb-7-net-new-causes-the-exclusivestartkey-refusal.md: the starting-key and numeric-conversion ValidationException texts are still wrong (2 causes)

> _Note: this issue was identified against the code base at commit `9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Scan

## Description
REOPENS 20261213T055745Z-dynamodb-7-net-new-causes-the-exclusivestartkey-refusal.md: its fix left the call refused. That issue was resolved with the claim that the ExclusiveStartKey refusal's extra detail clause and the numeric-conversion refusal's dropped value echo were corrected; both calls are still refused with the same diverging text, so this is not a new defect but the same two causes. THIS BUNDLE CONTAINS 2 CAUSES.

Cause 1 of 2: the invalid-ExclusiveStartKey refusal carries an extra detail clause AWS does not send.
Failing check ids: dynamodb.exclusive-start-key-outside-range-and-missing-attribute-rejected, dynamodb.ddb-gsi-select-count-scan-from-a-cursor-missing-its-sort-key-rejected.
AWS: recorded behavior only: a Scan or Query whose ExclusiveStartKey falls outside the scanned range, omits a key attribute, or omits the index sort key on an index read is refused ValidationException with exactly "The provided starting key is invalid" — the whole message is fixed text with no request-derived part.
Emulator: it appends a second clause: "The provided starting key is invalid: The provided key element does not match the schema" — on both the plain-table cursor and the COUNT scan from a GSI cursor missing its sort key.
Why: a client that matches AWS's refusal text to distinguish a bad cursor from a schema mismatch cannot; the appended clause names a different violation from the one that fired.
Fix: the ExclusiveStartKey validation message in the Scan/Query request-validation path — emit the bare sentence.
Traces: the two check ids above.

Cause 2 of 2: the numeric-conversion refusal drops the offending value from the message.
Failing check ids: dynamodb.malformed-n-in-expression-value-rejected-before-evaluation, dynamodb.malformed-n-in-key-is-top-level-validation-not-cancellation.
AWS: recorded behavior only: a malformed N value is refused ValidationException with the value echoed — in an expression attribute value "1 validation error detected: The parameter cannot be converted to a numeric value: <value>", and in a GetItem key the bare form "The parameter cannot be converted to a numeric value: <value>". The sentence is fixed text; <value> is the mantissa string taken from the request (an overflowing mantissa instead draws "Number overflow. Attempting to store a number with magnitude larger than supported range").
Emulator: the echo is missing on both surfaces — "1 validation error detected: The parameter cannot be converted to a numeric value" for the expression value, and "The parameter cannot be converted to a numeric value" for the key.
Why: with several numeric attributes in one request the caller cannot tell which value was malformed; the echo is the only locator AWS gives for this class.
Fix: the numeric-conversion validation message in attribute-value deserialization (expression values and key attributes).
Traces: the two check ids above.

## Evidence
Behavioral suite replay, service dynamodb: 1737/1824 (95%), 87 failed.

Cause 1 — AssertionError: expected AWS's exact ValidationException message 'The provided starting key is invalid', got 'The provided starting key is invalid: The provided key element does not match the schema' (both checks).
Cause 2 — AssertionError: expected AWS's exact message '1 validation error detected: The parameter cannot be converted to a numeric value: abc', got '1 validation error detected: The parameter cannot be converted to a numeric value'; and for the GetItem key, expected 'The parameter cannot be converted to a numeric value: abc', got 'The parameter cannot be converted to a numeric value'. ('abc' is the malformed mantissa the check submits; the requirement is the echo, not that literal.)

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: Scan a table with an ExclusiveStartKey that omits a key attribute (and COUNT-scan a GSI with a cursor missing the index sort key); read the ValidationException message.
3. Cause 2: UpdateItem with a ConditionExpression value {'N': 'abc'}, and GetItem with a key attribute {'N': 'abc'}; read the ValidationException messages.
4. Or replay the check ids in trace_ids.
