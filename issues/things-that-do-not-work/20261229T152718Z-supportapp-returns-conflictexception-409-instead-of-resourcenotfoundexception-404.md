Issue-Source: trace-sweep-divergence
Issue-Trace: support-app-delete-slack-channel-configuration-not-found
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: support-app-delete-slack-channel-configuration-not-found support-app-update-slack-channel-configuration-not-found
Issue-Shape-Id: com.amazonaws.supportapp#SupportApp
Issue-Key: supportapp|DeleteSlackChannelConfiguration|4xx->4xx|$.message
Issue-Key: supportapp|DeleteSlackChannelConfiguration|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: supportapp|DeleteSlackChannelConfiguration|4xx->4xx|status
Issue-Key: supportapp|UpdateSlackChannelConfiguration|4xx->4xx|$.message
Issue-Key: supportapp|UpdateSlackChannelConfiguration|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: supportapp|UpdateSlackChannelConfiguration|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.supportapp#SupportApp
Issue-Trace-Services: com.amazonaws.supportapp#SupportApp
Issue-Commit: 4febe03ecbc931b5bf734b1951e2efbdf29c822c

# supportapp returns ConflictException 409 instead of ResourceNotFoundException 404 for missing Slack channel configuration

> _Note: this issue was identified against the code base at commit `4febe03ecbc931b5bf734b1951e2efbdf29c822c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteSlackChannelConfiguration

## Description
The emulator's Slack-channel-configuration mutation handlers resolve the caller's Slack WORKSPACE installation before they look up the channel configuration, and when that lookup misses they fail the request as a workspace conflict. The result is that the ordinary "this channel configuration does not exist" path — the single most common client-visible error for these two operations — is reported with the wrong HTTP status, the wrong error code and a message about a different resource. 2 causes, one per affected operation; both share this handler-ordering fault.

Cause 1 of 2: DeleteSlackChannelConfiguration on a teamId/channelId pair that has no channel configuration (fixture support-app-delete-slack-channel-configuration-not-found, step task#1).
AWS: Smithy: DeleteSlackChannelConfiguration (POST /control/delete-slack-channel-configuration) models ResourceNotFoundException with httpError 404, documented as "The specified resource is missing or doesn't exist, such as an account alias, Slack channel configuration, or Slack workspace configuration." The recorded response is HTTP 404 with header x-amzn-errortype: ResourceNotFoundException and $.message "Slack channel configuration for team <teamId> and channel <channelId> not found". In that message the fixed text is "Slack channel configuration for team " / " and channel " / " not found"; the two variable parts are the teamId and channelId taken verbatim from the request (the recording's sim2real-probe-support-app-team-a48559b4 / sim2real-probe-support-app-channel-a48559b4 are just that run's values, not part of the requirement). ConflictException is also modeled (httpError 409) but its documentation scopes it to genuine conflicts — adding/updating/deleting a channel configuration before a Slack WORKSPACE has been added to the account, re-adding an existing configuration, deleting a live-chat channel — not to an absent channel configuration.
Emulator: returns HTTP 409 with x-amzn-errortype: ConflictException and $.message "Workspace installation not found for account <accountId> and team <teamId>".
Why: a client that branches on the modeled error — catching ResourceNotFoundException to treat the delete as idempotent/already-done, or checking for HTTP 404 — instead sees a 409 ConflictException. Most SDK retry and error-classification logic treats a conflict as a transient, retryable state collision, so callers will retry a request that can never succeed, and delete-if-exists flows surface a hard failure. The message also misdirects operators toward a nonexistent workspace-registration problem.
Fix: the DeleteSlackChannelConfiguration handler's lookup/validation ordering — it must resolve the channel configuration for (teamId, channelId) and raise ResourceNotFoundException (404) when it is absent, reserving ConflictException (409) for the conflict conditions the model documents; the not-found message must be rendered from the request's teamId and channelId.
Traces: support-app-delete-slack-channel-configuration-not-found#task#1.

Cause 2 of 2: UpdateSlackChannelConfiguration on a teamId/channelId pair that has no channel configuration (fixture support-app-update-slack-channel-configuration-not-found, step task#1).
AWS: Smithy: UpdateSlackChannelConfiguration (POST /control/update-slack-channel-configuration) models the same error set, including ResourceNotFoundException @httpError 404 and ConflictException @httpError 409. The recorded response is HTTP 404 with x-amzn-errortype: ResourceNotFoundException and $.message "Slack channel configuration for team <teamId> and channel <channelId> not found" — same template, same fixed text, with teamId and channelId taken from the request.
Emulator: returns HTTP 409 with x-amzn-errortype: ConflictException and $.message "Workspace installation not found for account <accountId> and team <teamId>".
Why: identical client impact — an update against a configuration that was never created, or was already deleted, is reported as a retryable conflict rather than a terminal 404, so reconcile loops that create-on-404 never create and callers retry indefinitely.
Fix: the UpdateSlackChannelConfiguration handler's lookup/validation ordering, the same correction as Cause 1; both handlers should share one channel-configuration resolution step that raises ResourceNotFoundException.
Traces: support-app-update-slack-channel-configuration-not-found#task#1.

No existing open issue covers either cause (no open supportapp issues are filed).

## Evidence
Cause 1 — DeleteSlackChannelConfiguration (fixture support-app-delete-slack-channel-configuration-not-found, step task#1):
  status: expected 404, got 409
  $headers.x-amzn-errortype: expected 'ResourceNotFoundException', got 'ConflictException'
  $.message: expected 'Slack channel configuration for team <teamId> and channel <channelId> not found' (recorded: '...team sim2real-probe-support-app-team-a48559b4 and channel sim2real-probe-support-app-channel-a48559b4 not found'), got 'Workspace installation not found for account 000000000000 and team sim2real-probe-support-app-team-a48559b4'

Cause 2 — UpdateSlackChannelConfiguration (fixture support-app-update-slack-channel-configuration-not-found, step task#1):
  status: expected 404, got 409
  $headers.x-amzn-errortype: expected 'ResourceNotFoundException', got 'ConflictException'
  $.message: expected 'Slack channel configuration for team <teamId> and channel <channelId> not found' (recorded: '...team sim2real-probe-support-app-team-69ff938a and channel sim2real-probe-support-app-channel-69ff938a not found'), got 'Workspace installation not found for account 000000000000 and team sim2real-probe-support-app-team-69ff938a'

Model evidence (services/service-com-amazonaws-supportapp-supportapp/smithy-model/com-amazonaws-supportapp-supportapp.json): both operations declare errors [AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ValidationException 400]; ResourceNotFoundException doc: "The specified resource is missing or doesn't exist, such as an account alias, Slack channel configuration, or Slack workspace configuration."; ConflictException doc enumerates only true conflicts (acting before a Slack workspace is added, re-adding an existing configuration, deleting a live-chat channel, organization-registration conflicts).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from the checkout.
2. Replay fixture support-app-delete-slack-channel-configuration-not-found, step task#1 — POST /control/delete-slack-channel-configuration with a teamId/channelId for which no Slack channel configuration exists. Observe HTTP 409 / x-amzn-errortype ConflictException / message 'Workspace installation not found for account ... and team ...' instead of HTTP 404 / ResourceNotFoundException / 'Slack channel configuration for team <teamId> and channel <channelId> not found'.
3. Replay fixture support-app-update-slack-channel-configuration-not-found, step task#1 — POST /control/update-slack-channel-configuration with the same kind of unknown teamId/channelId. Observe the identical 409/ConflictException divergence.
4. Or run replay_wire_corpus() for trace set simparity-wire-aws-v1 and inspect the two supportapp mismatch clusters.
