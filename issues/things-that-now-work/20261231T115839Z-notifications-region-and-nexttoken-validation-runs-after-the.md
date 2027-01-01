Issue-Source: trace-sweep-divergence
Issue-Trace: notifications-create-event-rule-region-length-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: notifications-create-event-rule-region-length-bounds notifications-deregister-notification-hub-region-length-bounds notifications-deregister-notification-hub-region-pattern-rejected notifications-list-channels-next-token-length-bound notifications-list-channels-next-token-pattern
Issue-Shape-Id: com.amazonaws.notifications#Notifications
Issue-Key: notifications|CreateEventRule|4xx->4xx|$.message
Issue-Key: notifications|DeregisterNotificationHub|4xx->4xx|$.message
Issue-Key: notifications|ListChannels|4xx->4xx|$.message
Issue-Related: 20261230T075923Z-notifications-inputs-aws-refuses-are-accepted-or-refused.md
Issue-Finder-Service: com.amazonaws.notifications#Notifications
Issue-Trace-Services: com.amazonaws.notifications#Notifications
Issue-Commit: 2d799935ba3d9c50608b7698ca524422c4216314

# notifications: region and nextToken validation runs after the resource lookup, so AWS's 400 ValidationException is answered as 404 ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `2d799935ba3d9c50608b7698ca524422c4216314`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventRule, DeregisterNotificationHub, ListChannels

## Description
Three net-new causes in the User Notifications (notifications) emulator, all of one shape: a request member that AWS rejects in input validation BEFORE any state is consulted is never examined at all, so the request falls through to the state lookup and is refused as a missing resource (404 ResourceNotFoundException) instead of a 400 ValidationException. The modelled ValidationException.reason / ValidationException.fieldList members are consequently never populated on these paths.

Related open issue (does NOT cover these): 20261230T075923Z-notifications-inputs-aws-refuses-are-accepted-or-refused.md describes the same family, but its replay pointer binds only the CreateNotificationConfiguration tag-key cluster and the GetManagedNotificationEvent cluster (its Issue-Trace-Ids list bare fixture ids with no `#step`, so these three clusters are not marked OWNED by it and would never be re-replayed under it). They are therefore filed here in their own right, each with a fixture#step binding.

Cause 1 of 3: CreateEventRule never refuses a region that is shape-valid but is not a region of the partition.
AWS: Smithy: CreateEventRule.regions is @required, targets Regions (@length min 1) whose member targets Region (@length 2..25, @pattern ^([a-z]{1,4})-([a-z]{1,15}-)+([0-9])$); errors include ValidationException @httpError 400 and ResourceNotFoundException @httpError 404; ValidationException carries `message` (@required), `reason` (ValidationExceptionReason: fieldValidationFailed|other) and `fieldList` (ValidationExceptionField{name,message}). The partition rule itself is recorded behavior only: a region string that satisfies the pattern but names no region of the partition is refused BEFORE notificationConfigurationArn is resolved, with HTTP 400 ValidationException, reason = `fieldValidationFailed`, fieldList = [{name: `regions`, message: `<the rejected region list, as submitted>`}] and the message `Regions '<the rejected region list>' are not supported in the <partition> partition`. Fixed text: `Regions '`, `' are not supported in the `, ` partition`. Variable parts: the offending region list exactly as submitted, and the endpoint's partition (`aws` in the recording).
Emulator: HTTP 404 with x-amzn-errortype: ResourceNotFoundException and the message `notification configuration with arn <arn> not found`; `reason` and `fieldList` are absent. The region is never inspected; the handler goes straight to the configuration lookup.
Why: a caller that mistypes a region is told its notification configuration does not exist, so it will re-create or re-resolve the configuration instead of correcting the region, and clients that read ValidationException.fieldList to point at the offending member get nothing on this operation.
Fix: input validation in the CreateEventRule handler — validate each member of `regions` against the partition and emit the ValidationException (with reason/fieldList populated) before the notificationConfigurationArn lookup.
Traces: notifications-create-event-rule-region-length-bounds#task#3.

Cause 2 of 3: DeregisterNotificationHub never refuses a region that is not in the partition.
AWS: Smithy: DeregisterNotificationHub.notificationHubRegion is @required @httpLabel on DELETE /notification-hubs/{notificationHubRegion}, targets Region (@length 2..25, @pattern ^([a-z]{1,4})-([a-z]{1,15}-)+([0-9])$); errors include ValidationException @httpError 400 and ResourceNotFoundException @httpError 404. Partition rule recorded behavior only: a shape-valid region naming no region of the partition is refused with HTTP 400 ValidationException, reason = `fieldValidationFailed`, fieldList = [{name: `region`, message: `<the region>`}] and the message `Region '<region>' is not supported in the <partition> partition`. Fixed text: `Region '`, `' is not supported in the `, ` partition`; variable parts: the submitted region and the endpoint's partition.
Emulator: HTTP 404 with x-amzn-errortype: ResourceNotFoundException and the message `notification hub with region <region> not found`, with no reason/fieldList.
Why: the deregistration path cannot distinguish "that region is not a region" from "no hub is registered there"; a client retrying on not-found (treating it as already deregistered) silently accepts a typo'd region as success.
Fix: input validation in the DeregisterNotificationHub handler, ordered before the notification-hub lookup, plus ValidationException reason/fieldList population.
Traces: notifications-deregister-notification-hub-region-length-bounds#task#1 (cluster also covers notifications-deregister-notification-hub-region-pattern-rejected#task#4).

