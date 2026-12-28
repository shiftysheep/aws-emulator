Issue-Source: trace-sweep-divergence
Issue-Trace: braket-search-and-inspect-devices
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: braket-search-and-inspect-devices
Issue-Shape-Id: com.amazonaws.braket#Braket
Issue-Key: braket|GetDevice|2xx->2xx|$.deviceCapabilities
Issue-Finder-Service: com.amazonaws.braket#Braket
Issue-Trace-Services: com.amazonaws.braket#Braket
Issue-Commit: c2dfbefcb44520dd5c4a421283fc80243418c103

# GetDevice deviceCapabilities tail after forbiddenArrayOperations is not the published text

> _Note: this issue was identified against the code base at commit `c2dfbefcb44520dd5c4a421283fc80243418c103`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDevice

## Description
Cause 1 of 1: GetDevice answers HTTP 200 for a published device, with the correct envelope and the correct media type, but the `deviceCapabilities` member it carries is not that device's published device-schema document, so the member compares unequal as a whole. Fixture braket-search-and-inspect-devices, step task#2 — GetDevice on the Amazon Braket state-vector simulator, arn:aws:braket:::device/quantum-simulator/amazon/sv1. Replay reports `$.deviceCapabilities: value_mismatch`, expected status 200 / actual status 200, divergence key `service=braket|GetDevice|status=200->200|keys=$.deviceCapabilities`, affected_count 1. The cluster is neither stub-blocked (stub_path empty) nor owned by an open issue (owned_by empty).

AWS: Smithy (services/service-com-amazonaws-braket-braket/smithy-model/com-amazonaws-braket-braket.json) — GetDevice is GET /device/{deviceArn}, success 200 (codeDefaulted: true); the output member `deviceCapabilities` targets `JsonValue`, is @required and carries @mediaType("application/json"), documented only as "Details about the capabilities of the device." The model therefore fixes the member's presence and media type and says NOTHING about the document inside it: its contents are recorded behavior only. What the recording shows is the device's published Braket device-schema document carried verbatim as that member's string value: a `service` section (braketSchemaHeader `braket.device_schema.device_service_properties` v1, executionWindows, shotsRange, deviceCost {price, unit}, deviceDocumentation {imageUrl, summary, externalDocumentationUrl}, updatedAt), an `action` map keyed by action type whose entries carry that action schema's members, a `deviceParameters` section holding the device's published device-parameters schema, the document-level `braketSchemaHeader` naming the device-capability schema of the device's family, and the device's own computing-properties section (`paradigm` for a gate-model device). Because the member is published TEXT that clients cache, fingerprint and diff, its member set, its member ORDER and the bytes between its tokens are all part of what AWS serves. In the recorded document the schema names, section keys and the action-schema vocabulary (gate catalog, pragma lists, maximumQubitArrays/maximumClassicalArrays, forbiddenArrayOperations) are the document's fixed text, while the per-device values (shot range, deviceCost price and unit, summary, imageUrl, updatedAt, qubit count) come from the catalog row of the device the request names. No status, error code or error message is at issue: both sides answer 200 with no error and every other member of the response matches.

Emulator: answers 200 with a `deviceCapabilities` string whose text is not that document. The handler copies the stored string through unchanged (src/ops/get_device.rs, the GetDeviceOutput construction), and the string is composed per seed row by `crate::state::capabilities_document` (src/state.rs), which renders `service`, one `action` entry per action type, `deviceParameters`, the document-level `braketSchemaHeader` and then the computing-properties section, written out through src/state/published_capability_framing.rs.

Where the difference is NOT: the replay prints the expected document's leading text, and that prefix is reproduced by the current composer — the whole `service` section in the recorded order (this device's seeded shotsRange [0, 100000], deviceCost {price 0.075, unit "minute"}, the summary, the fingerprinted imageUrl, the externalDocumentationUrl built from the developer-guide device page and the simulator anchor, updatedAt "2022-06-22T10:18:00"), and the `braket.ir.openqasm.program` entry's `version` ["1.0"], `actionType`, `supportedOperations`, `supportedPragmas`, `forbiddenPragmas`, `maximumQubitArrays` 1, `maximumClassicalArrays` 1 and `forbiddenArrayOperations`. The published framing (one space after every member-name colon and every separating comma, nothing else between tokens) is what the recorded text shows and what the framing module writes, and serde_json's `preserve_order` is enabled for this crate, so insertion order is the published order. The divergence therefore lies in the sections the recorded prefix stops before: the remainder of each action entry, the second (`braket.ir.jaqcd.program`) action entry, the published `deviceParameters` schema, the document-level `braketSchemaHeader` and the `paradigm` section.

