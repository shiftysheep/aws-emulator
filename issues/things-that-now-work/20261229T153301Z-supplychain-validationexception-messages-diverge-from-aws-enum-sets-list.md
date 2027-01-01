Issue-Source: trace-sweep-divergence
Issue-Trace: supplychain-data-integration-event-validation
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: supplychain-data-integration-event-validation supplychain-instance-request-validation supplychain-list-page-size-bounds
Issue-Shape-Id: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Key: supplychain|ListDataIntegrationEvents|4xx->4xx|$.message
Issue-Key: supplychain|SendDataIntegrationEvent|4xx->4xx|$.message
Issue-Key: supplychain|ListInstances|4xx->4xx|$.message
Issue-Key: supplychain|ListDataIntegrationFlows|4xx->4xx|$.message
Issue-Key: supplychain|ListDataIntegrationFlows|4xx->4xx|$.Message
Issue-Key: supplychain|ListDataIntegrationFlows|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: supplychain|ListDataIntegrationFlows|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Trace-Services: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 4febe03ecbc931b5bf734b1951e2efbdf29c822c

# ValidationException messages diverge from AWS: enum sets, list-member paths and maxResults bounds

> _Note: this issue was identified against the code base at commit `4febe03ecbc931b5bf734b1951e2efbdf29c822c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDataIntegrationEvents

## Description
Five separate causes in the supplychain request-validation layer. All of them are about how an input constraint is CHECKED and how the resulting ValidationException message is RENDERED, so they share one fault and one fix site, but a fixer must close all five before submitting.

Cause 1 of 5 — ListDataIntegrationEvents: enum value set is listed in the wrong order (fixture supplychain-data-integration-event-validation, step task#3).
AWS: an `eventType` query value outside DataIntegrationEventType is rejected with HTTP 400, x-amzn-errortype ValidationException, and message "1 validation error detected: Value at 'eventType' failed to satisfy constraint: Member must satisfy enum value set: [<members>]". Fixed text: everything outside the brackets, plus the member path 'eventType' taken from the request. Variable part: none from the request — <members> is a service constant. Recorded behavior only for the ORDER of <members>: the real service enumerates them as [scn.data.dataset, scn.data.processheader, scn.data.inboundorder, scn.data.supplyplan, scn.data.processoperation, scn.data.shipment, scn.data.forecast, scn.data.shipmentstop, scn.data.processproduct, scn.data.inboundorderlineschedule, scn.data.reservation, scn.data.inventorylevel, scn.data.inboundorderline, scn.data.shipmentstoporder, scn.data.outboundshipment, scn.data.outboundorderline], which is NOT the order the published model declares (Smithy: DataIntegrationEventType enum values, in declaration order, are scn.data.forecast, scn.data.inventorylevel, scn.data.inboundorder, scn.data.inboundorderline, scn.data.inboundorderlineschedule, scn.data.outboundorderline, scn.data.outboundshipment, scn.data.processheader, scn.data.processoperation, scn.data.processproduct, scn.data.reservation, scn.data.shipment, scn.data.shipmentstop, scn.data.shipmentstoporder, scn.data.supplyplan, scn.data.dataset).
Emulator: status 400 and the fixed text are right, but it lists the members in model-declaration order.
Why: a client (or a test fixture, or a support tool) that matches on the enum-set text of the validation message does not recognise the emulator's message, and anyone reading it to learn the accepted values is shown a different ordering than production, which makes recorded-vs-replayed comparison of this error class impossible.
Fix: the enum-member branch of the ValidationException message builder shared by the supplychain request-validation layer — it must emit the service's own enumeration order for DataIntegrationEventType, not the model's.

Cause 2 of 5 — SendDataIntegrationEvent: same enum-set ordering defect on the request BODY member (fixture supplychain-data-integration-event-validation, step task#7).
AWS: a body `eventType` outside DataIntegrationEventType is rejected with 400 ValidationException and exactly the same message as Cause 1, including the same member ordering (Smithy: SendDataIntegrationEvent.eventType is required, target DataIntegrationEventType; modeled error ValidationException httpError 400).
Emulator: 400 with the member list in model-declaration order.
Why: same as Cause 1, and it confirms the ordering is produced by one shared builder rather than by one operation — so a per-operation patch would leave the other sites wrong.
Fix: same shared enum-member message builder; both the query-bound and body-bound validation paths must route through it.

Cause 3 of 5 — ListInstances: list-member constraint violations report a per-element path and an enum set missing a member (fixture supplychain-instance-request-validation, step task#6).
AWS: an invalid element of the `instanceStateFilter` list is rejected with 400 ValidationException and message "1 validation error detected: Value at 'instanceStateFilter' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [Active, Deleting, DeleteFailed, Inactive, Initializing, Deleted, CreateFailed]]". Fixed text: the whole template, including the nested "Member must satisfy constraint: [...]" wrapper that AWS uses for a CONSTRAINT ON A LIST'S MEMBERS. Variable part: the member path, which names the LIST ('instanceStateFilter') and never an element index. Recorded behavior only for the value set: the service accepts and advertises an `Inactive` state that the published model omits (Smithy: InstanceState enum values are Initializing, Active, CreateFailed, DeleteFailed, Deleting, Deleted — six values, no Inactive; InstanceStateList @length min 0 max 6).
Emulator: 400, but the message is "1 validation error detected: Value at 'instanceStateFilter.1.member' failed to satisfy constraint: Member must satisfy enum value set: [Initializing, Active, CreateFailed, DeleteFailed, Deleting, Deleted]" — it (a) addresses the offending element by index with a synthesised '.<index>.member' path instead of naming the list, (b) drops the nested list-member constraint wrapper, and (c) omits Inactive.
Why: a client parsing the member path to highlight the offending field gets a path that no AWS response ever contains, and a client that legitimately filters on `Inactive` is told that value does not exist. The index in the emulator's path is also request-derived noise AWS never emits.
Fix: the list-member branch of the same ValidationException message builder (emit the list's own path wrapped in "Member must satisfy constraint: [...]"), plus the InstanceState value set used for ListInstances filter validation, which must include Inactive in the service's order.

Cause 4 of 5 — ListDataIntegrationFlows: maxResults lower bound is off by one (fixture supplychain-list-page-size-bounds, step task#2).
AWS: `maxResults` below the modeled minimum is rejected with 400 ValidationException and message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 0". Fixed text: the whole template; variable parts: the member path 'maxResults' and the limit, which is the member's modeled minimum (Smithy: ListDataIntegrationFlows.maxResults target DataIntegrationFlowMaxResults, @range min 0 max 20, default 10 — so the limit quoted is 0).
Emulator: 400 with the same template but the limit rendered as 1: "...Member must have value greater than or equal to 1".
Why: the emulator is enforcing a range the service does not have. maxResults=0 is a legal request against AWS, and against the emulator it is a 400 — so a paginating client that passes 0 is broken by the emulator only, and every client is shown a lower bound that contradicts the model.
Fix: the maxResults range check and its message in the ListDataIntegrationFlows input validation — take both bounds from the member's modeled @range instead of a hard-coded 1.

Cause 5 of 5 — ListDataIntegrationFlows: maxResults upper bound rejects a value AWS accepts, pre-empting the authorization result (fixture supplychain-list-page-size-bounds, step task#3).
AWS: for this request the service does NOT raise a maxResults range error at all; it reaches the instance-ownership check and answers HTTP 403 AccessDeniedException with message "Authorization Failed (Public). The instanceId <instanceId> does not exist, or does not belong to the account <accountId>" — fixed text as quoted, with the instanceId taken from the request path and the account id from the caller's credentials (Smithy: ListDataIntegrationFlows models AccessDeniedException httpError 403 and ValidationException httpError 400; maxResults @range min 0 max 20).
Emulator: HTTP 400 with x-amzn-errortype ValidationException and message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 20" — it rejects at the top of the range a value the service accepts. Hypothesis: the upper-bound comparison is exclusive (value >= max fails) while the message is formatted with the modeled max, which is the same off-by-one seen on the lower bound in Cause 4.
Why: a client sending the largest page size the model permits gets a 400 from the emulator where AWS would have returned the real outcome of the call, so legal maximum-page-size pagination is unusable and a genuine authorization failure is masked behind a bogus validation error.
Fix: the same maxResults range check in the ListDataIntegrationFlows input validation — the modeled max must be inclusive; see also the status/precedence defects filed as the companion instance-ownership bundle for this service.

## Evidence
Replay of trace set simparity-wire-aws-v1 (16 fixtures, 144 steps, 134 passed, 10 mismatched). The five clusters bundled here, expected (recorded AWS) vs actual (emulator):

1) supplychain-data-integration-event-validation#task#3 — ListDataIntegrationEvents, status 400 -> 400, key $.message:
   expected "1 validation error detected: Value at 'eventType' failed to satisfy constraint: Member must satisfy enum value set: [scn.data.dataset, scn.data.processheader, scn.data.inboundorder, scn.data.supplyplan, scn.data.processoperation, scn.data.shipment, scn.data.forecast, scn.data.shipmentstop, scn.data.processproduct, scn.data.inboundorderlineschedule, scn.data.reservation, scn.data.inventorylevel, scn.data.inboundorderline, scn.data.shipmentstoporder, scn.data.outboundshipment, scn.data.outboundorderline]"
   got      "1 validation error detected: Value at 'eventType' failed to satisfy constraint: Member must satisfy enum value set: [scn.data.forecast, scn.data.inventorylevel, scn.data.inboundorder, scn.data.inboundorderline, scn.data.inboundorderlineschedule, scn.data.outboundorderline, scn.data.outboundshipment, scn.data.processheader, scn.data.processoperation, scn.data.processproduct, scn.data.reservation, scn.data.shipment, scn.data.shipmentstop, scn.data.shipmentstoporder, scn.data.supplyplan, scn.data.dataset]"

2) supplychain-data-integration-event-validation#task#7 — SendDataIntegrationEvent, status 400 -> 400, key $.message: identical expected/actual pair to (1).

3) supplychain-instance-request-validation#task#6 — ListInstances, status 400 -> 400, key $.message:
   expected "1 validation error detected: Value at 'instanceStateFilter' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [Active, Deleting, DeleteFailed, Inactive, Initializing, Deleted, CreateFailed]]"
   got      "1 validation error detected: Value at 'instanceStateFilter.1.member' failed to satisfy constraint: Member must satisfy enum value set: [Initializing, Active, CreateFailed, DeleteFailed, Deleting, Deleted]"

4) supplychain-list-page-size-bounds#task#2 — ListDataIntegrationFlows, status 400 -> 400, key $.message:
   expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 0"
   got      "...Member must have value greater than or equal to 1"

5) supplychain-list-page-size-bounds#task#3 — ListDataIntegrationFlows, status 403 -> 400, keys status, $.Message, $headers.x-amzn-errortype:
   expected 403 / AccessDeniedException / 'Authorization Failed (Public). The instanceId <uuid> does not exist, or does not belong to the account <accountId>'
   got      400 / ValidationException / "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 20"

Model evidence (services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model): DataIntegrationEventType enum declaration order; InstanceState has six values and no Inactive; InstanceStateList @length 0..6 with member target InstanceState; ListDataIntegrationFlows.maxResults @range min 0 max 20 default 10; AccessDeniedException httpError 403, ValidationException httpError 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: GET /api-data/data-integration/instance/{instanceId}/data-integration-events?eventType=<not-a-member> (fixture supplychain-data-integration-event-validation, step task#3) and compare $.message's enum list order.
3. Cause 2: POST /api-data/data-integration/instance/{instanceId}/data-integration-events with body eventType=<not-a-member> (same fixture, step task#7); same comparison.
4. Cause 3: GET /api/instance?instanceStateFilter=<valid>&instanceStateFilter=<not-a-member> (fixture supplychain-instance-request-validation, step task#6) and compare the member path and the enum set (expect the list's own path, the nested "Member must satisfy constraint: [...]" wrapper, and Inactive present).
5. Cause 4: GET /api/data-integration/instance/{instanceId}/data-integration-flows?maxResults=<below range> (fixture supplychain-list-page-size-bounds, step task#2) and compare the quoted lower bound (expect 0).
6. Cause 5: same route with the maxResults the fixture's step task#3 sends — expect the request to pass range validation and return 403 AccessDeniedException, not a 400 'less than or equal to 20' ValidationException.
7. Re-replay all five fixture#step bindings listed in Issue-Trace/Issue-Step and trace_ids to confirm the fix.
