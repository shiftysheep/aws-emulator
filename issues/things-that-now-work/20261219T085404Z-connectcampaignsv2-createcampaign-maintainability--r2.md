Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 5bc67fd9ecf25f33e156697ce783b78cfcdf5c84

# The "a scope that is no ARN Region is served in the default Region" rule is implemented twice in state.rs, 15 lines apart

_Filed: 2026-12-19T08:54:04Z_
_Operation: CreateCampaign | Class: maintainability_

> _Note: this issue was identified against the code base at commit `5bc67fd9ecf25f33e156697ce783b78cfcdf5c84`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` decides the same rule — a region value that is not a Region this service's ARNs can carry (`is_arn_region`) becomes `DEFAULT_REGION` — in two separate places: once in `request_region`, which every handler calls to get the region it serves a request in, and again in `campaign_arn`, which roots a minted campaign ARN. `campaign_arn` has exactly ONE call site in `src/`, `create_campaign.rs:357`, and it is handed the output of `request_region(ctx)` from `create_campaign.rs:298` — a value the first copy has already normalised — so the second copy's branch can never be taken by a served request. `request_region`'s own doc claims the decision is made once ("ONE value for both things a region decides here, so the two cannot disagree: which region's records the request resolves in, and which region the ARNs minted while serving it are rooted in"), while the code below it re-decides it. Two copies of one normalisation can drift: the region a campaign RECORD is filed under comes from the first copy and the region its ARN names comes from the second, and the tag plane resolves an ARN by looking the id up in the request's region and then comparing the stored ARN byte for byte (`campaign_by_arn`, state.rs:3874-3878), so any divergence between the copies makes a newly created campaign's whole tag plane unreachable. The rule belongs in one place that both read.

## Evidence

Copy 1 — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:125-130:
```rust
pub fn request_region(ctx: &smithy_server_runtime::OperationContext<'_>) -> String {
    ::emulator_server::sigv4_credential_scope(&ctx.parts().headers)
        .map(|scope| scope.region)
        .filter(|region| is_arn_region(region))
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}
```
with its own doc at state.rs:118-124: "ONE value for both things a region decides here, so the two cannot disagree: which region's records the request resolves in, and which region the ARNs minted while serving it are rooted in."

Copy 2 — the same rule again at state.rs:139-146:
```rust
pub fn campaign_arn(region: &str, id: &str) -> String {
    let region = if is_arn_region(region) {
        region
    } else {
        DEFAULT_REGION
    };
    ::emulator_server::emulator_arn(ARN_NAMESPACE, region, &format!("campaign/{id}"))
}
```
with its doc at state.rs:136-138: "rooted in `region` only when that is a Region this service's own ARNs can carry ([`is_arn_region`]) — otherwise in [`DEFAULT_REGION`]".

The only `src/` caller feeds copy 2 the already-normalised output of copy 1 — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/create_campaign.rs:298 `let region = crate::state::request_region(ctx);` and :357 `let arn = crate::state::campaign_arn(&region, &id);` (grep for `campaign_arn(` across `src/` returns this one call site).

Test coverage that must stay unchanged: tests/all/minted_arn_region.rs drives every non-ARN credential scope end to end — its `scopes()` table (lines 46-132) asserts `DEFAULT_REGION` for "one character past the label bound", "underscores for dashes", "upper case", "four fields", "an ordinal of three digits" and the rest — plus `a_minted_campaign_arn_is_one_its_own_tag_operations_serve` (line 202); tests/all/region_scoping.rs:529 `a_campaign_arn_is_tagged_only_through_its_own_regions_endpoint` and :703 `arn: campaign_arn(region, id)`; tests/all/tag_key_refusal.rs:535 and tests/all/validation_refusal_wording.rs:372 all call `campaign_arn` with Regions `is_arn_region` admits, so neither copy's fallback is what they exercise.

## Steps to Reproduce

1. Open services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs and read `request_region` (lines 125-130): a credential-scope region that fails `is_arn_region` is replaced with `DEFAULT_REGION`.
2. Read `campaign_arn` 9 lines below (lines 139-146): the identical `is_arn_region(region)` / `DEFAULT_REGION` decision is written a second time.
3. Grep `campaign_arn(` under `src/`: the only call site is `ops/create_campaign.rs:357`, whose `region` comes from `request_region(ctx)` at `ops/create_campaign.rs:298`, so the value reaching copy 2 has already passed copy 1 — the second branch is unreachable from any served request.
4. Note that the two copies decide, respectively, the region a campaign record is stored under and the region its ARN names, while `campaign_by_arn` (state.rs:3874-3878) requires those two to agree for the tag plane to resolve the ARN at all.
