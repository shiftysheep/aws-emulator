Issue-Source: trace-sweep-divergence
Issue-Trace: iotdata-connection-client-id-length-edge
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotdata-connection-client-id-length-edge iotdata-delete-thing-shadow-charset-cells iotdata-publish-qos-floor-and-indicator-case retained-publish-content-type-size-limit shadow-thing-name-byte-limit
Issue-Shape-Id: com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Key: iot-data|DeleteConnection|4xx->4xx|$.message
Issue-Key: iot-data|DeleteConnection|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iot-data|DeleteConnection|4xx->4xx|status
Issue-Key: iot-data|DeleteThingShadow|4xx->4xx|$.message
Issue-Key: iot-data|DeleteThingShadow|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iot-data|DeleteThingShadow|4xx->4xx|status
Issue-Key: iot-data|Publish|4xx->4xx|$.message
Issue-Key: iot-data|Publish|4xx->2xx|$.message
Issue-Key: iot-data|Publish|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iot-data|Publish|4xx->2xx|status
Issue-Key: iot-data|GetRetainedMessage|4xx->2xx|$.message
Issue-Key: iot-data|GetRetainedMessage|4xx->2xx|$.traceId
Issue-Key: iot-data|GetRetainedMessage|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iot-data|GetRetainedMessage|4xx->2xx|status
Issue-Key: iot-data|UpdateThingShadow|4xx->4xx|$.message
Issue-Key: iot-data|UpdateThingShadow|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iot-data|UpdateThingShadow|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Trace-Services: com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Commit: 986441b8740f3af1a46c2db76ee01f350f2a139c

# iot-data: 6 net-new causes — data-plane input-constraint refusals answer the wrong status, error class and message

