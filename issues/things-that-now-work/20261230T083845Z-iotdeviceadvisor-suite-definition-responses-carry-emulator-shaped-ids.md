Issue-Source: trace-sweep-divergence
Issue-Trace: create-suite-definition-root-group-length-bound
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-suite-definition-root-group-length-bound iotdeviceadvisor-create-suite-definition-client-token-character-range iotdeviceadvisor-create-suite-definition-device-role-arn-validated-by-role-not-length iotdeviceadvisor-create-suite-definition-tag-count-bound iotdeviceadvisor-create-suite-definition-tag-key-length-bound iotdeviceadvisor-create-suite-definition-tag-value-length-bound list-suite-definitions-max-results-range
Issue-Shape-Id: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Key: iotdeviceadvisor|CreateSuiteDefinition|2xx->2xx|$.createdAt
Issue-Key: iotdeviceadvisor|CreateSuiteDefinition|2xx->2xx|$.suiteDefinitionArn
Issue-Key: iotdeviceadvisor|CreateSuiteDefinition|2xx->2xx|$.suiteDefinitionId
Issue-Key: iotdeviceadvisor|GetSuiteDefinition|2xx->2xx|$.createdAt
Issue-Key: iotdeviceadvisor|GetSuiteDefinition|2xx->2xx|$.lastModifiedAt
Issue-Key: iotdeviceadvisor|GetSuiteDefinition|2xx->2xx|$.suiteDefinitionConfiguration.rootGroup
Issue-Key: iotdeviceadvisor|ListSuiteDefinitions|2xx->2xx|$.suiteDefinitionInformationList[*].createdAt
Issue-Key: iotdeviceadvisor|ListSuiteDefinitions|2xx->2xx|$.suiteDefinitionInformationList[*].suiteDefinitionId
Issue-Finder-Service: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Trace-Services: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Commit: 11182def7e94b9661fd7d4b2822bed4a0275b396

# iotdeviceadvisor suite-definition responses carry emulator-shaped ids, timestamps and root-group document

> _Note: this issue was identified against the code base at commit `11182def7e94b9661fd7d4b2822bed4a0275b396`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSuiteDefinition

## Description
Five net-new wire-replay divergence clusters of the iotdeviceadvisor emulator, all on 200-status suite-definition responses whose SHAPE the fixtures assert (the recording marks the volatile value itself '<shaped-not-asserted>', so only the value's form is at stake). They are bundled because they share one service; a fixer must close ALL FIVE causes before submitting. They reduce to three defects in the suite-definition record the emulator mints and reads back: the id it mints, the precision of the timestamps it stamps, and the root-group document it stores in place of the caller's. NOTE: the id form is also described by the OPEN behavioral issue 20261229T140800Z-iotdeviceadvisor-2-net-new-causes-createsuitedefinition-mints-a.md (corpus simparity-behavioral-aws-v1); that issue carries no wire replay key for any of the steps below, so these wire causes are filed here and are not covered by it.

Cause 1 of 5: CreateSuiteDefinition answers a suiteDefinitionId (and the suiteDefinitionArn built from it) in the wrong FORM. Fixture create-suite-definition-root-group-length-bound, step task#2 (cluster also covers task#4).
AWS: Smithy (com-amazonaws-iotdeviceadvisor-iotsenateservice): CreateSuiteDefinition is POST /suiteDefinitions, code 200; CreateSuiteDefinitionResponse.suiteDefinitionId -> UUID @length min 12 max 36, suiteDefinitionArn -> AmazonResourceName @length 20..2048. The model bounds the length only and pins no pattern, so the id's form is recorded behavior only: Device Advisor mints an opaque 12-character identifier of lower-case letters and digits (^[a-z0-9]{12}$, the shape's length floor), and the ARN is arn:<partition>:iotdeviceadvisor:<region>:<account>:suitedefinition/<that id>. The id VALUE is per-resource and never a requirement; its LENGTH (12) and CHARACTER SET (lower-case alphanumeric, no hyphens) are.
Emulator: 200, but suiteDefinitionId is a 36-character hyphenated canonical UUID v4 and suiteDefinitionArn embeds it (replay: '$.suiteDefinitionId: value_mismatch (expected <shaped-not-asserted>, got a hyphenated 8-4-4-4-12 UUID)', '$.suiteDefinitionArn: ... got arn:...:suitedefinition/<that UUID>'). src/state.rs new_uuid() returns ::emulator_telemetry::BatchId::random() (a hyphenated uuid::Uuid::new_v4), and src/ops/create_suite_definition.rs calls it for the definition id, then builds the ARN as suitedefinition/{id}.
Why: this id is the httpLabel of GetSuiteDefinition, UpdateSuiteDefinition, DeleteSuiteDefinition, StartSuiteRun and ListSuiteRuns and is embedded in suite-run ARNs. A client that pins Device Advisor's id form (a regex, a fixed-width key or column, an ARN resource-portion parser) mismatches on every suite it creates even though every call returned 200, and an id recorded against real AWS cannot be round-tripped into the emulator or back.
Fix: the id minting the CreateSuiteDefinition handler uses (the shared mint in the service state) must produce 12 lower-case alphanumeric characters, with the ARN and every stored cross-reference derived from it.
Traces: create-suite-definition-root-group-length-bound#task#2, #task#4.

