Issue-Source: trace-sweep-divergence
Issue-Trace: create-suite-definition-root-group-length-bound
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-suite-definition-root-group-length-bound
Issue-Shape-Id: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Key: iotdeviceadvisor|GetSuiteDefinition|2xx->2xx|$.suiteDefinitionConfiguration.rootGroup
Issue-Finder-Service: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Trace-Services: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Commit: ee1cb044e9ef99277e3ea5ed655d961bf37244fc

# iotdeviceadvisor GetSuiteDefinition answers a root group at RootGroup's length bound in the caller's raw form, not the form Device Advisor serves

> _Note: this issue was identified against the code base at commit `ee1cb044e9ef99277e3ea5ed655d961bf37244fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSuiteDefinition

## Description
One net-new root cause in the iotdeviceadvisor emulator, grounded in a replayed wire fixture of simparity-wire-aws-v1. It is the only divergence cluster of this replay that the report marked neither stub-blocked nor owned by an open issue.

Cause 1 of 1: a suite definition created with a rootGroup document AT RootGroup's published length bound is read back by GetSuiteDefinition in the caller's raw text, instead of in the form Device Advisor stores and serves a root group in. The emulator applies its root-group reading (completing each `test` block's member set and answering the document in one canonical, sorted-member serialization) only while the resulting document still fits RootGroup's published `@length max 2048`; a document whose completion would cross that bound is abandoned and the caller's bytes are answered verbatim, so the SAME document is served in two different forms depending only on its length.

AWS: Smithy (services/service-com-amazonaws-iotdeviceadvisor-iotsenateservice/smithy-model/com-amazonaws-iotdeviceadvisor-iotsenateservice.json): GetSuiteDefinition is GET /suiteDefinitions/{suiteDefinitionId}, success code 200, output member suiteDefinitionConfiguration -> SuiteDefinitionConfiguration; SuiteDefinitionConfiguration$rootGroup -> RootGroup, a plain string with @length min 0 max 2048 and no pattern; errors ValidationException (400), ResourceNotFoundException (404), InternalServerException (500). The model says nothing about the JSON DOCUMENT inside rootGroup, so what Device Advisor does to that document is recorded behavior only: the service stores a submitted root group in its OWN form and every read answers that form, which the recording of this fixture asserts as a shape rather than as a literal (the fixture's expectation for $.suiteDefinitionConfiguration.rootGroup is reported as '<shaped-not-asserted>', i.e. the recorded document's structure, because the per-node values it carries are per-resource). That form is NOT length-dependent: the published 2048 is a bound on what a request may SEND, not a budget the service spends when it serializes what it serves — this crate's own state/occupancy.rs lines 18-23 record that the service serves a root group longer than the published maximum and that is why the store keeps up to 32*2048 characters of one. So a root group at the bound is answered in the same form as a short one.
Emulator: GetSuiteDefinition answers HTTP 200 (status matches) with a suiteDefinitionConfiguration.rootGroup whose structure does not match the recorded one: it is the caller's submitted text byte for byte. This is visible in the answered member order — the nested node comes back as {"name":"limit-group","configuration":{},"tests":[...]} with `name` BEFORE `configuration`, which is the caller's order and not the sorted order the emulator's own canonical serialization produces (`configuration` sorts before `name`), proving the normalization path was skipped entirely for this document rather than applied and matched.
Why: a client cannot rely on the shape of a root group it reads back. Submit a document and the answer's form depends on its length: a document comfortably under the bound comes back completed and canonically serialized, and the same document padded to the bound comes back exactly as sent. Any client that parses the read-back document and reads a member of a `test` block (or, per the related finding below, a per-node identifier) without first testing for its presence works against short suites and breaks against a suite at the bound, with no error anywhere to explain it — both calls returned 200.
Fix: the suite-definition state's root-group reading, services/service-com-amazonaws-iotdeviceadvisor-iotsenateservice/src/state/root_group.rs — the ceiling check in normalized_root_group that discards the completed document and returns the caller's text when the completion exceeds RootGroup's published maximum. The form a stored root group is served in must not depend on the document's length (the store already keeps documents far past 2048; see state/occupancy.rs). Reached from the CreateSuiteDefinition and UpdateSuiteDefinition handlers through crate::state::resolved_configuration -> stored_root_group, and served unchanged by the read (src/ops/get_suite_definition.rs lines 192-205 clone the stored configuration and never re-read it).
Traces: create-suite-definition-root-group-length-bound#task#3, create-suite-definition-root-group-length-bound#task#5.

Related open issues, none of which covers this cluster (the replay report marked it owned_by nothing): 20261231T121246Z-iotdeviceadvisor-2-net-new-causes-a-stored-rootgroup.md, Cause 1, reports from the BEHAVIORAL corpus that a stored rootGroup carries no service-assigned per-node `id` — the same member family, but it carries only that behavioral check's replay keys and no fixture step of this wire corpus, so this fixture's read-back of a root group at the length bound stays un-gated by it, and a fixer who adds per-node ids but leaves the length-driven fallback in place will still answer THIS document in the caller's raw form. 20261229T213607Z-iotdeviceadvisor-returns-generic-framework-validation-text-instead-of.md concerns the TEXT of 400 refusals, not a 200 body. 20261126T104537Z and 20261121T044054Z concern the endpoint address GetEndpoint/StartSuiteRun announce.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 17 fixtures replayed, 123 steps, 110 passed, 13 mismatched, 0 errored, 0 blocked, score 89.4%, 6 divergence clusters). Five clusters are owned by 20261229T213607Z-iotdeviceadvisor-returns-generic-framework-validation-text-instead-of.md; this is the sixth and is owned by nothing.

Cause 1 — root group at the length bound read back unnormalized:
  fixture create-suite-definition-root-group-length-bound, step task#3, service iotdeviceadvisor, operation GetSuiteDefinition, verdict mismatch, expected_status 200, actual_status 200
  detail: `$.suiteDefinitionConfiguration.rootGroup: value_mismatch (expected '<shaped-not-asserted>', got '{"configuration":{},"tests":[{"name":"limit-group","configuration":{},"tests":[{"name":"ccccccc…(padding to the bound)…"'`
  affected (2): create-suite-definition-root-group-length-bound#task#3, create-suite-definition-root-group-length-bound#task#5
  divergence_key: service=iotdeviceadvisor|GetSuiteDefinition|status=200->200|keys=$.suiteDefinitionConfiguration.rootGroup
  Shape evidence in the actual value: the nested node is answered as {"name":"limit-group","configuration":{},…} — caller order, not the emulator's own sorted canonical order — so normalized_root_group returned the input text unchanged for this document.
  Smithy: GetSuiteDefinition GET /suiteDefinitions/{suiteDefinitionId} code 200; SuiteDefinitionConfiguration$rootGroup -> RootGroup, string, @length 0..2048, no pattern, required; errors ValidationException 400, ResourceNotFoundException 404, InternalServerException 500.
  Emulator source: src/state/root_group.rs lines 81-87 (MAX_ROOT_GROUP_LENGTH = 2048, 'the longest root group a read may answer'), lines 112-125 (normalized_root_group: `if completed.chars().count() > MAX_ROOT_GROUP_LENGTH { return root_group.to_string(); }`), lines 95-100 (stored_root_group, the one reading both the create and the update path use), and its own unit test at lines 298-311/348-390 ('a document the completion would push past the modelled maximum' is asserted to be stored unchanged — the behavior this fixture contradicts); src/state/occupancy.rs lines 18-23 (the store keeps 32*2048 characters of a root group precisely because 'the service serves a longer document'); src/ops/get_suite_definition.rs lines 192-205 (the read clones the stored configuration verbatim).

Per-run values — the suite definition id and ARN, the account and region, the padding characters and the timestamps — are from this environment and are not part of the requirement; the requirement is that the FORM of the answered document does not depend on its length.

## Steps to Reproduce
Cause 1 (root group at the length bound read back unnormalized):
1. Boot the emulator from this checkout and point an iotdeviceadvisor client at it.
2. Call CreateSuiteDefinition with a non-qualification suiteDefinitionConfiguration whose rootGroup is a well-formed document holding a nested group and one case with a `test` block that omits a member of that block (e.g. {"configuration":{},"tests":[{"name":"limit-group","configuration":{},"tests":[{"name":"c","configuration":{},"test":{"id":"MQTT_Connect","version":"0.0.0"}}]}]}), padded with repeated characters inside the inner group name until the document is exactly 2048 characters. Note suiteDefinitionId.
3. Call GetSuiteDefinition for that id and compare suiteDefinitionConfiguration.rootGroup with the document you sent: it is byte-identical, in your own member order, with the `test` block left as you wrote it.
4. Repeat steps 2-3 with the SAME document shortened (fewer padding characters, e.g. 500 characters total): now the answer comes back completed and in sorted member order. The two answers having different FORMS for the same document is the divergence — AWS's read-back form does not depend on the document's length.
5. Re-replay fixture create-suite-definition-root-group-length-bound (task#3 and task#5) to confirm the fix.