> _Note: this issue was identified against the code base at commit `986441b8740f3af1a46c2db76ee01f350f2a139c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteConnection

## Description
Six net-new wire divergences in the iot-data (IoT Data Plane, restJson1) emulator. They share one fault: when a request violates a modeled input constraint the emulator either does not refuse it at all, or refuses it in the wrong error class with an emulator-authored message instead of the AWS wording — in several cases because the resource lookup runs BEFORE input validation. All six are mismatches (no step was blocked or stubbed), no open issue owns any of their replay keys, and all six belong to service iot-data. The open iot-data issue '4 net-new causes — a REVOKED certificate...' concerns MQTT session/broker behavior and does not cover any of these REST data-plane refusals. A fixer must close all six before submitting.

Cause 1 of 6 — DeleteConnection does not validate clientId; an invalid client id is reported as a missing connection (fixture iotdata-connection-client-id-length-edge, step task#5).
AWS: Smithy: DeleteConnection.clientId -> ClientId, @httpLabel, @required, @length min 1 max 128, @pattern "^[^$]"; modeled error InvalidRequestException (httpError 400). A clientId that exceeds 128 characters or starts with '$' is refused with HTTP 400 and the message "This client ID isn't valid. Client IDs must not exceed 128 characters and can't start with a dollar sign ($). Enter a different client ID" — that whole string is fixed text for this error class, it has no variable parts.
Emulator: HTTP 404, header x-amzn-errortype: ResourceNotFoundException, body message "Not Found".
Why: a client that branches on the error class sees 'no such connection' where AWS says 'malformed client id', so it silently swallows (or retries) a request AWS tells it to fix, and the 128-character / no-leading-'$' rule is never surfaced.
Fix: DeleteConnection's handler input validation — enforce ClientId's @length and @pattern and raise InvalidRequestException with the AWS text BEFORE the connection lookup.

Cause 2 of 6 — DeleteThingShadow checks shadow existence before shadow-name validity (fixture iotdata-delete-thing-shadow-charset-cells, step task#5).
AWS: Smithy: DeleteThingShadow.shadowName -> ShadowName, @httpQuery("name"), @length min 1 max 64, @pattern "^[$a-zA-Z0-9:_-]+$" ('$' is legal only as the reserved leading prefix); modeled error InvalidRequestException (httpError 400). A shadow name carrying '$' other than as its prefix is refused with HTTP 400 and the message "Invalid shadow name : <shadowName>" — fixed text "Invalid shadow name : " followed by the shadowName taken verbatim from the request's name query parameter.
Emulator: HTTP 404, header x-amzn-errortype: ResourceNotFoundException, body message "No shadow exists with name: '<shadowName>'" — i.e. the name was accepted as well-formed and only looked up.
Why: the caller cannot tell a typo'd/illegal shadow name from an absent shadow; a provisioning flow that creates-on-404 will keep re-attempting a name AWS will never accept.
Fix: DeleteThingShadow's validation, ordered ahead of the shadow-store lookup.

Cause 3 of 6 — Publish's out-of-range qos refusal uses emulator wording (fixture iotdata-publish-qos-floor-and-indicator-case, step task#2).
AWS: Smithy: Publish.qos -> Qos, @httpQuery("qos"), @range min 0 max 1, default 0; modeled error InvalidRequestException (httpError 400). A qos outside 0..1 is refused with HTTP 400 and the message "Invalid QoS value: <qos>" — fixed text "Invalid QoS value: " followed by the rejected value as supplied in the request.
Emulator: HTTP 400 (status and class correct) but the message is "QoS -1 is currently not supported", which is not AWS's wording for this error and reads as an unsupported-feature notice rather than a range violation.
Why: clients and test harnesses that assert on the error message (the only place the rule is stated) see a different contract.
Fix: Publish's validation message text.

Cause 4 of 6 — Publish accepts a contentType longer than 256 bytes and publishes the message (fixture retained-publish-content-type-size-limit, step task#2).
AWS: Smithy: Publish.contentType -> ContentType, @httpQuery("contentType"), a plain string with no modeled length, so recorded behavior only: the service enforces the MQTT5 property limit and refuses the request with HTTP 400, an x-amzn-errortype error header, and the message "Property contentType cannot be greater than 256 bytes" — entirely fixed text; the member name contentType and the 256-byte limit ARE the rule.
Emulator: HTTP 200 with body message "OK" and no x-amzn-errortype header — the publish is accepted and the message is stored/delivered.
Why: an oversized MQTT5 property that AWS rejects is admitted, so a client is told its message was published when against AWS it never would be, and the emulator's retained/broker state is polluted with a message AWS never accepted.
Fix: Publish's input validation (the contentType property-size check), with InvalidRequestException serialized in the restJson1 error shape.

Cause 5 of 6 — GetRetainedMessage answers 200 for a topic with no retained message instead of the 404 miss (fixture retained-publish-content-type-size-limit, step task#4).
AWS: Smithy: GetRetainedMessage.topic -> Topic @httpLabel @required; modeled error ResourceNotFoundException (httpError 404). When no retained message exists for the topic the service answers HTTP 404 with an x-amzn-errortype error header and a body carrying message "Retained message not found" (fixed text) plus a traceId member (a per-run value — only its presence is a requirement, never its content).
Emulator: HTTP 200 with no message, no traceId and no x-amzn-errortype — a retained message is returned for a topic that should have none.
Why: a caller cannot detect the absence of a retained message at all; the documented 404/ResourceNotFoundException contract is unreachable on this path.
Hypothesis: in this fixture the topic only has a retained message because the emulator wrongly accepted the oversize-contentType publish of Cause 4, so Cause 4 may mask the miss path here; the requirement stands independently — the retained-message miss must serve 404 ResourceNotFoundException with the message and traceId above.
Fix: GetRetainedMessage's handler and the retained-message state lookup — a miss must raise ResourceNotFoundException rather than fall through to a 200.

Cause 6 of 6 — UpdateThingShadow refuses an out-of-limit thing name as a generic 400 "Bad Request" (fixture shadow-thing-name-byte-limit, step task#2).
AWS: Smithy: UpdateThingShadow.thingName -> ThingName, @httpLabel, @required, @length min 1 max 128, @pattern "^[a-zA-Z0-9:_-]+$"; modeled errors include ResourceNotFoundException (httpError 404) and InvalidRequestException (400). Recorded behavior: a thing name past the 128-byte limit is refused on the shadow data plane with HTTP 404 and the message "Invalid thing name specified in request" — entirely fixed text, no variable parts.
Emulator: HTTP 400, header x-amzn-errortype: InvalidRequestException, body message "Bad Request" — the framework's default refusal text, not an AWS data-plane message, and in the wrong error class.
Why: the status a client branches on (404 vs 400) is inverted for this refusal, and the message carries none of AWS's wording, so retry/branching logic and any assertion on the error text diverge.
Fix: UpdateThingShadow's thing-name validation and its error serializer — answer ResourceNotFoundException (404) with the AWS text for a thing name that violates ThingName's length/pattern.

## Evidence
Replay of trace set simparity-wire-aws-v1: 211 steps, 205 passed, 6 mismatched (score 97.2), emulator up (/__admin/health 200, data listener accepts). All 6 mismatches are service=iot-data, stub_path empty, owned_by empty.

Cause 1 — iotdata-connection-client-id-length-edge#task#5, DeleteConnection:
  status: expected 400, got 404
  $.message: expected "This client ID isn't valid. Client IDs must not exceed 128 characters and can't start with a dollar sign ($). Enter a different client ID", got "Not Found"
  $headers.x-amzn-errortype: expected a shaped error type, got "ResourceNotFoundException"

Cause 2 — iotdata-delete-thing-shadow-charset-cells#task#5, DeleteThingShadow:
  status: expected 400, got 404
  $.message: expected "Invalid shadow name : <shadowName>" (recorded: 'Invalid shadow name : sim2real$probe-dsc-b3c36b71'), got "No shadow exists with name: '<shadowName>'"
  $headers.x-amzn-errortype: got "ResourceNotFoundException"

Cause 3 — iotdata-publish-qos-floor-and-indicator-case#task#2, Publish:
  status 400 on both sides
  $.message: expected "Invalid QoS value: <qos>" (recorded: 'Invalid QoS value: -1'), got "QoS -1 is currently not supported"

Cause 4 — retained-publish-content-type-size-limit#task#2, Publish:
  status: expected 400, got 200
  $.message: expected "Property contentType cannot be greater than 256 bytes", got "OK"
  $headers.x-amzn-errortype: expected a shaped error type, got none

Cause 5 — retained-publish-content-type-size-limit#task#4, GetRetainedMessage:
  status: expected 404, got 200
  $.message: expected "Retained message not found", got none
  $.traceId: expected present, got none
  $headers.x-amzn-errortype: expected a shaped error type, got none

Cause 6 — shadow-thing-name-byte-limit#task#2, UpdateThingShadow:
  status: expected 404, got 400
  $.message: expected "Invalid thing name specified in request", got "Bad Request"
  $headers.x-amzn-errortype: got "InvalidRequestException"

Model grounding (services/service-com-amazonaws-iotdataplane-iotmoonrakerservice/smithy-model/com-amazonaws-iotdataplane-iotmoonrakerservice.json): ClientId @length 1..128 @pattern ^[^$]; ShadowName @length 1..64 @pattern ^[$a-zA-Z0-9:_-]+$; ThingName @length 1..128 @pattern ^[a-zA-Z0-9:_-]+$; Qos @range 0..1; ContentType unconstrained string; InvalidRequestException httpError 400, ResourceNotFoundException httpError 404.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: DELETE /connections/{clientId} with a clientId longer than 128 characters (fixture iotdata-connection-client-id-length-edge, step task#5) — observe 404 ResourceNotFoundException 'Not Found' instead of 400 InvalidRequestException with the AWS client-ID message.
4. Cause 2: DELETE /things/{thingName}/shadow?name=<name containing '$' other than as prefix> (iotdata-delete-thing-shadow-charset-cells, task#5) — observe 404 'No shadow exists with name: ...' instead of 400 'Invalid shadow name : <shadowName>'.
5. Cause 3: POST /topics/{topic}?qos=-1 (iotdata-publish-qos-floor-and-indicator-case, task#2) — observe message 'QoS -1 is currently not supported' instead of 'Invalid QoS value: -1'.
6. Cause 4: POST /topics/{topic}?retain=true&contentType=<string longer than 256 bytes> (retained-publish-content-type-size-limit, task#2) — observe 200 OK instead of 400 'Property contentType cannot be greater than 256 bytes'.
7. Cause 5: GET /retainedMessage/{topic} for that topic (retained-publish-content-type-size-limit, task#4) — observe 200 instead of 404 ResourceNotFoundException 'Retained message not found' with a traceId.
8. Cause 6: POST /things/{thingName}/shadow with a thingName past the 128-byte limit (shadow-thing-name-byte-limit, task#2) — observe 400 InvalidRequestException 'Bad Request' instead of 404 with 'Invalid thing name specified in request'.
9. Re-replay all six fixture steps listed in Issue-Trace/Issue-Step and trace_ids to confirm a fix.
