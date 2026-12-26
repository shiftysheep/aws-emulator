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
Issue-Commit: c0fb49aaef0dfd626b5895ed24d63339f345f228

# GetDevice serves a deviceCapabilities text unequal to SV1's published document

> _Note: this issue was identified against the code base at commit `c0fb49aaef0dfd626b5895ed24d63339f345f228`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDevice

## Description
Cause 1 of 1: GetDevice answers 200 for a published device but the `deviceCapabilities` member it carries is not that device's published capability document. Fixture braket-search-and-inspect-devices, step task#2 (GetDevice on the Amazon Braket state-vector simulator, arn:aws:braket:::device/quantum-simulator/amazon/sv1). Replay reports `$.deviceCapabilities: value_mismatch`, expected status 200 / actual status 200, divergence key `service=braket|GetDevice|status=200->200|keys=$.deviceCapabilities`, affected_count 1. The cluster is neither stub-blocked (stub_path empty) nor owned by an open issue (owned_by empty).

AWS: Smithy (services/service-com-amazonaws-braket-braket/smithy-model/com-amazonaws-braket-braket.json) — GetDevice is GET /device/{deviceArn}, success 200 (codeDefaulted: true); output member `deviceCapabilities` targets `JsonValue`, is @required and carries @mediaType("application/json"), documented only as "Details about the capabilities of the device." The model therefore constrains the member's presence and media type and says NOTHING about the document inside it: its contents are recorded behavior only. What the recording shows is the device's PUBLISHED Braket device-schema document carried verbatim as that member's string value — a `service` section (braketSchemaHeader `braket.device_schema.device_service_properties` v1, executionWindows, shotsRange, deviceCost {price, unit}, deviceDocumentation {imageUrl, summary, externalDocumentationUrl}, updatedAt), an `action` map keyed by action type whose entries carry that action schema's members, a `deviceParameters` section holding the device's published device-parameter JSON Schema, the document-level `braketSchemaHeader` naming the device-capability schema of the device's family, and the device's own computing-properties section (`paradigm` for a gate-model device). Because the member is published TEXT that clients cache, fingerprint and diff, its member set, member ORDER and the bytes between its tokens are all part of what AWS serves. In the recorded document the schema names, section keys and the action-schema vocabulary (gate catalog, pragma lists, maximumQubitArrays/maximumClassicalArrays, forbiddenArrayOperations) are the document's fixed text; the per-device values (shot range, deviceCost price and unit, summary, imageUrl, updatedAt, qubit count) are the catalog row of the device the request names. No status, error code or error message is at issue here: both sides answer HTTP 200 with no error and the rest of the response shape matches.

Emulator: answers 200 with a `deviceCapabilities` string whose text is not that document. The handler copies the stored string through unchanged (src/ops/get_device.rs, the GetDeviceOutput construction), and the string is composed per seed row by `crate::state::capabilities_document`, which renders `service`, one `action` entry per action type, `deviceParameters`, the document-level `braketSchemaHeader` and then the computing-properties section, written through the published framing in src/state/published_capability_framing.rs.

Where the residual difference is NOT: the replay prints the expected document's leading text, and that prefix is reproduced exactly by the current composer — the whole `service` section in order (this device's seeded shotsRange [0, 100000], deviceCost {price 0.075, unit "minute"}, the summary, the fingerprinted imageUrl, the externalDocumentationUrl built from the guide's device page and the simulator anchor, updatedAt "2022-06-22T10:18:00"), and the `braket.ir.openqasm.program` entry's `version` ["1.0"], `actionType`, `supportedOperations` (the standard gate catalog followed by the provider-native gpi/gpi2/ms), `supportedPragmas`, `forbiddenPragmas` (state_vector and density_matrix first, then the ten noise pragmas in published order), `maximumQubitArrays` 1, `maximumClassicalArrays` 1 and `forbiddenArrayOperations`. The published framing — one space after every member-name colon and every separating comma, nothing else between tokens — is what the recorded text shows and what the framing module writes, and `preserve_order` is enabled for this crate's serde_json, so insertion order is kept. The divergence is therefore in the sections the recorded prefix stops before: the remainder of each action entry (`supportedResultTypes` and the six OpenQASM constraint booleans), the second (`braket.ir.jaqcd.program`) action entry, the published `deviceParameters` schema, the document-level `braketSchemaHeader`, and the `paradigm` computing-properties section.

