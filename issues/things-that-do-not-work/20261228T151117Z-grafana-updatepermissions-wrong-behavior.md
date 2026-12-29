Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: 35be591d944e563f8ce5d646632c9e6aa71d1d0f

# UpdatePermissions rewrites the workspace's permission records without moving `modified`, the stamp every sibling writer of that record sets

_Filed: 2026-12-28T15:11:17Z_
_Operation: UpdatePermissions | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `35be591d944e563f8ce5d646632c9e6aa71d1d0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdatePermissions` replaces the stored `permissions` map on the workspace record (`workspace.permissions = updated`) but never writes `workspace.modified`, even though it has already computed `now` for the lookup on the line above. Every other operation in this crate that writes a field of the workspace record and is NOT a tag mutation sets `workspace.modified = now` on the same line class — `UpdateWorkspaceAuthentication`, the closest sibling (the other operation the model's own `UpdateWorkspace` doc names as a way to modify a workspace), does exactly that two statements after its own write.

The two operations that deliberately leave `modified` alone — `TagResource` and `UntagResource` — each carry a comment stating the rule they are applying ("`modified` reports when the workspace's own configuration last changed"). `UpdatePermissions` carries no such comment and no other statement of why it is exempt, so the stamp is simply dropped.

The observable consequence: after a `PATCH /workspaces/{workspaceId}/permissions` that grants or revokes a Grafana role, `DescribeWorkspace` and `ListWorkspaces` keep reporting the `modified` instant of the previous call, so `WorkspaceDescription$modified` ("The most recent date that the workspace was modified") names an instant earlier than the last change this service actually made to the record. A subsequent `ListPermissions` shows the new roles while `modified` still points at the older write.

## Evidence

The handler writes the record and never stamps it — services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/update_permissions.rs:187-221 (`now` is computed at 187 and used only for the lookup at 192):
```
        let now = ::std::time::SystemTime::now();
        let mut store = state.lock();
...
        let Some(workspace) = store.settled_mut(&input.workspace_id, now) else {
...
        workspace.permissions = updated;

        // `errors` reports "the errors from the operation, if any", one per instruction
...
        Ok(UpdatePermissionsOutput { errors: Vec::new() })
```

The closest sibling writer of the same record does stamp it — services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/update_workspace_authentication.rs:216-225:
```
        // `authenticationProviders` is `@required`, so it REPLACES the stored
        // list: it "specifies whether this workspace uses SAML 2.0, IAM Identity
        // Center, or both" after this call.
        workspace.authentication_providers = input.authentication_providers;
...
        workspace.modified = now;
```

The crate states the rule for when `modified` is deliberately NOT moved, and states it only for the tag mutations — services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/tag_resource.rs:232-235:
```
        // Only the tags change: `modified` reports when the workspace's own
        // configuration last changed, and nothing this service documents says
        // associating a tag with a resource rewrites that date.
        workspace.tags = merged;
```
and services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/untag_resource.rs:197-199 repeats the same statement. `UpdatePermissions` carries no counterpart.

The model puts `UpdatePermissions` beside `UpdateWorkspaceAuthentication` as a way of modifying the workspace — `smithy_query(query="doc", shape="UpdateWorkspace")`:
```
To modify the user authentication methods that the workspace uses, such as SAML or IAM Identity Center, use UpdateWorkspaceAuthentication.
To modify which users in the workspace have the Admin and Editor Grafana roles, use UpdatePermissions.
```
and `WorkspaceDescription$modified` is documented as "The most recent date that the workspace was modified." (`smithy_query(query="shape", shape="WorkspaceDescription")`).

The permission records are fields of the workspace record itself, not of a separate resource — services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/state.rs:516-522:
```
    /// The Grafana role each IAM Identity Center user and group holds in this
    /// workspace: what `UpdatePermissions` writes and `ListPermissions`
    /// reports, keyed by the identity that holds it (see
    /// [`permissions`]). They live on the workspace record because they
    /// belong to it: `DeleteWorkspace` dropping the workspace releases them
    /// with it.
    pub permissions: BTreeMap<PermissionHolder, String>,
```

Test coverage: no suite under services/service-com-amazonaws-grafana-awsgrafanacontrolplane/tests/all/ asserts anything about `modified` for `UpdatePermissions` (`grep -n modified tests/` matches only tests/all/workspace_lifecycle.rs:464-772 for `UpdateWorkspace`, tests/all/state_roundtrip/workspace_license.rs:312/493/924 for the licence calls, and tests/all/workspace_authentication.rs:463-489 for a READ not bumping it), so nothing pins the current behaviour with a stated reason.

## Steps to Reproduce

1. POST /workspaces with a valid body to mint a workspace; note `workspace.modified` in the 202 body.
2. Wait for the workspace to settle to ACTIVE, then GET /workspaces/{workspaceId} and record `workspace.modified` (call it M1).
3. PATCH /workspaces/{workspaceId}/permissions with `{"updateInstructionBatch":[{"action":"ADD","role":"ADMIN","users":[{"id":"<a well-formed SsoId>","type":"SSO_USER"}]}]}` — answers 200 with `{"errors":[]}`.
4. GET /workspaces/{workspaceId}/permissions: the new role is stored and reported.
5. GET /workspaces/{workspaceId} again: `workspace.modified` is still M1, unchanged by the permission write.
6. Compare with POST /workspaces/{workspaceId}/authentication (update_workspace_authentication.rs:225), after which the same GET reports a `modified` that has moved forward.
