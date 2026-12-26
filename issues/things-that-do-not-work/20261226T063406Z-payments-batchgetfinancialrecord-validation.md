Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Commit: e4c9800b580cbdb9c280cf39abcaacd4712835c5

# A `keys` entry naming both identifiers or neither is never refused with the modelled ValidationException

_Filed: 2026-12-26T06:34:06Z_
_Operation: BatchGetFinancialRecord | Class: validation_

> _Note: this issue was identified against the code base at commit `e4c9800b580cbdb9c280cf39abcaacd4712835c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The `FinancialRecordKey` union carries the SAME "specify exactly one member" rule as `GetFinancialRecordRequest`, and this crate says so in its own words: `state/refusals.rs` documents `EXACTLY_ONE_IDENTIFIER` as the message for "Both `GetFinancialRecord` and the `FinancialRecordKey` union", and documents `IDENTIFIER_MEMBER`/`INVOICE_IDENTIFIER_MEMBER` as naming `FinancialRecordKey$identifier` / `FinancialRecordKey$invoiceIdentifier` as well as the request members. `get_financial_record.rs` implements the rule (`requested_key`, which refuses `(Some, Some)` and `(None, None)` with the modelled `ValidationException`, reason `FIELD_VALIDATION_FAILED`, `fieldList` naming both members). `batch_get_financial_record.rs` never applies it: `record_key` only maps the already-deserialized union variant, and neither the handler nor the front gate ever looks at how many members a `keys` entry set. Nothing in the crate consumes the two constants for the union side of the rule.

Consequence on the wire: because the generated union deserializer is the only layer that sees the arity, a key such as `{"identifier":"INV-1001-2001-3001-4001","invoiceIdentifier":"AWSINV-2026-1001"}` (or `{}`) fails deserialization with a bare serde message, which the framework renders as a 400 whose `__type` is `ValidationException` and which carries NO `reason` — a member the model declares `@required` on `ValidationException`. So the one documented rule about the union is answered with an envelope the model declares impossible, and with a parser sentence instead of the service's own, while the sibling single-get answers the same rule correctly. The documented trigger ("If you specify both or neither, the request fails with `ValidationException`") is therefore met only in name.

This is NOT the already-open `BatchGetFinancialRecord` error-response issue about a wrong-TYPED value nested inside `keys`: here both values are well-typed strings, so extending the readability stage with `json_wire_values::reads_as` (the fix that issue proposes) does not detect this case at all. The missing piece is the arity check the crate already owns for the other half of the same rule.

## Evidence

The model states the rule and its outcome — `smithy_query(query="shape", shape="FinancialRecordKey")`:
```
"doc": "<p>A way to identify a financial record. Specify exactly one member: the ID that Amazon Web Services Payments issued, in <code>identifier</code>, or the invoice ID that Amazon Web Services Invoicing issued, in <code>invoiceIdentifier</code>. If you specify both or neither, the request fails with <code>ValidationException</code>.</p>"
```
and `ValidationException` requires `reason` — `smithy_query(query="shape", shape="ValidationException")`: `"reason": {"target": "ValidationExceptionReason", "required": true, ...}`.

The crate's own claim that the rule covers the union — services/service-com-amazonaws-payments-awspayments/src/state/refusals.rs:136-147:
```
/// `ValidationExceptionField$message` on each of the two members when a request names
/// both ways of identifying a financial record, or neither.
///
/// Both `GetFinancialRecord` and the `FinancialRecordKey` union state the same rule:
/// "specify exactly one member: ... If you specify both or neither, the request fails with
/// `ValidationException`." The rule is about the TWO of them together, so each one's
/// entry states it, naming both members ...
pub const EXACTLY_ONE_IDENTIFIER: &str =
    "Exactly one of identifier or invoiceIdentifier must be set";
