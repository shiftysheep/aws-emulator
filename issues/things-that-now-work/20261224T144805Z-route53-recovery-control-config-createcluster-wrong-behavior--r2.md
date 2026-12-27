Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: 3ad0f9ffa66730996b09247e23fa0a41c0a69af5

# CreateCluster's ClientToken fingerprint omits the resolved home Region, so a token replayed from another Region is served as a retry

_Filed: 2026-12-24T14:48:05Z_
_Operation: CreateCluster | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3ad0f9ffa66730996b09247e23fa0a41c0a69af5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateCluster` resolves the Region the call was addressed to (`crate::state::request_region(ctx.parts())`) and STORES it on the record as `ClusterRecord::home_region`. That value is not cosmetic: it decides the ORDER in which the cluster publishes its five data-plane `ClusterEndpoints` (the cluster's own Region leads), and the handler's own module doc says the endpoints are "led by the entry for the Region this create call was addressed to". Two creates that differ only in the Region they were addressed to therefore produce two DIFFERENT clusters.

But the idempotency fingerprint this handler builds covers only `ClusterName`, the resolved `NetworkType` and `Tags` — never `home_region`. So `CreateCluster{ClientToken: T, ClusterName: N}` addressed to `eu-west-1`, followed by the same token/name/tags/network addressed to `us-west-2`, fingerprints alike: `token_outcome` answers `Replay`, and the second caller is handed the FIRST cluster, whose endpoints lead with `eu-west-1` rather than the Region it addressed. Per this crate's own rule that is exactly the case the ledger exists to refuse (`TokenOutcome::Mismatch` -> `ConflictException` 409); here a refusal is turned into a wrong success.

This also diverges from the sibling create in the same crate: `CreateRoutingControl` deliberately resolves the default control panel BEFORE fingerprinting, precisely so the fingerprint stands for the request as the operation RESOLVES it. `CreateCluster` resolves `home_region` and then leaves it out.

## Evidence

The rule this crate states for a fingerprint — `services/.../src/state/request_fingerprint.rs:10-13`:

    //! with the fingerprint of the request that first spent it
    //! ... That reading is only as good as the encoding: an encoding under which
    //! two DIFFERENT requests can produce one string turns the refusal into a wrong success,
    //! answering the second caller with a resource whose parameters are not the ones it asked
    //! for.

The sibling handler applying that rule to a RESOLVED (non-spelled) value — `services/.../src/ops/create_routing_control.rs:219-227`:

    // `ControlPanelArn` is optional: without it the routing control belongs to the
    // cluster's default control panel ... That default is resolved HERE, ahead of the
    // fingerprint, so the fingerprint stands for the request as this operation RESOLVES it
    // rather than for the spelling it arrived in

The value `CreateCluster` resolves from the request — `services/.../src/ops/create_cluster.rs:181-184`:

    // The Region the cluster lives in: the one this create call was addressed to. The
    // cluster leads its published endpoints with its own Region's, so the Region is
    // stored with the record and every later read answers in that same order.
    let home_region = crate::state::request_region(ctx.parts());

The fingerprint that omits it — `services/.../src/ops/create_cluster.rs:230-234`:

    let fingerprint = crate::state::RequestFingerprint::new()
        .field(&input.cluster_name)
        .field(&network_type)
        .tags(input.tags.as_ref())
        .finish();

…and the stored field it omits — `services/.../src/ops/create_cluster.rs:302` (`home_region,` inside the inserted `ClusterRecord`), whose effect is stated at `services/.../src/state.rs:299-303`:

    /// The Region this cluster lives in: the one its create call was addressed to
    /// ([`request_region`]). The cluster publishes its own Region's data-plane endpoint
    /// first ([`cluster_endpoint_regions`]), and that order belongs to the cluster rather
    /// than to the read, so every later projection publishes the same one.

and implemented at `services/.../src/state.rs:157-167` (`cluster_endpoint_regions` moves the home Region to the front of the published list).

Test coverage: `tests/all/recovery_control_lifecycle.rs:2596-2642` (`a_client_token_covers_the_sibling_creates_defaulted_members`) pins the resolved `NetworkType` and `Tags` into `CreateCluster`'s fingerprint — a replay naming `DUALSTACK` is asserted `409 ConflictException` — but no row varies the Region. `tests/all/cluster_endpoint_addressing.rs:298` (`a_cluster_publishes_its_own_regions_endpoint_first`) pins that the Region changes the created cluster, and `tests/all/common.rs:95-109` already provides `call_in_region`/`answered_in_region`, so the two halves of the contradiction are each pinned but never crossed.

## Steps to Reproduce

1. Start the emulator with the route53-recovery-control-config service mounted.
2. POST /cluster signed with a SigV4 credential scope naming `eu-west-1`, body {"ClusterName":"idem-region","ClientToken":"tok-region"} -> 200; note the returned ClusterArn and that ClusterEndpoints[0].Region == "eu-west-1".
3. POST /cluster signed with a credential scope naming `us-west-2`, with the IDENTICAL body {"ClusterName":"idem-region","ClientToken":"tok-region"}.
4. Observe: 200 with the SAME ClusterArn as step 2 and ClusterEndpoints still led by `eu-west-1` — the second caller is answered with a cluster whose home Region is not the one it addressed.
5. Expected per this crate's own fingerprint rule (request_fingerprint.rs:10-13) and the sibling resolve-then-fingerprint rule (create_routing_control.rs:219-227): the two calls are DIFFERENT requests, so the second is `TokenOutcome::Mismatch` -> 409 ConflictException, exactly as a replay naming a different NetworkType already is.
