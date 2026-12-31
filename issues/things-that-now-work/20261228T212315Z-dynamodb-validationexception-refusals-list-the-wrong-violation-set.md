Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-malformed-table-names-listed-with-other-violations
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-malformed-table-names-listed-with-other-violations dynamodb-return-option-violations-on-single-item-writes dynamodb-single-item-write-constraint-violations-listed-with-table-name dynamodb-single-item-write-violation-precedence dynamodb-single-item-write-violations-listed-with-key-or-item dynamodb-single-item-write-violations-listed-without-key-or-item dynamodb-update-item-answers-one-return-option-violation dynamodb-update-item-set-and-list-actions dynamodb-describe-continuous-backups-table-name-length-bounds dynamodb-describe-contributor-insights-table-name-length dynamodb-get-item-combined-table-name-key-and-attributes-to-get-validation dynamodb-get-item-return-consumed-capacity-enum-joins-name-and-key-validation-errors dynamodb-null-member-and-table-name-aggregation-on-item-ops dynamodb-read-batch-and-transaction-constraint-violations-listed-together dynamodb-batch-caps-and-unprocessed dynamodb-batch-item-value-validation-matches-single-item-wording dynamodb-batch-request-structural-limits dynamodb-batch-write-item-malformed-key-beside-bad-return-consumed-capacity dynamodb-batch-write-item-request-items-key-pattern-violation-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|UpdateItem|4xx->4xx|$.message
Issue-Key: dynamodb|DescribeContinuousBackups|4xx->4xx|$.message
Issue-Key: dynamodb|DescribeContributorInsights|4xx->4xx|$.message
Issue-Key: dynamodb|GetItem|4xx->4xx|$.message
Issue-Key: dynamodb|BatchWriteItem|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 8974c22e711ce80c8a17d9b3c05708742c3e3d21

# DynamoDB ValidationException refusals list the wrong violation set and drop the echoed value

