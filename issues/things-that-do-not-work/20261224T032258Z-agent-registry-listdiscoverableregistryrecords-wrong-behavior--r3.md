Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Commit: 8de58093d083455f560b9e2e6290dc530866b818

# Registry-scoped discovery reads authorize against a Region-substituted ARN while resolving the registry Region-blind

_Filed: 2026-12-24T03:22:58Z_
_Operation: ListDiscoverableRegistryRecords | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8de58093d083455f560b9e2e6290dc530866b818`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The two registry-scoped discovery reads (`ListDiscoverableRegistryRecords`, and `SearchDiscoverableRegistryRecords` through the same helper) take their IAM decision against an ARN this crate MINTS from the Region the request signed for, but then resolve the registry through a lookup that carries no Region at all and answer with the registry ARN the owning plane minted (the Region the registry was CREATED in).

The two halves therefore name different resources whenever the reading request and the creating request signed for different Regions:

* the gate asks IAM about `arn:aws:agent-registry:<reader's Region>:<acct>:registry/<id>` — an ARN that names no registry this emulator holds;
* the read then serves the records of the registry with that id whatever Region it lives in, and publishes `registryArn` as `arn:aws:agent-registry:<creator's Region>:<acct>:registry/<id>` in every `DiscoverableRegistryRecordSummary` / `RegistryRecordSummary` it returns.

So an identity-based policy scoped to the registry ARN the service itself publishes (and that the control plane returned from `CreateRegistry`) does NOT govern the read — such a caller is refused 403 — while a policy scoped to a registry ARN in the reader's Region, naming a registry that does not exist, DOES grant the read of another Region's registry. The resource the decision is made against is not the resource that is served.

The crate's third read does not share the defect, which is the contrast that shows the two halves disagree: the batch read judges the registry ARN the entry CARRIED (`carried_registry_resource`), so for it the Region of the judged resource comes from the resource, not from the credential scope.

## Evidence

The gate substitutes the request's Region into a freshly minted ARN —
`services/service-com-amazonaws-agentregistry-agentregistry/src/state/authorization.rs:93-105`:
```
/// ... The Region is the one the request signed for, since
/// a registry is a regional resource and a request addresses the one in its own Region.
pub fn resolved_registry_resource(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    identifier: &str,
) -> String {
    let registry_id = crate::state::registry_id_from_identifier(identifier);
    ::engine::emulator_arn(
        crate::state::ARN_SERVICE,
        &request_region(ctx),
        &format!("registry/{registry_id}"),
    )
}
```
and `authorization.rs:156-162` shows that Region is read off the credential scope: `::emulator_server::sigv4_credential_scope(&ctx.parts().headers) ... .unwrap_or_else(|| crate::state::DEFAULT_REGION.to_string())`.

But the registry the same request is then served is looked up with NO Region at all —
`src/state/owner.rs:64-67`:
```
    let mut state = state.lock();
    state.materialise_due_transitions();
    let registry_id = super::registry_id_from_identifier(identifier);
    Ok(state.registries.get(registry_id).map(discoverable))
```

and the ARN the answer publishes for that very resource is the STORED one, not the one the gate judged —
`src/state.rs:549` (`published_summary`) and `src/state.rs:571` (`discoverable_summary`): `registry_arn: self.registry_arn.clone(),`, whose source is the control plane's mint for the CREATING request's Region (`services/service-com-amazonaws-agentregistrycontrol-agentregistrycontrol/src/ops/create_registry.rs:181` `let region = crate::state::request_region(ctx);` and `:269` `let registry_arn = crate::state::registry_arn(&region, &registry_id);`).

This crate's own state module asserts the property the Region-blind lookup breaks —
`src/state.rs:51-55`:
```
/// The region every ARN this service mints is scoped to.
///
/// Registry records are region-scoped resources, and nothing in a discovery read
/// names a region, so the store records the one it was seeded in.
pub const DEFAULT_REGION: &str = "us-east-1";
```

The sibling read that does NOT substitute a Region —
`src/state/authorization.rs:117-122`:
```
/// The ARN is judged as sent, read through the shared ARN parse
pub fn carried_registry_resource(identifier: &str) -> Option<&str> {
    ::service_common::arn::parse_of(identifier, crate::state::ARN_SERVICE).map(|_| identifier)
}
```

Test coverage: no test exercises a reader whose credential scope differs from the Region the registry was created in — `tests/all/discovery_read_authorization.rs:64` pins one Region for both halves (`const REGION: &str = "us-east-1";`, used both for the signing scope at `:149` and for the resource ARN a policy names at `:188`), so the divergence is unpinned.

## Steps to Reproduce

1. Sign a control-plane `CreateRegistry` for Region us-east-1 and note the returned `registryArn` = `arn:aws:agent-registry:us-east-1:<acct>:registry/<id>`; create, submit and approve a record in it so it is discoverable.
2. Attach to the calling principal an identity-based policy allowing `agent-registry:ListDiscoverableRegistryRecords` on exactly that published ARN.
3. Call `POST /registries/<id>/discoverable-records-list` with a SigV4 credential scope for a different Region (e.g. `.../20260101/eu-west-1/agent-registry/aws4_request`).
4. Observe 403 `AccessDeniedException`: `resolved_registry_resource` (authorization.rs:95) asked IAM about `arn:aws:agent-registry:eu-west-1:<acct>:registry/<id>`, which the policy does not name — even though the registry served by `owner::registry` (owner.rs:67) is the us-east-1 one the policy allows.
5. Now change the policy to allow only `arn:aws:agent-registry:eu-west-1:<acct>:registry/<id>` (an ARN naming no registry this emulator holds) and repeat the same request: it is served 200 with the us-east-1 registry's records, each `registryArn` reading `arn:aws:agent-registry:us-east-1:<acct>:registry/<id>` — the ARN judged and the ARN served are different resources.
