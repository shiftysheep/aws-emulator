Issue-Source: trace-sweep-divergence
Issue-Trace: payments-balance-and-instrument-request-validation
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: payments-balance-and-instrument-request-validation payments-financial-record-request-validation payments-list-payment-instruments-request-validation
Issue-Shape-Id: com.amazonaws.payments#AWSPayments
Issue-Key: payments|GetAccountBalance|4xx->4xx|$.fieldList
Issue-Key: payments|GetAccountBalance|4xx->4xx|$.message
Issue-Key: payments|GetAccountBalance|4xx->4xx|$.reason
Issue-Key: payments|GetPaymentInstrument|4xx->4xx|$.fieldList
Issue-Key: payments|GetPaymentInstrument|4xx->4xx|$.message
Issue-Key: payments|GetPaymentInstrument|4xx->4xx|$.reason
Issue-Key: payments|GetFinancialRecord|4xx->4xx|$.fieldList[name="identifier"].message
Issue-Key: payments|GetFinancialRecord|4xx->4xx|$.fieldList[name="invoiceIdentifier"].message
Issue-Key: payments|GetFinancialRecord|4xx->4xx|$.message
Issue-Key: payments|GetFinancialRecord|4xx->4xx|$.fieldList
Issue-Key: payments|GetFinancialRecord|4xx->4xx|$.reason
Issue-Key: payments|ListFinancialRecords|4xx->4xx|$.fieldList
Issue-Key: payments|ListFinancialRecords|4xx->4xx|$.message
Issue-Key: payments|ListFinancialRecords|4xx->4xx|$.reason
Issue-Key: payments|BatchGetFinancialRecord|4xx->4xx|$.fieldList
Issue-Key: payments|BatchGetFinancialRecord|4xx->4xx|$.message
Issue-Key: payments|BatchGetFinancialRecord|4xx->4xx|$.reason
Issue-Key: payments|ListPaymentInstruments|4xx->4xx|$.fieldList
Issue-Key: payments|ListPaymentInstruments|4xx->4xx|$.message
Issue-Key: payments|ListPaymentInstruments|4xx->4xx|$.reason
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Trace-Services: com.amazonaws.payments#AWSPayments
Issue-Commit: d096cbca757a1381bdb09a75300c513530fb35b3

# payments: ValidationException omits reason and fieldList and inlines per-member detail into message

