Issue-Severity: MEDIUM
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: 70208cba5f1de4852bbcd9dbcb023ff15e0a80a6

# amplifyuibuilder__cloudformation: a 409 name collision is reported as HandlerErrorCode InvalidRequest instead of AlreadyExists, and GetComponent omits the empty bindings/concat members AWS fills on a component property read

> _Note: this issue was identified against the code base at commit `70208cba5f1de4852bbcd9dbcb023ff15e0a80a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetComponent

## Description
This issue bundles 2 net-new root causes found by the behavioral suite against the AWS::AmplifyUIBuilder CloudFormation deployment surface. Both failing checks are listed under the suite's amplifyuibuilder__cloudformation heading, so both carry that one service token.

Related but NOT covering: open issue 20261229T151314Z-amplifyuibuilder-cloudformation-component-form-and-theme-ids-are.md covers the SHAPE of the ids CFN-created UI Builder entities are minted with. Those id assertions now pass in both checks below (the Component ids match `c-[A-Za-z0-9]{18}`), and neither check is marked OWNED in the suite report; the two causes here are an error classification and a read projection, which that issue does not describe.

Cause 1 of 2: when a Component replacement would take a name the target app already holds, the resource handler's failure is classified HandlerErrorCode InvalidRequest where AWS classifies it AlreadyExists (failing check: amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-component-move-into-app-holding-its-name-rejected).
AWS: a stack update that changes AWS::AmplifyUIBuilder::Component's AppId replaces the resource, and CreateComponent for the replacement is refused by AmplifyUIBuilder when the target app environment already holds a component of that Name. CloudFormation records an UPDATE_FAILED event on the logical resource whose ResourceStatusReason has the fixed frame `Resource handler returned message: "<service message> (Service: AmplifyUiBuilder, Status Code: <status>, Request ID: <uuid>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: <code>)`. For this refusal the recording shows the service message `Item name already exists`, status `409`, and HandlerErrorCode `AlreadyExists` — those three are the requirement; the request id, request token and attempt count are per-run values, and the stack settles UPDATE_ROLLBACK_COMPLETE with the original component intact in its original app.
Emulator: the message and the status are right and the rollback is right — the recorded reason is `Resource handler returned message: "Item name already exists (Service: AmplifyUiBuilder, Status Code: 409, Request ID: <uuid>) (SDK Attempt Count: 1)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)` — but the handler error code is `InvalidRequest` instead of `AlreadyExists`.
Why: HandlerErrorCode is the machine-readable classification a caller branches on. `AlreadyExists` tells a deployer the name is taken and that renaming or importing the existing resource is the remedy and that a retry is pointless; `InvalidRequest` says the template itself is malformed. Automation that retries, imports, or surfaces a remediation based on the code takes the wrong branch, and CFN's own per-code handling (and anything asserting on the event reason) diverges.
Fix: the AWS::AmplifyUIBuilder::Component resource handler's error-classification mapping in the CloudFormation deployment layer — the step that turns an AmplifyUIBuilder refusal into a HandlerErrorCode. A 409 name collision must map to AlreadyExists; the message text, status and rollback behaviour are already correct and must not change.
Traces: amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-component-move-into-app-holding-its-name-rejected.

Cause 2 of 2: GetComponent reports a component property without the empty `bindings` map and `concat` list AWS materialises on read (failing check: amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-theme-component-form-app-id-change-replaces-each).
AWS: Smithy (services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json) models ComponentProperty with optional members including `value` (String), `bindings` (FormBindings, a map) and `concat` (ComponentPropertyList, a list); none is @default, so what a read returns is recorded behavior only. The recording shows that for a component created with a property carrying only a value, GetComponent fills the property's empty `bindings` and `concat` members: the property reads `{"value": <the submitted value>, "bindings": {}, "concat": []}`. The requirement is the member set and the empty map/list — the value itself comes from the template. The sibling read behaves the same way for themes (GetTheme fills the nested ThemeValue's empty `children: []`, asserted immediately before this and passing).
Emulator: GetComponent answers with the property holding `value` only — `{'children': {'value': '<the submitted value>'}}` — omitting both `bindings` and `concat`.
Why: a caller reading a component back (to render it, to diff it against a template, or to feed it into a later UpdateComponent body) expects the property's binding map and concat list to be present and empty, and indexes them without a presence check. Against the emulator those reads raise or take an absent-member branch; conversely code written against the emulator's sparser read omits members AWS always returns. This read is the only way to confirm a CFN replacement actually landed the template's property, so a deployment assertion built on it diverges.
Fix: the GetComponent read projection / ComponentProperty serializer in the amplifyuibuilder service — it must materialise the empty `bindings` map and `concat` list on a property read, as the theme read already materialises the empty `children` list. The CloudFormation handler and the stored record are not involved: the same divergence is reachable through a direct CreateComponent + GetComponent pair.
Traces: amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-theme-component-form-app-id-change-replaces-each.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator booted from this checkout: 27/32 passed, 5 mismatched, 0 errored, 0 skipped, bootstrap_signal false. Per-service: amplifyuibuilder__cloudformation 1/3 (33%), 2 failed; amplifyuibuilder 24/27 (89%), 3 failed; amplify__amplifyuibuilder__cloudformation 2/2 ✓.

