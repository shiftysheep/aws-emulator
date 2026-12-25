Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-getitem-batchgetitem-key-and-query-filter-n-value-boundaries
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-getitem-batchgetitem-key-and-query-filter-n-value-boundaries dynamodb-getitem-number-partition-key-magnitude-limits dynamodb-null-member-and-table-name-aggregation-on-item-ops dynamodb-read-batch-and-transaction-constraint-violations-listed-together dynamodb-transact-get-items-rejects-empty-and-magnitude-overflow-key
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|GetItem|4xx->4xx|$.message
Issue-Key: dynamodb|TransactGetItems|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: be8bcb302800fc253f6cbe8a6d183c9b1e837e7f

# DynamoDB numeric-conversion ValidationException message drops the offending value suffix

> _Note: this issue was identified against the code base at commit `be8bcb302800fc253f6cbe8a6d183c9b1e837e7f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetItem

## Description
When a request carries an AttributeValue whose `N` member is not convertible to a number, the emulator raises the right exception with the right status but truncates the message: it omits the trailing `: <value>` suffix that names the offending operand. The same truncation shows up on two read paths that are not covered by any open issue, so both are bundled here.

Cause 1 of 2: GetItem — a `Key` entry whose `N` member cannot be converted to a numeric value.
  AWS: recorded behavior only — the ValidationException message is not described by the Smithy model (Smithy: GetItem input `Key` targets shape `Key`, a map of AttributeValue; `GetItem` models no ValidationException at all, so the refusal comes from the Coral validation layer and only the recording states its text). The recording shows HTTP 400 with `__type` `com.amazon.coral.validate#ValidationException` and message `The parameter cannot be converted to a numeric value: <value>`. The fixed text is `The parameter cannot be converted to a numeric value:` followed by a space; the variable part is the rejected `N` string taken verbatim from the request — in this step that operand is the empty string, so the recorded message ends at the separator with nothing after it. The separator is part of the fixed text, not an artifact of this one operand.
  Emulator: answers HTTP 400 with the correct `__type`, but message `The parameter cannot be converted to a numeric value` — no colon, no space, and no operand. Replay reports `$.message: value_mismatch (expected 'The parameter cannot be converted to a numeric value: ', got 'The parameter cannot be converted to a numeric value')`.
  Why: a client that parses the ValidationException message to learn WHICH value it sent was rejected gets nothing to parse. The emulator's form is also not a prefix-compatible truncation — it lacks the `:` delimiter entirely, so a client splitting on `': '` to recover the operand finds no delimiter and either throws or reports the whole sentence as the operand. Error-message assertions in client test suites and in SDK retry/classification helpers that match the documented sentence fail against the emulator even though the status and error code are right.
  Fix: the numeric-conversion check in DynamoDB's AttributeValue validation — the site that builds this ValidationException message must append `: ` plus the rejected operand string, not just the bare sentence. It is one shared message builder, since every operation below emits the identical truncated text.
  Traces: dynamodb-getitem-batchgetitem-key-and-query-filter-n-value-boundaries#task#4 (representative); same cluster also at dynamodb-getitem-number-partition-key-magnitude-limits#task#10, dynamodb-null-member-and-table-name-aggregation-on-item-ops#task#12, dynamodb-read-batch-and-transaction-constraint-violations-listed-together#task#8.

Cause 2 of 2: TransactGetItems — a `TransactItems[].Get.Key` entry whose `N` member cannot be converted to a numeric value.
  AWS: recorded behavior only — likewise unmodelled (Smithy: TransactGetItems input `TransactItems` targets `TransactGetItemList`, @length 1..100; the operation models InternalServerError, InvalidEndpointException, ProvisionedThroughputExceededException, RequestLimitExceeded, ResourceNotFoundException, ThrottlingException and TransactionCanceledException, but no ValidationException, so the refusal again comes from the validation layer). The recording shows HTTP 400, `com.amazon.coral.validate#ValidationException`, and the identical message template `The parameter cannot be converted to a numeric value: <value>` — the same fixed text, with the rejected `N` string from the request after the separator (the empty operand in this step).
  Emulator: HTTP 400 with the same correct exception type but message `The parameter cannot be converted to a numeric value`, again missing `: ` and the operand. Replay reports `$.message: value_mismatch (expected 'The parameter cannot be converted to a numeric value: ', got 'The parameter cannot be converted to a numeric value')`.
  Why: identical client impact to Cause 1, on the transactional read path — and because TransactGetItems rejects the whole transaction, the operand is the only thing in the message that tells a caller which of up to 100 Get slots carried the bad value. Dropping it makes a multi-item transaction's refusal unactionable.
  Fix: same component — DynamoDB's AttributeValue numeric-conversion validation, reached from the TransactGetItems handler's per-slot key validation. Fixing the shared message builder should close both causes; confirm the transactional path routes through it rather than formatting its own copy.
  Traces: dynamodb-transact-get-items-rejects-empty-and-magnitude-overflow-key#task#5.

