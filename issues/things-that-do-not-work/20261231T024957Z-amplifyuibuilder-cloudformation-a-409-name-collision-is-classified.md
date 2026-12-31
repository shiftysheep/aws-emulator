Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-component-move-into-app-holding-its-name-rejected amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-theme-component-form-app-id-change-replaces-each
Issue-Key: amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-component-move-into-app-holding-its-name-rejected|run#18|AssertionError|assert parsed == [("AlreadyExists", "409", "Item name already exists")], (
Issue-Key: amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-theme-component-form-app-id-change-replaces-each|run#26|AssertionError|assert got == want, f"GetComponent on the replacement read {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder com.amazonaws.cloudformation#CloudFormation
Issue-Commit: ad85106e5c967c3921d0572f73b0c8d2c820ce51

# amplifyuibuilder__cloudformation: a 409 name collision is classified HandlerErrorCode InvalidRequest instead of AlreadyExists, and GetComponent omits the empty bindings/concat members AWS fills on a component property read

> _Note: this issue was identified against the code base at commit `ad85106e5c967c3921d0572f73b0c8d2c820ce51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetComponent

## Description
This issue bundles 2 net-new root causes found by the behavioral suite against the AWS::AmplifyUIBuilder CloudFormation deployment surface. Both failing checks are listed under the suite's `amplifyuibuilder__cloudformation` heading, so both carry that one service token.

NAMED, NOT ASSUMED TO COVER: open issue 20261230T133644Z-amplifyuibuilder-cloudformation-a-409-name-collision-is-reported.md describes the same two causes against an earlier commit. The suite report does NOT mark either failing check below as OWNED or ALREADY FILED, so neither check's replay key is carried by that issue and the divergence is still live in this checkout. A fixer closing this one should close that one with it. Also related but not covering: fixed issue 20261229T151314Z-amplifyuibuilder-cloudformation-component-form-and-theme-ids-are.md (id SHAPE of CFN-created entities) — those id assertions now pass in both checks; the two causes here are an error classification and a read projection.

Cause 1 of 2: a Component replacement that would take a name the target app already holds is classified HandlerErrorCode InvalidRequest where AWS classifies it AlreadyExists (failing check: amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-component-move-into-app-holding-its-name-rejected).
AWS: changing AWS::AmplifyUIBuilder::Component's AppId replaces the resource, and CreateComponent for the replacement is refused by AmplifyUIBuilder when the target app environment already holds a component of that Name. CloudFormation records an UPDATE_FAILED event on the logical resource whose ResourceStatusReason has the fixed frame `Resource handler returned message: "<service message> (Service: AmplifyUiBuilder, Status Code: <status>, Request ID: <uuid>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: <code>)`. Smithy (services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder) models no name-collision error for CreateComponent, so the collision's class is recorded behavior only: the recording shows service message `Item name already exists`, status `409`, HandlerErrorCode `AlreadyExists`. Those three are the requirement; the request id, request token and attempt count are per-run values, and the stack settles UPDATE_ROLLBACK_COMPLETE with the original component intact in its original app.
Emulator: the message, the status and the rollback are all correct — the reason reads `Resource handler returned message: "Item name already exists (Service: AmplifyUiBuilder, Status Code: 409, Request ID: <uuid>) (SDK Attempt Count: 1)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)` — but the handler error code is `InvalidRequest` instead of `AlreadyExists`.
Why: HandlerErrorCode is the machine-readable classification a deployer branches on. `AlreadyExists` says the name is taken and that renaming or importing the existing resource is the remedy and a retry is pointless; `InvalidRequest` says the template itself is malformed. Automation that retries, imports, or surfaces a remediation on the code takes the wrong branch.
Fix: the error-classification mapping in the AWS::AmplifyUIBuilder::Component resource handler — the step that turns an AmplifyUIBuilder refusal into a HandlerErrorCode. A 409 name collision must map to AlreadyExists; message text, status and rollback behaviour are already correct and must not change.
Traces: amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-component-move-into-app-holding-its-name-rejected.

Cause 2 of 2: GetComponent reports a component property without the empty `bindings` map and `concat` list AWS materialises on read (failing check: amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-theme-component-form-app-id-change-replaces-each).
AWS: Smithy models ComponentProperty with optional members including `value` (String), `bindings` (FormBindings, a map) and `concat` (ComponentPropertyList, a list); none is @default, so what a read returns is recorded behavior only. The recording shows that for a component created with a property carrying only a value, GetComponent fills the property's empty `bindings` and `concat`: the property reads `{"value": <the submitted value>, "bindings": {}, "concat": []}`. The requirement is the member set plus the empty map and empty list — the value itself comes from the template. The sibling theme read behaves the same way (GetTheme fills the nested ThemeValue's empty `children: []`, asserted immediately before this and passing).
Emulator: GetComponent answers with `value` only — the property reads `{'children': {'value': '<the submitted value>'}}` — omitting both `bindings` and `concat`.
Why: a caller reading a component back (to render it, to diff it against a template, or to feed it into a later UpdateComponent body) expects the binding map and concat list to be present and empty and indexes them without a presence check; against the emulator those reads raise or take an absent-member branch. This read is the only way to confirm a CFN replacement landed the template's property, so a deployment assertion built on it diverges.
Fix: the GetComponent read projection / ComponentProperty serializer in the amplifyuibuilder service — it must materialise the empty `bindings` map and `concat` list on a property read, as the theme read already materialises the empty `children` list. The CloudFormation handler and the stored record are not involved: the same divergence is reachable through a direct CreateComponent + GetComponent pair.
Traces: amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-theme-component-form-app-id-change-replaces-each.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator booted from this checkout: 2402/3771 passed, 729 mismatched, 640 errored, 0 skipped, 0 unloadable, bootstrap_signal false. Per-service: amplifyuibuilder__cloudformation 1/3 (33%), 2 failed. Neither failing check is marked OWNED or ALREADY FILED in the report.

