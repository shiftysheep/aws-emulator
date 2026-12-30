Issue-Source: trace-sweep-divergence
Issue-Trace: appintegrations-application-subscriptions-bound
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appintegrations-application-subscriptions-bound
Issue-Shape-Id: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Key: app-integrations|CreateApplication|4xx->4xx|$.message
Issue-Key: app-integrations|CreateApplication|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: app-integrations|GetApplication|2xx->2xx|$.CreatedTime
Issue-Key: app-integrations|GetApplication|2xx->2xx|$.LastModifiedTime
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Trace-Services: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: c0f12349bbe60972e6f11edc1335933b8a460486

# CreateApplication Subscriptions-bound refusal and GetApplication timestamp precision diverge from AWS

> _Note: this issue was identified against the code base at commit `c0f12349bbe60972e6f11edc1335933b8a460486`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
Replay of the wire fixture `appintegrations-application-subscriptions-bound` shows two unrelated-looking but co-located defects on the Application write/read pair: the refusal envelope for an over-long `Subscriptions` list, and the on-the-wire form of the Application timestamps. TWO causes.

Cause 1 of 2: the over-long `Subscriptions` list is refused with the wrong error type and the wrong message (step task#1, CreateApplication).
  AWS: the model bounds the member — `CreateApplication.Subscriptions` targets `SubscriptionList` (`@length min 0 max 50`, member `Subscription{Event required, Description}`), so a request carrying more than 50 subscriptions fails a MODELLED constraint, and AWS reports it through the standard constraint-validation envelope rather than through one of the operation's business errors (`DuplicateResourceException` 409, `ResourceQuotaExceededException` 429, `UnsupportedOperationException` 400). The recording shows HTTP 400 with the lowercase `message` key and the frame "1 validation error detected: Value '<the submitted list>' at 'subscriptions' failed to satisfy constraint: <the constraint sentence>", where the submitted list is rendered as the service's structure form — `[Subscription(event=<Event>, description=<Description>), Subscription(event=…, description=…), …]` — and the member name is the wire member `subscriptions`. Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: "; variable parts: the rendered list (from the request), the member name, and the bound (from the model's `@length max 50`). The recording also pins a specific `x-amzn-errortype` for this envelope, which is NOT the one this emulator sends. Hypothesis: the recorded type is the generic `ValidationException` the constraint layer raises, distinct from any error this operation models — the recording is the authority, so copy the header it carries verbatim.
  Emulator: answers HTTP 400 (status agrees) but with a DIFFERENT `x-amzn-errortype` header and a different `$.message` body than the recorded validation envelope; both keys are reported diverged for this step.
  Why: SDKs dispatch on `x-amzn-errortype`, so a client that catches AWS's constraint-validation exception does not catch this one at all — it surfaces as an unmodelled/unknown error — and any message-based assertion on the "1 validation error detected … at 'subscriptions' …" frame fails even though the request was rejected for exactly the right reason.
  Fix: the shared request-validation layer's constraint reporting for `CreateApplication` (the `@length` check on `SubscriptionList` and the error type/wording it maps to), not the handler's business rules.
  Traces: appintegrations-application-subscriptions-bound#task#1 (status 400 on both sides; `$.message` and `$headers.x-amzn-errortype` diverge).

Cause 2 of 2: `GetApplication` serializes `CreatedTime`/`LastModifiedTime` with sub-second float precision (step task#3, GetApplication).
  AWS: `GetApplicationResponse.CreatedTime` and `.LastModifiedTime` target `com.amazonaws.appintegrations#Timestamp` with NO `@timestampFormat`, and the service is `restJson1`, so both serialize as the protocol default epoch-seconds number. The recording does not assert the instants themselves (it asserts their SHAPE — the fixture marks them `<shaped-not-asserted>`), and the shape it recorded is the whole-second epoch number AWS emits for a resource's creation and last-modification time.
  Emulator: emits a full-precision float carrying the host clock's sub-second fraction (e.g. `1798584385.9020717`) for both members, which fails the recorded shape. The records hold `SystemTime` values taken from `SystemTime::now()` (src/state.rs:703-704 `ApplicationRecord::created_time` / `last_modified_time`, written at create and moved by the tag/update paths, e.g. src/state.rs:1768), and the response conversion passes the raw instant through instead of truncating it to whole epoch seconds.
  Why: clients and fixtures that parse these numbers as an integer epoch (or compare them for equality across a create/read round-trip) see a value AWS never emits; the fractional component is emulator-clock noise, not data the service reports.
  Fix: the record-to-response conversion / timestamp serializer for the Application reads (`GetApplication`, and any other output carrying these members) — truncate to whole epoch seconds at the serialization boundary, not per-handler.
  Traces: appintegrations-application-subscriptions-bound#task#3 (`$.CreatedTime` and `$.LastModifiedTime` shape mismatch, status 200 on both sides).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (10 fixtures, 76 steps, 7 mismatched):

1) fixture `appintegrations-application-subscriptions-bound` step `task#1` (CreateApplication) — verdict mismatch, expected_status 400, actual_status 400.
   divergence_key: service=app-integrations|CreateApplication|status=400->400|keys=$.message,$headers.x-amzn-errortype
   expected `$.message` (as recorded, elided mid-list by the reporter): "1 validation error detected: Value '[Subscription(event=sim2real.probe::evt00, description=entry 0), Subscription(event=sim2real.probe::evt01, description=entry 1), … Subscription(event=sim2real.probe::evt29, descripti…" — i.e. the submitted `Subscriptions` list rendered as `Subscription(event=…, description=…)` entries, followed by the "at 'subscriptions' failed to satisfy constraint: …" tail for the `@length max 50` bound.
   actual: a different `$.message` and a different `x-amzn-errortype` header (both keys reported diverged).

2) fixture `appintegrations-application-subscriptions-bound` step `task#3` (GetApplication) — verdict mismatch, status 200 on both sides.
   divergence_key: service=app-integrations|GetApplication|status=200->200|keys=$.CreatedTime,$.LastModifiedTime
   detail: `$.CreatedTime`: value_mismatch (expected '<shaped-not-asserted>', got 1798584385.9020717); `$.LastModifiedTime`: value_mismatch (expected '<shaped-not-asserted>', got 1798584385.9020717).

