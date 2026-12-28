Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: a7a76ed48d9240f6d7a57c9a46d3b300efade11f

# Populate ValidationExceptionFieldList on refusals the service attributes to a specific request field

_Filed: 2026-12-28T03:47:42Z_
_Operation: StartChangeSet | Class: error-response_

> _Note: this issue was identified against the code base at commit `a7a76ed48d9240f6d7a57c9a46d3b300efade11f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every `ValidationException` this crate answers is built through `crate::state::validation_message`, which hard-codes `validation_exception_field_list: None`. The model documents that member as present precisely when the failure is attributable to specific request fields, and this service's refusals are *always* attributed to one: the shared constructor `crate::state::validation(field, message)` is handed the exact field path (`"ChangeSet.Details"`, `"ChangeSet.Entity.Type"`, `"FilterList.Name"`, `"Controls.Input"`, `"Tags"`, …) and then folds that path into the free-text `Message` instead of into the modelled structure the model declares for it. `ValidationExceptionField` carries `Reason`, `Field`, `EntityType`, `EntityId`, `ChangeType` and `Message`; the struct is generated in this crate (`src/ops/types/shared_types.rs:39-48`) and is never constructed anywhere in `src/`. A client that reads the structured field list — the only machine-readable half of the contract, since `Message` is prose — gets nothing on any refusal, including a StartChangeSet refusal where the model's own examples for `Field` (`Details.DeliveryOptions[0].Type`) and `ChangeType` (`AddDeliveryOptions`) point directly at the data the handler already has in hand (the change index, its `ChangeType`, and the entity its `Entity` names). The crate's own `cannot_parse` comment admits the gap: it says the only thing that distinguished such a refusal was `ValidationExceptionField$Reason` (the model's enum value `CannotParse`) "and this service reports no field list to carry a reason in".

## Evidence

Smithy model (`smithy_query(query="shape", shape="ValidationException")`), member `ValidationExceptionFieldList`: "A list of detailed entries describing the request fields that failed validation. **Present when the failure can be attributed to one or more specific fields.**" — and `ValidationExceptionField$Field`: "The name of the request field that failed validation, expressed as a JSON path (for example, `Details.DeliveryOptions[0].Type`).", `ValidationExceptionField$ChangeType`: "The change type the failing field applies to, if the field is part of a change request. For example, `AddDeliveryOptions`.", `ValidationExceptionField$Reason` (enum `ValidationExceptionReason`): `UnknownOperation | CannotParse | FieldValidationFailed | Other`.

Handler/state side — the member is hard-coded absent for every refusal:
`services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:3588-3592`:
```
pub fn validation_message(message: impl Into<String>) -> ValidationException {
    ValidationException {
        message: Some(format!("[{}]", message.into())),
        validation_exception_field_list: None,
```
and the field name is available but goes into the prose instead, `src/state.rs:3620-3622`:
```
pub fn validation(field: &str, message: impl Into<String>) -> ValidationException {
    validation_message(format!("{field}: {}", message.into()))
```
The crate admits the gap at `src/state.rs:3652-3657`:
```
/// Stated like any other refusal: the only thing that distinguished it was
/// `ValidationExceptionField$Reason`, and this service reports no field list to
/// carry a reason in, so the message says what could not be read.
pub fn cannot_parse(field: &str, message: impl Into<String>) -> ValidationException {
```
StartChangeSet call sites that already know the field, `src/ops/start_change_set.rs:469-477`:
```
            if change.details.is_some() && document.is_some() {
                return Err(StartChangeSetErrorModeled::ValidationException(
                    crate::state::validation(
                        "ChangeSet.Details",
                        "a change carries either Details or DetailsDocument, but not both",
```
and `src/ops/start_change_set.rs:579-591` (`"ChangeSet.Entity.Type"`, with the offending change's name interpolated into the sentence).

The generated type that is never built: `src/ops/types/shared_types.rs:39-48` (`pub struct ValidationExceptionField { pub reason, entity_type, entity_id, change_type, field, message }`) — `grep ValidationExceptionField src/` matches only this declaration, the `None` above and doc comments.

Test coverage: `tests/all/validation_refusal_class.rs:164-169` currently asserts the member is ABSENT on every refusal ("case {case:?}: this service says everything it has to say in Message"), so that assertion is what encodes the divergence from the quoted model sentence; `tests/all/single_line_refusal_messages.rs` pins the `Message` wording, which stays unchanged.

## Steps to Reproduce

1. POST /StartChangeSet with `{"Catalog":"AWSMarketplace","ChangeSet":[{"ChangeType":"CreateProduct","Entity":{"Type":"AmiProduct@1.0"},"Details":"{\"ProductTitle\":\"x\"}","DetailsDocument":{"ProductTitle":"x"}}]}` (signed for `aws-marketplace`).
2. Observe HTTP 422 `ValidationException` whose body carries only `Message` = `[ChangeSet.Details: a change carries either Details or DetailsDocument, but not both]` and NO `ValidationExceptionFieldList` member, although the failure is attributed to one specific field (`ChangeSet.Details`) of one specific change (`ChangeType=CreateProduct`, entity type `AmiProduct@1.0`).
3. Repeat with any other field-attributed refusal of the service — e.g. POST /ListChangeSets with `{"Catalog":"AWSMarketplace","FilterList":[{"Name":"Nope","ValueList":["x"]}]}` (`FilterList.Name`) or POST /StartAssessment with a `Controls[].Input` that is not an object (`Controls.Input`) — and observe the same: no `ValidationExceptionFieldList` on any of them.
