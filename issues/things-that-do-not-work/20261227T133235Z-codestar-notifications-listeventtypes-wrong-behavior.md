Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Commit: 1ab9cec2adffb367c96fb66c21930ccbd2d1ba0c

# The SERVICE_NAME filter matches case-insensitively on a justification its own comment states only for RESOURCE_TYPE, against the crate's exact-spelling rule

_Filed: 2026-12-27T13:32:35Z_
_Operation: ListEventTypes | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1ab9cec2adffb367c96fb66c21930ccbd2d1ba0c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`entry_satisfies` is the per-item filter table `ListEventTypes` supplies to the shared filter match. Both of its branches compare with `eq_ignore_ascii_case`, but the doc comment directly above it justifies the leniency for ONE of them only: it says the comparison ignores ASCII case *because* `ListEventTypesFilter$Value` documents a RESOURCE TYPE in lower case while `EventTypeSummary$ResourceType` reports the capitalised noun. That reason does not reach the `SERVICE_NAME` branch: the same model sentence documents the service name as `CodePipeline`, which is exactly the spelling `EVENT_TYPE_CATALOG` stores and `EventTypeSummary$ServiceName` reports, so there are no two spellings for the leniency to reconcile.

The consequence is that `ListEventTypes` selects catalog entries for a service-name spelling the service does not publish (`{"Name":"SERVICE_NAME","Value":"codedeploy"}` returns the three CodeDeploy entries), which is the opposite of the rule the crate states and enforces everywhere else it compares a caller value against a published spelling: `SUPPORTED_TARGET_TYPES`' own doc says "the comparison is exact, because a spelling the service does not publish is not one of them" and `target_type_is_supported` refuses `sns`; `resource_type_is_supported` and `event_type_ids_violation` are exact too; and both sibling listings in this crate match their filter values with `==` rather than a case-folding compare. `SERVICE_NAME` is the one caller-supplied published spelling in this crate that is accepted in any case, and nothing in the crate states a reason for it.

## Evidence

The code, with the comment whose stated reason covers only the first branch — `src/ops/list_event_types.rs:99-116`:
```
/// Does one catalogued event type satisfy one filter?
///
/// The filter names are `ListEventTypesFilterName`'s own values. The comparison ignores
/// ASCII case because `ListEventTypesFilter$Value` documents a resource type in lower
/// case ("for example, pipeline") while `EventTypeSummary$ResourceType` reports the
/// capitalised noun, so both spellings name the same type.
fn entry_satisfies(
    entry: &crate::state::EventTypeCatalogEntry,
    name: &str,
    value: &str,
) -> bool {
    match name {
        "RESOURCE_TYPE" => entry.resource_type.eq_ignore_ascii_case(value),
        "SERVICE_NAME" => entry.service_name.eq_ignore_ascii_case(value),
```

The model sentence the comment cites, in full — `smithy_query(query="doc",shape="ListEventTypesFilter",member="Value")`: "The name of the resource type (for example, pipeline) or service name (for example, CodePipeline) that you want to filter by." The service-name example is already the published spelling: `src/state.rs:1461` stores `entry("codepipeline-pipeline-pipeline-execution-failed", "CodePipeline", "Pipeline", ...)`, i.e. `service_name` is `"CodePipeline"` verbatim.

The rule this crate states for a caller-supplied published spelling — `src/state.rs:728-739`:
```
/// Microsoft Teams as `AWSChatbotMicrosoftTeams` — and `TargetSummary$TargetType` names
/// the same three. These are those three, spelled as the documentation spells them; the
/// comparison is exact, because a spelling the service does not publish is not one of
/// them.
pub const SUPPORTED_TARGET_TYPES: &[&str] =
    &["SNS", "AWSChatbotSlack", "AWSChatbotMicrosoftTeams"];
...
pub fn target_type_is_supported(target_type: &str) -> bool {
    SUPPORTED_TARGET_TYPES.contains(&target_type)
}
```

The two sibling listings of the same crate, which compare exactly — `src/ops/list_notification_rules.rs:86-94`:
```
fn rule_satisfies(rule: &crate::state::NotificationRule, name: &str, value: &str) -> bool {
    match name {
        "CREATED_BY" => rule.created_by == value,
        "EVENT_TYPE_ID" => rule.event_type_ids.iter().any(|id| id == value),
        "RESOURCE" => rule.resource == value,
```
and `src/ops/list_targets.rs:97-104`:
```
fn target_satisfies(target: &crate::state::RegisteredTarget<'_>, name: &str, value: &str) -> bool {
    match name {
        "TARGET_ADDRESS" => target.address == value,
        "TARGET_TYPE" => target.target_type == value,
        "TARGET_STATUS" => target.status == value,
```

Test coverage: the case-folding is pinned for RESOURCE_TYPE ONLY. `tests/all/list_event_types.rs:118-122` states the generalisation as "the spelling of the value (`ListEventTypesFilter$Value` documents a resource type in lower case, 'for example, pipeline', while the summaries report the capitalised noun)", and the only lower-case row is `tests/all/list_event_types.rs:174-179`: `label: "a resource type spelled in lower case names the same type"` with `{ "Name": "RESOURCE_TYPE", "Value": "application" }`. Every `SERVICE_NAME` row in the suite uses the published spelling (`tests/all/list_event_types.rs:164` `"Value": "CodeDeploy"`, lines 183-201, 570-598), so no test pins the `SERVICE_NAME` branch's leniency. The opposite rule IS pinned for a published spelling elsewhere — `tests/all/create_rule_input_validation.rs:563-567` lists `("a published type in lower case", "sns")` and `("a published type in another case", "awschatbotmicrosoftteams")` among `UNPUBLISHED_TARGET_TYPES`, i.e. values the service refuses with 400.

## Steps to Reproduce

1. POST /listEventTypes with `{"Filters": [{"Name": "SERVICE_NAME", "Value": "CodeDeploy"}], "MaxResults": 100}` and note the three `codedeploy-*` entries returned.
2. POST /listEventTypes with `{"Filters": [{"Name": "SERVICE_NAME", "Value": "codedeploy"}], "MaxResults": 100}` — a spelling no catalog entry and no `EventTypeSummary$ServiceName` carries. The same three entries come back, because `src/ops/list_event_types.rs:112` folds case.
3. Read the comment the branch sits under (`src/ops/list_event_types.rs:101-104`): the stated reason is about `ListEventTypesFilter$Value` documenting a RESOURCE TYPE in lower case against `EventTypeSummary$ResourceType`'s capitalised noun — nothing about the service name, whose documented example (`CodePipeline`) is the spelling the catalog stores at `src/state.rs:1461`.
4. Compare with the crate's rule for the other caller-supplied published spelling: POST /createNotificationRule with a `Targets` entry whose `TargetType` is `"sns"` — refused 400 because `src/state.rs:737-739` compares exactly, per the doc at `src/state.rs:729-731`.
5. Compare with the sibling listings: POST /listTargets with `{"Filters": [{"Name": "TARGET_TYPE", "Value": "sns"}]}` selects nothing, because `src/ops/list_targets.rs:100` compares with `==`.