Model facts used: smithy_query(query="operation", operation="CreateApplication,GetApplication") — `CreateApplication.Subscriptions` -> `SubscriptionList` @length 0..50; modelled errors are `DuplicateResourceException` (409), `ResourceQuotaExceededException` (429), `UnsupportedOperationException` (400), plus the common `AccessDeniedException`/`InternalServiceError`/`InvalidRequestException`/`ThrottlingException`; `GetApplicationResponse.CreatedTime`/`.LastModifiedTime` -> `Timestamp`. smithy_query(query="shape", shape="SubscriptionList,Subscription,Timestamp") — list bound 0..50, member structure `Subscription{Event (required, pattern ^[a-zA-Z0-9\\/\\._\\-]+::[a-zA-Z0-9\\/\\._\\-]+(?:\\*)?$), Description}`; `Timestamp` carries no `@timestampFormat`, and the service protocol is `restJson1` (smithy_query query="service_info": protocols [restJson1], endpointPrefix `app-integrations`).

Code: src/state.rs:703-704 (`ApplicationRecord::created_time` / `last_modified_time` held as `SystemTime`), src/state.rs:1768 (`SystemTime::now()` written into those fields).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Cause 1: POST /applications with a valid `Name`, `Namespace` and `ApplicationSourceConfig` and a `Subscriptions` list of more than 50 entries (e.g. 51 entries of the form {"Event":"sim2real.probe::evtNN","Description":"entry NN"}). Observe HTTP 400 whose `x-amzn-errortype` and body message differ from AWS's constraint-validation envelope "1 validation error detected: Value '[Subscription(event=…, description=…), …]' at 'subscriptions' failed to satisfy constraint: …".
3. Cause 2: POST /applications with a legal request, then GET /applications/{Arn} and read `CreatedTime` / `LastModifiedTime`. Observe a float with a sub-second fraction (e.g. 1798584385.9020717); AWS reports whole epoch seconds for both members.
4. Re-replay fixture `appintegrations-application-subscriptions-bound` steps task#1 and task#3 to confirm both causes are closed.
