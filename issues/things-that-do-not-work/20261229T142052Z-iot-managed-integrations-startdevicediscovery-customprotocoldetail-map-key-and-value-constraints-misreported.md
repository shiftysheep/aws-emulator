Issue-Source: trace-sweep-divergence
Issue-Trace: iot-managed-integrations-device-discovery-custom-protocol-detail-charset
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-managed-integrations-device-discovery-custom-protocol-detail-charset iot-managed-integrations-device-discovery-custom-protocol-detail-key-pattern
Issue-Shape-Id: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Key: iot-managed-integrations|StartDeviceDiscovery|4xx->4xx|$.Message
Issue-Key: iot-managed-integrations|StartDeviceDiscovery|4xx->2xx|$.Message
Issue-Key: iot-managed-integrations|StartDeviceDiscovery|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iot-managed-integrations|StartDeviceDiscovery|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Trace-Services: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Commit: 6f4e9afb957c8f1c207157f482517be2c43373b7

# StartDeviceDiscovery customProtocolDetail map key and value constraints misreported

> _Note: this issue was identified against the code base at commit `6f4e9afb957c8f1c207157f482517be2c43373b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDeviceDiscovery

## Description
This issue bundles TWO causes in StartDeviceDiscovery's validation of the CustomProtocolDetail map: the value-constraint message is reported at the wrong path and without AWS's aggregated clause list, and the KEY constraints are not enforced at all. Both must be fixed and re-replayed before closing.

Cause 1 of 2 - map VALUE constraint violation reported per-entry instead of aggregated on the map member.
AWS: Smithy: StartDeviceDiscovery.CustomProtocolDetail -> CustomProtocolDetail (map, @length max 50); value target CustomProtocolDetailValue @length min 1 max 512, @pattern ^[a-zA-Z0-9 _.{}:"-]+$; error ValidationException (httpError 400). For a map whose VALUE violates its constraints, AWS reports one violation against the MAP MEMBER itself and lists every constraint of the value shape in brackets. Fixed text: "1 validation error detected: Value at '<mapMember>' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to <max>, Member must have length greater than or equal to <min>, Member must satisfy regular expression pattern: <pattern>]"; the variable parts are the map member name and the limits/pattern from the model (pattern rendered without ^...$ anchors). The offending entry's key is NOT part of the path.
Emulator: same 400, but the message names the individual entry and only the clause that actually failed: "1 validation error detected: Value at 'customProtocolDetail.<key>' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9 _.{}:\"-]+". So both the path (a dotted per-entry path AWS never emits) and the clause list (one clause instead of the bracketed set) diverge.
Why: a client asserting on, logging, or parsing the ValidationException message gets a path and a clause list that cannot occur on AWS; code that extracts the offending member from the path sees a key name appended to it.
Fix: the map-constraint branch of StartDeviceDiscovery's input validation / the shared ValidationException renderer - raise the violation against the map member and render the value shape's full constraint set in AWS's bracketed form.
Traces: iot-managed-integrations-device-discovery-custom-protocol-detail-charset#task#2.

Cause 2 of 2 - map KEY constraints not validated; the request is accepted.
AWS: Smithy: CustomProtocolDetail key target CustomProtocolDetailKey @length min 1 max 256, @pattern ^[a-zA-Z0-9 _.-]+$; error ValidationException (400). A key violating either constraint is rejected with HTTP 400 and the fixed text "1 validation error detected: Value at '<mapMember>' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to <max>, Member must have length greater than or equal to <min>, Member must satisfy regular expression pattern: <pattern>]" - same bracketed form as Cause 1 but introduced by "Map keys", with the limits/pattern taken from the key shape. The x-amzn-errortype header carries the ValidationException error type.
Emulator: no validation of map keys at all - the operation succeeds with HTTP 201 and a StartDeviceDiscovery response body; no Message and no x-amzn-errortype are emitted.
Why: invalid input is accepted and a device-discovery resource is created from it, so a client that relies on AWS rejecting a malformed CustomProtocolDetail key silently proceeds with bad state, and negative tests pass against the emulator but fail against AWS.
Fix: StartDeviceDiscovery's input validation - apply the key shape's length and pattern constraints to every map key before the handler mutates state, then render the message through the same aggregated map-constraint path as Cause 1.
Traces: iot-managed-integrations-device-discovery-custom-protocol-detail-charset#task#3 (cluster also covers iot-managed-integrations-device-discovery-custom-protocol-detail-key-pattern#task#2 and #task#3).

## Evidence
Replay of simparity-wire-aws-v1, 2 mismatch clusters on StartDeviceDiscovery:

1) iot-managed-integrations-device-discovery-custom-protocol-detail-charset#task#2 - 400 vs 400, $.Message value_mismatch:
   expected: "1 validation error detected: Value at 'customProtocolDetail' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 512, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9 _.{}:\"-]+]"
   actual:   "1 validation error detected: Value at 'customProtocolDetail.Name' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9 _.{}:\"-]+"
   (the ".Name" segment is the request's map key, not part of AWS's path template)

2) iot-managed-integrations-device-discovery-custom-protocol-detail-charset#task#3 (cluster: ...-key-pattern#task#2, ...-key-pattern#task#3) - expected 400, got 201:
   expected $.Message: "1 validation error detected: Value at 'customProtocolDetail' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9 _.-]+]"
   expected $headers.x-amzn-errortype: present (ValidationException); actual: absent
   actual: HTTP 201 success response, no Message

Model cross-check (smithy_query shape CustomProtocolDetail): key CustomProtocolDetailKey length 1..256 pattern ^[a-zA-Z0-9 _.-]+$; value CustomProtocolDetailValue length 1..512 pattern ^[a-zA-Z0-9 _.{}:"-]+$.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus against the booted emulator.
2. Cause 1: POST /device-discoveries with DiscoveryType set and CustomProtocolDetail containing one entry whose VALUE contains a character outside ^[a-zA-Z0-9 _.{}:"-]+$; observe the 400 message path/clauses and compare with fixture iot-managed-integrations-device-discovery-custom-protocol-detail-charset step task#2.
3. Cause 2: POST /device-discoveries with CustomProtocolDetail containing an entry whose KEY violates ^[a-zA-Z0-9 _.-]+$ (or is empty/over 256 chars); the emulator returns 201 instead of the 400 ValidationException recorded at task#3 of the same fixture and at task#2/task#3 of iot-managed-integrations-device-discovery-custom-protocol-detail-key-pattern.
