Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: 3b7f776fb20f711efb7a11cff6413967212d8308

# The enum-parameter-type census claims to cover every enum parameter type but omits the three organization-configuration ones

_Filed: 2026-12-23T18:38:14Z_
_Operation: PutOrganizationEnrollmentConfiguration | Class: error-response_

> _Note: this issue was identified against the code base at commit `3b7f776fb20f711efb7a11cff6413967212d8308`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate words a value outside one of its enum PARAMETER TYPES itself (the type name, the value as sent, and the type's modelled values) instead of the generic constraint report. The implementation's own census of those types, `state::REQUEST_ENUM_TYPES`, holds NINE entries and explicitly names the three that reach the organization-configuration operations: `organizationRuleMode` (`OrganizationRuleMode`) on `PutOrganizationEnrollmentConfiguration`, an element of `configurationTypes` (`OrganizationEnrollmentConfigurationType`) on `DeleteOrganizationEnrollmentConfiguration`, and `targetType` (`OrganizationTargetType`) on `ListOrganizationEnrollmentConfigurations`.

The suite that owns the rule, `tests/all/enum_parameter_rejection.rs`, states that it is "asserted over a TABLE spanning the class rather than one request: every enum parameter type of this service", and its `enum_parameter_types()` helper repeats "The table below has to cover all of them" — yet that table lists only SIX types, leaving exactly those three out. Nothing in the test crate drives any of the three members with an out-of-set value, so the type-named refusal for the whole organization-configuration surface is asserted by nothing.

Unlike this crate's two sibling censuses, which assert themselves against the shipped model (`gated_operation_census::the_census_is_every_modelled_operation_but_the_two_exceptions`, and the paginated-operation census), this one's self-check (`the_value_sets_under_test_are_the_model_s`) only verifies that each LISTED set equals its generated constant. It never checks that the list covers `REQUEST_ENUM_TYPES` or the model's enum-typed input members, so the census and the implementation it claims to span can silently drift: a later change that drops `OrganizationRuleMode`, `OrganizationTargetType` or `OrganizationEnrollmentConfigurationType` from `REQUEST_ENUM_TYPES` — making those three refusals fall back to the generic `N validation errors detected: Value at '…' failed to satisfy constraint: …` report the suite's own `a_refusal_with_no_enum_parameter_type_keeps_the_generic_report` reserves for legacy `@enum` strings and `@pattern`/`@length` failures — would pass every test in this crate.

The fix is to complete the census (three rows, plus a case per member) and to assert it the way the crate's other two censuses assert theirs, against the implementation's own table or the model, so the omission cannot recur. Responses stay unchanged.

## Evidence

The suite's claim, `tests/all/enum_parameter_rejection.rs:15-18`:
```
//! It is asserted over a TABLE spanning the class rather than one request: every
//! enum parameter type of this service, on reporting and mutating operations
//! alike, at the top level of an input, inside a list, and nested in a
//! structure.
```
and `tests/all/enum_parameter_rejection.rs:85-89`:
```
/// Every enum parameter type of this service, each with the values the model
/// declares for it and the generated constant that carries the same set. The
/// table below has to cover all of them: the rule is about an enum type, not
/// about the one type the recorded request named.
fn enum_parameter_types() -> Vec<(&'static str, &'static [&'static str], &'static [&'static str])> {
```
The table it introduces (`tests/all/enum_parameter_rejection.rs:90-110`) holds six entries: `ComparisonOperator`, `EnrollmentStatus`, `RecommendedActionType`, `RuleApplyOrder`, `RuleStatus`, `RuleType`.

The implementation's census, `src/state.rs:1309-1322`, holds nine:
```
const REQUEST_ENUM_TYPES: &[(&str, &[&str])] = &[
    ("ComparisonOperator", COMPARISON_OPERATOR_VALUES),
    ("EnrollmentStatus", ENROLLMENT_STATUS_VALUES),
    (
        "OrganizationEnrollmentConfigurationType",
        ORGANIZATION_ENROLLMENT_CONFIGURATION_TYPE_VALUES,
    ),
    ("OrganizationRuleMode", ORGANIZATION_RULE_MODE_VALUES),
    ("OrganizationTargetType", ORGANIZATION_TARGET_TYPE_VALUES),
    ("RecommendedActionType", RECOMMENDED_ACTION_TYPE_VALUES),
    ("RuleApplyOrder", RULE_APPLY_ORDER_VALUES),
    ("RuleStatus", RULE_STATUS_VALUES),
    ("RuleType", RULE_TYPE_VALUES),
];
```
and its doc, `src/state.rs:1274-1285`, names the three the suite omits as request parameters:
```
/// Every entry is a typed Smithy `enum` SHAPE that some input member targets:
/// … `organizationRuleMode`
/// (`OrganizationRuleMode`) on the organization-configuration put, an element of
/// its delete's `configurationTypes`
/// (`OrganizationEnrollmentConfigurationType`) and the configuration listing's
/// `targetType` (`OrganizationTargetType`) — the enum-typed input members of
/// this service
```
The model agrees that all three are `enum` shapes on input members: `PutOrganizationEnrollmentConfigurationRequest` carries `"organizationRuleMode": {"target": "OrganizationRuleMode", "type": "enum"}`; `DeleteOrganizationEnrollmentConfigurationRequest` carries `"configurationTypes": {"target": "OrganizationEnrollmentConfigurationTypes", …}` whose `"member": {"target": "OrganizationEnrollmentConfigurationType", "type": "enum"}`; `ListOrganizationEnrollmentConfigurationsRequest` carries `"targetType": {"target": "OrganizationTargetType", "type": "enum"}` (`smithy_query(query="shape", shape="PutOrganizationEnrollmentConfigurationRequest,DeleteOrganizationEnrollmentConfigurationRequest,ListOrganizationEnrollmentConfigurationsRequest,OrganizationEnrollmentConfigurationTypes")`).

Test coverage: `grep -n 'OrganizationRuleMode|OrganizationTargetType|OrganizationEnrollmentConfigurationType|targetType|organizationRuleMode|configurationTypes|PutOrganizationEnrollmentConfiguration|DeleteOrganizationEnrollmentConfiguration|ListOrganizationEnrollmentConfigurations' tests/all/enum_parameter_rejection.rs` → "No matches."; `grep -n 'REQUEST_ENUM_TYPES|Invalid OrganizationRuleMode|Invalid OrganizationTargetType|Invalid OrganizationEnrollmentConfigurationType' tests/` → "No matches." The suite's self-check only compares listed sets, `tests/all/enum_parameter_rejection.rs:621-626`:
```
/// The value sets this suite asserts over are the model's, read back from the
/// crate's generated value constants: a type whose modelled set moved fails
/// HERE rather than leaving a stale set in an assertion above.
#[test]
fn the_value_sets_under_test_are_the_model_s() {
    for (enum_type, declared, generated) in enum_parameter_types() {
```
Contrast the crate's sibling census, which IS asserted against the shipped model, `tests/all/gated_operation_census.rs:126-132`:
```
/// The gate's census is exactly the operations the model binds, minus the two
/// the gate does not cover — in both directions, so neither a gated operation
/// missing from it nor a row naming an operation the model does not bind can
/// pass unnoticed.
#[test]
fn the_census_is_every_modelled_operation_but_the_two_exceptions() {
```

## Steps to Reproduce

1. Open `services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/tests/all/enum_parameter_rejection.rs` and read the module doc (lines 15-18) and `enum_parameter_types()` (lines 85-110): the doc says the table covers "every enum parameter type of this service" and "has to cover all of them"; the table has six entries.
2. Open `services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/state.rs` lines 1274-1322 and count `REQUEST_ENUM_TYPES`: nine entries, three of which (`OrganizationEnrollmentConfigurationType`, `OrganizationRuleMode`, `OrganizationTargetType`) are absent from the suite's table.
3. Grep the test crate for those three type names, for `organizationRuleMode`, `configurationTypes` and `targetType`, and for `REQUEST_ENUM_TYPES`: no match — no case drives an out-of-set value on any of the three members, and nothing asserts the suite's table against the implementation's.
4. Read `the_value_sets_under_test_are_the_model_s` (line 624): it iterates only the six rows the table already holds, so adding a tenth request enum type — or dropping one of the three — fails no test here, unlike `gated_operation_census::the_census_is_every_modelled_operation_but_the_two_exceptions` (line 131), which compares its census against the shipped model in both directions.
