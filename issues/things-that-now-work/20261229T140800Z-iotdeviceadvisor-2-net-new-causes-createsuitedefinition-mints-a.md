Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iotdeviceadvisor.create-suite-definition-repeated-client-token-returns-same-suite iotdeviceadvisor.start-suite-run-unknown-selected-test-id-rejected iotdeviceadvisor.untag-resource-accepts-more-than-fifty-keys iotdeviceadvisor.start-suite-run-absent-thing-rejected
Issue-Shape-Id: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Key: iotdeviceadvisor.create-suite-definition-repeated-client-token-returns-same-suite|_assert_minted#9|AssertionError|assert isinstance(sid, str) and _ID.match(sid), (
Issue-Key: iotdeviceadvisor.start-suite-run-unknown-selected-test-id-rejected|_assert_id#13|AssertionError|assert isinstance(value, str) and _ID.match(value), (
Issue-Key: iotdeviceadvisor.untag-resource-accepts-more-than-fifty-keys|run#9|AssertionError|assert isinstance(suite_id, str) and _ID.match(suite_id), (
Issue-Key: iotdeviceadvisor.start-suite-run-absent-thing-rejected|run#11|AssertionError|raise AssertionError("StartSuiteRun accepted a primary device naming a thing that does not exist")
Issue-Finder-Service: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Trace-Services: com.amazonaws.iotdeviceadvisor#IotSenateService
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# iotdeviceadvisor: 2 net-new causes — CreateSuiteDefinition mints a hyphenated 36-char UUID instead of the 12-character lower-case alphanumeric suite definition id AWS mints, and StartSuiteRun accepts a primaryDevice whose thingArn names no thing instead of refusing with ValidationException

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSuiteDefinition

## Description
Two net-new root causes in the iotdeviceadvisor emulator, both grounded in failing behavioral checks of the simparity-behavioral-aws-v1 suite. They are bundled because they share one service; a fixer must close BOTH causes before submitting.

Cause 1 of 2: CreateSuiteDefinition mints the suite definition id in the wrong form — a canonical hyphenated UUID — where Device Advisor mints a 12-character lower-case alphanumeric id. Failing checks: iotdeviceadvisor.create-suite-definition-repeated-client-token-returns-same-suite, iotdeviceadvisor.start-suite-run-unknown-selected-test-id-rejected, iotdeviceadvisor.untag-resource-accepts-more-than-fifty-keys.
AWS: Smithy (com-amazonaws-iotdeviceadvisor-iotsenateservice): CreateSuiteDefinition is POST /suiteDefinitions, code 200; CreateSuiteDefinitionResponse.suiteDefinitionId -> UUID with @length min 12 max 36; the same UUID shape with the same bound is the StartSuiteRun input httpLabel suiteDefinitionId and the GetSuiteDefinition / DeleteSuiteDefinition path member. The model therefore bounds the length only and does not pin the character set, so for the id's FORM this is recorded behavior only: AWS Device Advisor mints an opaque identifier of exactly 12 characters drawn from lower-case letters and digits (matching ^[a-z0-9]{12}$) — it is not a hyphenated UUID, and the service's own documented id examples for suite definitions are of that short alphanumeric form. The id's value itself is a per-resource generated identifier and is never a requirement; its LENGTH (12) and its CHARACTER SET (lower-case alphanumeric, no hyphens) are.
Emulator: CreateSuiteDefinition answers 200 but returns a 36-character hyphenated UUID. Replay output, with letters masked to 'a' and digits to '9' by the check so no identifier is quoted: `AssertionError: the suite id should be 12 lower-case letters or digits, got shape 'a9aaa9a9-aa9a-99aa-a99a-99999999aaa9'` (and the same shape, differently masked, in the other two checks: 'aa99a999-999a-999a-a99a-99999a999999' and '9a999999-999a-99a9-9999-999aa9999a9a'). So the minted id is 36 chars with four hyphens at the 8-4-4-4-12 positions, i.e. the canonical UUID form, rather than 12 lower-case alphanumerics. The suiteDefinitionArn is consistent with the id the emulator minted (it embeds it), so the ARN is wrong only by inheriting the wrong id.
Why: the suite definition id is the path label of StartSuiteRun, GetSuiteDefinition, UpdateSuiteDefinition, DeleteSuiteDefinition and ListSuiteRuns, and it appears inside the suite-run ARN (`suiterun/<suiteDefinitionId>/<suiteRunId>`). A client, fixture or test that pins Device Advisor's id form — a regex on the id, a fixed-width column or key, a parser that splits a suite-run ARN's resource portion, or an assertion that the id is not a UUID — mismatches on every suite it creates even though every call returned 200. Round-tripping an id recorded against real AWS into this emulator, or vice versa, also fails, because the two services mint identifiers of different widths from different alphabets.
Fix: the identifier minting used by the CreateSuiteDefinition handler (it calls the shared UUID mint in the service state, the same helper StartSuiteRun uses for suiteRunId) — a Device-Advisor-shaped id generator producing 12 lower-case alphanumeric characters, applied where suite definition ids are minted, with the suite ARN and every stored cross-reference derived from it.
Traces: iotdeviceadvisor.create-suite-definition-repeated-client-token-returns-same-suite (group idempotency), iotdeviceadvisor.start-suite-run-unknown-selected-test-id-rejected (group negative-classes), iotdeviceadvisor.untag-resource-accepts-more-than-fifty-keys (group tagging). All three fail at their very first assertion on the created id, before exercising the idempotency, test-id-rejection and >50-key-untag behavior they were written for, so those behaviors are still unverified behind this cause.

