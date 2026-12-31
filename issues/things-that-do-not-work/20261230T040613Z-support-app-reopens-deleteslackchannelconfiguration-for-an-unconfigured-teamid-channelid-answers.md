Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: support-app.delete-slack-channel-configuration-no-workspace-not-found
Issue-Shape-Id: com.amazonaws.supportapp#SupportApp
Issue-Key: support-app.delete-slack-channel-configuration-no-workspace-not-found|run#5|AssertionError|assert code == "ResourceNotFoundException", f"unexpected code: {code}: {message}"
Issue-Finder-Service: com.amazonaws.supportapp#SupportApp
Issue-Trace-Services: com.amazonaws.supportapp#SupportApp
Issue-Commit: 60b8cee2c29374551984e4854630d82de3af9b71

# REOPENS: DeleteSlackChannelConfiguration for an unconfigured (teamId, channelId) answers 409 ConflictException "Workspace installation not found..." instead of 404 ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `60b8cee2c29374551984e4854630d82de3af9b71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteSlackChannelConfiguration

## Description
REOPENS 20261224T222150Z-support-app-deleteslackchannelconfiguration-error-response--r3.md: its fix left the call refused. (The same ordering was previously also closed as 20261024T194403Z-support-app-deleteslackchannelconfiguration-error-response.md and re-corrected by 20261026T021120Z-support-app-workspace-registration-conflict-is-checked-before-channel-configuration.md / 20261026T035535Z-supportapp-support-app-checks-workspace-registration-before-channel-configuration.md, so the handler has oscillated between the two answers.)

Cause 1 of 1: the unregistered-workspace ConflictException precondition is evaluated BEFORE the (teamId, channelId) configuration lookup, so a delete naming a pair that has no configuration is refused as a workspace conflict instead of as a missing resource. Failing check: support-app.delete-slack-channel-configuration-no-workspace-not-found.

AWS: recorded behavior only (the Smithy model binds both ConflictException (HTTP 409) and ResourceNotFoundException (HTTP 404) on DeleteSlackChannelConfiguration and does not order them; smithy_query operation=DeleteSlackChannelConfiguration: input teamId/channelId @required, @length 1-256, @pattern ^\S+$; errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ValidationException 400). The recording shows real AWS answering ResourceNotFoundException for a well-formed (teamId, channelId) pair that has no Slack channel configuration, even when the account has added no Slack workspace for that teamId at all — i.e. the absent configuration is reported, not the account-level workspace precondition. Message template: the fixed text "Slack channel configuration for team " + <teamId from the request> + " and channel " + <channelId from the request> + " not found"; only the two ids are variable parts taken from the request.

Emulator: answers ConflictException (HTTP 409) with the message "Workspace installation not found for account <accountId> and team <teamId>" — e.g. "Workspace installation not found for account 000000000000 and team T684036FD7C" in the replay (the account id and team id are per-run values, the divergence is the code and the message class). ResourceNotFoundException is never reached for this input.

Why: a client branches on these two answers. AWS's 404 ResourceNotFoundException tells an idempotent-delete or teardown caller that the configuration is already gone and the delete can be treated as a no-op; the emulator's 409 ConflictException tells it the account has a pending setup problem ("add a Slack workspace first"), which is retryable/alarmable in most client policies. Code-driven error handling and the recorded message text both break.

Fix: the delete handler's refusal ordering — resolve the (teamId, channelId) configuration first and return the modelled ResourceNotFoundException with the configuration-not-found sentence; the unregistered-workspace ConflictException must not pre-empt it on this operation. The crate's own test that pins the 409 for this case must be re-pointed at the recorded 404.

Traces: support-app.delete-slack-channel-configuration-no-workspace-not-found. Code citations: services/service-com-amazonaws-supportapp-supportapp/src/ops/delete_slack_channel_configuration.rs:204-223 (unregistered_workspace_conflict -> ConflictException) evaluated before :225-244 (remove_channel_configuration -> ResourceNotFoundException).

## Evidence
Failing check support-app.delete-slack-channel-configuration-no-workspace-not-found.

Expected (recorded AWS): botocore ClientError with Error.Code == "ResourceNotFoundException" (HTTP 404) and Error.Message == "Slack channel configuration for team {teamId} and channel {channelId} not found" for a freshly generated teamId/channelId pair.

Actual (emulator): ClientError with Error.Code == "ConflictException" (HTTP 409) and Error.Message == "Workspace installation not found for account 000000000000 and team T684036FD7C".

Assertion text from the replay:
  check_support_app_delete_slack_channel_configuration_no_workspace_not_found.py, line 28, in run
  assert code == "ResourceNotFoundException", f"unexpected code: {code}: {message}"
  AssertionError: unexpected code: ConflictException: Workspace installation not found for account 000000000000 and team T684036FD7C

Message anatomy — fixed text: "Slack channel configuration for team ", " and channel ", " not found"; variable parts: the request's teamId and channelId. The emulator's substitute message has no fixed text in common with it.

Source: services/service-com-amazonaws-supportapp-supportapp/src/ops/delete_slack_channel_configuration.rs:216-223 returns ConflictException from store.unregistered_workspace_conflict(&input.team_id) before the configuration lookup at :234.

## Steps to Reproduce
1. Boot the emulator and point a botocore support-app client at it with credentials the IAM gate allows.
2. Add no Slack workspace (leave the workspace registry empty for the account).
3. Call DeleteSlackChannelConfiguration (POST /control/delete-slack-channel-configuration) with a well-formed, never-configured pair, e.g. teamId="T0123456789", channelId="C0123456789" (both satisfy ^\S+$).
4. Observe HTTP 409 ConflictException "Workspace installation not found for account <account> and team <teamId>".
5. Real AWS answers HTTP 404 ResourceNotFoundException "Slack channel configuration for team <teamId> and channel <channelId> not found".
6. Controls that still pass: ListSlackWorkspaceConfigurations returns a list, and ListSlackChannelConfigurations lists nothing for the pair.