Hypothesis (two candidates, neither stated by the model or printed by the replay, so a fixer must diff the tail rather than take either as given):
(a) MEMBER ORDER inside the OpenQASM action entry after `forbiddenArrayOperations`. The recorded prefix carries the entry's members in the published action-schema's own declaration order (version, actionType, supportedOperations, supportedPragmas, forbiddenPragmas, maximumQubitArrays, maximumClassicalArrays, forbiddenArrayOperations). The composer then inserts `supportedResultTypes` (src/state.rs, action_properties) and only afterwards the six constraint booleans, in the order supportPhysicalQubits, requiresAllQubitsMeasurement, requiresContiguousQubitIndices, disabledQubitRewiringSupported, supportsUnassignedMeasurements, supportsPartialVerbatimBox. If the published document carries the constraint booleans directly after `forbiddenArrayOperations` (and/or lists them in a different order), the text diverges from the first byte after that member even though every value in it is right.
(b) The published `deviceParameters` schema. src/state/published_device_parameters.rs composes it as an exported model schema (title / type / properties / required / definitions, each described member titled from its own name, no JSON Schema dialect), but it carries NO `description` for the model or for the models it defines; an exported Braket device-schema carries the schema package's own documentation text on each model. The previous, now-resolved issue on this member recorded that gap explicitly as a residue it deliberately did not invent text for.

Why: the capability document is the contract a Braket client reads BEFORE it submits anything. The Braket SDK and any client that validates locally decide from it which operations, pragmas and result types a program may use, how many shots each result type needs, and whether its own `deviceParameters` document will be accepted. A document whose tail sections differ from the published one makes a client build a program or a parameters document the service then refuses, or refuse one it would have accepted; and because the member is published text, a client that caches, fingerprints or diffs it sees a change nobody published.

Fix: the capability-document composer in the braket service's state module — `capabilities_document` and the section helpers it calls (`action_properties`, `supported_result_types`, `action_result_types`, `published_operations`, `pragmas`, `device_parameters_schema`, `device_properties`, `capabilities_schema`, `device_properties_schema`), the exported-schema builder in src/state/published_device_parameters.rs and the seed rows they read. Every published device's document must be reproduced as published — member set, member order and framing included. This is not a handler, serializer or state-mutation defect: the handler serves the stored string verbatim and the response envelope is already correct.

History: every earlier issue on this member is RESOLVED, so none covers this failure — 20261221T155127Z-braket-getdevice-serves-a-devicecapabilities-text-unequal-to-sv1.md (fixed; its resolution note states the served text still diverges and asks for a later report), and before it 20261220T095920Z, 20261216T010551Z, 20261211T151057Z, 20261208T124138Z, 20261128T191634Z, 20261124T121559Z, 20261103T044954Z and 20261022T061137Z. The one OPEN braket issue, 20261119T014646Z-braket-204-no-content-answers-omit-the-content.md, is about `content-length` on the 204 tag mutations and does not touch this document.

Traces: braket-search-and-inspect-devices#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator up: /__admin/health answered 200 and the :34521 data listener accepts): 39 steps total, 37 passed, 2 mismatched, 0 errored, 0 blocked, score 94.9%, 1 divergence cluster, bootstrap_signal false.

Cluster (net-new; stub_path empty, owned_by empty):
  fixture_id: braket-search-and-inspect-devices
  step_key:   task#2
  service:    braket
  operation:  GetDevice
  verdict:    mismatch
  expected_status 200 / actual_status 200
  divergence_key: service=braket|GetDevice|status=200->200|keys=$.deviceCapabilities
  detail: $.deviceCapabilities: value_mismatch
  affected: braket-search-and-inspect-devices#task#2 (affected_count 1)

