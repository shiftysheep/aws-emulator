Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13

# The enum-member suite's census says this service models two enum-valued input members over eighteen operations; the crate has three over twenty-one, and PutMpaConfiguration$ProtectedActionsVersion is absent from the table

_Filed: 2026-12-28T04:11:20Z_
_Operation: PutMpaConfiguration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/enum_input_validation.rs` opens by stating the rule it enforces for *every* enum-valued input member of this service, then names the members that rule is driven over. Its census is wrong on two counts, and the crate's own files are what contradict it.

1. It claims the service has "eighteen operations". The crate's generated `OPERATIONS.md` says twenty-one, and `src/service.rs` wires twenty-one operations into the routing table.

2. It claims "This service models two such members" and that "The table below spans both". There is a THIRD: `PutMpaConfigurationRequest$ProtectedActionsVersion`, which is `@required` and targets the `ProtectedActionsVersion` enum (`V1`). The crate knows that member is an enum — `src/ops/types/shared_types.rs:110` declares `PROTECTED_ACTIONS_VERSION_VALUES`, `OPERATIONS.md:109` records it as `one of: V1`, and `src/ops/put_mpa_configuration.rs:191-192` asserts that its "enumerated values were enforced at the boundary". No row, no constant and no assertion in `enum_input_validation.rs` mentions `ProtectedActionsVersion`: a grep of that file for the member returns nothing, and its six `#[tokio::test]` cases all drive `AlternateContactType` or `RegionOptStatusContains`.

The consequence is a real coverage hole, not only a stale sentence: `PutMpaConfiguration` is the one operation whose enum member the handler explicitly declines to re-check (it relies on the boundary), and the suite that claims to be the single place that pins the enum rule "for every input member this service models as a string enum" never exercises it. A reader who trusts the census concludes the member is covered. The third enum-valued member is also the only one on a `202`-status, `@idempotent` operation, so nothing pins that an inadmissible `ProtectedActionsVersion` is refused 400 rather than recorded in an `MpaConfigurationRequest` and later reported back by `GetMpaConfiguration` as `ProtectedActionsVersion` / `RequestedProtectedActionsVersion` (`src/state/mpa.rs:129`, `:336-339`, `src/ops/get_mpa_configuration.rs:177-180` all copy the string through verbatim).

## Evidence

The census, `services/service-com-amazonaws-account-account/tests/all/enum_input_validation.rs:5-21`:

```
//! The rule under test: every input member this service models as a string enum —
//! a member that targets an enum, and every ELEMENT of a list whose member targets
//! one — admits exactly the values the model spells and nothing else, ...
//!
//! This service models two such members
//! (`smithy_query(query="operation", operation="…")` over its eighteen
//! operations): `AlternateContactType`, ... and
//! `RegionOptStatusContains`, ... on `ListRegions`. The table below spans both:
```

The crate on the other side:

- `services/service-com-amazonaws-account-account/OPERATIONS.md:3`: "21 operations from `smithy-model/com-amazonaws-account-account.json`." (not eighteen); `src/service.rs:286-310` wires twenty-one operations into `wrap_operations!`.
- `services/service-com-amazonaws-account-account/OPERATIONS.md:109` (PutMpaConfiguration): "**Input:** `MpaApprovalTeamArn` (...), `ProtectedActionsVersion` (string, one of: V1, required), `ClientToken` ..., `RequesterComment` ..."
- `services/service-com-amazonaws-account-account/src/ops/types/shared_types.rs:109-110`: "/// The values `ProtectedActionsVersion` accepts on the wire." / `pub const PROTECTED_ACTIONS_VERSION_VALUES: &[&str] = &["V1"];`
- `services/service-com-amazonaws-account-account/src/ops/put_mpa_configuration.rs:191-192`: "// `MpaApprovalTeamArn`'s `@pattern` and `ProtectedActionsVersion`'s / // enumerated values were enforced at the boundary" — the handler performs no check of its own on that member.
- `smithy_query(query="operation", operation="PutMpaConfiguration")`: `"ProtectedActionsVersion": {"target": "ProtectedActionsVersion", "required": true}`, and `smithy_query(query="shape", shape="ProtectedActionsVersion")`: `{"type": "string", "values": ["V1"]}` — the same kind of enum-trait string shape as `AlternateContactType` (`values: [BILLING, OPERATIONS, SECURITY]`) and `RegionOptStatus`.

Test coverage today: the six cases in `enum_input_validation.rs` (`the_region_status_filter_refuses_a_value_the_enum_does_not_admit` :268, `the_alternate_contact_type_refuses_a_value_the_enum_does_not_admit` :352, `every_value_the_enum_admits_reaches_the_handler` :391, `a_refused_enum_value_changes_nothing` :478, `an_admitted_contact_type_round_trips_through_all_three_operations` :549, `an_inadmissible_contact_type_is_refused_the_same_way_on_all_three_operations` :638) carry only `ALTERNATE_CONTACT_TYPES` (:61) and `REGION_OPT_STATUSES` (:51). `tests/all/account_settings.rs:959-967` and `tests/all/primary_email_update_acceptance.rs:817-830` send `ProtectedActionsVersion` but only ever the admitted `V1`, so no suite in the crate sends an inadmissible value for it.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-account-account/tests/all/enum_input_validation.rs:14-21`: the suite declares that this service models exactly two string-enum input members, over "eighteen operations", and that its table spans both.
2. Read `services/service-com-amazonaws-account-account/OPERATIONS.md:3` (21 operations) and `:109` (PutMpaConfiguration input `ProtectedActionsVersion` (string, one of: V1, required)) — a third enum-valued input member over twenty-one operations.
3. grep `ProtectedActionsVersion` in `tests/all/enum_input_validation.rs`: no match, so the member the census omits is also absent from every row and every assertion of the suite that claims to span every such member.
4. Confirm the handler declines the check itself: `src/ops/put_mpa_configuration.rs:191-192` states the enumerated values "were enforced at the boundary", so nothing in the crate pins that an out-of-enum `ProtectedActionsVersion` is refused rather than stored by `MpaConfigurationRequest::put` and echoed back by `GetMpaConfiguration`.
