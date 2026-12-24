Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: 4d3a87cff4c6bf3827b89205b9a0159eea35f720

# A key create that fails because no secret could be minted is reported as "the grafana workspace store is unavailable"

_Filed: 2026-12-23T05:11:09Z_
_Operation: CreateWorkspaceApiKey | Class: error-response_

> _Note: this issue was identified against the code base at commit `4d3a87cff4c6bf3827b89205b9a0159eea35f720`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateWorkspaceApiKey` funnels two distinct server faults through one helper, `server_unavailable()`, whose own documentation enumerates both — the store not being mounted, and the credential store minting no secret — while the `InternalServerException` message it builds states only the first. So a request that reached the store fine, resolved its workspace, passed every gate, and then failed only because `mint_grafana_bearer_token` handed back no secret is answered with a sentence asserting the store is unavailable, which is false for that path and is the one diagnosis the caller reads.

The crate's sibling helpers show the message is meant to state the actual cause: `delete_workspace_service_account.rs` documents exactly one cause ("the service's store was not mounted") and words the same message for it, so there the doc and the sentence agree. Only the two secret-minting creates document more causes than their sentence names.

## Evidence

services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/create_workspace_api_key.rs:128-135 — the helper documents TWO causes and words the message for one:
```
/// The modelled server fault for a request this emulator could not serve from its own
/// state: the service's store was not mounted, or the credential store minted no secret
/// to answer with. Neither is something the caller can fix, and neither leaves this
/// operation free to invent a key.
fn server_unavailable() -> CreateWorkspaceApiKeyError {
    CreateWorkspaceApiKeyErrorModeled::InternalServerException(InternalServerException {
        message: "the grafana workspace store is unavailable".to_string(),
```

services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/create_workspace_api_key.rs:279-281 — the second cause reaches that same sentence, long after the store was reached (line 191) and the workspace resolved (line 222):
```
        let Some(key) = crate::state::mint_grafana_bearer_token(ctx.credential_store()) else {
            return Err(server_unavailable());
        };
```

The sibling in the same crate, services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/delete_workspace_service_account.rs:117-122 — one cause documented, and the sentence states that cause:
```
/// The modelled server fault for a request this emulator could not serve from its own
/// state: the service's store was not mounted, which is not something the caller can fix.
fn server_unavailable() -> DeleteWorkspaceServiceAccountError {
    DeleteWorkspaceServiceAccountErrorModeled::InternalServerException(InternalServerException {
        message: "the grafana workspace store is unavailable".to_string(),
```

Test coverage: no suite under services/service-com-amazonaws-grafana-awsgrafanacontrolplane/tests/all/ asserts on the `InternalServerException` message of either cause (grep for "store is unavailable" matches only src/).

## Steps to Reproduce

1. Read services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/create_workspace_api_key.rs:128-135 and note the doc comment names two causes while the message names only the store.
2. Read line 191 (`service_state` resolved, so the store IS mounted) and line 279 (`mint_grafana_bearer_token` returning `None` returns the same `server_unavailable()`).
3. Drive `POST /workspaces/{workspaceId}/apikeys` on a mounted store against a credential store that mints no session-token secret: the answer is HTTP 500 `InternalServerException` with message "the grafana workspace store is unavailable", although the store was reached and the workspace resolved.
4. Compare with services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/delete_workspace_service_account.rs:117-122, whose helper documents the single cause its sentence states.