Cause 1 — [mismatch] amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-component-move-into-app-holding-its-name-rejected
  check_amplifyuibuilder__cloudformation_deploy_amplifyuibuilder_component_move_into_app_holding_its_name_rejected.py, line 293:
    assert parsed == [("AlreadyExists", "409", "Item name already exists")]
  AssertionError: Mover UPDATE_FAILED reasons ['Resource handler returned message: "Item name already exists (Service: AmplifyUiBuilder, Status Code: 409, Request ID: 622b38ca-05b0-9b4e-4fe4-7879f731930f) (SDK Attempt Count: 1)" (RequestToken: 24a61ac2-9d54-1a94-7a56-807669b146ef, HandlerErrorCode: InvalidRequest)']
  Expected: HandlerErrorCode AlreadyExists, Status Code 409, message "Item name already exists".
  Actual:   HandlerErrorCode InvalidRequest, Status Code 409, message "Item name already exists".
  Fixed text of the reason: the `Resource handler returned message: "... (Service: AmplifyUiBuilder, Status Code: <status>, Request ID: <uuid>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: <code>)` frame and the service message "Item name already exists". Values from state/request: the status, the code, and the two uuids and the attempt count (per-run, not part of the requirement). Only the code diverges.

Cause 2 — [mismatch] amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-theme-component-form-app-id-change-replaces-each
  check_amplifyuibuilder__cloudformation_deploy_amplifyuibuilder_theme_component_form_app_id_change_replaces_each.py, line 345:
    assert got == want, f"GetComponent on the replacement read {got!r}, expected {want!r}"
  AssertionError: GetComponent on the replacement read ('<appId>', '<Name>', 'Heading', {'children': {'value': 'Quarterly report'}}), expected ('<appId>', '<Name>', 'Heading', {'children': {'value': 'Quarterly report', 'bindings': {}, 'concat': []}})
  Expected: the property carries value + bindings {} + concat [].
  Actual:   the property carries value only.
  'Quarterly report' is the template's own value, not a requirement; the requirement is the presence of the empty bindings map and concat list. appId, name and componentType of the replacement are correct, so the replacement itself landed in the new app, and the immediately preceding THEME read (GetTheme filling the nested ThemeValue's empty children: []) passed.

Model: ComponentProperty = structure { value: String, bindings: FormBindings (map), concat: ComponentPropertyList (list), ... } — all optional, none @default, so the filled member set on read is recorded behavior only. ThemeValue = structure { value: String, children: ThemeValuesList } — same, and the theme read is observed to fill children.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Cause 1: replay amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-component-move-into-app-holding-its-name-rejected. By hand: amplify CreateApp twice (appA, appB); CreateStack with two AWS::AmplifyUIBuilder::Component resources — Mover in appA and Resident in appB, both with the SAME Name, EnvironmentName staging, ComponentType Text, Properties {"children": {"Value": <label>}}, Variants [], Overrides {}, BindingProperties {} — and wait for CREATE_COMPLETE.
3. UpdateStack with Mover's AppId changed to appB (a replacement into the app that already holds the name). The stack settles UPDATE_ROLLBACK_COMPLETE; read DescribeStackEvents and take the Mover UPDATE_FAILED ResourceStatusReason. It reports HandlerErrorCode: InvalidRequest where AWS reports HandlerErrorCode: AlreadyExists with the same message and Status Code: 409.
4. Confirm nothing else changes with the fix: the Mover output Id is unchanged by the rollback, GetComponent on it still reads (appA, shared name), and appB still holds exactly the Resident under the shared name.
5. Cause 2: replay amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-theme-component-form-app-id-change-replaces-each. By hand (no CloudFormation needed): CreateComponent with properties {"children": {"value": <any string>}} then GetComponent on the created id — the returned property carries only `value`, where AWS returns `{"value": <same string>, "bindings": {}, "concat": []}`.
6. Apply the same fill on every ComponentProperty a read reports (including nested properties reached through `concat` and `condition`), matching how the theme read already fills the nested ThemeValue's empty `children` list, and leave the CREATE echo alone.
7. Re-replay both check ids in trace_ids before closing.
