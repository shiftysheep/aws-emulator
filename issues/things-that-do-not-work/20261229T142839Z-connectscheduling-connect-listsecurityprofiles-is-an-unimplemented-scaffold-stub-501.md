Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connectscheduling.time-off-on-unscheduled-instance-rejected-like-absent-instance
Issue-Shape-Id: com.amazonaws.connectscheduling#AmazonConnectScheduling
Issue-Key: connectscheduling|ListSecurityProfiles|NotImplemented
Issue-Finder-Service: com.amazonaws.connectscheduling#AmazonConnectScheduling
Issue-Trace-Services: com.amazonaws.connectscheduling#AmazonConnectScheduling
Issue-Commit: 211a6fe179b06df9efcc60435564116012632338

# connect ListSecurityProfiles is an unimplemented scaffold stub (501 NotImplemented), blocking every Connect-Scheduling time-off rejection check

> _Note: this issue was identified against the code base at commit `211a6fe179b06df9efcc60435564116012632338`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSecurityProfiles

## Description
Cause 1 of 1: `connect.ListSecurityProfiles` is still a scaffold stub and answers HTTP 501 `NotImplemented`, so no caller can enumerate an instance's security profiles — and the Connect-Scheduling time-off check that must create an agent on a freshly created instance cannot get past its setup.

AWS: Smithy `com.amazonaws.connect#ListSecurityProfiles` — `GET /security-profiles-summary/{InstanceId}`, success 200, input `InstanceId` (@required, @length 1..100, @httpLabel), `MaxResults` (@range 1..1000, @httpQuery maxResults), `NextToken` (@httpQuery nextToken); output `SecurityProfileSummaryList` + `NextToken`; @paginated(inputToken: NextToken, outputToken: NextToken, items: SecurityProfileSummaryList, pageSize: MaxResults). Modeled errors are only `InternalServiceException` (500), `InvalidParameterException` (400), `InvalidRequestException` (400), `ResourceNotFoundException` (404) and `ThrottlingException` (429) — `NotImplemented` is not one of them, and 501 is not a status this operation can return. The model documents the operation as "Provides summary information about the security profiles for the specified Connect Customer instance." Recorded behavior only, for the content: a CONNECT_MANAGED instance that has settled to ACTIVE answers 200 with a summary list that contains exactly one entry whose `Name` is `Agent` (the default profile set a new instance is provisioned with); each summary carries that profile's `Id`, `Arn` and `Name`.

Emulator: the call is refused with HTTP 501 and `botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListSecurityProfiles operation: operation ListSecurityProfiles is scaffolded but not implemented in this emulator`. The handler body is the generator's placeholder — it binds input/ctx/engine and immediately returns `Scaffolded::not_implemented("ListSecurityProfiles")`, so no instance is ever looked up and neither the ResourceNotFoundException path (unknown/deleted `InstanceId`) nor the pagination contract exists.

Why: a client cannot discover the `Agent` security-profile id a new instance is provisioned with, so it cannot call `CreateUser` (whose `SecurityProfileIds` is required), and any workflow that provisions an agent on an emulated instance is dead on arrival. The error class is also wrong for a client: 501 `NotImplemented` is not in this operation's modeled error set, so SDK retry/branching logic that expects `ResourceNotFoundException` for an absent instance or `InvalidParameterException` for a bad `MaxResults` never sees them. Downstream, the whole Connect-Scheduling negative-class contract (every time-off call on an ACTIVE-but-unscheduled instance refusing with 403 `AccessDeniedException` / "Caller is not authorized to access the requested instance.", and field validation answering 400 `ValidationException` first) is unverifiable because the check cannot build its fixture.

Fix: implement the operation's handler — it is the only file for it — so that it reads the instance from this service's state, refuses an unknown or deleted `InstanceId` with the modeled `ResourceNotFoundException` (404), returns the instance's provisioned default security profiles (including the `Agent` profile) as `SecurityProfileSummaryList` with `Id`/`Arn`/`Name` populated, and honours the modeled `MaxResults`/`NextToken` pagination; then remove the scaffold `NotImplemented` return for this operation.

Traces: see trace_ids — the single failing check wedged on this stub.

## Evidence
Expected (AWS): `ListSecurityProfiles(InstanceId=<new ACTIVE CONNECT_MANAGED instance>)` → HTTP 200, body `{"SecurityProfileSummaryList": [{"Id": <uuid>, "Arn": <arn:aws:connect:<region>:<account>:instance/<instance-id>/security-profile/<id>>, "Name": "Agent"}, ...]}` (the probe filters that list for `Name == "Agent"` and requires exactly one). Unknown instance → 404 `ResourceNotFoundException`.

Actual (emulator): HTTP 501, error code `NotImplemented`, message `operation ListSecurityProfiles is scaffolded but not implemented in this emulator`. In that message, "operation " / " is scaffolded but not implemented in this emulator" is the emulator's own fixed text and `ListSecurityProfiles` the only request-derived part — neither the code nor the status is in the operation's modeled error set.

Replay excerpt:
```
File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListSecurityProfiles operation: operation ListSecurityProfiles is scaffolded but not implemented in this emulator
```

Source: `services/service-com-amazonaws-connect-amazonconnectservice/src/ops/list_security_profiles.rs` line 4 carries the `//! SCAFFOLDED, NOT IMPLEMENTED:` marker and line 172 is `Err(crate::scaffolded::Scaffolded::not_implemented("ListSecurityProfiles"))`; the 501 rendering lives in `services/service-com-amazonaws-connect-amazonconnectservice/src/scaffolded.rs`. Model: `services/service-com-amazonaws-connect-amazonconnectservice/smithy-model/com-amazonaws-connect-amazonconnectservice.json`.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. `connect.create_instance(IdentityManagementType="CONNECT_MANAGED", InstanceAlias=<unique alias>, InboundCallsEnabled=False, OutboundCallsEnabled=False)` and poll `connect.describe_instance(InstanceId=<Id>)` until `Instance.InstanceStatus == "ACTIVE"`.
3. Call `connect.get_paginator("list_security_profiles").paginate(InstanceId=<Id>)` and read a page.
4. Observed: HTTP 501 `NotImplemented` — "operation ListSecurityProfiles is scaffolded but not implemented in this emulator". Expected: HTTP 200 with `SecurityProfileSummaryList` containing the instance's default profiles, exactly one of which is named `Agent`.
5. Also call it with an `InstanceId` that was never created, and with `MaxResults=0`: expected 404 `ResourceNotFoundException` and 400 `InvalidParameterException` respectively; both currently answer 501.
6. Equivalent end-to-end: replay `connectscheduling.time-off-on-unscheduled-instance-rejected-like-absent-instance`.
