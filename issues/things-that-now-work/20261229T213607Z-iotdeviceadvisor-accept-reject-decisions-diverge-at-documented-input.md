Issue-Source: trace-sweep-divergence
Issue-Trace: create-suite-definition-root-group-length-bound
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-suite-definition-root-group-length-bound iotdeviceadvisor-create-suite-definition-client-token-character-range iotdeviceadvisor-create-suite-definition-tag-value-length-bound iotdeviceadvisor-create-suite-definition-device-role-arn-validated-by-role-not-length iotdeviceadvisor-create-suite-definition-tag-key-length-bound list-suite-definitions-max-results-range
Issue-Shape-Id: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Key: iotdeviceadvisor|CreateSuiteDefinition|2xx->4xx|$.createdAt
Issue-Key: iotdeviceadvisor|CreateSuiteDefinition|2xx->4xx|$.suiteDefinitionArn
Issue-Key: iotdeviceadvisor|CreateSuiteDefinition|2xx->4xx|$.suiteDefinitionId
Issue-Key: iotdeviceadvisor|CreateSuiteDefinition|2xx->4xx|$.suiteDefinitionName
Issue-Key: iotdeviceadvisor|CreateSuiteDefinition|2xx->4xx|status
Issue-Key: iotdeviceadvisor|CreateSuiteDefinition|4xx->2xx|$.message
Issue-Key: iotdeviceadvisor|CreateSuiteDefinition|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iotdeviceadvisor|CreateSuiteDefinition|4xx->2xx|status
Issue-Key: iotdeviceadvisor|ListSuiteDefinitions|2xx->4xx|$.suiteDefinitionInformationList
Issue-Key: iotdeviceadvisor|ListSuiteDefinitions|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Trace-Services: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Commit: a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f

# iotdeviceadvisor accept/reject decisions diverge at documented input bounds

