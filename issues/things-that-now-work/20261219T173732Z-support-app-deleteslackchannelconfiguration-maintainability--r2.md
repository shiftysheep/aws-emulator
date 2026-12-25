Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.supportapp#SupportApp
Issue-Commit: 96da4913e7c9b3a831ef2f0a7135b0ad20b2f436

# Route the (teamId, channelId) clause pair through the one channel-write rule, as the sibling one-member view already is, and correct its stale entry-point doc

_Filed: 2026-12-19T17:37:31Z_
_Operation: DeleteSlackChannelConfiguration | Class: maintainability_

> _Note: this issue was identified against the code base at commit `96da4913e7c9b3a831ef2f0a7135b0ad20b2f436`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::channel_pair_refusal` documents itself as the entry point that `CreateSlackChannelConfiguration`, `UpdateSlackChannelConfiguration` and `DeleteSlackChannelConfiguration` all go through for the `(teamId, channelId)` clauses. That is no longer true: the create and the update handlers go through `channel_write_refusal` (which judges the pair, `channelName` and `channelRoleArn` in one pass), and `channel_pair_refusal` is reached by the delete handler and by nothing else in `src/`.

The consequence is that the one rule 'which path names the teamId clause and which names the channelId clause, in model order' is spelled TWICE in this crate's own code: once in `channel_pair_refusal` (state.rs:1000) and once again inside `channel_write_violations` (state.rs:1188-1195), which re-builds the same `(path, value)` list for the same two members. The two copies can drift — a reordering or a path rename on one side would make the delete's refusal envelope name its clauses differently from the create's and the update's for exactly the same two members — and the file itself shows the shape that avoids that: the one-member view of `channelRoleArn` is NOT re-spelled, it is defined through the shared rule (`channel_role_arn_refusal`, state.rs:1253-1259, calls `channel_write_refusal` with only that member set).

The fix is the same move for the pair: define `channel_pair_refusal` through `channel_write_violations`/`channel_write_refusal` with only `team_id` and `channel_id` set (the `channel_name`/`channel_role_arn` members are `None`, so the pass-role branch cannot fire and the rendered envelope is byte-identical), and correct the doc sentence to name the operation that actually calls it. No response and no existing test changes.

## Evidence

Side 1 — the doc that names three callers, and the body that re-spells the pair list.
`services/service-com-amazonaws-supportapp-supportapp/src/state.rs:993-1001`:
```
/// Why the `(teamId, channelId)` pair a request carried is outside the constraints those
/// members declare, or `None` when both values are ones they admit — the entry point
/// the operations that name a channel configuration by its pair
/// (`CreateSlackChannelConfiguration`, `UpdateSlackChannelConfiguration` and
/// `DeleteSlackChannelConfiguration`) go through. Every clause travels in one envelope, in
/// the order the model declares the members. See [`slack_id_refusal`] for the rule.
pub fn channel_pair_refusal(team_id: &str, channel_id: &str) -> Option<String> {
    slack_id_refusal(&[(TEAM_ID_PATH, team_id), (CHANNEL_ID_PATH, channel_id)])
}
```

Side 2 — the second copy of the same pair list, in the rule the create and the update DO go through.
`services/service-com-amazonaws-supportapp-supportapp/src/state.rs:1185-1195`:
```
fn channel_write_violations(
    members: &ChannelWriteMembers<'_>,
) -> Vec<::aws_smithy_schema_server::constraints::Violation> {
    let patterned_ids: Vec<(&str, &str)> = [
        members.team_id.map(|value| (TEAM_ID_PATH, value)),
        members.channel_id.map(|value| (CHANNEL_ID_PATH, value)),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut violations = slack_id_violations(&patterned_ids);
```
and its own entry point claims the same exclusivity — `state.rs:1211-1213`: "This is the single entry point every operation that writes a channel configuration goes through, so the ORDER of the rules, and the class each refusal travels in, is stated once here instead of once per writing handler".

Proof of which handler calls which (so the doc at :993-998 is stale):
* `src/ops/create_slack_channel_configuration.rs:231-237` — `crate::state::channel_write_refusal(&crate::state::ChannelWriteMembers { team_id: Some(&input.team_id), channel_id: Some(&input.channel_id), ... })`
* `src/ops/update_slack_channel_configuration.rs:249-255` — the same call
* `src/ops/delete_slack_channel_configuration.rs:183-184` — `crate::state::channel_pair_refusal(&input.team_id, &input.channel_id)`
* a repo-wide grep for `channel_pair_refusal` finds only `state.rs:999`, `src/ops/delete_slack_channel_configuration.rs:182,184` and the delete's types file comment — no create/update call site exists.

The precedent in the same file that the pair should follow — `state.rs:1253-1259`:
```
pub fn channel_role_arn_refusal(role_arn: &str) -> Option<ChannelRoleArnRefusal> {
    channel_write_refusal(&ChannelWriteMembers {
        channel_role_arn: Some(role_arn),
        ..ChannelWriteMembers::default()
    })
    .map(ChannelRoleArnRefusal::from)
}
```

Test coverage that pins the behaviour both copies must keep producing: `tests/all/combined_declared_constraint_clauses.rs` (create/update, every subset of members outside its declared constraint, one counted envelope in model order), `tests/all/channel_configuration_write_before_the_workspace.rs:300-318` (the delete refused for an empty `teamId`, whitespace in `channelId` and a `teamId` past the length bound), `tests/all/slack_id_pattern.rs`, `tests/all/handler_clause_composition.rs` and `tests/all/shared_pattern_anchor_rendering.rs:110` (the delete route's clause rendering).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-supportapp-supportapp/src/state.rs` at line 993 and read the doc: it names `CreateSlackChannelConfiguration`, `UpdateSlackChannelConfiguration` and `DeleteSlackChannelConfiguration` as the callers of `channel_pair_refusal`.
2. Grep the crate for `channel_pair_refusal`: the only `src/ops/` call site is `delete_slack_channel_configuration.rs:184`; the create (`create_slack_channel_configuration.rs:231`) and the update (`update_slack_channel_configuration.rs:249`) call `channel_write_refusal` instead.
3. Compare `state.rs:1000` with `state.rs:1188-1194`: the `(TEAM_ID_PATH, team_id)` / `(CHANNEL_ID_PATH, channel_id)` list, in model order, is built in both places.
4. Compare with `state.rs:1253-1259`, where the one-member view of `channelRoleArn` is instead defined by calling `channel_write_refusal` with only that member set — the shape the pair view does not use.
5. Reorder or rename either copy's paths and observe that the delete's refusal envelope would state its clauses differently from the create's and the update's for the same two members, with no test forcing the two copies to agree.
