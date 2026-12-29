Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.costandusagereportservice#AWSOrigamiServiceGatewayService
Issue-Commit: 7da0e78829e54c4cc9a46a126432e97f1ce83d66

# Collapse the second delivery-test harness onto the one `recorded_report_delivery` publishes

_Filed: 2026-12-25T19:01:30Z_
_Operation: DescribeReportDefinitions | Class: maintainability_

> _Note: this issue was identified against the code base at commit `7da0e78829e54c4cc9a46a126432e97f1ce83d66`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate's test target states, in a module whose whole purpose is to say where the delivery harness lives, that there is exactly ONE harness for the delivery plane and that a delivery suite consumes it instead of standing up its own. `tests/all/recorded_report_delivery.rs` publishes that harness `pub(crate)` (`Emulator` + `call` + `described_as` + `advance`/`cross_the_delivery_span` + `authorization`), and `tests/all/owed_delivery_outlives_the_next_call.rs` consumes it.

`tests/all/delivery_schedule_one_rule.rs` — itself a delivery suite, about the very schedule the shared harness exists to cross — breaks that rule: it declares a SECOND private `Emulator` that rebuilds the identical engine/router pair (same `InMemoryEngine`, the same two services registered in the same order, the same `clock::stop`) and restates `call`, `described_as`, `advance` and the free `authorization` helper essentially verbatim. The two copies of the same harness logic can now drift: a change to how a delivery suite reaches this service over awsJson1_1 (the `x-amz-target` prefix, the credential scope the router picks the service by, whether the clock starts stopped, how `DescribeReportDefinitions` is read for a report) has to be made twice, and a suite updated on only one side silently exercises a different emulator from its siblings while still passing.

The fix is to delete the private copy and `use super::recorded_report_delivery::Emulator` (extending the shared harness with the one method the schedule suite still needs, `ungranted_bucket`, which is `bucket_with(case, bucket, None)` on the shared type). No assertion, no row table and no response changes.

## Evidence

The rule, stated by this crate's own test target — `tests/all/delivery_emulator.rs:3-10`:

```
//! WHERE the delivery harness of this test target lives: `recorded_report_delivery`.
//!
//! That suite publishes the emulator a delivery suite drives (this service and Amazon S3 over
//! one shared engine, with the emulator's clock stopped), the table of destinations the rows
//! of a delivery suite span, and the delivery grant a destination carries — all `pub(crate)`,
//! so a suite about delivery consumes them (`use super::recorded_report_delivery::{…}`) rather
//! than standing a second emulator up for itself. This module holds no harness of its own, so
//! there is only ever the one.
```

The harness that rule points at — `tests/all/recorded_report_delivery.rs:49-73`:

```
/// `pub(crate)` with the table below it, so the sibling suites of this test target drive the
/// delivery plane through ONE harness: a suite about the schedule and a suite about what a
/// delivery writes read the same destinations through the same calls.
pub(crate) struct Emulator {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Emulator {
    pub(crate) fn new() -> Self {
        ...
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(cur::EmulatedService::new(Arc::clone(&engine)));
        service_common::clock::stop(&*engine).expect("the shared in-memory engine holds a clock");
```

The second harness, in a delivery suite — `tests/all/delivery_schedule_one_rule.rs:44-65`:

```
/// This service and Amazon S3 over ONE shared engine, plus the engine itself, so a test can
/// cross the span a delivery is owed after by advancing the emulator's clock.
struct Emulator {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        ...
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(cur::EmulatedService::new(Arc::clone(&engine)));
        service_common::clock::stop(&*engine).expect("the shared in-memory engine holds a clock");
```

The restated members, side by side:
- `call` — `delivery_schedule_one_rule.rs:68-88` vs `recorded_report_delivery.rs:76-96` (identical request build, same `format!("AWSOrigamiServiceGatewayService.{operation}")`, same body/status/parse tail).
- `described_as` — `delivery_schedule_one_rule.rs:113-126` vs `recorded_report_delivery.rs:150-163` (identical `DescribeReportDefinitions` read and `find` on `ReportName`).
- `advance` — `delivery_schedule_one_rule.rs:130-133` vs `recorded_report_delivery.rs:182`.
- `fn authorization(service: &str)` — `delivery_schedule_one_rule.rs:138-143` vs `recorded_report_delivery.rs:190`.

Tests that cover both copies and must keep passing unchanged: `delivery_schedule_one_rule.rs` (the suite holding the duplicate) and, on the shared harness, `recorded_report_delivery.rs` plus `owed_delivery_outlives_the_next_call.rs:31` — `use super::recorded_report_delivery::{assert_delivered, delivery_grant, Emulator, Row, ROWS};`.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-costandusagereportservice-awsorigamiservicegatewayservice/tests/all/delivery_emulator.rs` — it states the delivery harness lives in `recorded_report_delivery` and that a delivery suite consumes it 'rather than standing a second emulator up for itself. This module holds no harness of its own, so there is only ever the one.'
2. Read `tests/all/recorded_report_delivery.rs:52` — `pub(crate) struct Emulator`, built with the S3 and CUR services on one engine and the clock stopped.
3. Read `tests/all/delivery_schedule_one_rule.rs:46` — a second, private `struct Emulator` in a delivery suite, with the same two fields, the same `new()` construction, and `call`/`described_as`/`advance`/`authorization` restated.
4. Run `grep -n 'struct Emulator|fn authorization' tests/all/*.rs` in the crate: two `Emulator` declarations and three `authorization` definitions, where the module doc says there is only ever one harness.