Cause 2 of 5: GetSuiteDefinition answers a suiteDefinitionConfiguration.rootGroup that the emulator REWROTE, not the document the caller stored. Fixture create-suite-definition-root-group-length-bound, step task#3 (cluster also covers task#5).
AWS: Smithy: GetSuiteDefinition is GET /suiteDefinitions/{suiteDefinitionId}, code 200; SuiteDefinitionConfiguration.rootGroup -> RootGroup, a plain string with @length min 0 max 2048 and no document semantics, no pattern and no normalization trait. rootGroup is therefore opaque to the service on the wire: recorded behavior only — a read answers the caller's own text, character for character, including its key order, spacing and exactly the members the caller wrote.
Emulator: the read answers a re-serialized document. src/state/root_group.rs normalized_root_group() parses the caller's JSON, inserts every member of TEST_BLOCK_MEMBERS = ["id", "testCase", "version"] that a 'test' block omits as an explicit null, and returns serde_json's own serialization of the tree (document.to_string(), i.e. serde's key order and spacing), and src/state.rs resolved_configuration() applies it on the way into the store, so GetSuiteDefinition, ListSuiteDefinitions and UpdateSuiteDefinition all answer the rewritten text. Replay: '$.suiteDefinitionConfiguration.rootGroup: value_mismatch (expected <shaped-not-asserted>, got {"configuration":{},"tests":[{"name":"limit-group",...}]})' — the stored form differs from the submitted one.
Why: a client that round-trips its suite definition (create, read back, diff, re-submit on change) sees members it never wrote and a document whose length and text differ from what it stored; a declared-against-reported comparison never terminates clean, and a configuration-management client re-submits a document it believes changed on every pass. Filling members also silently pushes a document toward RootGroup's 2048 bound.
Fix: the suite-definition state's root-group handling (src/state/root_group.rs, applied from resolved_configuration) — store and answer rootGroup as the opaque string the caller sent; if the execution planner needs the filled-out member set, fill it in the planner's own in-memory view, never in the stored/served value.
Traces: create-suite-definition-root-group-length-bound#task#3, #task#5.

Cause 3 of 5: CreateSuiteDefinition stamps createdAt with sub-millisecond precision. Fixture iotdeviceadvisor-create-suite-definition-client-token-character-range, step task#2 (cluster covers 7 steps across the client-token, device-role-arn, tag-count, tag-key-length and tag-value-length fixtures).
AWS: Smithy: CreateSuiteDefinitionResponse.createdAt -> Timestamp (no timestampFormat trait), so the restJson1 default applies and the member is serialized as epoch-seconds, a JSON number. The precision is recorded behavior only: AWS service clocks are millisecond-resolution, so an epoch-seconds timestamp carries at most three fractional digits (e.g. 1718052000 or 1718052000.123) and never sub-millisecond digits.
Emulator: '$.createdAt: value_mismatch (expected <shaped-not-asserted>, got 1798619578.2936184)' — seven fractional digits, i.e. sub-microsecond precision straight off std::time::SystemTime::now() (src/ops/create_suite_definition.rs, `let now = SystemTime::now()` stored as SuiteDefinition.created_at and serialized via `stored.created_at.into()`).
Why: the number of fractional digits is part of the wire shape. A client that compares the serialized timestamp text, re-emits it, or feeds it to a parser accepting at most millisecond precision diverges from AWS even though the call succeeded; recordings taken against the emulator cannot be matched against AWS-shaped ones.
Fix: the suite-definition state/handler clock — truncate the minted creation and modification instants to millisecond precision before storing them (or truncate in this service's timestamp serialization), so every member projected off the stored record carries at most three fractional digits.
Traces: iotdeviceadvisor-create-suite-definition-client-token-character-range#task#2, #task#4; iotdeviceadvisor-create-suite-definition-device-role-arn-validated-by-role-not-length#task#3; iotdeviceadvisor-create-suite-definition-tag-count-bound#task#2; iotdeviceadvisor-create-suite-definition-tag-key-length-bound#task#2; iotdeviceadvisor-create-suite-definition-tag-value-length-bound#task#2, #task#5.

Cause 4 of 5: GetSuiteDefinition answers createdAt AND lastModifiedAt with the same sub-millisecond precision. Fixture iotdeviceadvisor-create-suite-definition-client-token-character-range, step task#3 (cluster covers 7 read steps across the same five fixtures).
AWS: Smithy: GetSuiteDefinitionResponse.createdAt and .lastModifiedAt -> Timestamp, restJson1 epoch-seconds; at most millisecond precision as above (recorded behavior only).
Emulator: '$.createdAt: ... got 1798619578.2936184' and '$.lastModifiedAt: ... got 1798619578.2936184' — seven fractional digits on both members, read back off the stored SuiteDefinition.created_at / .last_modified_at.
Why: same as cause 3, and it affects every later read of the resource, not just the create response, so a client that polls the definition keeps seeing a timestamp of a precision AWS never emits.
Fix: same state/handler clock as cause 3 — truncating at the point the instants are minted fixes the create response and every projection of the record together; confirm the read path (GetSuiteDefinition) answers the truncated value.
Traces: iotdeviceadvisor-create-suite-definition-client-token-character-range#task#3, #task#5; iotdeviceadvisor-create-suite-definition-device-role-arn-validated-by-role-not-length#task#4; iotdeviceadvisor-create-suite-definition-tag-count-bound#task#3; iotdeviceadvisor-create-suite-definition-tag-key-length-bound#task#3; iotdeviceadvisor-create-suite-definition-tag-value-length-bound#task#3, #task#6.

Cause 5 of 5: ListSuiteDefinitions carries both defects into its list entries. Fixture list-suite-definitions-max-results-range, step task#4.
AWS: Smithy: ListSuiteDefinitions is GET /suiteDefinitions, code 200, output suiteDefinitionInformationList -> SuiteDefinitionInformationList of SuiteDefinitionInformation {suiteDefinitionId -> UUID @length 12..36, createdAt -> Timestamp, ...}. The list entry reports the same id form and the same epoch-seconds timestamp as the per-resource reads: a 12-character lower-case alphanumeric id and at most millisecond precision (recorded behavior only for both forms).
Emulator: '$.suiteDefinitionInformationList[0].suiteDefinitionId: value_mismatch (expected <shaped-not-asserted>, got a hyphenated 36-char UUID)' and '$.suiteDefinitionInformationList[0].createdAt: ... got 1798619589.718779)'.
Why: the list is how a client enumerates suites it did not create in this session; both the key it indexes on and the timestamp it sorts/compares on are of a form AWS never produces, so pagination and listing clients that pin either diverge.
Fix: nothing of its own — ListSuiteDefinitions projects the stored record, so it is fixed by causes 1 and 3; it is listed as its own cause because it is a separate replay cluster that must be re-replayed to confirm the fix reaches the list projection.
Traces: list-suite-definitions-max-results-range#task#4.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 123 steps, 93 passed, 30 mismatched, score 75.6%, emulator_up=true. Ten divergence clusters; five are owned by the open issue 20261229T213607Z-iotdeviceadvisor-returns-generic-framework-validation-text-instead-of.md (the generic ValidationException text) and are NOT part of this issue. The five clustered here are the net-new ones (owned_by empty, stub_path empty).

Cause 1 — create-suite-definition-root-group-length-bound#task#2 (CreateSuiteDefinition), expected 200 / actual 200, affected: task#2, task#4.
  detail: $.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1798619602.5120482)
          $.suiteDefinitionArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:iotdeviceadvisor:us-west-2:000000000000:suitedefinition/9b391568-d178-421e-980b-571b9f9a7825')
          $.suiteDefinitionId: value_mismatch (expected '<shaped-not-asserted>', got '9b391568-d178-421e-980b-571b9f9a7825')
  Expected shape: suiteDefinitionId matching ^[a-z0-9]{12}$ and suiteDefinitionArn = arn:<partition>:iotdeviceadvisor:<region>:<account>:suitedefinition/<that id>. Actual: a 36-character hyphenated UUID (the concrete UUID and the region/account above are per-run values, not requirements).
  Emulator source: services/service-com-amazonaws-iotdeviceadvisor-iotsenateservice/src/state.rs lines 1506-1519 (new_uuid() = emulator_telemetry::BatchId::random(), documented as 'a random v4 UUID, 36 characters'); src/ops/create_suite_definition.rs lines 299-300 (let id = crate::state::new_uuid(); let arn = crate::state::arn(&region, &format!("suitedefinition/{id}"))).

Cause 2 — create-suite-definition-root-group-length-bound#task#3 (GetSuiteDefinition), expected 200 / actual 200, affected: task#3, task#5.
  detail: $.createdAt and $.lastModifiedAt value_mismatch (got 1798619602.5120482), and
          $.suiteDefinitionConfiguration.rootGroup: value_mismatch (expected '<shaped-not-asserted>', got '{"configuration":{},"tests":[{"name":"limit-group","configuration":{},"tests":[{"name":"cccc…"}]}]}') — serde-serialized text, not the caller's submitted text.
  Emulator source: src/state/root_group.rs lines 59-71 (normalized_root_group: parse, fill_test_blocks(), return document.to_string()) and lines 43/81-105 (TEST_BLOCK_MEMBERS = ["id","testCase","version"] inserted as Value::Null when absent); src/state.rs line 1356 (configuration.root_group = normalized_root_group(&configuration.root_group) inside resolved_configuration), reached from src/ops/create_suite_definition.rs line 247. The module header states the rewrite is deliberate — it is the behavior that diverges.
  Smithy: SuiteDefinitionConfiguration.rootGroup -> RootGroup, type string, @length min 0 max 2048; no pattern, no document/normalization trait — an opaque string.

Cause 3 — iotdeviceadvisor-create-suite-definition-client-token-character-range#task#2 (CreateSuiteDefinition), expected 200 / actual 200, affected 7 steps: client-token-character-range#task#2/#task#4, device-role-arn-validated-by-role-not-length#task#3, tag-count-bound#task#2, tag-key-length-bound#task#2, tag-value-length-bound#task#2/#task#5.
  detail: $.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1798619578.2936184) — 7 fractional digits.
  Expected shape: epoch-seconds with at most 3 fractional digits. Emulator source: src/ops/create_suite_definition.rs line 243 (let now = ::std::time::SystemTime::now()) stored at lines 303-311 and serialized at lines 342-347 (created_at: Some(stored.created_at.into())).

