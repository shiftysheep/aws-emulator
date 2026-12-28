Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 9cdff1841d45176534e92011aeaee8334495ddec

# entity_missing_message claims "both paths have judged the id an entity id", but the ARN-addressed surfaces reach it without that check

_Filed: 2026-12-28T02:45:25Z_
_Operation: DeleteResourcePolicy | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `9cdff1841d45176534e92011aeaee8334495ddec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::entity_missing_message` is the one sentence this crate words a missing entity in. Its doc states, as the justification for splicing the id into the sentence RAW (no `quoting`/`cut_to`), that it has exactly two callers and that both have already held the id to the entity-id form before the lookup.

That is not what the code under it does. Besides the two paths the doc names (the single entity read and the batch read), the sentence is reached by two further helpers — `resource_not_found` (entity arm) and `policy_resource_not_found` — which are called by five more operations (`DeleteResourcePolicy`, `GetResourcePolicy`, `PutResourcePolicy`, `TagResource`, `UntagResource`, `ListTagsForResource`), seven call sites in all. On those paths the id does NOT come from a member judged by `is_entity_id`: it is the third `/`-separated segment of a resource ARN, produced by `parse_resource_arn`, and the only gate it passed is `check_resource_arn`, which calls `is_resource_arn` and `parse_resource_arn` and never `is_entity_id`.

So the stated precondition the raw splice rests on does not hold for the majority of the callers. What keeps those messages inside `ExceptionMessageContent`'s `@length(1, 2048)` and its `^(.)+$` today is a DIFFERENT bound the doc does not mention — `ResourceARN`'s own `@length(min: 1, max: 255)` and the `[\w+=,.@-]` segment class that `is_resource_arn` enforces. The doc therefore records a rule the crate does not follow, and anybody widening the ARN segment bound (or adding a caller that passes an unchecked id) would read this doc as saying no quoting is needed when in fact nothing in `entity_missing_message` protects the member's contract.

This is a record-vs-code contradiction with no behavioural impact today, hence LOW. The fix is to make the doc match the callers (or to route the ARN-derived id through `quoting`, as every other sentence built around an unchecked value is).

## Evidence

The claim — `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:4454-4465`:
```
/// The sentence that states `entity_id` names no entity, shared by the
/// `ResourceNotFoundException` a single entity read answers and the
/// `BatchDescribeErrorDetail$ErrorMessage` the batch read reports for the same
/// entity.
///
/// Both paths have judged the id an entity id before they look it up, so it is
/// inside that shape's `@length` and the sentence is inside its own without
/// cutting the quote — and, in the batch read, the id is one its `Errors` key
/// shape admits.
pub fn entity_missing_message(entity_id: &str) -> String {
    format!("Requested entity '{entity_id}' does not exist.")
}
```

The third and fourth paths — `state.rs:4490-4496` and `state.rs:4506-4508`:
```
pub fn resource_not_found(resource: &CatalogResource) -> ResourceNotFoundException {
    match resource {
        CatalogResource::Entity { id, .. } => entity_not_found(id),
```
```
pub fn policy_resource_not_found(resource: &CatalogResource) -> ResourceNotFoundException {
    entity_not_found(resource.id())
}
```
(`entity_not_found` is `state.rs:4448-4452`, whose body is `message: Some(entity_missing_message(entity_id))`.)

The id on those paths is never judged an entity id — `src/state/arns.rs:463-475`:
```
pub fn check_resource_arn(
    operation: &str,
    resource_arn: &str,
) -> Result<CatalogResource, ResourceArnFault> {
    if !is_resource_arn(resource_arn) {
        return Err(ResourceArnFault::Validation(invalid_resource_arn(
            resource_arn,
        )));
    }
    parse_resource_arn(resource_arn).ok_or_else(|| {
        ResourceArnFault::AccessDenied(access_denied(operation, resource_arn))
    })
}
```
and `arns.rs:376-401` (`parse_resource_arn`) only requires `if id.is_empty() { return None; }` for the id segment.

The seven call sites that reach it without the check: `src/ops/delete_resource_policy.rs:174`, `src/ops/get_resource_policy.rs:177`, `src/ops/put_resource_policy.rs:192` and `:199`, `src/ops/tag_resource.rs:183`, `src/ops/untag_resource.rs:187`, `src/ops/list_tags_for_resource.rs:180`.

Contrast the two paths the doc DOES describe, where the id is held to the form first: `src/ops/describe_entity.rs:188` (`if !crate::state::is_entity_id(&input.entity_id)`) and `src/ops/batch_describe_entities.rs:203` (the same predicate per entry).

Contrast also the sibling sentence that DOES quote, `arns.rs:207-215` (`assessment_not_found`), whose doc states the reason: "`AssessmentIdentifier` is `@length(max: 2048)`, the very length a `Message` may be, so the id the sentence names is quoted through [`quoting`]".

Test coverage: `tests/all/single_line_refusal_messages.rs` asserts the single-line/length rule for the handler, boundary and change-error channels but exercises no ARN-derived missing-resource message; `tests/all/resource_policy_lifecycle.rs`, `tests/all/resource_policy_reads.rs` and `tests/all/delete_resource_policy_existence.rs` cover the 404 these helpers build without asserting anything about the id's form.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs` and read the doc comment on `entity_missing_message` (lines 4454-4462): it names exactly two callers and asserts "Both paths have judged the id an entity id before they look it up".
2. In the same file read `resource_not_found` (4490-4496) and `policy_resource_not_found` (4506-4508): both funnel into `entity_not_found` -> `entity_missing_message`.
3. Grep the crate for those two helpers: `src/ops/delete_resource_policy.rs:174`, `get_resource_policy.rs:177`, `put_resource_policy.rs:192`/`:199`, `tag_resource.rs:183`, `untag_resource.rs:187`, `list_tags_for_resource.rs:180` — seven call sites beyond the two the doc names.
4. Follow the id those call sites pass: it is `CatalogResource::id()`, built by `parse_resource_arn` (`src/state/arns.rs:376-401`) out of a resource-ARN segment, and gated only by `check_resource_arn` (`arns.rs:463-475`), which never calls `is_entity_id`.
5. Confirm the contrast: `src/ops/describe_entity.rs:188` and `src/ops/batch_describe_entities.rs:203` — the two paths the doc describes — do call `crate::state::is_entity_id` before the lookup.