Hypothesis: the likeliest residual is the published `deviceParameters` schema. src/state/published_device_parameters.rs composes it as `$schema` / `title` / `type` / `properties` / `required` / `definitions`, with no per-property `title` or `description` entries, whereas a published Braket device-schema document carries a title (and description) on the model and on each described property. The result-type shot ranges, hypothesised by the previous issue on this member, have since been reworked into the three-way ResultTypeShots classification (Measured -> 1..max, MeasuredOrExact -> min..max, Exact -> 0..0), so for this device they now read Sample 1..100000, Expectation/Variance/Probability 0..100000, Amplitude and AdjointGradient 0..0 — plausible, but equally unverified. Neither the model nor the replay detail states the tail, so a fixer must diff the two documents section by section rather than take either as given; the replay clips the expected text at `forbiddenArrayOperations` and never prints the actual.

Why: the capability document is the contract a Braket client reads BEFORE it submits anything. The Braket SDK and any client that validates locally decide from it which operations, pragmas and result types a program may use, how many shots each result type needs, and whether its own `deviceParameters` document will be accepted. A document whose tail sections differ from the published one makes a client build a program or a parameters document the service then refuses, or refuse one the service would have accepted; and because the member is published text, a client that caches, fingerprints or diffs it sees a change nobody published.

Fix: the capability-document composer in the braket service's state module — `capabilities_document` and the section helpers it calls (`action_properties`, `supported_result_types`, `action_result_types`, `device_parameters_schema`, `device_properties`, `capabilities_schema`, `device_properties_schema`), the published-schema builder in src/state/published_device_parameters.rs, and the seed rows they read. Each published device's document must be reproduced as published, member set, member order and framing included. This is not a handler, serializer or state-mutation defect: the handler serves the stored string verbatim and the response envelope is already correct.

History: every earlier issue on this member is RESOLVED, so none covers this failure — 20261220T095920Z-braket-getdevice-capability-document-tail-sections-diverge-from.md (fixed) named the same tail sections and the then-current shot-range derivation; 20261216T010551Z, 20261211T151057Z, 20261128T191634Z, 20261124T121559Z, 20261208T124138Z (the imageUrl fingerprint) and 20261022T061137Z are likewise fixed. The one OPEN braket issue, 20261119T014646Z-braket-204-no-content-answers-omit-the-content.md, is about `content-length` on the 204 tag mutations and does not touch this document.

Traces: braket-search-and-inspect-devices#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator up: /__admin/health answered 200 and the :33661 data listener accepts): 39 steps total, 37 passed, 2 mismatched, 0 errored, 0 blocked, score 94.9%, 1 divergence cluster, bootstrap_signal false.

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
and continues with the remaining published sections (the rest of this action entry, the jaqcd action entry, deviceParameters, the document-level braketSchemaHeader and the paradigm section). The replay detail clips the expected text at that point and does not print the actual document.

Actual (emulator): HTTP 200, correct response shape and correct media type, but $.deviceCapabilities carries a different document text, so the whole member compares unequal.

Code evidence that the quoted prefix is NOT where the difference is, and that the composer is the component at fault (paths relative to services/service-com-amazonaws-braket-braket/):
- src/ops/get_device.rs:241-250 — the handler copies `device.device_capabilities` through verbatim; no composition happens per request.
- src/state.rs:1725-1784 — `capabilities_document` composes service / action / deviceParameters / braketSchemaHeader / computing-properties in exactly the recorded order and writes it through the published framing.
- src/state.rs:1331-1356 — the SV1 seed row carries the shotsRange (0, 100000), cost (0.075, "minute"), summary, fingerprinted image_url and published_at "2022-06-22T10:18:00" the recorded `service` section states.
- src/state.rs:1191-1230 with :1941-1949 — GATE_MODEL_OPERATIONS plus this device's (empty) native gates reproduce the recorded `supportedOperations` exactly, gpi/gpi2/ms included and in the recorded order.
- src/state.rs:1008-1044 and :2015-2045 — the pragma families and the sorting rule reproduce the recorded `supportedPragmas`/`forbiddenPragmas` lists and their order; :943-973 — ACTION_SCHEMA_VERSIONS ["1.0"], MAXIMUM_QUBIT_ARRAYS 1, MAXIMUM_CLASSICAL_ARRAYS 1 and FORBIDDEN_ARRAY_OPERATIONS reproduce the recorded values.
- src/state/published_capability_framing.rs:24-72 — the published framing (one space after each colon and comma, nothing else between tokens) is what the recorded text shows; Cargo.toml:26-31 enables serde_json's `preserve_order`, so insertion order is the published order.
- Remaining, unverified-against-the-recording sections: src/state.rs:1974-1998 (`supported_result_types`, per-result-type minShots/maxShots), :1908-1930 (the six OpenQASM constraint booleans), :1861-1866 with src/state/published_device_parameters.rs:56-97 (the published deviceParameters schema, which carries no per-property title/description), :2050-2064 (`device_properties`, the paradigm section) and :1809-1836 (the two schema-name helpers).