Expected (recorded), as the replay detail prints it, is the published capability document beginning:
'{"service": {"braketSchemaHeader": {"name": "braket.device_schema.device_service_properties", "version": "1"}, "executionWindows": [{"executionDay": "Everyday", "windowStartHour": "00:00:00", "windowEndHour": "23:59:59"}], "shotsRange": [0, 100000], "deviceCost": {"price": 0.075, "unit": "minute"}, "deviceDocumentation": {"imageUrl": "https://d1.awsstatic.com/about-aws/whats-new/lpm-assets/services/SiteMerch_Qx_Editorial-reInvent.d5a91c3e3fa666a2c33b8a912c21d1cb4ef270fb.png", "summary": "Amazon Braket state vector simulator", "externalDocumentationUrl": "https://docs.aws.amazon.com/braket/latest/developerguide/braket-devices.html#choose-a-simulator"}, "updatedAt": "2022-06-22T10:18:00"}, "action": {"braket.ir.openqasm.program": {"version": ["1.0"], "actionType": "braket.ir.openqasm.program", "supportedOperations": ["barrier", "ccnot", "cnot", "cphaseshift", "cphaseshift00", "cphaseshift01", "cphaseshift10", "cswap", "cy", "cz", "ecr", "h", "i", "iswap", "pswap", "phaseshift", "rx", "ry", "rz", "s", "si", "swap", "t", "ti", "v", "vi", "x", "xx", "xy", "y", "yy", "z", "zz", "gpi", "gpi2", "ms"], "supportedPragmas": ["braket_unitary_matrix", "braket_basis_rotation", "braket_result_type_sample", "braket_result_type_expectation", "braket_result_type_variance", "braket_result_type_probability", "braket_result_type_amplitude", "braket_result_type_adjoint_gradient"], "forbiddenPragmas": ["braket_result_type_state_vector", "braket_result_type_density_matrix", "braket_noise_amplitude_damping", "braket_noise_bit_flip", "braket_noise_depolarizing", "braket_noise_kraus", "braket_noise_pauli_channel", "braket_noise_generalized_amplitude_damping", "braket_noise_phase_flip", "braket_noise_phase_damping", "braket_noise_two_qubit_dephasing", "braket_noise_two_qubit_depolarizing"], "maximumQubitArrays": 1, "maximumClassicalArrays": 1, "forbiddenArrayOperations": ["concatenation", "negativeIndex", "range", "rangeWithStep", "slicing", "sel...'
and continues with the remaining published sections. The replay detail clips the expected text at that point and never prints the actual document, so the tail must be diffed against the recording itself.

Actual (emulator): HTTP 200, correct response shape and correct media type, but $.deviceCapabilities carries a different document text, so the whole member compares unequal.

Code evidence that the quoted prefix is not where the difference is, and that the composer is the component at fault (paths relative to services/service-com-amazonaws-braket-braket/):
- src/ops/get_device.rs:241-250 — the handler copies `device.device_capabilities` through verbatim; no composition happens per request.
- src/state.rs:1756-1815 — `capabilities_document` composes service / action / deviceParameters / braketSchemaHeader / computing-properties in the recorded section order and writes the result through the published framing.
- src/state.rs:1362-1387 — the SV1 seed row carries the shotsRange (0, 100000), cost (0.075, "minute"), summary, fingerprinted image_url and published_at "2022-06-22T10:18:00" the recorded `service` section states, and the action types [openqasm, jaqcd], 34 qubits, no native gates, no noise, no verbatim.
- src/state.rs:1908-1963 — `action_properties`: version, actionType, supportedOperations, supportedPragmas, forbiddenPragmas, maximumQubitArrays, maximumClassicalArrays, forbiddenArrayOperations (all matching the recorded prefix), then `supportedResultTypes`, then the six constraint booleans in the order supportPhysicalQubits, requiresAllQubitsMeasurement, requiresContiguousQubitIndices, disabledQubitRewiringSupported, supportsUnassignedMeasurements, supportsPartialVerbatimBox — this insertion order is hypothesis (a) above.
- src/state.rs:1977-2006 (`published_operations`) and :2072-2102 (`pragmas`) — reproduce the recorded operation catalog and the two pragma lists in the recorded order.
- src/state.rs:2031-2055 (`supported_result_types`, per-result-type observables and minShots/maxShots from the ResultTypeShots classification), :2107-2121 (`device_properties`, the paradigm section) and :1823-1866 (the section-key and schema-name helpers) — the unverified tail sections.
- src/state/published_device_parameters.rs:76-125 — the exported `deviceParameters` schema; it carries a title per model and per described member but no `description` anywhere, which is hypothesis (b).
- src/state/published_capability_framing.rs — the published framing (one space after each colon and comma, nothing else between tokens), which the recorded text shows.

