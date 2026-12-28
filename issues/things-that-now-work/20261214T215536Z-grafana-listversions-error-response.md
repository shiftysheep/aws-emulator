Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: f55c3bea97ba82df7af22abf58122dcb1a0ca95c

# ListVersions resolves the workspace before refusing a nextToken it never issued, unlike its four sibling listings

_Filed: 2026-12-14T21:55:36Z_
_Operation: ListVersions | Class: error-response_

> _Note: this issue was identified against the code base at commit `f55c3bea97ba82df7af22abf58122dcb1a0ca95c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every paginated read of this crate refuses a `nextToken` the operation never issued with the modelled `ValidationException` (`crate::state::not_a_pagination_token`). Four of the five take that decision — which depends on the REQUEST alone, never on the store — before the store is touched; `ListVersions` is the one that reads the store first.

In `list_versions.rs` the workspace-scoped branch takes the store lock and resolves the record at lines 193-203, returning `ResourceNotFoundException` for an id that names no workspace, and only then (lines 216-227) checks whether the `nextToken` is a token this operation could have issued. So a request carrying BOTH a workspace id that no longer names a workspace AND a `nextToken` outside the catalogue is answered 404 `ResourceNotFoundException`, where the identical malformed token on `ListWorkspaces`, `ListPermissions`, `ListWorkspaceServiceAccounts` and `ListWorkspaceServiceAccountTokens` is answered 400 `ValidationException` before those handlers read anything. Nothing in `list_versions.rs` states that the order is deliberate, and the token check consults only `SUPPORTED_GRAFANA_VERSIONS` (`catalog_version_order`), so it does not depend on the record the handler read first.

The crate states the rule it breaks here in its own words in `associate_license.rs`: a decision "about the REQUEST alone" is "taken before any workspace is read".

## Evidence

The handler that reads first — services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/list_versions.rs:193-203:
```
            Some(id) => {
                let now = ::std::time::SystemTime::now();
                let mut store = state.lock();
                let Some(workspace) = store.settled_mut(id, now) else {
                    return Err(ListVersionsErrorModeled::ResourceNotFoundException(
                        crate::state::workspace_not_found(id),
                    )
                    .into());
                };
```
and only afterwards, list_versions.rs:216-224:
```
        let resume_at = match input.next_token.as_deref() {
            None => None,
            Some(token) => {
                let Some(order) = crate::state::catalog_version_order(token) else {
                    return Err(ListVersionsErrorModeled::ValidationException(
                        crate::state::not_a_pagination_token(Self::NAME, token),
                    )
                    .into());
```

The four siblings that refuse the token first:
* src/ops/list_workspaces.rs:183-190 — `if let Some(token) = input.next_token.as_deref() { if !crate::state::is_workspace_id(token) { return Err(... not_a_pagination_token(Self::NAME, token) ...) } }` — while the store is first locked at line 199 (`let mut store = state.lock();`).
* src/ops/list_permissions.rs:210-221 — `let resume_at = match input.next_token.as_deref() { ... return Err(...not_a_pagination_token(Self::NAME, token)...) }` — store locked at line 224, record resolved at line 230.
* src/ops/list_workspace_service_accounts.rs:199-200 — `let resume_at = crate::state::decimal_id_resume(Self::NAME, input.next_token.as_deref()).map_err(ListWorkspaceServiceAccountsErrorModeled::ValidationException)?;` — store locked at line 203, record resolved at 209.
* src/ops/list_workspace_service_account_tokens.rs:203-204 — the same `decimal_id_resume(...)?` call — store locked at line 207, record resolved at 213.

The crate's own statement of the rule — src/ops/associate_license.rs:190-191:
  "The decision is about the REQUEST alone, so it is taken before any workspace is read."

Test coverage: tests/all/workspace_refusal_messages/pagination_token_refusals.rs:88-94 drives the refusal for `ListVersions` in both scopes (`/versions` and `/versions?workspace-id={workspace_id}`) but only against a workspace that EXISTS, so nothing pins the answer when the two refusals meet.

## Steps to Reproduce

1. Create a workspace and note its id, then DELETE /workspaces/{id} and wait until GET /workspaces/{id} answers 404 (the removal the clock owed has fallen due).
2. GET /versions?workspace-id={id}&nextToken=not-a-version — observe 404 ResourceNotFoundException (src/ops/list_versions.rs:196-201 answers before the token is ever looked at).
3. For the same malformed token on a sibling listing, GET /workspaces/{deleted-id}/serviceaccounts?nextToken=not-a-version — observe 400 ValidationException, because src/ops/list_workspace_service_accounts.rs:199-200 refuses the token before the store is read.
4. Compare the two answers: one request shape, two different refusals, decided only by which handler reads the store first.
