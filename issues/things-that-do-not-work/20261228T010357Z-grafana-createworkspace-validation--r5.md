Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: 0e89f43af3e107b7a0d15b6c8faf46c22a2feef1

# CreateWorkspace stores permissionType SERVICE_MANAGED, the value its own member documentation reserves to the console

_Filed: 2026-12-28T01:03:57Z_
_Operation: CreateWorkspace | Class: validation_

> _Note: this issue was identified against the code base at commit `0e89f43af3e107b7a0d15b6c8faf46c22a2feef1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateWorkspaceRequest$permissionType` carries a `<note>` that states, for this operation, which of the two enum values a create through this API may carry: "Use only the CUSTOMER_MANAGED permission type when creating a workspace with the API, CLI or Amazon Web Services CloudFormation.", after stating that SERVICE_MANAGED is the value the CONSOLE may set ("supported only in the Amazon Managed Grafana console, where this value may be set to SERVICE_MANAGED").

The handler reads three other sentences out of that same paragraph and enforces each of them (the workspaceRoleArn requirement, the organizationRoleName condition, the organizational-units condition — each through a shared `crate::state` helper), but takes no decision at all about the value itself: `permission_type: input.permission_type` stores whatever the request carried, so a create through this API mints a SERVICE_MANAGED workspace and `DescribeWorkspace` reports it. Because `workspace_role_arn_required` only fires for CUSTOMER_MANAGED, such a create is also admitted with no `workspaceRoleArn` at all — exactly the record the paragraph's first two sentences rule out for an API create ("you must manage IAM roles ... You must also specify a workspaceRoleArn").

The crate already enforces the console-only half of the very same reservation on the other writer of this member: `UpdateWorkspace` refuses a move to SERVICE_MANAGED as "the one use this request's `permissionType` documents as unavailable here". The create side of the same reservation is unenforced, so the combination one writer refuses to produce is minted by the other.

## Evidence

The model sentence, verbatim — `smithy_query(query="doc", shape="CreateWorkspaceRequest", member="permissionType")`:
```
<p>The ability for Amazon Managed Grafana to create and update IAM roles on behalf of the user is supported only in the Amazon Managed Grafana console, where this value may be set to <code>SERVICE_MANAGED</code>.</p> <note> <p>Use only the <code>CUSTOMER_MANAGED</code> permission type when creating a workspace with the API, CLI or Amazon Web Services CloudFormation. </p> </note>
```

The handler stores the value unchecked — `services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/create_workspace.rs:388-389`:
```
            account_access_type: input.account_access_type,
            permission_type: input.permission_type,
```
while quoting other sentences of that same paragraph as rules it does enforce — `src/ops/create_workspace.rs:269-283`:
```
        // `permissionType` states a cross-member rule of the same shape about the role a
        // workspace it makes customer managed must hold: a create through this API "must
        // also specify a workspaceRoleArn", ...
        if let Some(refusal) = crate::state::workspace_role_arn_required(
            &input.permission_type,
            input.workspace_role_arn.as_deref(),
        ) {
```
and that helper is conditioned on CUSTOMER_MANAGED alone — `src/state.rs:2054-2058`:
```
    if permission_type_after != PERMISSION_TYPE_CUSTOMER_MANAGED
        || workspace_role_arn_after.is_some()
    {
        return None;
```

The sibling writer that DOES enforce the same console-only reservation — `src/ops/update_workspace.rs:150-153`:
```
/// the value a workspace may be moved AWAY from through this operation but never back
/// to, which is the one use this request's `permissionType` documents as unavailable
/// here.
const PERMISSION_TYPE_SERVICE_MANAGED: &str = "SERVICE_MANAGED";
```
and `src/ops/update_workspace.rs:416-419`:
```
        if workspace.permission_type == PERMISSION_TYPE_CUSTOMER_MANAGED
            && input.permission_type.as_deref() == Some(PERMISSION_TYPE_SERVICE_MANAGED)
        {
            return Err(UpdateWorkspaceErrorModeled::ValidationException(
```

Test coverage: no test asserts the note. `tests/all/workspace_refusal_messages/workspace_role_arn_condition.rs:243-254` currently lists a SERVICE_MANAGED create among "the creates the condition admits", with a reason stated about the ROLE condition only ("The condition is on a customer-managed record only, so a record that is not one is minted with no role at all"), and several suites use `service_managed_create()` (`tests/all/workspace_refusal_messages.rs:469-476`) as a fixture for other rules — those fixtures would have to carry CUSTOMER_MANAGED plus a `workspaceRoleArn` instead.

## Steps to Reproduce

1. Run `smithy_query(query="doc", shape="CreateWorkspaceRequest", member="permissionType")` and read the note: "Use only the CUSTOMER_MANAGED permission type when creating a workspace with the API, CLI or Amazon Web Services CloudFormation."
2. POST /workspaces with body {"accountAccessType":"CURRENT_ACCOUNT","permissionType":"SERVICE_MANAGED","authenticationProviders":["AWS_SSO"]} and no workspaceRoleArn.
3. Observe HTTP 202 and a stored workspace; GET /workspaces/{id} reports "permissionType": "SERVICE_MANAGED" with no workspaceRoleArn.
4. Compare with src/ops/update_workspace.rs:416 where the same crate refuses the console-only value on the other writer of the member.
