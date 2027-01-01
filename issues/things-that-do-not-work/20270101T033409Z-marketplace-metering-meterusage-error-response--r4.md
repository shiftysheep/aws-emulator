Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: d4c6924e9cf7961ae210670e0bd5065c85b2438d

# Handler-returned ValidationException omits the "N validation error(s) detected: " prefix the same service's boundary walk renders for the same constraint

_Filed: 2027-01-01T03:34:09Z_
_Operation: MeterUsage | Class: error-response_

> _Note: this issue was identified against the code base at commit `d4c6924e9cf7961ae210670e0bd5065c85b2438d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This service refuses a usage report whose product-naming member names no product from inside the handler, through `crate::service::required_members::unnamed_product_clause` -> `MeterUsageError::validation(clause)`. The module that builds that clause states that the sentence it produces is the framework's own for the constraint and "the same sentence the walk states when it finds the same constraint broken" (src/service/required_members.rs:34-36), and the service's refusal seam documents the envelope as carrying the `N validation error(s) detected: ` prefix AHEAD of the `Value '<value>' at '<member path>' failed to satisfy constraint: <requirement>` clause (src/service.rs:214-217).

The code under those statements does not do that. `unnamed_product_clause` returns `Violation { .. }.message()` — the bare clause, with no prefix (src/service/required_members.rs:61-76) — and `Scaffolded::validation` puts that string into the response `message` member verbatim (src/scaffolded.rs:302-304, 173-178). So on one and the same operation and one and the same member, `MeterUsage` answers two different message shapes for HTTP 400 `ValidationException`:

* `ProductCode` left out (the walk, since the member is `@required`): "1 validation error detected: Value null at 'productCode' failed to satisfy constraint: Member must not be null";
* `ProductCode` sent as "" (the handler, src/ops/meter_usage.rs:293-298): "Value '' at 'productCode' failed to satisfy constraint: Member must have length greater than or equal to 1" — the same clause form, minus the envelope prefix the service says every boundary clause of this service carries.

Both shapes are pinned by wire-level tests of this crate (see Evidence), so the framework demonstrably does NOT add the prefix to a handler-returned refusal, and the length-constraint clause the walk renders for this service DOES carry it (tests/all/metering_loop.rs:3614-3618, for `usageRecords`). A client that parses the documented envelope — or merely matches the message of a length violation — sees two incompatible renderings of one logical failure from one service. `BatchMeterUsage` carries the same defect through the same helper (src/ops/batch_meter_usage.rs:321-328, asserted bare at src/service/product_code.rs:431-441), and its second handler-side refusal `RECORD_WITHOUT_CUSTOMER` is a bare sentence as well (src/ops/batch_meter_usage.rs:417-421).

Fix: render a handler-returned constraint clause through the same envelope the walk renders, i.e. prefix the clause `unnamed_product_clause` returns exactly as `stated_refusal` documents, or correct the two statements that claim it already is the walk's sentence. The message assertions in the three tests that pin the bare form change with it.

## Evidence

The rule the crate states — services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/service/required_members.rs:34-36:
```
//! Neither sentence is spelled here: both come from the framework's own clause for the
//! constraint ([`Violation::message`]), the same sentence the walk states when it finds the
//! same constraint broken.
```
and src/service/required_members.rs:6-12, which attributes the prefix to the same shared envelope:
```
//! Every member this service's operations declare `@required` is enforced by the framework's
//! own validating walk against the model, before any handler of this crate runs: a request
//! that leaves such a member out is refused with the shared `ValidationException` envelope and
//! the clause that names the member and the requirement it broke (`Member must not be null`),
//! inflected and prefixed by the framework exactly as every other boundary clause of this
//! service is
```
and the envelope as the refusal seam documents it — src/service.rs:214-217:
```
/// The envelope is the framework's and is not restated: same HTTP 400, same
/// `ValidationException` code, same `N validation error(s) detected: ` prefix, same
/// `Value '<value>' at '<member path>' failed to satisfy constraint: <requirement>` clause,
/// same member paths and the same requirement sentences.
```

The code under it — src/service/required_members.rs:61-76 (no prefix is ever added):
```
pub fn unnamed_product_clause(member: &str, submitted: Option<&str>) -> Option<String> {
    let kind = match submitted {
        None => ViolationKind::MissingRequiredMember,
        Some("") => ViolationKind::MinLength(PRODUCT_CODE_MIN_LENGTH),
        Some(_) => return None,
    };
    Some(
        Violation {
            path: member.to_string(),
            kind,
            value: submitted.map(str::to_string),
            sensitive: false,
        }
        .message(),
    )
}
```
returned straight to the client by the handler — src/ops/meter_usage.rs:293-298:
```
        if let Some(clause) = crate::service::required_members::unnamed_product_clause(
            crate::service::required_members::PRODUCT_CODE_MEMBER,
            Some(input.product_code.as_str()),
        ) {
            return Err(MeterUsageError::validation(clause));
        }
