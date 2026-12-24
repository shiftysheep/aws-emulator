Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.conditionaloperator-enum-error-precedes-nesting-depth-in-legacy-expected dynamodb.scan-filter-conditional-operator-document-value-equality
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.conditionaloperator-enum-error-precedes-nesting-depth-in-legacy-expected|run#16|AssertionError|assert message == MSG_BADOP, f'combo: expected the ConditionalOperator enum message, got {message!r}'
Issue-Key: dynamodb.scan-filter-conditional-operator-document-value-equality|run#25|AssertionError|assert message == (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: f192286d30e47ebd4bb2c6f9f1026a21a485252e

# dynamodb: the ConditionalOperator enum-constraint message on PutItem/Expected and Scan/ScanFilter names the value set [AND, OR] where AWS names [ALL, OR]

> _Note: this issue was identified against the code base at commit `f192286d30e47ebd4bb2c6f9f1026a21a485252e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutItem

## Description
Cause 1 of 1: an out-of-set ConditionalOperator value is refused for the right reason, with the right status and error code, but the refusal message renders the permitted value list as "[AND, OR]" where AWS renders "[ALL, OR]" in this message form. Failing checks: dynamodb.conditionaloperator-enum-error-precedes-nesting-depth-in-legacy-expected, dynamodb.scan-filter-conditional-operator-document-value-equality.

AWS: ConditionalOperator is modelled as an enum (Smithy: com.amazonaws.dynamodb#ConditionalOperator, type enum, values ["AND", "OR"]) and is bound on PutItem/DeleteItem/UpdateItem/Query/Scan input. A value outside the set is refused BEFORE any condition — and before the item/attribute-value checks such as the nesting-depth limit — is evaluated, with HTTP 400 ValidationException. For the member-constraint form of the message that these two operations emit, the recorded AWS text is: PutItem with a legacy Expected map -> "1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL, OR]"; Scan with a ScanFilter map -> "Failed to satisfy constraint: Member must satisfy enum value set: [ALL, OR]" (no violation-count prefix). The fixed text is "Failed to satisfy constraint: Member must satisfy enum value set: [...]", optionally preceded by "<N> validation error detected: " where N is the violation count taken from the request; the only variable parts are that count and the bracketed value list. In this form AWS spells the conjunction member as ALL, not AND — recorded behavior only; the model does not state it.

Note the contrast with the already-open issue 20261215T050005Z-dynamodb-the-conditionaloperator-enum-constraint-validationexception-lists-the.md, which is grounded in dynamodb.delete-item-lowercase-conditional-operator-rejected: in the value-echoing form ("1 validation error detected: Value '<v>' at 'conditionalOperator' failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]") AWS DOES name [AND, OR], and that check passes today. So the two forms are not interchangeable and this is NOT covered by that issue: a global replacement of the list text would simply move the failure from these two checks to that one. Hypothesis: the emulator has one shared constraint-message table for ConditionalOperator, and the recent change that made the value-echoing form say [AND, OR] also changed the member-constraint form, which AWS renders as [ALL, OR].

Emulator: PutItem with Expected={a: EQ <39-level-deep document>, b: EQ <scalar>} and ConditionalOperator='XOR' answers ValidationException "1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]"; Scan with ConditionalOperator='XOR' and a two-entry ScanFilter answers ValidationException "Failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]". Everything else about both refusals is correct: 400/ValidationException, the enum check wins over the nesting-depth check for the combined PutItem case, and the rejected put leaves the stored item untouched.

Why: the message is the only place a caller learns which values the service accepts, and clients, SDK integration tests and log-scraping tooling assert on AWS's exact refusal text. A caller or test tuned to AWS sees a different permitted-value list from the emulator for the same refusal, so a correct rejection reads as an unknown/foreign error and a text assertion fails even though the request was refused for the right reason.

Fix: the DynamoDB request-validation layer's shared constraint-violation message builder for the ConditionalOperator member — specifically the member-constraint (non value-echoing) rendering used by the PutItem handler's legacy-Expected validation and the Scan handler's ScanFilter validation. Keep the value-echoing rendering (DeleteItem and friends) at [AND, OR] so the fix does not regress 20261215T050005Z; the two renderings need separate value-list text rather than one shared constant.

Traces: dynamodb.conditionaloperator-enum-error-precedes-nesting-depth-in-legacy-expected (PutItem arm; the combined deep-value + bad-operator case and the bad-operator-only case both diverge), dynamodb.scan-filter-conditional-operator-document-value-equality (Scan arm; all the EQ/AND/OR filtering assertions ahead of it pass).

## Evidence
Check dynamodb.conditionaloperator-enum-error-precedes-nesting-depth-in-legacy-expected, step: PutItem(TableName=<table>, Item={pk:{S:'combo'}, a:{S:'overwritten'}, b:{S:'vb'}}, Expected={'a':{ComparisonOperator:'EQ',AttributeValueList:[<map nested 39 levels>]}, 'b':{ComparisonOperator:'EQ',AttributeValueList:[{S:'leaf'}]}}, ConditionalOperator='XOR').
Expected (AWS): Code="ValidationException", Message="1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL, OR]" (HTTP 400) — the enum check precedes the nesting-depth check.
Actual (emulator): Code="ValidationException", Message="1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]".
Replay assertion: AssertionError: combo: expected the ConditionalOperator enum message, got '1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]'.

Check dynamodb.scan-filter-conditional-operator-document-value-equality, step: Scan(TableName=<table>, ConditionalOperator='XOR', ScanFilter={'doc':{ComparisonOperator:'EQ',AttributeValueList:[{M:{a:{S:'y'},b:{N:'1'}}}]}, 'id':{ComparisonOperator:'EQ',AttributeValueList:[{S:'list-other'}]}}).
Expected (AWS): Code="ValidationException", Message="Failed to satisfy constraint: Member must satisfy enum value set: [ALL, OR]".
Actual (emulator): Code="ValidationException", Message="Failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]".
Replay assertion: AssertionError: unexpected message 'Failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]'.

Model evidence: smithy_query shape ConditionalOperator -> {"type": "enum", "values": ["AND", "OR"]}; the model does not define the refusal text, so the recorded message form is the requirement.

Cross-check inside this same suite run: dynamodb.delete-item-lowercase-conditional-operator-rejected PASSES, i.e. the value-echoing form correctly says [AND, OR]. Only the member-constraint form diverges.

Because each check aborts on this assertion, the behavior behind it is unverified: for the PutItem check, the badop-only arm and the untouched-item assertions after it; for the Scan check, nothing further (it is the last assertion).

## Steps to Reproduce
1. CreateTable with KeySchema pk (HASH, S), AttributeDefinitions pk:S, BillingMode=PAY_PER_REQUEST; wait for ACTIVE.
2. PutItem Item={pk:{S:'combo'}, a:{S:'va'}, b:{S:'vb'}}.
3. PutItem(TableName=<table>, Item={pk:{S:'combo'}, a:{S:'overwritten'}, b:{S:'vb'}}, Expected={'a':{ComparisonOperator:'EQ',AttributeValueList:[{S:'leaf'}]}, 'b':{ComparisonOperator:'EQ',AttributeValueList:[{S:'leaf'}]}}, ConditionalOperator='XOR'). Read Error.Message: the emulator lists the value set as [AND, OR]; AWS lists [ALL, OR].
4. Put four items carrying an L and an M attribute, then Scan(TableName=<table>, ConditionalOperator='XOR', ScanFilter={two EQ entries}). Read Error.Message: same divergence, in the form without the '<N> validation error detected: ' prefix.
5. Confirm the value-echoing form is unaffected: DeleteItem(..., ConditionalOperator='and') must still answer "1 validation error detected: Value 'and' at 'conditionalOperator' failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]".
