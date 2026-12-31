Issue-Source: trace-sweep-divergence
Issue-Trace: iot-managed-integrations-device-discovery-custom-protocol-detail-charset
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-managed-integrations-device-discovery-custom-protocol-detail-charset iot-managed-integrations-device-discovery-custom-protocol-detail-key-pattern
Issue-Shape-Id: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Key: iot-managed-integrations|StartDeviceDiscovery|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iot-managed-integrations|StartDeviceDiscovery|4xx->4xx|status
Issue-Related: 20261229T142052Z-iot-managed-integrations-startdevicediscovery-customprotocoldetail-map-key-and-value-constraints-misreported.md
Issue-Finder-Service: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Trace-Services: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Commit: 11182def7e94b9661fd7d4b2822bed4a0275b396

# StartDeviceDiscovery validates controller existence before input constraints, returning 404 for invalid customProtocolDetail keys

> _Note: this issue was identified against the code base at commit `11182def7e94b9661fd7d4b2822bed4a0275b396`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDeviceDiscovery

## Description
ONE cause, covering the whole mismatch cluster for StartDeviceDiscovery requests whose CustomProtocolDetail map contains a KEY that violates the key shape's constraints.

Cause 1 of 1 - map KEY constraint violations are never reported: the handler resolves the controller/managed thing first and fails the request as a missing resource, so the modeled ValidationException is never produced.

AWS: Smithy: StartDeviceDiscovery (POST /device-discoveries, success code 201) input member CustomProtocolDetail -> CustomProtocolDetail (map, @length max 50); key target CustomProtocolDetailKey @length min 1 max 256, @pattern ^[a-zA-Z0-9 _.-]+$; errors include ValidationException (errorKind client, httpError 400) and ResourceNotFoundException (client, 404). AWS applies input constraint validation BEFORE any resource lookup, so a request carrying a malformed map key is rejected with HTTP 400 and x-amzn-errortype: ValidationException regardless of whether the referenced controller exists. The message is the standard aggregated map-key form; its fixed text is "1 validation error detected: Value at '<mapMember>' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to <max>, Member must have length greater than or equal to <min>, Member must satisfy regular expression pattern: <pattern>]", and its variable parts are the request's map member name (customProtocolDetail) and the key shape's limits and pattern from the model (pattern rendered without the ^...$ anchors) - here max 256, min 1, pattern [a-zA-Z0-9 _.-]+. No key from the request appears in the path.

Emulator: returns HTTP 404 with x-amzn-errortype: ResourceNotFoundException and Message "Controller for Managed Thing not found." - i.e. it reaches the controller lookup before validating the map keys, so the status class, the error type header and the message all diverge. No ValidationException is emitted for any key-constraint violation.

Why: a client relying on AWS's behavior cannot distinguish bad input from a missing resource. Request-validation error handling (retry/no-retry decisions, surfacing which member was invalid, SDK error-type branching on ValidationException) never fires; instead the client is told a resource is absent and may go create or re-resolve a controller that was never the problem. Negative tests asserting a 400 ValidationException fail against the emulator.

Fix: StartDeviceDiscovery's handler/validation ordering - run full input-shape validation (including CustomProtocolDetail key length and pattern) before the controller/managed-thing resolution step, and render the failure through the shared aggregated map-key ValidationException renderer so the status is 400, the error type is ValidationException, and the message uses AWS's bracketed "Map keys must satisfy constraint" form.

Related but NOT covering this: open issue 20261229T142052Z-iot-managed-integrations-startdevicediscovery-customprotocoldetail-map-key-and-value-constraints-misreported.md describes the same fixtures when the emulator answered 201 (keys not validated at all); the emulator now answers 404 ResourceNotFoundException instead, a different divergence key, and replay reports this cluster as unowned.

Traces: iot-managed-integrations-device-discovery-custom-protocol-detail-charset#task#3 (representative); cluster also covers iot-managed-integrations-device-discovery-custom-protocol-detail-key-pattern#task#2 and iot-managed-integrations-device-discovery-custom-protocol-detail-key-pattern#task#3.

## Evidence
Replay of simparity-wire-aws-v1 (emulator up, /__admin/health 200), 1 mismatch cluster, affected_count 3:

fixture iot-managed-integrations-device-discovery-custom-protocol-detail-charset, step task#3 (cluster members: iot-managed-integrations-device-discovery-custom-protocol-detail-key-pattern#task#2, #task#3)
  status: expected 400, got 404
  $.Message: expected "1 validation error detected: Value at 'customProtocolDetail' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9 _.-]+]"
               got      "Controller for Managed Thing not found."
  $headers.x-amzn-errortype: expected the shaped ValidationException type, got "ResourceNotFoundException"
  divergence_key: service=iot-managed-integrations|StartDeviceDiscovery|status=400->404|keys=$.Message,$headers.x-amzn-errortype,status

Message breakdown: fixed text is "1 validation error detected: Value at '...' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to ..., Member must have length greater than or equal to ..., Member must satisfy regular expression pattern: ...]"; the variable parts are the map member name taken from the request (customProtocolDetail) and the limits/pattern taken from the model's key shape (256, 1, [a-zA-Z0-9 _.-]+).

Model cross-check (smithy_query): CustomProtocolDetail key -> CustomProtocolDetailKey, length min 1 max 256, pattern ^[a-zA-Z0-9 _.-]+$; ValidationException httpError 400; ResourceNotFoundException httpError 404; operation http POST /device-discoveries code 201.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus() against the booted emulator.
2. Replay fixture iot-managed-integrations-device-discovery-custom-protocol-detail-charset up to step task#3 (or iot-managed-integrations-device-discovery-custom-protocol-detail-key-pattern steps task#2/task#3).
3. POST /device-discoveries with a required DiscoveryType and a CustomProtocolDetail entry whose KEY violates ^[a-zA-Z0-9 _.-]+$ (or is empty / longer than 256 characters), referencing a ControllerIdentifier that does not resolve in emulator state.
4. Observe HTTP 404 with x-amzn-errortype: ResourceNotFoundException and Message "Controller for Managed Thing not found."; AWS and the recording return HTTP 400 ValidationException with the aggregated "Map keys must satisfy constraint: [...]" message for customProtocolDetail.