Cause 2 of 2: StartSuiteRun does not check that the primary device's thingArn names an existing IoT thing — it accepts the request and mints a run. Failing check: iotdeviceadvisor.start-suite-run-absent-thing-rejected.
AWS: Smithy: StartSuiteRun is POST /suiteDefinitions/{suiteDefinitionId}/suiteRuns, code 200, input suiteRunConfiguration -> SuiteRunConfiguration (required) carrying primaryDevice -> DeviceUnderTest {thingArn, certificateArn, deviceRoleArn}; modeled errors ConflictException (400), ValidationException (400), InternalServerException (500). The model expresses no existence constraint, so the referential rule is recorded behavior only: AWS resolves primaryDevice.thingArn against IoT before scheduling anything and refuses a run whose device names no thing with `ValidationException`, HTTP 400, message `Thing does not exist for <thingArn>` — fixed text `Thing does not exist for ` followed by the thing ARN taken verbatim from the request's suiteRunConfiguration.primaryDevice.thingArn (the related recorded refusal in the same family, for a thing that exists but carries no certificate, is `No certificates found attached to thing with arn <thingArn>. Certificate arn cannot be null`). The refusal is total: no suite run is recorded, so a following ListSuiteRuns of that definition returns an empty suiteRunsList. Once that thing is created (and a certificate attached) the identical request starts a run.
Emulator: the call is accepted — it returns 200 with a suiteRunId and persists the run. Replay output: `AssertionError: StartSuiteRun accepted a primary device naming a thing that does not exist` (raised on the else-branch of the check's try/except around start_suite_run, i.e. no ClientError at all was raised). The handler validates only the SHAPE of the primary device — `crate::state::run_configuration_violation` requires that a device be named and that it be named by an ARN of the right service — and never resolves the ARN against IoT's things, so an ARN that is well-formed but dangling passes.
Why: the whole point of a suite run is to drive a named device, and StartSuiteRun is the one place a caller learns its device reference is wrong. A client that typos a thing name, or starts a run before its CreateThing has landed, is told the run started: it gets a run id, polls GetSuiteRun, and the run moves through the lifecycle without any device ever existing — so the caller sees a non-existent device as a test outcome (a timeout/FAIL) instead of as the input error it is, and cannot distinguish a broken device from a misnamed one. A qualification pipeline that branches on ValidationException to repair its device wiring never takes that branch, and the emulator additionally accumulates runs that the real service would never have created, so subsequent ListSuiteRuns and concurrency/ConflictException behavior diverge too.
Fix: the StartSuiteRun handler's input validation — the primary-device check must resolve suiteRunConfiguration.primaryDevice.thingArn against the IoT thing registry in addition to its current ARN-shape check, and refuse with the modeled ValidationException (400, message `Thing does not exist for <thingArn>`) before any run is minted, so the refused start leaves the definition's run list unchanged.
Traces: iotdeviceadvisor.start-suite-run-absent-thing-rejected (group negative-classes).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading `### iotdeviceadvisor`: 21/27 passed, 6 failed. Two of the six (get-endpoint-returns-valid-device-advisor-domain, mqtt-connect-native-protocol-round-trip) are OWNED by 20261126T104537Z-iotdeviceadvisor-2-net-new-causes-getendpoint-now-answers.md and are not part of this issue. The remaining four are the four clustered here.

Cause 1 — the minted suite definition id (three checks, one assertion):
  [mismatch] iotdeviceadvisor.create-suite-definition-repeated-client-token-returns-same-suite
    check_iotdeviceadvisor_create_suite_definition_repeated_client_token_returns_same_suite.py line 43 -> _assert_minted() line 86, immediately after `first = da.create_suite_definition(suiteDefinitionConfiguration={suiteDefinitionName, rootGroup:'', devicePermissionRoleArn, intendedForQualification:True}, clientToken=<token>, tags={...})`.
    Assertion: `_ID = re.compile(r"^[a-z0-9]{12}$")`, `assert isinstance(sid, str) and _ID.match(sid)`.
    Raised: `AssertionError: the suite id should be 12 lower-case letters or digits, got shape 'a9aaa9a9-aa9a-99aa-a99a-99999999aaa9'` (the check masks letters to 'a' and digits to '9', so the shape — 8-4-4-4-12 with hyphens, 36 chars — is the evidence, not any concrete id).
  [mismatch] iotdeviceadvisor.start-suite-run-unknown-selected-test-id-rejected
    check_iotdeviceadvisor_start_suite_run_unknown_selected_test_id_rejected.py line 55 -> _assert_id() line 129, same regex.
    Raised: `AssertionError: the suite id should be 12 lower-case letters or digits, got shape 'aa99a999-999a-999a-a99a-99999a999999'`.
  [mismatch] iotdeviceadvisor.untag-resource-accepts-more-than-fifty-keys
    check_iotdeviceadvisor_untag_resource_accepts_more_than_fifty_keys.py line 44, same regex, asserted on `created['suiteDefinitionId']`.
    Raised: `AssertionError: the suite id should be 12 lower-case letters or digits, got shape '9a999999-999a-99a9-9999-999aa9999a9a'`.
  Expected: an id matching ^[a-z0-9]{12}$ (12 lower-case letters/digits, no hyphens), with suiteDefinitionArn = arn:aws<partition>:iotdeviceadvisor:<region>:<account>:suitedefinition/<that id>.
  Actual: a 36-character hyphenated canonical UUID; HTTP status matched (200) — the divergence is the body value's form.
  Smithy (com-amazonaws-iotdeviceadvisor-iotsenateservice): CreateSuiteDefinition http POST /suiteDefinitions code 200; CreateSuiteDefinitionResponse.suiteDefinitionId -> UUID @length min 12 max 36 (length bound only; the lower-case-alphanumeric 12-char form is recorded behavior).
  Emulator source: the suite-run sibling path in services/service-com-amazonaws-iotdeviceadvisor-iotsenateservice/src/ops/start_suite_run.rs line 356 mints ids with `crate::state::new_uuid()`; the CreateSuiteDefinition handler mints the definition id the same way.

Cause 2 — StartSuiteRun accepts a dangling primaryDevice.thingArn:
  [mismatch] iotdeviceadvisor.start-suite-run-absent-thing-rejected
    check_iotdeviceadvisor_start_suite_run_absent_thing_rejected.py line 54, the else-branch of `try: accepted = advisor.start_suite_run(...) except ClientError`.
    Raised: `AssertionError: StartSuiteRun accepted a primary device naming a thing that does not exist` — i.e. no ClientError was raised at all; the emulator answered 200 with a suiteRunId (the check then has to register a stop/teardown for the run it never expected).
    Expected: `ValidationException` / HTTP 400 with Message exactly `Thing does not exist for <thingArn>` (the check compares the (Code, Message) pair against `("ValidationException", f"Thing does not exist for {thing_arn}")`, where thing_arn is `arn:aws:iot:<region>:<account>:thing/<name>` built by the check for a name it never created), and `ListSuiteRuns(suiteDefinitionId=...)` returning `suiteRunsList == []` afterwards. The same check's retry helper shows the sibling recorded refusal AWS gives once the thing exists but has no certificate: `No certificates found attached to thing with arn <thingArn>. Certificate arn cannot be null`.
    Actual: 200 + a persisted run; no refusal, and the definition's run list is non-empty.
  Smithy: StartSuiteRun http POST /suiteDefinitions/{suiteDefinitionId}/suiteRuns code 200; errors ConflictException 400, ValidationException 400, InternalServerException 500; input suiteRunConfiguration -> SuiteRunConfiguration (required).
  Emulator source: services/service-com-amazonaws-iotdeviceadvisor-iotsenateservice/src/ops/start_suite_run.rs lines 237-246 are the only primary-device validation — `crate::state::run_configuration_violation(&input.suite_run_configuration)` — and it checks ARN form only; nothing resolves the thing ARN against the IoT registry before the run is minted at lines 356-392.

## Steps to Reproduce
Cause 1 (suite definition id form):
1. Boot the emulator from this checkout.
2. Create an IAM role trusted by iotdeviceadvisor.amazonaws.com (any trust-only role).
3. Call iotdeviceadvisor CreateSuiteDefinition with suiteDefinitionConfiguration={"suiteDefinitionName": "<name>", "rootGroup": "", "devicePermissionRoleArn": "<role arn>", "intendedForQualification": true}.
4. Read suiteDefinitionId from the 200 response: it is a 36-character hyphenated canonical UUID, not 12 lower-case letters/digits; suiteDefinitionArn embeds that same wrong-form id.
5. Re-replay behavioral checks iotdeviceadvisor.create-suite-definition-repeated-client-token-returns-same-suite, iotdeviceadvisor.start-suite-run-unknown-selected-test-id-rejected and iotdeviceadvisor.untag-resource-accepts-more-than-fifty-keys to confirm a fix (each then proceeds past its first assertion into the idempotency / test-id-rejection / >50-key-untag behavior it actually targets).

Cause 2 (StartSuiteRun accepts an absent thing):
1. Boot the emulator from this checkout.
2. Create an IAM role trusted by iotdeviceadvisor.amazonaws.com and CreateSuiteDefinition with rootGroup "" and that devicePermissionRoleArn; note suiteDefinitionId.
3. Pick a thing name that was never created and build thingArn = arn:aws:iot:<region>:<account>:thing/<that name>. Do NOT call CreateThing.
4. Call StartSuiteRun on that suiteDefinitionId with suiteRunConfiguration={"primaryDevice": {"thingArn": "<that arn>"}, "parallelRun": false}.
5. Observe HTTP 200 and a suiteRunId instead of HTTP 400 ValidationException with Message `Thing does not exist for <that arn>`.
6. Call ListSuiteRuns(suiteDefinitionId=...): suiteRunsList holds the run the service should never have created (AWS leaves it empty).
7. Now CreateThing with that name and attach an active certificate, then repeat step 4: the same request should be accepted and start a run, which is what distinguishes the missing existence check from a blanket rejection.
8. Re-replay behavioral check iotdeviceadvisor.start-suite-run-absent-thing-rejected to confirm a fix.