```
and serialized verbatim — src/scaffolded.rs:302-304 with src/scaffolded.rs:173-178:
```
    pub fn validation(message: impl Into<String>) -> Self {
        Self::ValidationException(ValidationException::new(message))
    }
...
        s.write_string(&VALIDATION_EXCEPTION_MESSAGE, self.message.as_str())?;
```

Both renderings, proven from this crate's own wire-level assertions.
Walk path, PREFIXED — src/service/required_members.rs:238-247 (row `("MeterUsage", "productCode", ...)` at :198-203):
```
            let expected = format!(
                "1 validation error detected: Value null at '{member}' failed to satisfy \
                 constraint: Member must not be null"
            );
            assert_eq!(
                error_message(&answered),
                expected,
```
Walk path for a LENGTH constraint of this service, also prefixed — tests/all/metering_loop.rs:3614-3618:
```
        let expected = format!(
            "1 validation error detected: Value '[{}]' at 'usageRecords' failed to satisfy \
             constraint: Member must have length less than or equal to 25",
            quoted.join(", ")
        );
```
Handler path for a LENGTH constraint on the same `productCode` member, UNPREFIXED — src/service/required_members.rs:279-286:
```
            (
                "a member sent with no characters",
                Some(""),
                Some(
                    "Value '' at 'productCode' failed to satisfy constraint: Member must have \
                     length greater than or equal to 1"
                        .to_string(),
                ),
            ),
```
and over the wire — src/service/product_code.rs:431-441 asserts the response message equals `unnamed_product_clause(...)` exactly, i.e. with no prefix:
```
            let expected = crate::service::required_members::unnamed_product_clause(
                crate::service::required_members::PRODUCT_CODE_MEMBER,
                submitted,
            )
            .expect("a member naming no product is owed a clause");
            assert_eq!(
                error_message(&answered),
                expected,
```

Test coverage touched by the fix: `src/service/required_members.rs::the_clause_states_the_constraint_the_submitted_form_broke` (:261-327), `src/service/required_members.rs::the_product_naming_clause_is_answered_before_the_caller_and_the_catalog` (:397-479), `src/service/product_code.rs::a_batch_naming_no_product_is_refused_for_the_form_the_member_arrived_in` (:394-448) and `::a_product_code_the_model_admits_is_judged_by_the_platform_and_the_catalog` (:261-381). The walk-path assertions (`required_members.rs:182-249`, `tests/all/metering_loop.rs:3590-3625`) stay as they are.

## Steps to Reproduce

1. Mount the service and POST `AWSMPMeteringService.MeterUsage` signed with a security token, with the body `{"UsageDimension": "Users", "UsageQuantity": 1, "Timestamp": <now - 60>}` — `ProductCode` left out. Observe HTTP 400 `ValidationException` with message "1 validation error detected: Value null at 'productCode' failed to satisfy constraint: Member must not be null" (pinned at src/service/required_members.rs:238-247).
2. POST the same request with `"ProductCode": ""` added. Observe HTTP 400 `ValidationException` with message "Value '' at 'productCode' failed to satisfy constraint: Member must have length greater than or equal to 1" — the same clause form for the same member, with no `1 validation error detected: ` prefix (pinned at src/service/required_members.rs:279-286 and, over the wire, src/service/product_code.rs:431-441).
3. POST `AWSMPMeteringService.BatchMeterUsage` with 26 usage records to see the walk's own LENGTH clause for this service: "1 validation error detected: Value '[...]' at 'usageRecords' failed to satisfy constraint: Member must have length less than or equal to 25" (tests/all/metering_loop.rs:3614-3618) — prefixed, unlike step 2's length clause.
4. Read src/service/required_members.rs:34-36 ("the same sentence the walk states when it finds the same constraint broken") and src/service.rs:214-217 ("same `N validation error(s) detected: ` prefix, same `Value '<value>' at '<member path>' failed to satisfy constraint: <requirement>` clause"), then src/service/required_members.rs:61-76 and src/scaffolded.rs:302-304 — nothing on the handler path ever adds that prefix.