Every value quoted here is this device's published catalog value; no request id, clock time, host, port, generated name or per-run id takes part in the comparison.

## Steps to Reproduce
1. git_clone the repository and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus). One divergence cluster is reported.
3. Fixture braket-search-and-inspect-devices, step task#2: GET /device/arn%3Aaws%3Abraket%3A%3A%3Adevice%2Fquantum-simulator%2Famazon%2Fsv1 (GetDevice on the published Amazon Braket state-vector simulator), after the SearchDevices step that precedes it.
4. The emulator answers HTTP 200. Take the response body's `deviceCapabilities` string as TEXT (not as a parsed document) and compare it with the recorded one; the replay reports `$.deviceCapabilities: value_mismatch` with both statuses 200.
5. Diff the two documents section by section — service / each action entry / deviceParameters / the document-level braketSchemaHeader / the paradigm section — and also compare the raw text for member order and inter-token framing. The sections the recorded prefix covers (the whole service section, and the openqasm action entry through `forbiddenArrayOperations`) already agree byte for byte, so start the diff at `supportedResultTypes`, then the six OpenQASM constraint booleans, then the published `deviceParameters` schema, then the paradigm section.
6. Expected after a fix: the body's `deviceCapabilities` text equals the published document for that device byte for byte, and step task#2 passes (39/39, no divergence cluster).

## Resolution (what was fixed, and the residue that was not)

Fixed in the composer, over the WHOLE published inventory rather than the cited device:

* the `deviceParameters` section is now composed as the schema EXPORTED from that device's
  device-parameters model, which is the form the section's `definitions` + `$ref` +
  `allOf`-beside-`default` layout already followed: it is titled with the model's own name,
  each model it defines under `definitions` with that model's name, and every member it
  describes carries the title the exporter derives from the member's own name
  (`braketSchemaHeader` -> `Braketschemaheader`, `qubitCount` -> `Qubitcount`); a member
  whose model carries a default is published as `title`, `default`, then the reference, and a
  member described by a reference alone as that reference and nothing else. The JSON Schema
  dialect the section used to declare (`"$schema": ".../draft-07/schema#"`) is gone: the
  dialect is the exporter's, so the published document states the model, not the dialect;
* `action.<type>.supportedOperations` is now the catalog of THAT action's own program
  language rather than one catalog per device: the legacy `braket.ir.jaqcd.program` entry no
  longer publishes the OpenQASM `barrier` statement, for which the legacy instruction set has
  no counterpart, and does publish `unitary` — the instruction a legacy program names a
  caller-supplied matrix with, where an OpenQASM program asks for one with a pragma — among
  the standard gates at the position the published catalog carries it at, and only for a
  device with no native gate layer, which is the same rule that already decides the matrix
  pragmas.

Pinned by tests: `a_published_section_is_an_exported_model_schema` and
`an_exported_schema_titles_a_member_from_its_own_name`
(`src/state/published_device_parameters.rs`) walk every described member of every published
device's section and of each model it defines; the per-language operation rule is pinned over
HTTP, over the whole inventory and for both gate-model languages, by
`a_gate_model_entry_publishes_the_operations_the_service_accepts`
(`tests/all/device_capabilities.rs`), which carries a hand-written catalog per language.

Residue, still diverging on replay (the key
`braket|GetDevice|2xx->2xx|$.deviceCapabilities`): the served text is still not equal to the
recorded one, and the replay withholds the recorded values while this report's printed
expected text is clipped at `forbiddenArrayOperations`, so no further section can be diffed
from the evidence available. One difference is known and deliberately not papered over: an
exported schema also carries each model's own documentation text, which is text of the schema
package rather than anything this emulator holds — no description was invented to reach
equality, and nothing was fitted to the recording. A later report that carries the recorded
tail (the remainder of each action entry, the exported schema's descriptions, or the member
order after `forbiddenArrayOperations`) should reopen this one.