> _Note: this issue was identified against the code base at commit `a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSuiteDefinition

## Description
Three net-new root causes in the iotdeviceadvisor emulator, all grounded in replayed wire fixtures of simparity-wire-aws-v1 and all of the same family: the emulator decides ACCEPT vs REJECT differently from Device Advisor at the edge of a documented constraint — it refuses inputs that sit exactly ON an inclusive bound, and accepts inputs that lie outside a bound it does not check at all. They are bundled because they share one service; a fixer must close ALL THREE causes before submitting.

Cause 1 of 3: CreateSuiteDefinition refuses, with HTTP 400, a request whose members sit exactly on the inclusive maximum of their modelled constraint, where AWS accepts it with HTTP 200 and mints the definition.
AWS: Smithy (com-amazonaws-iotdeviceadvisor-iotsenateservice): CreateSuiteDefinition is POST /suiteDefinitions with success code 200; SuiteDefinitionConfiguration$rootGroup -> RootGroup @length min 0 max 2048; CreateSuiteDefinitionRequest$clientToken -> ClientToken @length min 1 max 64 @pattern ^[\u0021-\u007E]+$ @idempotencyToken; TagMap value -> String256 @length min 1 max 256. A Smithy @length max and @range max are INCLUSIVE, and a @pattern character range includes both endpoints, so a rootGroup of exactly 2048 characters, a clientToken built from the boundary characters of \u0021-\u007E and a tag value of exactly 256 characters are all valid input; the only modelled client error is ValidationException (400), and it must not be raised for them. The recording confirms the service's behavior: 200 with suiteDefinitionId, suiteDefinitionArn, suiteDefinitionName (the name sent in the request, e.g. the probe name) and createdAt.
Emulator: the request is refused with HTTP 400 and an empty success body. Replay output for this cause: `status: expected 200, got 400`, with `$.createdAt`, `$.suiteDefinitionArn`, `$.suiteDefinitionId` reported `missing` and `$.suiteDefinitionName: missing (expected 'sim2real-probe-iotda-lim-15df5859', got None)`. The same refusal reproduces for the at-bound clientToken step (iotdeviceadvisor-create-suite-definition-client-token-character-range#task#4) and the at-bound tag value step (iotdeviceadvisor-create-suite-definition-tag-value-length-bound#task#5), so it is the bound itself and not one member. Hypothesis: the shared boundary validator the request walk runs before `handle` (see services/service-com-amazonaws-iotdeviceadvisor-iotsenateservice/src/ops/create_suite_definition.rs lines 15-18 for the deserialize -> validate -> handle order, and the comment at services/service-com-amazonaws-iotdeviceadvisor-iotsenateservice/src/state.rs line 1262 attributing the bound check to it) compares with a strict instead of a non-strict relation, or counts UTF-8 BYTES where @length counts characters — the same validator reports its rejected value in bytes (`... [2049 bytes]`), which is what a byte-counting length check looks like.
Why: every caller that drives Device Advisor at a documented limit — a client that stores a maximum-size root-group document, an SDK that mints a 64-character idempotency token, a tagging policy that uses the full 256-character tag value — gets a hard 400 for a request real AWS accepts, and no suite definition is created. The failure is silent in the worst way: the client's own input is valid per the published model, so it has nothing to correct, and a retry fails identically.
Fix: the shared input-constraint validation stage that runs before the CreateSuiteDefinition handler (not the handler body, which never length-checks these members) — @length max, @range max and @pattern character-class endpoints must be treated as INCLUSIVE and @length must be measured in characters, not bytes.
Traces: create-suite-definition-root-group-length-bound#task#4 (representative), iotdeviceadvisor-create-suite-definition-client-token-character-range#task#4, iotdeviceadvisor-create-suite-definition-tag-value-length-bound#task#5.

Cause 2 of 3: CreateSuiteDefinition ACCEPTS, with HTTP 200, requests AWS refuses with ValidationException (400) — a deviceRoleArn that is well formed but is not a role Device Advisor can assume, and a tag key beyond TagMap's key bound.
AWS: Smithy: SuiteDefinitionConfiguration$devices -> DeviceUnderTestList (@length 0..2) of DeviceUnderTest{thingArn, certificateArn, deviceRoleArn -> AmazonResourceName @length 20..2048}; TagMap key -> String128 @length min 1 max 128; modelled client error ValidationException (400). The model cannot express either rule as a constraint on the operation, so for the role the rule is recorded behavior only: AWS resolves the device role ARN against IAM and refuses a role it cannot assume with ValidationException, HTTP 400, message `Invalid Request: There is an issue with your deviceRoleArn arn. Please make sure it’s a valid ARN and allow AWS Device Advisor to assume this.` — entirely FIXED text (note the `Invalid Request: ` prefix this service uses on prose-rule refusals and the U+2019 apostrophe in `it’s`); the offending ARN is NOT interpolated. The tag-key rule is the modelled key bound: a key longer than 128 characters is a ValidationException, not a stored tag.
Emulator: both requests return HTTP 200 and mint/modify a definition. Replay output for this cause: `status: expected 400, got 200`, `$.message: missing (expected 'Invalid Request: There is an issue with your deviceRoleArn arn. Please make sure it’s a valid ARN and allow AWS Device Advisor to assume this.', got None)` and `$headers.x-amzn-errortype: missing`. The cause is structural: `crate::state::definition_configuration_violation` (services/service-com-amazonaws-iotdeviceadvisor-iotsenateservice/src/state.rs line 1798, called from create_suite_definition.rs line 176) checks only the rootGroup prose rule and the ARN FORM of each device member (`arn_member_violation` over `DeviceIdentity::arn_members`, state.rs lines 1633-1639) — nothing resolves the role — and the shared constraint validator does not apply TagMap's KEY constraints at all, so an over-long key passes.
Why: the device role is the one credential the suite runs under, and CreateSuiteDefinition is where a caller learns it is wrong. A client that mistypes the role, points at a role whose trust policy omits iotdeviceadvisor.amazonaws.com, or writes a tag key past the limit, is told the definition was created; it then fails later (or never) instead of at the call that was actually invalid, and a pipeline that branches on ValidationException to repair its role wiring never takes that branch. The emulator also persists definitions and tags AWS would never have stored, so later reads, tag listings and quota behavior diverge from the recording onwards.
Fix: CreateSuiteDefinition's input validation — `crate::state::definition_configuration_violation` must resolve devicePermissionRoleArn and each device's deviceRoleArn against the IAM role registry (existence plus a trust policy admitting Device Advisor) and refuse with the modelled ValidationException carrying the fixed message above, in addition to its current ARN-form check; and the TagMap key constraint (@length 1..128) must be enforced on map KEYS, not only on values.
Traces: iotdeviceadvisor-create-suite-definition-device-role-arn-validated-by-role-not-length#task#5 (representative), iotdeviceadvisor-create-suite-definition-tag-key-length-bound#task#4, iotdeviceadvisor-create-suite-definition-tag-key-length-bound#task#5.

Cause 3 of 3: ListSuiteDefinitions refuses with HTTP 400 a maxResults that sits on the inclusive edge of its modelled range, where AWS answers 200 with the page.
AWS: Smithy: ListSuiteDefinitions is GET /suiteDefinitions, code 200, paginated (inputToken/outputToken nextToken, pageSize maxResults); ListSuiteDefinitionsRequest$maxResults -> MaxResults @range min 1 max 50 (inclusive on both ends); only modelled client error is ValidationException (400). A maxResults at the edge of 1..50 is therefore valid and the listing must answer 200 with suiteDefinitionInformationList holding the account's definitions (the recording shows the two probe definitions, each with createdAt, defaultDevices, intendedForQualification, isLongDurationTest, protocol MqttV3_1_1, suiteDefinitionId and suiteDefinitionName).
Emulator: HTTP 400 with no listing. Replay output: `status: expected 200, got 400` and `$.suiteDefinitionInformationList: missing (expected [{...two definitions...}], got None)`. The emulator's own paging code documents that the bound check happens upstream of it ("The boundary validator has already refused a `maxResults` outside `range 1..50`", state.rs line 1262), so the refusal comes from the same off-by-one boundary validator as Cause 1 — but it is a separate cause for the fixer because it is a separate shape (@range on an integer, not @length on a string) and a separate operation's page path.
Why: paginating clients routinely send the documented maximum page size (or the minimum, to walk one record at a time); against this emulator every such ListSuiteDefinitions fails with 400 and the caller can never enumerate its suite definitions, even though nothing in its request violates the published range.
Fix: the same shared input-constraint validation stage, for @range: min and max are inclusive, so maxResults == 1 and maxResults == 50 must pass through to the ListSuiteDefinitions handler and `crate::state::page_request`.
Traces: list-suite-definitions-max-results-range#task#6, list-suite-definitions-max-results-range#task#8.

None of these clusters was marked owned_by or blocked by a stub in the replay report. The open issues 20261126T104537Z-iotdeviceadvisor-2-net-new-causes-getendpoint-now-answers.md (GetEndpoint address form) and 20261229T140800Z-iotdeviceadvisor-2-net-new-causes-createsuitedefinition-mints-a.md (suite definition id form, StartSuiteRun thing resolution) concern different causes and do not cover any of the three above.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 17 fixtures replayed, 123 steps, 85 passed, 30 mismatched, score 69.1%).

Cause 1 — at-bound input refused (3 steps, one cluster):
  fixture create-suite-definition-root-group-length-bound, step task#4, operation CreateSuiteDefinition
  expected_status 200, actual_status 400
  detail: `status: expected 200, got 400` / `$.createdAt: missing (expected '<shaped-not-asserted>', got None)` / `$.suiteDefinitionArn: missing` / `$.suiteDefinitionId: missing` / `$.suiteDefinitionName: missing (expected 'sim2real-probe-iotda-lim-15df5859', got None)`
  affected: create-suite-definition-root-group-length-bound#task#4, iotdeviceadvisor-create-suite-definition-client-token-character-range#task#4, iotdeviceadvisor-create-suite-definition-tag-value-length-bound#task#5
  Smithy: RootGroup @length 0..2048; ClientToken @length 1..64 @pattern ^[\u0021-\u007E]+$; TagMap value String256 @length 1..256 — all inclusive; CreateSuiteDefinition success code 200.

Cause 2 — out-of-bound / unassumable input accepted (3 steps, one cluster):
  fixture iotdeviceadvisor-create-suite-definition-device-role-arn-validated-by-role-not-length, step task#5, operation CreateSuiteDefinition
  expected_status 400, actual_status 200
  detail: `status: expected 400, got 200` / `$.message: missing (expected 'Invalid Request: There is an issue with your deviceRoleArn arn. Please make sure it’s a valid ARN and allow AWS Device Advisor to assume this.', got None)` / `$headers.x-amzn-errortype: missing`
  affected: iotdeviceadvisor-create-suite-definition-device-role-arn-validated-by-role-not-length#task#5, iotdeviceadvisor-create-suite-definition-tag-key-length-bound#task#4, iotdeviceadvisor-create-suite-definition-tag-key-length-bound#task#5
  Expected: ValidationException / HTTP 400 with the fixed message above (no value interpolated). Actual: 200 and a persisted definition.
  Emulator source: src/ops/create_suite_definition.rs line 176 calls crate::state::definition_configuration_violation; src/state.rs lines 1798-1807 check the rootGroup prose rule and ARN FORM only (arn_member_violation over DeviceIdentity::arn_members, state.rs 1633-1639). TagMap key constraints are not applied anywhere.

Cause 3 — at-bound maxResults refused (2 steps, one cluster):
  fixture list-suite-definitions-max-results-range, step task#6, operation ListSuiteDefinitions
  expected_status 200, actual_status 400
  detail: `status: expected 200, got 400` / `$.suiteDefinitionInformationList: missing (expected [{'createdAt': '<shaped-not-asserted>', 'defaultDevices': [], 'intendedForQualification': True, 'isLongDurationTest': False, 'protocol': 'MqttV3_1_1', 'suiteDefinitionId': ..., 'suiteDefinitionName': 'sim2real-probe-iotda-pg-380fb476'}, {... 'sim2real-probe-iotda-pg-cf4182b2'}], got None)`
  affected: list-suite-definitions-max-results-range#task#6, list-suite-definitions-max-results-range#task#8
  Smithy: MaxResults @range 1..50 (inclusive), ListSuiteDefinitions GET /suiteDefinitions code 200, paginated.
  Emulator source: src/state.rs lines 1262-1266 (page_request) states the boundary validator already refused anything outside range 1..50, i.e. the refusal is upstream of the handler.

## Steps to Reproduce
Cause 1 (at-bound input refused with 400):
1. Boot the emulator from this checkout and point an iotdeviceadvisor client at the data listener.
2. Call CreateSuiteDefinition with suiteDefinitionConfiguration whose rootGroup is a document of exactly 2048 characters (RootGroup's inclusive maximum), a valid devicePermissionRoleArn and a suiteDefinitionName.
3. Observe HTTP 400 instead of HTTP 200 with suiteDefinitionId / suiteDefinitionArn / suiteDefinitionName / createdAt.
4. Repeat with rootGroup of 2047 characters: it is accepted, which isolates the bound itself.
5. Repeat the same at the other two bounds: a clientToken built from the boundary characters of the pattern ^[\u0021-\u007E]+$ (0x21 '!' and 0x7E '~') and a tags entry whose value is exactly 256 characters — both are refused with 400 and both must be accepted.
6. Re-replay fixtures create-suite-definition-root-group-length-bound (task#4), iotdeviceadvisor-create-suite-definition-client-token-character-range (task#4) and iotdeviceadvisor-create-suite-definition-tag-value-length-bound (task#5) to confirm the fix.

Cause 2 (out-of-bound / unassumable input accepted with 200):
1. Boot the emulator from this checkout.
2. Call CreateSuiteDefinition with a devices entry whose deviceRoleArn is a well-formed IAM role ARN that names no role Device Advisor can assume (e.g. a role that does not exist, or one whose trust policy omits iotdeviceadvisor.amazonaws.com).
3. Observe HTTP 200 and a minted definition instead of HTTP 400 ValidationException with message `Invalid Request: There is an issue with your deviceRoleArn arn. Please make sure it’s a valid ARN and allow AWS Device Advisor to assume this.`
4. Call CreateSuiteDefinition with a tags entry whose KEY is 129 characters (TagMap key @length max 128): observe HTTP 200 and the tag stored, instead of HTTP 400 ValidationException.
5. Verify the accepted-but-invalid records are persisted (GetSuiteDefinition / ListTagsForResource on the returned ARN).
6. Re-replay fixtures iotdeviceadvisor-create-suite-definition-device-role-arn-validated-by-role-not-length (task#5) and iotdeviceadvisor-create-suite-definition-tag-key-length-bound (task#4, task#5) to confirm the fix.

Cause 3 (at-bound maxResults refused with 400):
1. Boot the emulator from this checkout and create two suite definitions.
2. Call ListSuiteDefinitions with maxResults at the inclusive edge of its modelled range (50, and again 1).
3. Observe HTTP 400 instead of HTTP 200 with suiteDefinitionInformationList holding the definitions (and a nextToken when the page is short of the set).
4. Call ListSuiteDefinitions with maxResults 49: it is accepted, isolating the bound.
5. Re-replay fixture list-suite-definitions-max-results-range (task#6 and task#8) to confirm the fix.