Note on scope: the replay also reports the same truncated sentence on BatchGetItem and TransactWriteItems, but those clusters are already owned by the open issues 20261220T082428Z-dynamodb-validationexception-refusals-name-the-wrong-violation-set.md and 20261219T221849Z-dynamodb-validation-refusals-select-the-wrong-violation-message.md respectively, so they are deliberately not re-filed here. Neither of those open issues carries the GetItem or TransactGetItems replay keys, so neither covers the two causes above.

## Evidence
Cause 1 — GetItem, fixture dynamodb-getitem-batchgetitem-key-and-query-filter-n-value-boundaries step task#4 (cluster of 4 steps):
  expected: HTTP 400, __type com.amazon.coral.validate#ValidationException, $.message = "The parameter cannot be converted to a numeric value: " (fixed text + ": " + the rejected N operand, empty in this step)
  actual:   HTTP 400, __type com.amazon.coral.validate#ValidationException, $.message = "The parameter cannot be converted to a numeric value"
  replay detail: $.message: value_mismatch (expected 'The parameter cannot be converted to a numeric value: ', got 'The parameter cannot be converted to a numeric value')
  other members of the cluster: dynamodb-getitem-number-partition-key-magnitude-limits#task#10, dynamodb-null-member-and-table-name-aggregation-on-item-ops#task#12, dynamodb-read-batch-and-transaction-constraint-violations-listed-together#task#8

Cause 2 — TransactGetItems, fixture dynamodb-transact-get-items-rejects-empty-and-magnitude-overflow-key step task#5:
  expected: HTTP 400, $.message = "The parameter cannot be converted to a numeric value: "
  actual:   HTTP 400, $.message = "The parameter cannot be converted to a numeric value"
  replay detail: $.message: value_mismatch (expected 'The parameter cannot be converted to a numeric value: ', got 'The parameter cannot be converted to a numeric value')

In both causes the HTTP status (400) and the error code/__type (ValidationException) match; only the message text diverges, and it diverges the same way — the `: ` separator and the operand that follows it are absent.

Smithy grounding: GetItem.Key -> shape Key (map of AttributeValue); TransactGetItems.TransactItems -> TransactGetItemList @length 1..100. Neither operation binds a ValidationException, so the message template is recorded behavior only.

## Steps to Reproduce
Cause 1 (GetItem):
1. Replay fixture dynamodb-getitem-batchgetitem-key-and-query-filter-n-value-boundaries against the emulator and stop at step task#4.
2. That step issues GetItem on the probe table with a Key whose attribute carries an N member that is not a convertible number (the step uses the empty string).
3. Observe HTTP 400 with __type com.amazon.coral.validate#ValidationException and body $.message == "The parameter cannot be converted to a numeric value".
4. Compare to the recorded response, whose $.message is "The parameter cannot be converted to a numeric value: " — the fixed sentence, a colon, a space, then the rejected operand. The emulator's message is missing the colon, the space and the operand.

Cause 2 (TransactGetItems):
1. Replay fixture dynamodb-transact-get-items-rejects-empty-and-magnitude-overflow-key and stop at step task#5.
2. That step issues TransactGetItems whose TransactItems[].Get.Key carries an N member that is not a convertible number.
3. Observe HTTP 400 and body $.message == "The parameter cannot be converted to a numeric value", versus the recorded "The parameter cannot be converted to a numeric value: ".

Both causes must be closed before submitting: re-replay BOTH fixture steps above and confirm each response's $.message carries the `: ` separator followed by the operand taken from the request.
