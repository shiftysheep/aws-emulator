Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: support-app.update-slack-channel-configuration-no-workspace-not-found
Issue-Shape-Id: com.amazonaws.supportapp#SupportApp
Issue-Key: support-app.update-slack-channel-configuration-no-workspace-not-found|run#8|AssertionError|assert code == "ResourceNotFoundException", f"unexpected code: {code}: {message}"
Issue-Finder-Service: com.amazonaws.supportapp#SupportApp
Issue-Trace-Services: com.amazonaws.supportapp#SupportApp
Issue-Commit: 60b8cee2c29374551984e4854630d82de3af9b71

# REOPENS: UpdateSlackChannelConfiguration for an unconfigured (teamId, channelId) answers 409 ConflictException "Workspace installation not found..." instead of 404 ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `60b8cee2c29374551984e4854630d82de3af9b71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateSlackChannelConfiguration

## Description
REOPENS 20261026T035535Z-supportapp-support-app-checks-workspace-registration-before-channel-configuration.md: its fix left the call refused. (That fix, and its sibling 20261026T021120Z-support-app-workspace-registration-conflict-is-checked-before-channel-configuration.md, both closed exactly this ordering for Update/DeleteSlackChannelConfiguration; the handler has since been re-ordered back. The still-OPEN issue 20261119T054409Z-support-app-updateslackchannelconfiguration-error-response.md asks for the 409 this check shows AWS does not send — it does not cover this finding and is contradicted by the recording.)

Cause 1 of 1: the unregistered-workspace ConflictException precondition is evaluated BEFORE the (teamId, channelId) configuration lookup, so an update naming a pair that has no configuration is refused as a workspace conflict instead of as a missing resource. Failing check: support-app.update-slack-channel-configuration-no-workspace-not-found.

AWS: recorded behavior only (the Smithy model binds both ConflictException (HTTP 409) and ResourceNotFoundException (HTTP 404) on UpdateSlackChannelConfiguration and does not order them; smithy_query operation=UpdateSlackChannelConfiguration: teamId/channelId @required, @length 1-256, @pattern ^\S+$; errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ValidationException 400). The recording shows real AWS answering ResourceNotFoundException for a well-formed pair that has no Slack channel configuration, even when no Slack workspace has been added for that teamId. Message template: fixed text "Slack channel configuration for team " + <teamId from the request> + " and channel " + <channelId from the request> + " not found".

Emulator: answers ConflictException (HTTP 409) with "Workspace installation not found for account <accountId> and team <teamId>" (replay: "... for account 000000000000 and team T5B2E89428B"; account/team are per-run values — the code and the message class are the divergence). The modelled ResourceNotFoundException is unreachable for this input.

Why: an update-or-create client branches on the 404 to fall back to CreateSlackChannelConfiguration; against the emulator it instead sees a 409 conflict, which its retry/alarm policy treats as a transient account-setup problem, so the fallback never runs. The recorded message text is also lost. Note the check's distinguishing control still passes — a teamId of "   " is correctly refused ValidationException "1 validation error detected: Value '   ' at 'teamId' failed to satisfy constraint: Member must satisfy regular expression pattern: \\S+" — so this is specifically the resource-vs-conflict ordering, not a blanket wrong code.

Fix: the update handler's refusal ordering — resolve the (teamId, channelId) configuration first and return the modelled ResourceNotFoundException with the configuration-not-found sentence; the unregistered-workspace ConflictException must not pre-empt it on this operation.

Traces: support-app.update-slack-channel-configuration-no-workspace-not-found. Code citations: services/service-com-amazonaws-supportapp-supportapp/src/ops/update_slack_channel_configuration.rs:285-304 (unregistered_workspace_conflict -> ConflictException) evaluated before :306-326 (channel_configuration -> ResourceNotFoundException).

## Evidence
Failing check support-app.update-slack-channel-configuration-no-workspace-not-found.

Expected (recorded AWS): ClientError with Error.Code == "ResourceNotFoundException" (HTTP 404) and Error.Message == "Slack channel configuration for team {teamId} and channel {channelId} not found".

Actual (emulator): ClientError with Error.Code == "ConflictException" (HTTP 409), Error.Message == "Workspace installation not found for account 000000000000 and team T5B2E89428B".

Assertion text from the replay:
  check_support_app_update_slack_channel_configuration_no_workspace_not_found.py, line 50, in run
  assert code == "ResourceNotFoundException", f"unexpected code: {code}: {message}"
  AssertionError: unexpected code: ConflictException: Workspace installation not found for account 000000000000 and team T5B2E89428B

Passing control in the same check (shows the divergence is the ordering, not a constant code): teamId="   " is refused ValidationException "1 validation error detected: Value '   ' at 'teamId' failed to satisfy constraint: Member must satisfy regular expression pattern: \\S+".

Message anatomy — fixed text: "Slack channel configuration for team ", " and channel ", " not found"; variable parts: the request's teamId and channelId.

Source: services/service-com-amazonaws-supportapp-supportapp/src/ops/update_slack_channel_configuration.rs:297-304 returns ConflictException from store.unregistered_workspace_conflict(&input.team_id) before the lookup at :314.

## Steps to Reproduce
1. Boot the emulator and point a botocore support-app client at it with credentials the IAM gate allows.
2. Add no Slack workspace (empty workspace registry for the account).
3. Call UpdateSlackChannelConfiguration (POST /control/update-slack-channel-configuration) with teamId="T0123456789", channelId="C0123456789", notifyOnCaseSeverity="none" — a well-formed pair with no stored configuration.
4. Observe HTTP 409 ConflictException "Workspace installation not found for account <account> and team <teamId>".
5. Real AWS answers HTTP 404 ResourceNotFoundException "Slack channel configuration for team <teamId> and channel <channelId> not found".
6. Contrast with teamId="   " on the same call, which correctly answers ValidationException — the two inputs must not collapse onto one error class, and the missing-resource case must be the 404.
