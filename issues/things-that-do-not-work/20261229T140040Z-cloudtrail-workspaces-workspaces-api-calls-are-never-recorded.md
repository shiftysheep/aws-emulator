Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__workspaces.create-ip-group-duplicate-name-rejected-and-recorded-with-error-code cloudtrail__workspaces.ip-group-rule-changes-and-delete-recorded-against-the-group-id
Issue-Key: cloudtrail__workspaces.create-ip-group-duplicate-name-rejected-and-recorded-with-error-code|run#13|AssertionError|raise AssertionError(
Issue-Key: cloudtrail__workspaces.ip-group-rule-changes-and-delete-recorded-against-the-group-id|run#16|AssertionError|raise AssertionError(f"event history records naming the group, per event: {counts!r}")
Issue-Finder-Service: com.amazonaws.workspaces#WorkspacesService
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.workspaces#WorkspacesService
Issue-Commit: 94dbd04fac4549311ed1db249de9cd50eeecff6c

# cloudtrail__workspaces: WorkSpaces API calls are never recorded in CloudTrail event history, so no IP-group call (accepted or refused) is auditable

> _Note: this issue was identified against the code base at commit `94dbd04fac4549311ed1db249de9cd50eeecff6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIpGroup

## Description
1 cause.

Cause 1 of 1: no workspaces.amazonaws.com management event ever reaches CloudTrail event history, for either an accepted or a refused WorkSpaces call.
AWS: every WorkSpaces control-plane call is a management event recorded in CloudTrail event history and returned by LookupEvents with LookupAttributes EventName=<operation>. Smithy: cloudtrail LookupEvents takes LookupAttributes (AttributeKey EventName) and returns Events whose CloudTrailEvent is the JSON record; workspaces CreateIpGroup/AuthorizeIpRules/RevokeIpRules/DeleteIpGroup are modelled write operations of the WorkspacesService (sdkId workspaces, eventSource workspaces.amazonaws.com). Recorded behavior: a record of an accepted CreateIpGroup carries eventSource 'workspaces.amazonaws.com', eventName 'CreateIpGroup', readOnly false, recipientAccountId = the calling account, requestParameters.groupName = the name sent and responseElements.groupId = the id returned; the record of the call refused because the name is taken carries the same source/name/readOnly/account, errorCode 'ResourceAlreadyExistsException' and NO responseElements (the error code is the modelled error's code; the group name and id are values from the request and from the service's state). AuthorizeIpRules, RevokeIpRules and DeleteIpGroup are likewise each recorded as a write naming requestParameters.groupId = the group id sent, with errorCode absent, and the rule-mutating records carry requestParameters.userRules holding only the rule the request sent (not the untouched rules already on the group).
Emulator: LookupEvents returns nothing for any of these. The duplicate-name check polls event history to its deadline and reports 'event history held 0 accepted and 0 refused CreateIpGroup record(s) for the group name'; the rule-change check reports 'event history records naming the group, per event: {\'AuthorizeIpRules\': 0, \'RevokeIpRules\': 0, \'DeleteIpGroup\': 0}'. Both WorkSpaces call sequences themselves succeeded (the duplicate create was refused with the right code and message, the rules settled, the group was deleted), so only the audit trail is missing.
Why: a client that audits WorkSpaces administration — who created or deleted an IP access control group, which CIDR was authorized or revoked, which calls were refused and with what errorCode — sees an empty event history and concludes nothing happened. Compliance tooling, change-attribution and alerting built on LookupEvents by EventName are silently dead against the emulator, and a refused call is indistinguishable from a call never made.
Fix: the WorkSpaces service's request pipeline must emit a management event per call into the shared CloudTrail event-history store (the same ingest path other services' audited operations use), carrying eventSource, eventName, readOnly=false, recipientAccountId, requestParameters from the request, responseElements from a success and errorCode/errorMessage from a refusal; and CloudTrail's LookupEvents must return those records for an EventName lookup.
Traces: cloudtrail__workspaces.create-ip-group-duplicate-name-rejected-and-recorded-with-error-code, cloudtrail__workspaces.ip-group-rule-changes-and-delete-recorded-against-the-group-id

## Evidence
cloudtrail__workspaces.create-ip-group-duplicate-name-rejected-and-recorded-with-error-code — expected event history to hold one accepted CreateIpGroup record (responseElements.groupId = the returned id) and one refused record (errorCode 'ResourceAlreadyExistsException', no responseElements), both with eventSource 'workspaces.amazonaws.com', eventName 'CreateIpGroup', readOnly false, recipientAccountId = the caller's account; got AssertionError: 'event history held 0 accepted and 0 refused CreateIpGroup record(s) for the group name'.
cloudtrail__workspaces.ip-group-rule-changes-and-delete-recorded-against-the-group-id — expected one or more records per event naming requestParameters.groupId; got AssertionError: "event history records naming the group, per event: {'AuthorizeIpRules': 0, 'RevokeIpRules': 0, 'DeleteIpGroup': 0}".

## Steps to Reproduce
1. CreateIpGroup with a fresh group name; note the returned GroupId.
2. Call CreateIpGroup again with the SAME name — it is correctly refused ResourceAlreadyExistsException.
3. Poll cloudtrail LookupEvents with LookupAttributes [{AttributeKey: EventName, AttributeValue: CreateIpGroup}] and StartTime a few minutes back — expect an accepted and a refused record naming the group; observe no events at all.
4. On a group, call AuthorizeIpRules, then RevokeIpRules, then DeleteIpGroup, and poll LookupEvents for each EventName — expect one write record each naming requestParameters.groupId; observe zero.