```
and refusals.rs:163-170, which binds the member-name constants to the union too: "`GetFinancialRecordRequest$identifier` / `FinancialRecordKey$identifier`" and "`GetFinancialRecordRequest$invoiceIdentifier` / `FinancialRecordKey$invoiceIdentifier`".

The sibling that applies it — src/ops/get_financial_record.rs:191-226:
```
fn requested_key(input: &GetFinancialRecordInput) -> Result<RecordKey<'_>, GetFinancialRecordError> {
    match (input.identifier.as_deref(), input.invoice_identifier.as_deref()) {
        (Some(id), None) => Ok(RecordKey::Id(id)),
        (None, Some(invoice_id)) => Ok(RecordKey::InvoiceId(invoice_id)),
        (Some(_), Some(_)) | (None, None) => Err(not_exactly_one_identifier()),
    }
}
```

The batch that skips it — src/ops/batch_get_financial_record.rs:177-197:
```
        for key in &input.keys {
            match held.financial_records.lookup(record_key(key)) {
...
fn record_key(key: &FinancialRecordKey) -> RecordKey<'_> {
    match key {
        FinancialRecordKey::Identifier(id) => RecordKey::Id(id),
        FinancialRecordKey::invoiceIdentifier(invoice_id) => RecordKey::InvoiceId(invoice_id),
    }
}
```
(no arm, and no earlier check, for a key that set both members or neither).

The gate cannot see it either — src/service/unreadable_values.rs:41-43: "Only the body's own TOP level is read ... a value nested inside a structure, a list or a map is left to the codec exactly as it is today"; and src/service/validation.rs:18-21: "a body the codec cannot build an input from at all leaves no member to name, so it is left to the framework's own rendering."

What that rendering is — vendor/smithy-macros/src/lib.rs:1752-1758 and 1858-1862:
```
                if __out.is_some() {
                    return ::std::result::Result::Err(
                        ::aws_smithy_schema::serde::SerdeError::custom(
                            format!("union '{}' had more than one member set", #local_name),
```
```
                __out.ok_or_else(|| {
                    ::aws_smithy_schema::serde::SerdeError::custom(
                        format!("union '{}' had no member set", #local_name),
```

Test coverage: tests/all/financial_records.rs:496-536 (`naming_both_identifiers_or_neither_is_refused`) pins the rule for `GetFinancialRecord` only — "case {case}: fieldList names both members the rule is about". tests/all/financial_records.rs:580-688 (`a_batch_answers_every_key_once_and_one_missing_key_does_not_fail_it`) exercises only keys that set exactly one member, so nothing pins the batch's behaviour for both/neither.

## Steps to Reproduce

1. POST an awsJson1_0 request with `X-Amz-Target: AWSPayments.BatchGetFinancialRecord` and body `{"keys":[{"identifier":"INV-1001-2001-3001-4001","invoiceIdentifier":"AWSINV-2026-1001"}]}`.
2. Observe a 400 whose `__type` is `ValidationException` carrying the codec sentence "union 'FinancialRecordKey' had more than one member set", with no `reason` and no `fieldList` — although `smithy_query(query="shape", shape="ValidationException")` reports `reason` as `required: true`.
3. Repeat with `{"keys":[{}]}` (neither member) and observe the same envelope, from vendor/smithy-macros/src/lib.rs:1858-1862.
4. Compare with the sibling: POST `GetFinancialRecord` with `{"identifier":"INV-1001-2001-3001-4001","invoiceIdentifier":"AWSINV-2026-1001"}` and observe the modelled refusal — reason `FIELD_VALIDATION_FAILED`, `fieldList` naming `identifier` and `invoiceIdentifier`, each with "Exactly one of identifier or invoiceIdentifier must be set" (src/ops/get_financial_record.rs:212-226, pinned by tests/all/financial_records.rs:496-536).
5. Read src/state/refusals.rs:136-147 and 163-170, which state that the same rule and the same member names belong to the `FinancialRecordKey` union, and grep the crate for `EXACTLY_ONE_IDENTIFIER`: the only consumer is get_financial_record.rs.