> _Note: this issue was identified against the code base at commit `8974c22e711ce80c8a17d9b3c05708742c3e3d21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateItem

## Description
THIS BUNDLE CONTAINS 5 CAUSES. All five must be closed before submitting.

The shared fault: the emulator's Coral-style 'N validation error(s) detected: ...' refusal builder assembles a DIFFERENT set of violations from AWS's for the same request, and renders individual clauses without AWS's echoed-value frame. In every cause the HTTP status (400) and the error class are already right; only $.message diverges. Four causes drop or add a violation from the aggregated list; the fifth drops the value echo and half of a two-clause constraint. They are one renderer and one aggregation pass, but each arm has its own recorded step and must be re-replayed separately.

AWS's general shape, common to all five causes (recorded behavior; the model supplies only the constraints, not the sentence): the body is '<N> validation error<s> detected: ' followed by the violations joined with '; ', each rendered as "Value '<echoed request value>' at '<lower-camel member path>' failed to satisfy constraint: <constraint clause>". N is the COUNT of violations actually listed. The fixed text is the frame, the words 'failed to satisfy constraint: ' and the constraint clause wording; the variable parts are the echoed value (taken verbatim from the request), the member path (the operation's wire member, lower-camel, dotted for nested members) and the bound/allowed-value list (taken from the model's constraint). AWS lists EVERY violation the request commits, in input-member order, and never lists one the request does not commit.

Cause 1 of 5: DescribeContinuousBackups with TableName='' lists only the length violation. Fixture dynamodb/dynamodb-describe-continuous-backups-table-name-length-bounds, step task#9.
  AWS: Smithy: DescribeContinuousBackups.TableName is @required, targets TableArn (@length min 1 max 1024); the enforced table-name rule (min length 3 and the name pattern) is recorded behavior only. An empty string breaks BOTH, and AWS answers 400 with "2 validation errors detected: Value '' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3; Value '' at 'tableName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+" - two separate clauses for the same member, length first then pattern, with the count '2' agreeing.
  Emulator: "1 validation error detected: Value '' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3" - the pattern violation is never evaluated once the length violation fires, and the count is 1.
  Why: a client that parses this message to report which rules a name broke (and any test asserting the count) sees one rule where AWS names two, so a caller fixing only the length still gets refused on the next attempt with no warning it was also told about.
  Fix: the table-name validation pass used by the Describe* operations in the dynamodb service crate - the name-pattern check must run independently of the length check and both violations must be appended to the aggregate list.
  Traces: dynamodb-describe-continuous-backups-table-name-length-bounds#task#9.

Cause 2 of 5: DescribeContributorInsights with TableName='' lists only the length violation. Fixture dynamodb/dynamodb-describe-contributor-insights-table-name-length, step task#6.
  AWS: same rule and same recorded sentence as cause 1, on 'tableName' for DescribeContributorInsights: "2 validation errors detected: Value '' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3; Value '' at 'tableName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+".
  Emulator: "1 validation error detected: Value '' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3".
  Why: as cause 1 - a second Describe operation shows the omission is in the shared name validator, not in one handler.
  Fix: same shared table-name validation pass; this arm is listed separately because it is a distinct recorded step and must be re-replayed on its own.
  Traces: dynamodb-describe-contributor-insights-table-name-length#task#6.

Cause 3 of 5: GetItem aggregating table-name, key and attributesToGet violations omits the table-name pattern clause. Fixture dynamodb/dynamodb-get-item-combined-table-name-key-and-attributes-to-get-validation, step task#4 (cluster of 4 steps).
  AWS: Smithy: GetItem.TableName @required -> TableArn, GetItem.Key @required, GetItem.AttributesToGet -> AttributeNameList (@length min 1); table-name min-3/pattern is recorded behavior only. For a request with TableName='', no Key and AttributesToGet=[], AWS answers 400 with "4 validation errors detected: Value '' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3; Value '' at 'tableName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+; Value null at 'key' failed to satisfy constraint: Member must not be null; Value '[]' at 'attributesToGet' failed to satisfy constraint: Member must have length greater than or equal to 1" - four clauses, count 4.
  Emulator: "3 validation errors detected: Value '' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3; Value null at 'key' failed to satisfy constraint: Member must not be null; Value '[]' at 'attributesToGet' failed to satisfy constraint: Member must have length greater than or equal to 1" - the tableName pattern clause is missing and the count is 3; the other three clauses and their order are already right.
  Why: the count and the clause list are what a client reads to enumerate everything wrong with its request in one round trip; dropping one violation turns a single-round-trip fix into two, and a consumer asserting on the count is wrong by one.
  Fix: the same missing table-name pattern check, here inside the item-operation input validation aggregator - the pattern violation must be appended next to the length violation before the count is rendered.
  Traces: dynamodb-get-item-combined-table-name-key-and-attributes-to-get-validation#task#4, dynamodb-get-item-return-consumed-capacity-enum-joins-name-and-key-validation-errors#task#4, dynamodb-null-member-and-table-name-aggregation-on-item-ops#task#12, dynamodb-read-batch-and-transaction-constraint-violations-listed-together#task#8.

Cause 4 of 5: UpdateItem reports a returnConsumedCapacity enum violation AWS does not report. Fixture dynamodb/dynamodb-malformed-table-names-listed-with-other-violations, step task#8 (cluster of 45 steps - this bundle's representative).
  AWS: Smithy: UpdateItem.TableName @required -> TableArn, UpdateItem.ReturnConsumedCapacity -> the ReturnConsumedCapacity enum (INDEXES|TOTAL|NONE). For a request carrying TableName='u u' (a space breaks the name pattern) together with ReturnConsumedCapacity='Y', the recorded response is 400 with exactly one violation: "1 validation error detected: Value 'u u' at 'tableName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+" - the invalid enum value is NOT listed alongside it (recorded behavior only). Hypothesis: AWS does not run enum-membership validation on ReturnConsumedCapacity for these UpdateItem requests, so only the table-name violation reaches the aggregate.
  Emulator: "2 validation errors detected: Value 'Y' at 'returnConsumedCapacity' failed to satisfy constraint: Member must satisfy enum value set: [INDEXES, TOTAL, NONE]; Value 'u u' at 'tableName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+" - an extra leading clause and a count of 2.
  Why: this is the inverse of causes 1-3 and the highest-volume arm (45 recorded steps): a client told about a violation AWS never reports will 'fix' a request member AWS accepts, and the leading extra clause shifts every subsequent clause's position, so positional parsing of the message breaks.
  Fix: the violation-aggregation pass for the single-item write operations - it must not contribute a ReturnConsumedCapacity enum violation for these requests, and the rendered count must equal the number of clauses actually emitted.
  Traces: dynamodb-malformed-table-names-listed-with-other-violations#task#8 (representative) and dynamodb-return-option-violations-on-single-item-writes#task#11..#task#20, #task#25..#task#30, #task#35..#task#42.

Cause 5 of 5: BatchWriteItem's over-25 per-table cap refusal drops the value echo and the map-value constraint pair. Fixture dynamodb/dynamodb-batch-caps-and-unprocessed, step task#9 (cluster of 5 steps).
  AWS: Smithy: BatchWriteItem.RequestItems is @required and targets BatchWriteItemRequestMap, a map with @length min 1 max 25 whose value targets WriteRequests, itself a list with @length min 1 max 25. A per-table write list over the cap is refused 400 with the Coral value-echo rendering: "1 validation error detected: Value '" + the submitted request map echoed verbatim (the recorded step shows the whole '{<table>=[WriteRequest(putRequest=PutRequest(item={...}), deleteRequest=null), ...]}' rendering) + "' at 'requestItems' failed to satisfy constraint: ...". The fixed text is the frame and the constraint clause; the variable parts are the echoed request value and the model's bounds (25, 1); the member path is the fixed literal 'requestItems'.
  Emulator: a different $.message for the same 400 and the same error class - per the open behavioural report it renders "1 validation error detected: Value at 'RequestItems.<tableName>.member' failed to satisfy constraint: Member must have length less than or equal to 25": no "Value '<echoed value>' at " frame, a per-element member path with the request's table name interpolated into it instead of the fixed 'requestItems', and only the maximum half of the constraint clause.
  Why: handlers that strip the per-run value echo by splitting on "' at '" (the documented way to normalise these messages) find no such separator and fall through to reporting the entire raw string, and the leaked table name puts request-specific data into text AWS keeps table-agnostic.
  Fix: the @length clause builder for MAP-VALUE constraints in the dynamodb request-validation message renderer - emit the value-echo frame, use the fixed top-level member path 'requestItems', and name both bounds from the model.
  Traces: dynamodb-batch-caps-and-unprocessed#task#9 (this cause's representative), dynamodb-batch-item-value-validation-matches-single-item-wording#task#13, dynamodb-batch-request-structural-limits#task#7, dynamodb-batch-write-item-malformed-key-beside-bad-return-consumed-capacity#task#3, dynamodb-batch-write-item-request-items-key-pattern-violation-rejected#task#5.

None of the five clusters is marked ALREADY FILED or OWNED in the replay report. Related but NOT covering: 20261226T031628Z-dynamodb-400-refusal-messages-render-the-wrong-violation.md (owns the PutItem conditionalOperator, CreateTable nonKeyAttributes, DeleteItem prefix and ExecuteStatement key-path clusters, none of these five) and 20261225T144844Z-appsync-dynamodb-the-batchwriteitem-25-item-map-value.md (a BEHAVIOURAL issue on the same renderer as cause 5, carrying no wire replay key - cause 5 is the wire-side step for it and must be re-replayed here).

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up true, bootstrap_signal false, 11606 steps / 11402 passed (98.2%), 202 mismatched, 27 divergence clusters. dynamodb answers, so this is a fidelity defect.

Cause 1 - cluster service=dynamodb|DescribeContinuousBackups|status=400->400|keys=$.message, 1 step, dynamodb-describe-continuous-backups-table-name-length-bounds#task#9, expected 400 / actual 400:
  $.message: value_mismatch (expected "2 validation errors detected: Value '' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3; Value '' at 'tableName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+", got "1 validation error detected: Value '' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3")

Cause 2 - cluster service=dynamodb|DescribeContributorInsights|status=400->400|keys=$.message, 1 step, dynamodb-describe-contributor-insights-table-name-length#task#6, expected 400 / actual 400: identical expected/actual pair to cause 1.

Cause 3 - cluster service=dynamodb|GetItem|status=400->400|keys=$.message, 4 steps, dynamodb-get-item-combined-table-name-key-and-attributes-to-get-validation#task#4, expected 400 / actual 400:
  $.message: value_mismatch (expected "4 validation errors detected: Value '' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3; Value '' at 'tableName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+; Value null at 'key' failed to satisfy constraint: Member must not be null; Value '[]' at 'attributesToGet' failed to satisfy constraint: Member must have length greater than or equal to 1", got "3 validation errors detected: Value '' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3; Value null at 'key' failed to satisfy constraint: Member must not be null; Value '[]' at 'attributesToGet' failed to satisfy constraint: Member must have length greater than or equal to 1")

Cause 4 - cluster service=dynamodb|UpdateItem|status=400->400|keys=$.message, 45 steps, dynamodb-malformed-table-names-listed-with-other-violations#task#8, expected 400 / actual 400:
  $.message: value_mismatch (expected "1 validation error detected: Value 'u u' at 'tableName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+", got "2 validation errors detected: Value 'Y' at 'returnConsumedCapacity' failed to satisfy constraint: Member must satisfy enum value set: [INDEXES, TOTAL, NONE]; Value 'u u' at 'tableName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+")

Cause 5 - cluster service=dynamodb|BatchWriteItem|status=400->400|keys=$.message, 5 steps, dynamodb-batch-caps-and-unprocessed#task#9, expected 400 / actual 400:
  $.message: value_mismatch; the expected string recorded from AWS begins "1 validation error detected: Value '{<table>=[WriteRequest(putRequest=PutRequest(item={pk=AttributeValue(s=k0, n=null, b=null, ...)}, workloadProfileName=null), deleteRequest=null), WriteRequest(...), ..." - i.e. the whole submitted RequestItems map echoed inside the "Value '...' at '...'" frame. (The replay report truncates this detail at its length cap, so the 'got' half is not reproduced there; the emulator's rendering for this exact refusal is recorded verbatim in open issue 20261225T144844Z-appsync-dynamodb-the-batchwriteitem-25-item-map-value.md as "1 validation error detected: Value at 'RequestItems.<table>.member' failed to satisfy constraint: Member must have length less than or equal to 25".)

In all five, expected_status == actual_status == 400 and only $.message is keyed, so the status and error class are already correct.

Model used: GetItem.TableName/@required -> TableArn (@length 1..1024), GetItem.Key @required, GetItem.AttributesToGet -> AttributeNameList (@length min 1); UpdateItem.ReturnConsumedCapacity -> ReturnConsumedCapacity enum [INDEXES, TOTAL, NONE]; DescribeContinuousBackups.TableName @required -> TableArn; BatchWriteItem.RequestItems @required -> BatchWriteItemRequestMap (@length 1..25, value -> WriteRequests @length 1..25). The min-3 length and the [a-zA-Z0-9_.-]+ pattern for table names are not in the model and are taken from the recorded responses.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the wire corpus simparity-wire-aws-v1.
1. Cause 1: call DescribeContinuousBackups(TableName='') and read the whole Error.Message. It must be the 2-clause form naming BOTH the min-3 length and the [a-zA-Z0-9_.-]+ pattern for 'tableName', with the count '2 validation errors detected'. The emulator answers the 1-clause length-only form.
2. Cause 2: call DescribeContributorInsights(TableName='') and assert the identical 2-clause message.
3. Cause 3: call GetItem(TableName='', Key=None, AttributesToGet=[]) and assert the 4-clause message in input-member order: tableName length, tableName pattern, key must-not-be-null, attributesToGet min length, with the count '4 validation errors detected'. The emulator omits the tableName pattern clause and says '3'.
4. Cause 4: call UpdateItem(TableName='u u', Key={'pk':{'S':'a'}}, ReturnConsumedCapacity='Y') and assert exactly ONE violation - the tableName pattern clause - with the count '1 validation error detected'. The emulator additionally prepends a 'returnConsumedCapacity' enum clause and says '2'. Repeat across the recorded ReturnValues/ReturnItemCollectionMetrics/ReturnValuesOnConditionCheckFailure variants in dynamodb-return-option-violations-on-single-item-writes.
5. Cause 5: CreateTable(<t>, PAY_PER_REQUEST, pk HASH / pk S), then BatchWriteItem(RequestItems={<t>: [26 PutRequest entries]}). Assert 400 and the ValidationException class (already correct), then assert Error.Message opens "1 validation error detected: Value '", echoes the submitted RequestItems value, and continues "' at 'requestItems' failed to satisfy constraint: " naming both @length bounds of the map value (25 and 1) in one bracketed clause. The emulator emits no value echo, uses the per-element path 'RequestItems.<t>.member' and only the maximum clause.
6. Regression guards: a valid TableName must still pass every Describe*/item operation untouched; a GetItem naming a 3+ character valid table with a Key present must not produce any validation message; a 25-entry BatchWriteItem must still be accepted and written in full; the clause ORDER and the '; ' joiner of the already-correct clauses must not change.
7. Re-replay ALL FIVE representatives before closing: dynamodb-malformed-table-names-listed-with-other-violations#task#8, dynamodb-describe-continuous-backups-table-name-length-bounds#task#9, dynamodb-describe-contributor-insights-table-name-length#task#6, dynamodb-get-item-combined-table-name-key-and-attributes-to-get-validation#task#4 and dynamodb-batch-caps-and-unprocessed#task#9, plus the other fixtures listed under each cause's Traces.

## Resolution
All five causes are fixed and re-replayed: the four keys their clusters carry
(`dynamodb|DescribeContinuousBackups`, `dynamodb|DescribeContributorInsights`, `dynamodb|GetItem`
and `dynamodb|BatchWriteItem`, all `|4xx->4xx|$.message`) replay clean, and cause 4's
representative step `dynamodb-malformed-table-names-listed-with-other-violations#task#8` passes,
with the fixtures named under causes 4 and 5 passing beside it.

STILL OPEN, carried by the `dynamodb|UpdateItem|4xx->4xx|$.message` key rather than by any of the
five causes above: `dynamodb-single-item-write-violations-listed-without-key-or-item#task#2`, a
keyed update that breaks SIX members at once (its four report members, the legacy combining member
and an absent key). Every clause that refusal states now matches the recording, and its first two
clauses are in the recorded order; what still differs is where the combining member's and the
absent key's clauses stand among the last four, which the replay's truncated expected message does
not reveal. Whoever picks that up: the clause order lives in `STATED_MEMBER_ORDERS`' keyed-item-write
row in `services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/service.rs`, whose comment
records which positions a recording pins and which it does not.