Every value quoted here is this device's published catalog value; no request id, clock time, host, port, generated name or per-run id takes part in the comparison.

## Steps to Reproduce
1. git_clone the repository and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus). One divergence cluster is reported.
3. Fixture braket-search-and-inspect-devices, step task#2: GET /device/arn%3Aaws%3Abraket%3A%3A%3Adevice%2Fquantum-simulator%2Famazon%2Fsv1 (GetDevice on the published Amazon Braket state-vector simulator), after the SearchDevices step that precedes it.
4. The emulator answers HTTP 200. Take the response body's `deviceCapabilities` string as TEXT (not as a parsed document) and compare it with the recorded one; replay reports `$.deviceCapabilities: value_mismatch` with both statuses 200.
5. Diff the two documents starting at the first byte AFTER `"forbiddenArrayOperations": [...]` in the `braket.ir.openqasm.program` entry — everything up to and including that member already agrees. Check, in order: whether the next member of the entry is `supportedResultTypes` or a constraint boolean, and in which order the constraint booleans appear; then the `braket.ir.jaqcd.program` entry; then the `deviceParameters` exported schema (member set, titles and whether each model carries a `description`); then the document-level `braketSchemaHeader`; then the `paradigm` section.
6. Compare the raw text, not parsed values: member ORDER and the inter-token framing are part of the published document.
7. Expected after a fix: the body's `deviceCapabilities` text equals the published document for that device byte for byte, and step task#2 passes (39/39 steps, no divergence cluster).

## Resolution (what was fixed, and the residue that was not)

Hypothesis (a) was taken, over EVERY published device and both gate-model program
languages rather than the cited device: an `action` entry now carries its members in the
order the device-action schema of THAT action declares them — what the action is
(`version`, `actionType`), then what a program for it may contain (its operations, and for
an OpenQASM action the two pragma lists and the array limits that schema defines), then the
constraint flags a program must respect, and the result types it may ask for LAST. So in an
OpenQASM entry the flags now follow `forbiddenArrayOperations` with nothing between them,
in the schema's own order (`requiresAllQubitsMeasurement`, `supportPhysicalQubits`,
`requiresContiguousQubitIndices`, `supportsPartialVerbatimBox`,
`supportsUnassignedMeasurements`, `disabledQubitRewiringSupported`), and
`supportedResultTypes` closes the entry; the composer used to insert the result types before
the flags and the flags in an order of its own (`src/state.rs`, `action_properties`). The
legacy `braket.ir.jaqcd.program` entry and the entries of the families that name no gates
already carried their members in that order, so their text is unchanged.

Pinned by `an_action_entry_carries_its_members_in_its_action_schema_s_order`
(`tests/all/device_capabilities.rs`), which walks every action entry of every published
device over HTTP, asserts the entry's whole member list against the published order written
out per program language, asserts the result types close a gate-model entry, and asserts
the published order is not the sorted one.

Residue, still diverging on replay (the key
`braket|GetDevice|2xx->2xx|$.deviceCapabilities`): hypothesis (b), the `description` text an
exported Braket device-schema carries on the model it describes and on each model it
defines. That text is documentation of the device-schema PACKAGE, not data of the device
catalog this emulator holds, and the replay withholds the recorded values while this
report's printed expected text is clipped at `forbiddenArrayOperations` — so there is
nothing to reproduce it from, and none was invented to reach equality. A later report that
carries the recorded tail (the exported schema's descriptions, or the member order after
`forbiddenArrayOperations` if it is still not the one above) should reopen this one.
