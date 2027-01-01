Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Commit: 0e351d25385457805f654951cec09e1e5358ce75

# A wrong-typed value nested inside `keys` escapes the service's own refusal and is answered with a `ValidationException` carrying no `reason`

_Filed: 2026-12-26T01:39:37Z_
_Operation: BatchGetFinancialRecord | Class: error-response_

> _Note: this issue was identified against the code base at commit `0e351d25385457805f654951cec09e1e5358ce75`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate puts a front gate in front of every operation (`src/service/gate.rs`) whose SECOND stage refuses a request member whose JSON class the modelled type of that member cannot be read from. The crate states, in its own words, why that stage exists: the framework's fallback renders a codec failure as a `ValidationException` the model declares impossible, because `ValidationException$reason` is `@required` and a codec failure has none. The gate implements that rule for the body's TOP-LEVEL members ONLY — `unreadable_values::sentence` iterates `input.members()` and looks up each one's value in the top-level JSON object, never descending — and the module comment admits exactly that: "a value nested inside a structure, a list or a map is left to the codec exactly as it is today".

For `BatchGetFinancialRecord` that leaves the whole input surface uncovered: its ONLY input member is `keys`, a list of `FinancialRecordKey` unions, so every value a caller actually sends (`keys[i].identifier`, `keys[i].invoiceIdentifier`) is nested. A body such as `{"keys":[{"identifier":17}]}` passes the gate untouched — `unreadable_values::sentence` sees `keys` bound to a JSON array, which reads as a `List`, and `validation::refusal_of` finds no constraint violations because the deserializer never built an input to validate — and the request falls through to the framework's codec-failure path, which answers `__type: ValidationException` with a bare parser message and NO `reason` member. That response contradicts the model (`reason` is `@required` on `ValidationException`) and contradicts the gate's own stated purpose: the very envelope the gate exists to prevent is what a caller gets for this operation.

The same hole exists for the element values of `ListFinancialRecords`' `types` / `settlementStatuses`, but `BatchGetFinancialRecord` is the operation where it covers 100% of the input, which is why it is named here. The fix is to make the readability stage walk the elements of a collection member (the crate already owns the one membership test, `service_common::json_wire_values::reads_as`) rather than stopping at the body's top level.

## Evidence

The rule the gate exists to enforce, and why — services/service-com-amazonaws-payments-awspayments/src/service/unreadable_values.rs:28-33:
```
//! mapper — that tells an unreadable payload (not retryable; fix the serializer) from a
//! rejected value (fix the input) keys off exactly that code, and the `ValidationException` it
//! would get is itself invalid, because the modelled shape requires a `reason` a codec failure
//! has none of. The vendored tree is read-only from a service crate, so the separation is made
//! here, in front of the operation ([`super::gate`]).
```

The admitted limitation — same file, unreadable_values.rs:41-43:
```
//! Only the body's own TOP level is read, as the codec reads it: a member `Schema` in this
//! framework carries its target's kind but not its target's schema, so a value nested inside a
//! structure, a list or a map is left to the codec exactly as it is today.
```

The code that implements it, top level only — unreadable_values.rs:79-92:
```
pub(super) fn sentence(input: &Schema, body: &[u8]) -> Option<String> {
    let Ok(Value::Object(members)) = ::serde_json::from_slice::<Value>(body) else {
        return None;
    };
    input.members().iter().copied().find_map(|member| {
        let held = members.get(wire_name(member)?)?;
        (!::service_common::json_wire_values::reads_as(member.shape_type(), held)).then(|| {
```
(`member.shape_type()` for `keys` is `List`; a JSON array satisfies it, and the elements are never examined.)

The constraint layer cannot catch it either — src/service/validation.rs:18-21: "[`::service_common::validation::refusing_violations`] runs the framework's own deserializer and `constraints::validate` over the built input ... a body the codec cannot build an input from at all leaves no member to name, so it is left to the framework's own rendering."

What "the framework's own rendering" is — vendor/smithy-server-runtime/src/pre_dispatch.rs:331:
```
        ProtocolError::Serde(e) => (400, "ValidationException", serde_message(&e)),
```
and this service keeps it, src/service.rs:168-169: `let _ = refusal; None`.

The model this contradicts — `smithy_query(query="shape", shape="ValidationException")`: `"reason": {"target": "ValidationExceptionReason", "required": true}`; and `BatchGetFinancialRecord` input is `keys` alone (`smithy_query(query="operation", operation="BatchGetFinancialRecord")`: `{"keys": {"target": "FinancialRecordKeyList", "required": true, ...}}`), whose member is the `FinancialRecordKey` union with string members `identifier` / `invoiceIdentifier`.

Test coverage: every case in tests/all/unreadable_request_values.rs binds a wrong-typed value to a TOP-LEVEL member — line 135 `json!({ "keys": { "identifier": "US-2026-1234-5678" } })` (an object bound to the list) and line 289 `json!({ "keys": [{ "identifier": "US-2026-1234-5678" }] })` (a well-formed nested value, expected to pass). No case sends a wrong-typed value INSIDE `keys` or inside `types`, so nothing pins the behaviour described here.

## Steps to Reproduce

1. POST an awsJson1_0 request with `X-Amz-Target: AWSPayments.BatchGetFinancialRecord` and body `{"keys":[{"identifier":17}]}` (a JSON number bound to the union's string member).
2. Observe the response: 400 with `__type` `ValidationException` and a bare parser `message`, and NO `reason` member — although `smithy_query(query="shape", shape="ValidationException")` reports `reason` as `required: true`.
3. Compare with the equivalent TOP-LEVEL case the gate does handle, `{"keys":{"identifier":"US-2026-1234-5678"}}` (tests/all/unreadable_request_values.rs:135), which is refused by `unreadable_values::sentence` with the service's own sentence `OBJECT_VALUE can not be converted to a List`.
4. Read src/service/unreadable_values.rs:79-92 and confirm the walk only looks up `input.members()` in the body's top-level object, and unreadable_values.rs:41-43, which states that a value nested in a list is left to the codec.
5. Note that `keys` is BatchGetFinancialRecord's only input member, so no value a caller sends for this operation is reachable by the stage that exists to keep the modelled `ValidationException` envelope valid.