> _Note: this issue was identified against the code base at commit `d096cbca757a1381bdb09a75300c513530fb35b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccountBalance

## Description
Seven net-new causes, all one family: every Payments operation that rejects a request member answers 400 ValidationException with a body built by the generic Smithy constraint framework instead of the Payments shape. The shared fault has three parts: the required member `reason` is never set, the `fieldList` of failed members is absent (or carries the wrong per-member text), and the per-member detail plus the rejected value are inlined into the top-level `message`. Each operation below is a separate cause because each has its own handler/validation path and its own expected fieldList content.

Shared AWS reference (Smithy, com.amazonaws.payments#AWSPayments, awsJson1_0): ValidationException @error client @httpError 400 has required members `message` and `reason` (ValidationExceptionReason = [CANNOT_PARSE, FIELD_VALIDATION_FAILED, INVALID_PAGINATION_TOKEN, UNSUPPORTED_ACTION, OTHER]) plus `fieldList` (ValidationExceptionFieldList, @length 1..100, of ValidationExceptionField with required `name` and required `message`). The model states FIELD_VALIDATION_FAILED means 'One or more members failed validation. fieldList names them' and that fieldList 'is populated when reason is FIELD_VALIDATION_FAILED'; ValidationExceptionField.name is 'the name of the request member that failed validation ... a path from the request root, with the segments separated by periods'. The recordings show the wire form consistently: `message` is the fixed sentence '<n> validation error(s) detected' whose only variable part is the count of failed members, `reason` is 'FIELD_VALIDATION_FAILED', and every per-member explanation lives in fieldList as {name: <request member path>, message: <constraint sentence>}. The rejected value is NEVER echoed anywhere in an AWS Payments validation response. The emulator instead emits, for all seven, a message of the form "<n> validation error(s) detected: Value '<value>' at '<member>' failed to satisfy constraint: <sentence>[; ...]" with no `reason` and no `fieldList`.

Cause 1 of 7 — GetAccountBalance, required member absent.
AWS: Smithy GetAccountBalanceRequest.balanceType is @required (BalanceType enum). Recording: 400 ValidationException, message '1 validation error(s) detected', reason 'FIELD_VALIDATION_FAILED', fieldList [{name: 'balanceType', message: 'Member must not be null'}]. Fixed text: '<n> validation error(s) detected' and 'Member must not be null'; the only value from the request is the member name 'balanceType'.
Emulator: 400 with message "1 validation error detected: Value null at 'balanceType' failed to satisfy constraint: Member must not be null", `reason` missing, `fieldList` missing.
Why: a client reading reason/fieldList to report which member failed sees neither; a generated SDK deserialising a required member (`reason`) that is absent either throws or silently yields a half-built error, and message matching fails because the emulator writes 'error' where AWS writes 'error(s)' and appends detail AWS keeps out of the message.
Fix: the ValidationException builder/serializer used by GetAccountBalance's input validation.
Traces: payments-balance-and-instrument-request-validation#task#1 (+ task#2, task#3 in the same cluster).

Cause 2 of 7 — GetPaymentInstrument, identifier.
AWS: Smithy GetPaymentInstrumentRequest.identifier is @required, PaymentInstrumentIdentifier @length 1..128 @pattern '^(arn:[a-z0-9-]+:payments::[0-9]{12}:payment-instrument:[a-z0-9-]{1,64}|[a-z0-9-]{1,64})$'. Recording: 400 ValidationException, message '1 validation error detected', reason 'FIELD_VALIDATION_FAILED', fieldList [{name: 'identifier', message: 'Member must be a valid payment instrument ARN or id'}] — i.e. this operation collapses the ARN/id constraint into one human sentence (fixed text) naming the member, rather than reporting nullity or echoing the pattern.
Emulator: 400 with message "1 validation error detected: Value null at 'identifier' failed to satisfy constraint: Member must not be null", no reason, no fieldList — both the wrong explanation and the wrong envelope.
Why: a client cannot learn that the identifier must be an instrument ARN or id; it is told only that a value was null, in a message AWS does not emit.
Fix: GetPaymentInstrument's input validation plus the shared ValidationException builder.
Traces: payments-balance-and-instrument-request-validation#task#5.

Cause 3 of 7 — GetFinancialRecord, the exactly-one-of rule.
AWS: Smithy GetFinancialRecordRequest has optional `identifier` and `invoiceIdentifier` and the operation doc says 'Specify exactly one'. Recording: 400 ValidationException, message '2 validation error(s) detected', with fieldList carrying ONE ENTRY PER MEMBER involved — {name:'identifier'} and {name:'invoiceIdentifier'} — each with the same fixed message 'Exactly one of identifier or invoiceIdentifier must be set'. So the violation is reported as two field errors, and the count in the message is 2.
Emulator: emits fieldList here, but with message 'Specify exactly one of identifier or invoiceIdentifier.' on each entry (doc prose, trailing period) and uses that same sentence as the top-level `message` instead of '2 validation error(s) detected'.
Why: the client's error count and its per-field messages both differ from AWS, so code that counts validation errors or matches the field message misbehaves.
Fix: GetFinancialRecord's exactly-one-of validation (emit one field error per member, with the AWS sentence) and the message/count assembly.
Traces: payments-financial-record-request-validation#task#1.

Cause 4 of 7 — GetFinancialRecord, identifier length and pattern.
AWS: Smithy FinancialRecordIdentifier @length 17..23 @pattern '^[A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?$'. Recording: 400, message '2 validation error(s) detected', reason 'FIELD_VALIDATION_FAILED', fieldList [{name:'identifier', message:'Member must satisfy regular expression pattern: [A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?'}, {name:'identifier', message:'Member must have length greater than or equal to 17'}] — pattern error first, length second, and the pattern is quoted WITHOUT the ^ and $ anchors.
Emulator: single message "2 validation errors detected: Value 'not-a-record' at 'identifier' failed to satisfy constraint: Member must have length greater than or equal to 17; Value 'not-a-record' at 'identifier' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?$" — 'errors' instead of 'error(s)', both details inlined, the submitted value echoed, the anchors left on the pattern, the two errors in the opposite order, and no reason/fieldList.
Why: beyond the envelope, the emulator leaks the rejected identifier into the message (AWS keeps validation messages value-free) and reports a regex that differs from the one AWS publishes for the member.
Fix: GetFinancialRecord's member validation (constraint ordering and the anchor-stripped pattern text) and the shared ValidationException builder.
Traces: payments-financial-record-request-validation#task#2 (+ task#3).

Cause 5 of 7 — ListFinancialRecords, required list absent.
AWS: Smithy ListFinancialRecordsRequest.types is @required (FinancialRecordTypeList @length 1..20 @uniqueItems). Recording: 400, message '1 validation error(s) detected', reason 'FIELD_VALIDATION_FAILED', fieldList [{name:'types', message:'Member must not be null'}].
Emulator: message "1 validation error detected: Value null at 'types' failed to satisfy constraint: Member must not be null", no reason, no fieldList.
Why: as cause 1, for the service's main list operation — the one most clients call first.
Fix: ListFinancialRecords' input validation plus the shared builder.
Traces: payments-financial-record-request-validation#task#4 (+ task#5..task#8).

Cause 6 of 7 — BatchGetFinancialRecord, empty keys list.
AWS: Smithy BatchGetFinancialRecordRequest.keys is @required, FinancialRecordKeyList @length 1..100. Recording: 400, message '1 validation error(s) detected', reason 'FIELD_VALIDATION_FAILED', fieldList [{name:'keys', message:'Member must have length greater than or equal to 1'}] — the constraint sentence names the bound (1) from the model and the member name from the request; no rendering of the submitted list appears.
Emulator: message "1 validation error detected: Value '0 items' at 'keys' failed to satisfy constraint: Member must have length greater than or equal to 1", no reason, no fieldList — it invents a "'<n> items'" rendering of the collection as the echoed value.
Why: the client gets an un-AWS message and no structured field error for a batch call whose whole error contract is structured.
Fix: BatchGetFinancialRecord's input validation plus the shared builder.
Traces: payments-financial-record-request-validation#task#10 (+ task#11).

Cause 7 of 7 — ListPaymentInstruments, maxResults below range.
AWS: Smithy ListPaymentInstrumentsRequest.maxResults is MaxResults @range 1..25 (default 25). Recording: 400, message '1 validation error(s) detected', reason 'FIELD_VALIDATION_FAILED', fieldList [{name:'maxResults', message:'Member must have value greater than or equal to 1'}] — fixed sentence with the range minimum from the model; the submitted number is not echoed.
Emulator: message "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1", no reason, no fieldList.
Why: as above; paginating clients that validate maxResults locally from the field error get nothing to read.
Fix: ListPaymentInstruments' input validation plus the shared builder.
Traces: payments-list-payment-instruments-request-validation#task#1 (+ task#2, task#4, task#5, task#7).

Related but not covering: the open behavioral issue 20261216T205553Z-payments-3-net-new-causes-iam-authorization-is.md describes the same envelope defect for an out-of-set enum value on GetAccountBalance, but carries no wire fixture/step binding and none of the seven causes above (required-member, exactly-one-of, length, pattern, list-length and range paths across five more operations).

## Evidence
All seven causes replayed 400 -> 400 with a diverging body (verdict: mismatch).
Cause 1 (payments-balance-and-instrument-request-validation#task#1): $.reason missing (expected 'FIELD_VALIDATION_FAILED'); $.fieldList missing (expected [{'name':'balanceType','message':'Member must not be null'}]); $.message expected '1 validation error(s) detected', got "1 validation error detected: Value null at 'balanceType' failed to satisfy constraint: Member must not be null". Same cluster: task#2, task#3.
Cause 2 (…#task#5, GetPaymentInstrument): $.reason missing; $.fieldList missing (expected [{'name':'identifier','message':'Member must be a valid payment instrument ARN or id'}]); $.message expected '1 validation error detected', got "1 validation error detected: Value null at 'identifier' failed to satisfy constraint: Member must not be null".
Cause 3 (payments-financial-record-request-validation#task#1, GetFinancialRecord): $.fieldList[name="identifier"].message and $.fieldList[name="invoiceIdentifier"].message expected 'Exactly one of identifier or invoiceIdentifier must be set', got 'Specify exactly one of identifier or invoiceIdentifier.'; $.message expected '2 validation error(s) detected', got 'Specify exactly one of identifier or invoiceIdentifier.'.
Cause 4 (…#task#2, GetFinancialRecord): $.reason missing; $.fieldList missing (expected [{'name':'identifier','message':'Member must satisfy regular expression pattern: [A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?'}, {'name':'identifier','message':'Member must have length greater than or equal to 17'}]); $.message expected '2 validation error(s) detected', got "2 validation errors detected: Value 'not-a-record' at 'identifier' failed to satisfy constraint: Member must have length greater than or equal to 17; Value 'not-a-record' at 'identifier' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?$". Same cluster: task#3.
Cause 5 (…#task#4, ListFinancialRecords): $.reason missing; $.fieldList missing (expected [{'name':'types','message':'Member must not be null'}]); $.message expected '1 validation error(s) detected', got "1 validation error detected: Value null at 'types' failed to satisfy constraint: Member must not be null". Same cluster: task#5, task#6, task#7, task#8.
Cause 6 (…#task#10, BatchGetFinancialRecord): $.reason missing; $.fieldList missing (expected [{'name':'keys','message':'Member must have length greater than or equal to 1'}]); $.message expected '1 validation error(s) detected', got "1 validation error detected: Value '0 items' at 'keys' failed to satisfy constraint: Member must have length greater than or equal to 1". Same cluster: task#11.
Cause 7 (payments-list-payment-instruments-request-validation#task#1, ListPaymentInstruments): $.reason missing; $.fieldList missing (expected [{'name':'maxResults','message':'Member must have value greater than or equal to 1'}]); $.message expected '1 validation error(s) detected', got "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1". Same cluster: task#2, task#4, task#5, task#7.
Smithy cited: ValidationException (required message, required reason: ValidationExceptionReason, fieldList: ValidationExceptionFieldList @length 1..100); ValidationExceptionField (required name, required message); GetAccountBalanceRequest.balanceType @required; GetPaymentInstrumentRequest.identifier @required @length 1..128 @pattern '^(arn:[a-z0-9-]+:payments::[0-9]{12}:payment-instrument:[a-z0-9-]{1,64}|[a-z0-9-]{1,64})$'; GetFinancialRecordRequest.identifier FinancialRecordIdentifier @length 17..23 @pattern '^[A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?$'; ListFinancialRecordsRequest.types @required @length 1..20; BatchGetFinancialRecordRequest.keys @required @length 1..100; ListPaymentInstrumentsRequest.maxResults @range 1..25.

## Steps to Reproduce
Replay the corpus (replay_wire_corpus) and inspect the ValidationException bodies, or drive the emulator's payments endpoint directly with awsJson1_0 requests:
1. GetAccountBalance with an empty body {} — expect 400 ValidationException {message: '1 validation error(s) detected', reason: 'FIELD_VALIDATION_FAILED', fieldList: [{name: 'balanceType', message: 'Member must not be null'}]}. (fixture payments-balance-and-instrument-request-validation, step task#1)
2. GetPaymentInstrument with no identifier — expect message '1 validation error detected', reason FIELD_VALIDATION_FAILED, fieldList [{name:'identifier', message:'Member must be a valid payment instrument ARN or id'}]. (same fixture, step task#5)
3. GetFinancialRecord with neither/both of identifier and invoiceIdentifier — expect message '2 validation error(s) detected' and one fieldList entry per member, each 'Exactly one of identifier or invoiceIdentifier must be set'. (fixture payments-financial-record-request-validation, step task#1)
4. GetFinancialRecord with identifier='not-a-record' — expect message '2 validation error(s) detected', reason FIELD_VALIDATION_FAILED, fieldList pattern-error first (pattern quoted without ^/$), length-error second, and no echo of the submitted value. (same fixture, step task#2)
5. ListFinancialRecords with no types — expect message '1 validation error(s) detected' + fieldList [{name:'types', message:'Member must not be null'}]. (same fixture, step task#4)
6. BatchGetFinancialRecord with keys=[] — expect message '1 validation error(s) detected' + fieldList [{name:'keys', message:'Member must have length greater than or equal to 1'}]. (same fixture, step task#10)
7. ListPaymentInstruments with maxResults=0 — expect message '1 validation error(s) detected' + fieldList [{name:'maxResults', message:'Member must have value greater than or equal to 1'}]. (fixture payments-list-payment-instruments-request-validation, step task#1)
In every case the emulator returns a single inlined message with no reason and (except step 3) no fieldList.
