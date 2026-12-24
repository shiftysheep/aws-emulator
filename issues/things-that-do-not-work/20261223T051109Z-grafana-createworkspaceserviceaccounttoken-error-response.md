Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: 4d3a87cff4c6bf3827b89205b9a0159eea35f720

# A token create that fails after the store was reached is still reported as "the grafana workspace store is unavailable"

_Filed: 2026-12-23T05:11:09Z_
_Operation: CreateWorkspaceServiceAccountToken | Class: error-response_

> _Note: this issue was identified against the code base at commit `4d3a87cff4c6bf3827b89205b9a0159eea35f720`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateWorkspaceServiceAccountToken` routes three distinct server faults through one `server_unavailable()` helper whose message states only one of them. Its own documentation names two causes (the store not mounted, and the credential store minting no secret), and the handler additionally uses it for a third: the re-resolution of the service account failing after that account was already found. In the latter two cases the store WAS mounted and the workspace and account WERE resolved, yet the caller is told "the grafana workspace store is unavailable" — the one diagnosis the 500 carries, and false for both.

The crate's sibling `delete_workspace_service_account_token.rs` / `delete_workspace_service_account.rs` helpers document exactly one cause and word the same sentence for it, so there the doc and the message agree; only the two secret-minting creates diverge.

## Evidence

services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/create_workspace_service_account_token.rs:132-139 — two causes documented, one stated:
```
/// The modelled server fault for a request this emulator could not serve from its own
/// state: the service's store was not mounted, or the credential store minted no secret
/// to answer with. Neither is something the caller can fix, and neither leaves this
/// operation free to invent a key.
fn server_unavailable() -> CreateWorkspaceServiceAccountTokenError {
    CreateWorkspaceServiceAccountTokenErrorModeled::InternalServerException(
        InternalServerException {
            message: "the grafana workspace store is unavailable".to_string(),
```

Same file:296-298 — the credential-store cause, reached after `service_state` succeeded (line 197) and the workspace (line 212) and account (line 253) were resolved:
```
        let Some(key) = crate::state::mint_grafana_bearer_token(ctx.credential_store()) else {
            return Err(server_unavailable());
        };
```

Same file:301-305 — a THIRD cause the doc does not name at all, the account re-resolution the comment itself says is behind every refusal:
```
        // Re-reached mutably now that every refusal is behind us, so no refused request
        // has touched the store.
        let Some(account) = workspace.service_account_mut(&input.service_account_id) else {
            return Err(server_unavailable());
        };
```

The sibling helper in the same crate, services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/delete_workspace_service_account.rs:117-122, documents one cause and states it:
```
/// state: the service's store was not mounted, which is not something the caller can fix.
...
        message: "the grafana workspace store is unavailable".to_string(),
```

Test coverage: no suite under services/service-com-amazonaws-grafana-awsgrafanacontrolplane/tests/all/ asserts on this message for any of the three paths.

## Steps to Reproduce

1. Read services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/create_workspace_service_account_token.rs:132-139 and note the doc names two causes while the message names only the store.
2. Read lines 197, 212 and 253: by the time line 296 runs the store is mounted and both the workspace and the service account have been resolved.
3. Drive `POST /workspaces/{workspaceId}/serviceaccounts/{serviceAccountId}/tokens` with a credential store that mints no session-token secret: HTTP 500 `InternalServerException` with message "the grafana workspace store is unavailable".
4. Read lines 301-305: the account re-resolution failure, a cause the helper's doc does not list, answers with the same sentence.
5. Compare with services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/delete_workspace_service_account.rs:117-122, where the documented cause and the stated sentence match.
