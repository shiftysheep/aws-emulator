Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: 7a030c54fce1eabc8b97fd097184072d4d04dd46

# UpdateWorkspace stores a workspaceDescription its sibling CreateWorkspace refuses, breaking the store invariant its own helper states

_Filed: 2026-12-17T05:31:08Z_
_Operation: UpdateWorkspace | Class: validation_

> _Note: this issue was identified against the code base at commit `7a030c54fce1eabc8b97fd097184072d4d04dd46`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`workspace.description` has exactly two writers in this crate: `CreateWorkspace` and `UpdateWorkspace`. `CreateWorkspace` runs the crate's own helper `crate::state::description_outside_pattern` before storing the member, and that helper's documentation states the invariant it exists to keep: a description outside the documented form "is refused rather than stored for `DescribeWorkspace` and `ListWorkspaces` to report it back: the store holds only descriptions a caller could have been given by the service."

`UpdateWorkspace` writes the same field with no check at all (`if let Some(value) = input.workspace_description { workspace.description = Some(value); }`), so the invariant the helper claims about THE STORE is false: `PUT /workspaces/{id}` with `"workspaceDescription": "cost: $5 + tax = 100%"` persists a value the create path of the same crate refuses with a modelled `ValidationException`, and `DescribeWorkspace` / `ListWorkspaces` then report it back.

This is the one member where the two writers of the workspace record diverge. For every other cross-member/prose-only rule on this record the crate is explicit that both writers judge alike and says so in both handlers: `vpcConfiguration` duplicates, `workspaceRoleArn` vs `permissionType`, and `organizationRoleName` vs `permissionType` are each described as "the same judgement `UpdateWorkspace`, the other writer of this record, makes ... through the same construction". `UpdateWorkspace`'s own module doc also claims "A request whose members would leave a combination the model's own member documentation rules out is refused with the modelled `ValidationException` before anything is written" — the description it writes is the exception to that sentence.

The fix is to call the existing helper (already `pub` and already parameterised by member name) on the update path too; no new rule, constant or message is needed.

## Evidence

The invariant the crate states about the STORE — services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/state.rs:1878-1894:
  "/// The modelled `ValidationException` for a `workspaceDescription` outside the form its own
   /// documentation states, or `None` when the member is absent or of that form.
   ///
   /// A description outside the form is a member value the operation cannot honour, so it is
   /// refused rather than stored for `DescribeWorkspace` and `ListWorkspaces` to report it
   /// back: the store holds only descriptions a caller could have been given by the service."
  `pub fn description_outside_pattern(member: &str, description: Option<&str>) -> Option<ValidationException>`

The sibling writer that calls it — src/ops/create_workspace.rs:319-330:
  "// `workspaceDescription` states the FORM its value has in the member's own
   // documentation ... the form is this handler's to enforce, and a value outside it is refused rather than
   // stored for `DescribeWorkspace` and `ListWorkspaces` to report back."
  `if let Some(refusal) = crate::state::description_outside_pattern("workspaceDescription", input.workspace_description.as_deref()) { return Err(CreateWorkspaceErrorModeled::ValidationException(refusal).into()); }`

The writer that skips it — src/ops/update_workspace.rs:448-450:
  `        if let Some(value) = input.workspace_description {`
  `            workspace.description = Some(value);`
  `        }`
Nothing between the authorization call (src/ops/update_workspace.rs:265) and this write calls `description_outside_pattern`; a repo-wide grep finds the helper called from exactly one place: `src/ops/create_workspace.rs:325`.

The same handler's doc header it contradicts — src/ops/update_workspace.rs:7-8:
  "//! A request whose members would leave a combination the model's own member documentation rules out
   //! is refused with the modelled `ValidationException` before anything is written."

The two-writers-judge-alike rule the crate applies to every other member of this record — src/ops/update_workspace.rs:300-304 (`vpcConfiguration`): "The judgement is the one `CreateWorkspace`, the other writer of this member, makes, through the same construction."; src/ops/update_workspace.rs:360-363 (`workspaceRoleArn`) and 382-384 (`organizationRoleName`) repeat it verbatim.

Test coverage: tests/all/workspace_description_pattern.rs:3-14 pins the rule for `CreateWorkspace` only ("WHICH `workspaceDescription` values `CreateWorkspace` will hold on a workspace"), and no test in tests/all/ sends an out-of-form description to `PUT /workspaces/{id}` — every update description in the suite is of the admitted form (e.g. tests/all/workspace_lifecycle.rs:653 `json!({"workspaceDescription": "updated"})`), so nothing pins the current acceptance.

## Steps to Reproduce

1. POST /workspaces with the required members and `"workspaceDescription": "production dashboards"`; note HTTP 202 and the minted workspace id.
2. POST /workspaces again with `"workspaceDescription": "cost: $5 + tax = 100%"` and observe HTTP 400 ValidationException (`The workspaceDescription should satisfy the pattern ^[\p{L}\p{Z}\p{N}\p{P}]{0,2048}$.`) — src/ops/create_workspace.rs:325 refuses it and mints nothing.
3. PUT /workspaces/{workspaceId} with body `{"workspaceDescription": "cost: $5 + tax = 100%"}` and observe HTTP 202: src/ops/update_workspace.rs:448-450 stores the same value unchecked.
4. GET /workspaces/{workspaceId} and GET /workspaces: both report the stored out-of-form description, so the store now holds a description src/state.rs:1878-1884 says it never holds.
