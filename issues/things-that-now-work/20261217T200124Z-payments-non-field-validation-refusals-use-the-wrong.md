Issue-Source: trace-sweep-divergence
Issue-Trace: payments-list-payment-instruments-request-validation
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: payments-list-payment-instruments-request-validation payments-balance-and-instrument-request-validation payments-financial-record-request-validation
Issue-Shape-Id: com.amazonaws.payments#AWSPayments
Issue-Key: payments|ListPaymentInstruments|4xx->4xx|$.Message
Issue-Key: payments|ListPaymentInstruments|4xx->4xx|$.__type
Issue-Related: 20261217T200124Z-payments-validationexception-omits-reason-and-fieldlist-and-inlines.md
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Trace-Services: com.amazonaws.payments#AWSPayments
Issue-Commit: d096cbca757a1381bdb09a75300c513530fb35b3

# payments: non-field-validation refusals use the wrong error type and invented message text

> _Note: this issue was identified against the code base at commit `d096cbca757a1381bdb09a75300c513530fb35b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPaymentInstruments

## Description
Four net-new causes of one family: when a Payments request fails for a reason that is NOT a member-constraint violation — the body cannot be deserialised, or a pagination token is not one the service issued — the emulator answers with an error type and message text of its own invention instead of the ones AWS puts on the wire. All four replay 400 -> 400 with a diverging body, so only the type/message is wrong.

Cause 1 of 4: a JSON value of the wrong type is reported as ValidationException instead of the deserialiser's SerializationException.
AWS: Smithy ListPaymentInstrumentsRequest.maxResults targets MaxResults, an integer (@range 1..25); the protocol is awsJson1_0, where a body the framework cannot coerce fails BEFORE model validation. Recording: 400 with __type 'com.amazon.coral.service#SerializationException' and Message 'STRING_VALUE can not be converted to an Integer' — note the capitalised 'Message' key (not 'message') and the Coral shape id, and that the fixed text is '<value> can not be converted to an Integer' where the leading token is the value taken from the request (here the literal string the client sent) and 'Integer' is the target's type name.
Emulator: 400 with __type 'ValidationException' and Message 'expected number, got string' — a parser-internal sentence, under the modelled validation error rather than the serialisation error.
Why: a client distinguishing a malformed payload (not retryable, fix the serialiser) from a rejected value (fix the input) keys off the error type; here both collapse into ValidationException, and the ValidationException it gets is itself invalid because it carries no `reason` (required). Error-code based retry and reporting logic therefore misclassifies a protocol-level fault.
Fix: the awsJson1_0 request-deserialisation stage of the payments service dispatch — raise SerializationException ('com.amazon.coral.service#SerializationException') with the '<value> can not be converted to <Type>' message before the operation's model validation runs.
Traces: payments-list-payment-instruments-request-validation#task#3.

Causes 2-4: the refusal of a pagination token the service never issued carries the reason's DOCUMENTATION prose as its message instead of the Payments message. This is one defect per paginated operation (three separate handlers, three separate fixtures).
AWS (all three): Smithy — nextToken targets PaginationToken (@length 1..2048) on GetAccountBalance, ListFinancialRecords and ListPaymentInstruments (each @paginated with inputToken/outputToken nextToken), and ValidationException.reason has the value INVALID_PAGINATION_TOKEN whose model DOC reads 'The nextToken is malformed or expired, or doesn't match the original request. Start again from the first page.' The recordings show the wire message is the short fixed sentence 'Invalid or expired pagination token' — wholly fixed text, with no variable part and no echo of the submitted token — alongside reason 'INVALID_PAGINATION_TOKEN'.
Emulator (all three): message "The nextToken is malformed or expired, or doesn't match the original request. Start again from the first page." — the model's documentation string for the enum value has been used as the error message. The status (400) and the rest of the body match.
Why: a client that matches, logs or alerts on the documented AWS message does not recognise the error, and the emulator's text is prose AWS never emits on the wire; docs-as-message also means any model doc edit silently changes the API's observable behaviour.
Fix: the invalid-pagination-token refusal in each paginated operation's handler (shared token-decode path if there is one): message 'Invalid or expired pagination token', reason INVALID_PAGINATION_TOKEN.
  Cause 2 of 4 — GetAccountBalance. Traces: payments-balance-and-instrument-request-validation#task#4.
  Cause 3 of 4 — ListFinancialRecords. Traces: payments-financial-record-request-validation#task#9.
  Cause 4 of 4 — ListPaymentInstruments. Traces: payments-list-payment-instruments-request-validation#task#6.

Related but not covering: the open behavioral issue 20261216T205553Z-payments-3-net-new-causes-iam-authorization-is.md names the pagination-token wording for GetAccountBalance/ListFinancialRecords, but it is a behavioral finding with no wire fixture/step binding, and it does not cover the ListPaymentInstruments handler or the SerializationException cause above. All four clusters came back with owned_by empty, i.e. no open issue carries their replay keys.

## Evidence
Cause 1 (payments-list-payment-instruments-request-validation#task#3, ListPaymentInstruments, expected 400 / actual 400): $.__type expected 'com.amazon.coral.service#SerializationException', got 'ValidationException'; $.Message expected 'STRING_VALUE can not be converted to an Integer', got 'expected number, got string'.
Cause 2 (payments-balance-and-instrument-request-validation#task#4, GetAccountBalance, 400/400): $.message expected 'Invalid or expired pagination token', got "The nextToken is malformed or expired, or doesn't match the original request. Start again from the first page."
Cause 3 (payments-financial-record-request-validation#task#9, ListFinancialRecords, 400/400): identical $.message divergence.
Cause 4 (payments-list-payment-instruments-request-validation#task#6, ListPaymentInstruments, 400/400): identical $.message divergence.
Smithy cited: service AWSPayments, protocol awsJson1_0; ListPaymentInstrumentsRequest.maxResults -> MaxResults integer @range 1..25; PaginationToken @length 1..2048; ValidationException required `reason` -> ValidationExceptionReason value INVALID_PAGINATION_TOKEN, documented 'The nextToken is malformed or expired, or doesn't match the original request. Start again from the first page.' (documentation, not wire text); GetAccountBalance / ListFinancialRecords / ListPaymentInstruments all @paginated on nextToken.

## Steps to Reproduce
1. POST an awsJson1_0 ListPaymentInstruments request whose maxResults is a JSON string instead of a number. Expect 400 {'__type': 'com.amazon.coral.service#SerializationException', 'Message': '<value> can not be converted to an Integer'}; observed 400 {'__type': 'ValidationException', 'Message': 'expected number, got string'}. (fixture payments-list-payment-instruments-request-validation, step task#3)
2. Call GetAccountBalance with a well-formed balanceType and a nextToken the emulator never issued. Expect 400 ValidationException, reason 'INVALID_PAGINATION_TOKEN', message 'Invalid or expired pagination token'; observed the enum's documentation sentence as the message. (fixture payments-balance-and-instrument-request-validation, step task#4)
3. Same with ListFinancialRecords(types=[...], nextToken=<never issued>). (fixture payments-financial-record-request-validation, step task#9)
4. Same with ListPaymentInstruments(nextToken=<never issued>). (fixture payments-list-payment-instruments-request-validation, step task#6)