Cause 4 — iotdeviceadvisor-create-suite-definition-client-token-character-range#task#3 (GetSuiteDefinition), expected 200 / actual 200, affected 7 steps: client-token-character-range#task#3/#task#5, device-role-arn-validated-by-role-not-length#task#4, tag-count-bound#task#3, tag-key-length-bound#task#3, tag-value-length-bound#task#3/#task#6.
  detail: $.createdAt and $.lastModifiedAt: value_mismatch (expected '<shaped-not-asserted>', got 1798619578.2936184).

Cause 5 — list-suite-definitions-max-results-range#task#4 (ListSuiteDefinitions), expected 200 / actual 200.
  detail: $.suiteDefinitionInformationList[0].createdAt: value_mismatch (got 1798619589.718779)
          $.suiteDefinitionInformationList[0].suiteDefinitionId: value_mismatch (got 'a8700205-9883-4127-87a5-3168fbc37f1a')
  Smithy: SuiteDefinitionInformation.suiteDefinitionId -> UUID @length 12..36; .createdAt -> Timestamp ('Date (in Unix epoch time) when the test suite was created').

In every one of the five clusters the HTTP status matched (200 -> 200) and no header diverged: the divergence is the FORM of the body values the emulator mints and stores.

## Steps to Reproduce
1. Boot the emulator from this checkout (the wire corpus replay reports emulator_up=true, /__admin/health 200).
2. Create an IAM role trusted by iotdeviceadvisor.amazonaws.com to use as devicePermissionRoleArn.
3. Cause 1 + 3: call CreateSuiteDefinition (POST /suiteDefinitions) with suiteDefinitionConfiguration={"suiteDefinitionName":"<name>","rootGroup":"<a root-group document whose test block omits testCase and version>","devicePermissionRoleArn":"<role arn>"}. Observe suiteDefinitionId is a 36-character hyphenated UUID (expected 12 lower-case alphanumerics), suiteDefinitionArn embeds it, and createdAt is an epoch-seconds number with 7 fractional digits (expected at most 3).
4. Cause 2 + 4: call GetSuiteDefinition (GET /suiteDefinitions/{suiteDefinitionId}) for that id. Compare suiteDefinitionConfiguration.rootGroup byte-for-byte with what step 3 submitted: the emulator answers a re-serialized document with "testCase":null and "version":null inserted into each test block. createdAt and lastModifiedAt again carry 7 fractional digits.
5. Cause 5: call ListSuiteDefinitions (GET /suiteDefinitions?maxResults=...). Each suiteDefinitionInformationList entry carries the same UUID-form suiteDefinitionId and the same sub-millisecond createdAt.
6. Re-replay the wire corpus to confirm a fix, specifically fixtures create-suite-definition-root-group-length-bound (task#2-#5), iotdeviceadvisor-create-suite-definition-client-token-character-range (task#2-#5), iotdeviceadvisor-create-suite-definition-device-role-arn-validated-by-role-not-length (task#3-#4), iotdeviceadvisor-create-suite-definition-tag-count-bound (task#2-#3), iotdeviceadvisor-create-suite-definition-tag-key-length-bound (task#2-#3), iotdeviceadvisor-create-suite-definition-tag-value-length-bound (task#2-#3, #task#5-#6) and list-suite-definitions-max-results-range (task#4).