Cause 1 — [mismatch] amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-component-move-into-app-holding-its-name-rejected
  check_..._move_into_app_holding_its_name_rejected.py, line 293:
    _HANDLER_REASON = re.compile(r'Resource handler returned message: "(?P<message>.+) \(Service: AmplifyUiBuilder, Status Code: (?P<status>\d+), Request ID: [0-9a-f-]+\) \(SDK Attempt Count: \d+\)" \(RequestToken: [0-9a-f-]+, HandlerErrorCode: (?P<code>[A-Za-z]+)\)')
    parsed = [(m["code"], m["status"], m["message"]) for m in map(_HANDLER_REASON.fullmatch, reasons)]
    assert parsed == [("AlreadyExists", "409", "Item name already exists")]
  AssertionError: Mover UPDATE_FAILED reasons ['Resource handler returned message: "Item name already exists (Service: AmplifyUiBuilder, Status Code: 409, Request ID: 6de51316-864e-6f9b-0b39-acb874dbe530) (SDK Attempt Count: 1)" (RequestToken: d073ac51-fa7d-90ca-6da3-9f855d5af613, HandlerErrorCode: InvalidRequest)']
  Expected: code AlreadyExists, status 409, message "Item name already exists".
  Actual:   code InvalidRequest, status 409, message "Item name already exists".
  Only the code diverges. The two uuids in the reason are per-run values and are not part of the requirement. Everything before this assertion passed: CREATE_COMPLETE for one name in two apps, both Component ids matching c-[A-Za-z0-9]{18}, and the colliding move ending UPDATE_ROLLBACK_COMPLETE.

Cause 2 — [mismatch] amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-theme-component-form-app-id-change-replaces-each
  check_..._app_id_change_replaces_each.py, line 345:
    # template resource Banner: AWS::AmplifyUIBuilder::Component with Properties {"children": {"Value": "Quarterly report"}}, Variants [], Overrides {}, BindingProperties {}
    component = _read(uib, "Banner", second_id, new["Banner"])
    got  = (component["appId"], component["name"], component["componentType"], component["properties"])
    # The service fills the property's empty bindings and concat members on read.
    want = (second_id, names["Banner"], "Heading", {"children": {"value": "Quarterly report", "bindings": {}, "concat": []}})
    assert got == want
  AssertionError: GetComponent on the replacement read ('<appId>', '<Name>', 'Heading', {'children': {'value': 'Quarterly report'}}), expected ('<appId>', '<Name>', 'Heading', {'children': {'value': 'Quarterly report', 'bindings': {}, 'concat': []}})
  Expected: the property carries value + bindings {} + concat {} (empty list).
  Actual:   the property carries value only.
  The immediately preceding assertion on the THEME read passed, i.e. GetTheme already fills the nested ThemeValue's empty children: want = [{"key": "colors", "value": {"children": [{"key": "accent", "value": {"value": "#3366cc", "children": []}}]}}]. The appId and name of the replacement are correct, so the replacement itself landed in the new app.

Model (smithy_query, services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
  ComponentProperty = structure { value: String, bindingProperties, collectionBindingProperties, defaultValue, model, bindings: FormBindings (map), event, userAttribute, concat: ComponentPropertyList (list), condition, configured, type, importedValue, componentName, property } — all optional, none defaulted, so the read's filled member set is recorded behavior only.
  ThemeValue = structure { value: String, children: ThemeValuesList } — same, and the theme read is observed to fill children.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Cause 1: run check amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-component-move-into-app-holding-its-name-rejected. By hand: amplify CreateApp twice (appA, appB); CreateStack with two AWS::AmplifyUIBuilder::Component resources, Mover in appA and Resident in appB, both with the SAME Name, EnvironmentName staging, ComponentType Text, Properties {"children": {"Value": <label>}}, Variants [], Overrides {}, BindingProperties {}; wait CREATE_COMPLETE.
3. UpdateStack with Mover's AppId changed to appB (a replacement into the app that already holds the name). The stack settles UPDATE_ROLLBACK_COMPLETE; read DescribeStackEvents and take the Mover UPDATE_FAILED ResourceStatusReason. It reports HandlerErrorCode: InvalidRequest; AWS reports HandlerErrorCode: AlreadyExists with the same message "Item name already exists" and Status Code: 409.
4. Confirm nothing else changes with the fix: the Mover output Id is unchanged by the rollback, GetComponent on it still reads (appA, shared name), and appB still holds exactly the Resident under the shared name.
5. Cause 2: run check amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-theme-component-form-app-id-change-replaces-each. By hand (no CloudFormation needed): CreateComponent with properties {"children": {"value": "Quarterly report"}} and then GetComponent on the created id — the returned property carries only `value`, where AWS returns `{"value": ..., "bindings": {}, "concat": []}`.
6. Apply the same fill on every ComponentProperty a read reports (including nested properties reached through `concat` and `condition`), matching how the theme read already fills the nested ThemeValue's empty `children` list, and leave the CREATE echo alone.
7. Re-replay both check ids in trace_ids before closing.