Cause 3 of 3: ListChannels resolves notificationConfigurationArn before it validates nextToken, and never validates the token at all.
AWS: Smithy: ListChannels is @paginated (inputToken/outputToken nextToken, pageSize maxResults, items channels) on GET /channels; nextToken is @httpQuery nextToken targeting NextToken (@length 1..4096, @pattern ^[\w+-/=]+$); errors include ValidationException @httpError 400 and ResourceNotFoundException @httpError 404. Recorded behavior only for the rule: a nextToken that satisfies the shape but was not issued by this listing is refused with HTTP 400 ValidationException and the message `Invalid nextToken` — entirely fixed text, with the submitted token NOT echoed — and that refusal precedes any resolution of notificationConfigurationArn.
Emulator: HTTP 404 with x-amzn-errortype: ResourceNotFoundException and the message `notification configuration with arn <arn> not found`; the token is never decoded.
Why: a client paging a listing cannot tell a stale or garbled page token (restart the listing) from a deleted configuration (abandon it), so it branches or retries on the wrong error class.
Note: the open behavioral issue 20261229T165400Z-notifications-3-causes-resource-scoped-iam-denials-answer.md covers the unissued-token WORDING for ListNotificationConfigurations / ListManagedNotificationConfigurations and carries only behavioral check ids; this is a different operation and a different fault (no token validation at all, ordered after the ARN lookup) and is not marked OWNED by it.
Fix: the ListChannels handler — decode and validate nextToken, emitting the `Invalid nextToken` ValidationException, before the configuration lookup.
Traces: notifications-list-channels-next-token-length-bound#task#2 (cluster also covers notifications-list-channels-next-token-pattern#task#3 and #task#4).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (emulator_up=true, 149 steps, 111 passed, score 74.5%); these three clusters are verdict=mismatch on service=notifications, with no stub_path and no owned_by.

Cause 1 — notifications-create-event-rule-region-length-bounds#task#3 (CreateEventRule): status expected 400, got 404; $.message value_mismatch (expected "Regions '[abcd-efghijklmnopqrs-tu-1]' are not supported in the aws partition", got 'notification configuration with arn arn:aws:notifications::000000000000:configuration/<id> not found'); $.reason missing (expected 'fieldValidationFailed'); $.fieldList missing (expected [{'name': 'regions', 'message': '[abcd-efghijklmnopqrs-tu-1]'}]); $headers.x-amzn-errortype shape_mismatch, got 'ResourceNotFoundException'. (The region string and configuration id above are this recording's values filling the message template, not requirements.)

Cause 2 — notifications-deregister-notification-hub-region-length-bounds#task#1 (DeregisterNotificationHub), cluster also covers notifications-deregister-notification-hub-region-pattern-rejected#task#4: status expected 400, got 404; $.message value_mismatch (expected "Region 'us-abcdefghijklmno-abcd-1' is not supported in the aws partition", got 'notification hub with region us-abcdefghijklmno-abcd-1 not found'); $.reason missing (expected 'fieldValidationFailed'); $.fieldList missing (expected [{'name': 'region', 'message': 'us-abcdefghijklmno-abcd-1'}]); $headers.x-amzn-errortype got 'ResourceNotFoundException'.

Cause 3 — notifications-list-channels-next-token-length-bound#task#2 (ListChannels), cluster also covers notifications-list-channels-next-token-pattern#task#3 and #task#4: status expected 400, got 404; $.message value_mismatch (expected 'Invalid nextToken', got 'notification configuration with arn arn:aws:notifications::000000000000:configuration/<id> not found'); $headers.x-amzn-errortype got 'ResourceNotFoundException'.

## Steps to Reproduce
Cause 1: create a notification configuration, then POST /event-rules for its arn with source=aws.<service>, a valid eventType and regions=["abcd-efghijklmnopqrs-tu-1"] (matches the Region pattern, names no region of the partition) — expect HTTP 400 ValidationException with reason=fieldValidationFailed, fieldList naming `regions`, and the message "Regions '[...]' are not supported in the aws partition"; observe HTTP 404 ResourceNotFoundException about the notification configuration. Repeat with a nonexistent configuration arn: the region refusal must still win.

Cause 2: DELETE /notification-hubs/us-abcdefghijklmno-abcd-1 (25 chars, pattern-valid, not a real region) — expect HTTP 400 ValidationException "Region 'us-abcdefghijklmno-abcd-1' is not supported in the aws partition" with reason=fieldValidationFailed and fieldList naming `region`; observe HTTP 404 'notification hub with region ... not found'. Same for a pattern-valid but non-partition region such as in notifications-deregister-notification-hub-region-pattern-rejected#task#4.

Cause 3: GET /channels?notificationConfigurationArn=<any configuration arn>&nextToken=<a token matching ^[\w+-/=]+$ that no ListChannels call issued, e.g. a 4096-char or arbitrary base64 string> — expect HTTP 400 ValidationException with the message 'Invalid nextToken' (token not echoed), regardless of whether the configuration exists; observe HTTP 404 ResourceNotFoundException naming the configuration arn.
