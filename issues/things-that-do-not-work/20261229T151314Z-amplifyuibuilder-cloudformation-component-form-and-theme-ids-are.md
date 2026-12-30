Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-component-move-into-app-holding-its-name-rejected amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-form-and-component-environment-change-replaces-both amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-theme-component-form-app-id-change-replaces-each
Issue-Key: amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-component-move-into-app-holding-its-name-rejected|run#13|AssertionError|assert _COMPONENT_ID.fullmatch(entity_id), f"{label} Id {entity_id!r}"
Issue-Key: amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-form-and-component-environment-change-replaces-both|run#13|AssertionError|assert _ID[logical].fullmatch(old[logical]), f"{logical} Id {old[logical]!r}"
Issue-Key: amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-theme-component-form-app-id-change-replaces-each|run#12|AssertionError|assert _ID[k].fullmatch(old[k]), f"{k} Id {old[k]!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e80e83a00c274f8919f6def5569d2212e133cb36

# amplifyuibuilder__cloudformation: component, form and theme ids are hyphenated UUIDs instead of AmplifyUIBuilder entity ids

> _Note: this issue was identified against the code base at commit `e80e83a00c274f8919f6def5569d2212e133cb36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComponent

## Description
Cause 1 of 1: every AmplifyUIBuilder entity CloudFormation provisions is given a hyphenated UUID as its Id, which is not the id form AmplifyUIBuilder mints.
AWS: AmplifyUIBuilder mints its own opaque entity id for a Component, Form and Theme; GetComponent/GetForm/GetTheme and the CloudFormation resource's Ref/Fn::GetAtt Id return that form, and callers match it against the service's id shape. Recorded behavior only for the exact alphabet/length — what the recording pins is that the id is an AmplifyUIBuilder entity id, not a UUID: the check matches the returned Id against the service's id pattern and a canonical 8-4-4-12 hyphenated UUID does not satisfy it. The particular id value is per-run and is never a requirement; its form is.
Emulator: the Id served for the moved component, the replaced form/component and the replaced theme is a hyphenated UUIDv4 (for example '8c3605dc-0746-4786-bca1-7d9554cfc6a1'), so the pattern check fails on the first entity of every one of the three flows and none of them can proceed to the behaviour under test (a move into an app holding the name being rejected, an environment change replacing both entities, an app-id change replacing each).
Why: a client that validates, routes on or round-trips an AmplifyUIBuilder entity id gets a value in a shape the real service never produces, and three whole CloudFormation flows (move rejection, environment replacement, app-id replacement) cannot be exercised at all.
Fix: the id minting in the AmplifyUIBuilder Component/Form/Theme create handlers (and the state they key on), so Ref/Fn::GetAtt Id and the Get* responses carry the service's entity-id form.
Traces: all three failing check ids below; each fails on the same id-form check for a different entity.

## Evidence
amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-component-move-into-app-holding-its-name-rejected — `assert _COMPONENT_ID.fullmatch(entity_id)` -> AssertionError: Mover Id '8c3605dc-0746-4786-bca1-7d9554cfc6a1'.
amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-form-and-component-environment-change-replaces-both — AssertionError: Feedback Id '219944b2-937e-4167-b76f-341f368933d5'.
amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-theme-component-form-app-id-change-replaces-each — AssertionError: Palette Id '5636da36-afd0-4103-bbd1-37b3a476c842'.

## Steps to Reproduce
Replay the behavioral suite and re-run the three check ids in trace_ids: deploy a stack containing AWS::AmplifyUIBuilder::Component, ::Form and ::Theme resources, then read each resource's Id (Ref / Fn::GetAtt Id and GetComponent/GetForm/GetTheme) and match it against AmplifyUIBuilder's entity-id pattern — it must not be a hyphenated UUID.
