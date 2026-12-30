Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.supportapp#SupportApp
Issue-Commit: f6bb0d7aeb998da3a73d535af2cbeea9cdc0f1da

# DeleteSlackChannelConfiguration never answers the ConflictException its model documents for a delete before a Slack workspace is added

_Filed: 2026-12-24T22:21:50Z_
_Operation: DeleteSlackChannelConfiguration | Class: error-response_

> _Note: this issue was identified against the code base at commit `f6bb0d7aeb998da3a73d535af2cbeea9cdc0f1da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ConflictException`'s documentation names the deleting write explicitly: "Add, update, or delete a Slack channel configuration before you add a Slack workspace to your Amazon Web Services account." `DeleteSlackChannelConfiguration` declares `ConflictException` (HTTP 409) among its modelled errors, and this crate already owns the decision that condition turns on (`unregistered_workspace_conflict`), which the sibling create path calls.

The delete handler never calls it: it removes the pair straight out of the channel map and lifts the lookup miss into `ResourceNotFoundException` (404), so a delete aimed at a channel in a workspace the account has not registered is answered 404 and the `ConflictException` variant in its own error enum is never constructed. The crate's state module states the reinterpretation that produces this ("The two writes that act on a configuration that must already EXIST settle their answer on the resource the request identifies instead"), which is the reading the quoted sentence — which names `delete` itself — contradicts.

## Evidence

Smithy, `smithy_query(query="doc",shape="ConflictException")`:
  "you might receive this error if you try the following: Add, update, or delete a Slack channel configuration before you add a Slack workspace to your Amazon Web Services account."

The operation declares the error — `services/service-com-amazonaws-supportapp-supportapp/OPERATIONS.md:44`:
  "**Errors:** `AccessDeniedException (HTTP 403)`, `ConflictException (HTTP 409)`, `InternalServerException (HTTP 500)`, `ResourceNotFoundException (HTTP 404)`, `ValidationException (HTTP 400)`" (DeleteSlackChannelConfiguration)

The handler consults no registry and answers 404 — `src/ops/delete_slack_channel_configuration.rs:214-224`:
  `if let Err(message) = store.remove_channel_configuration(&input.team_id, &input.channel_id)`
  `{ return Err(DeleteSlackChannelConfigurationErrorModeled::ResourceNotFoundException(...`

The helper the sibling create calls for exactly this condition — `src/ops/create_slack_channel_configuration.rs:307`:
  `if let Some(message) = store.unregistered_workspace_conflict(&input.team_id) {`
and `src/state.rs:515-521`:
  "The two writes that act on a configuration that must already EXIST settle their answer on the resource the request identifies instead ([`Self::channel_configuration`], [`Self::remove_channel_configuration`])"
  `pub fn unregistered_workspace_conflict(&self, team_id: &str) -> Option<String> {`

Test coverage that pins the current 404 — `tests/all/channel_configuration_workspace_precondition.rs:133-138`:
  `assert_channel_not_found(&format!("{label} / DeleteSlackChannelConfiguration"), team_id, channel_id, &emulator.delete(team_id, channel_id).await,);`

## Steps to Reproduce

1. Start the emulator with this service mounted on a fresh engine (the account's Slack workspace registry is empty).
2. POST /control/delete-slack-channel-configuration with {"teamId":"T012ABCDEFG","channelId":"C01234A5BCD"} — i.e. delete a Slack channel configuration before any Slack workspace has been added to the account.
3. Observe HTTP 404 `ResourceNotFoundException` rather than the HTTP 409 `ConflictException` the shape's documentation names for this exact condition.
4. Compare with the create path for the same unregistered teamId, which calls `store.unregistered_workspace_conflict(..)` and answers 409.
