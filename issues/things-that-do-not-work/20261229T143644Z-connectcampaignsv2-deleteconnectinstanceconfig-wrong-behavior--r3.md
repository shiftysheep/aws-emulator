Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 211a6fe179b06df9efcc60435564116012632338

# remove_instance_configuration's doc claims both removers ask the campaigns question "before calling it, so neither takes the record out from under a campaign that depends on it", but the RETAIN_ALL path never asks it and does exactly that

_Filed: 2026-12-29T14:36:44Z_
_Operation: DeleteConnectInstanceConfig | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `211a6fe179b06df9efcc60435564116012632338`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`RegionStore::remove_instance_configuration` is this crate's single exit for an instance's onboarding/configuration record, and its doc states an invariant about every caller of it: the two operations that remove the record "[b]oth ask the same question before calling it ([`...::configuration_held_by_campaigns`]), so neither takes the record out from under a campaign that depends on it".

That is false for one of the two callers. `delete_instance_config` guards the question behind `policy.blocked_by_campaigns()`, which `CampaignDeletionPolicy::blocked_by_campaigns` answers `true` for `Unspecified` ALONE (`matches!(self, Self::Unspecified)`). So a request that names a policy short-circuits the question entirely:

* `DELETE_ALL` skips the question but then calls `remove_instance_campaigns`, so no campaign is left depending on the record and the invariant survives by accident of ordering;
* `RETAIN_ALL` skips the question, removes NO campaign, and still calls `store.remove_instance_configuration(connect_instance_id)` — so the record IS taken out from under campaigns that depend on it, which is the one thing the quoted doc says cannot happen.

The crate states the hazard that invariant exists to prevent two methods above the breaking line: "a campaign names the instance whose configuration it was created against, and a record taken out from under it would leave it pointing at a configuration no reader can resolve and no cascading delete can reach" (`configuration_held_by_campaigns`). After a `RETAIN_ALL` delete, the retained campaigns are in exactly that state: `GetConnectInstanceConfig`, `GetInstanceCommunicationLimits` and `ListConnectInstanceIntegrations` all answer 404 for their instance, `is_onboarded` is false, and no later `DeleteConnectInstanceConfig` can cascade into them because the configuration it would resolve is gone.

Which side is the drifted one is settled by the crate itself: `delete_instance_config`'s own doc and `CampaignDeletionPolicy`'s doc both state the RETAIN_ALL behaviour deliberately ("[`CampaignDeletionPolicy::RetainAll`] retains them exactly as they are"; "A caller that names a policy has decided, so the delete goes through either way"), and `tests/all/connect_instance_config_deletion.rs` pins it end to end. So the fix is doc-only: `remove_instance_configuration`'s universal claim has to be narrowed to the callers that actually make it — `DeleteInstanceOnboardingJob`, which asks it unconditionally, and `DeleteConnectInstanceConfig` only for a request that named no policy — leaving every response and every existing assertion unchanged. As written, a reader who trusts the invariant at the one place the record is removed concludes no campaign can ever outlive its configuration, which is the drift the crate's own one-home docs exist to prevent.

This is not the already-filed `20261219T203507Z-connectcampaignsv2-deleteconnectinstanceconfig-wrong-behavior--r2` (the Connect-instance REGISTRY-gate census) nor `20261229T042005Z-...-deleteconnectinstanceintegration-wrong-behavior--r2` (the instance-scoped 404 sentence census): neither cites `remove_instance_configuration` or `blocked_by_campaigns`.

## Evidence

The invariant, stated at the one removal point — `src/state.rs:3824-3831`:
```
    /// The ONE place an instance's onboarding record is taken out of the store, so the
    /// two operations that remove one — `DeleteInstanceOnboardingJob` on a job that has
    /// failed and `DeleteConnectInstanceConfig` on the configuration a finished job
    /// published — cannot disagree about what goes with it. Both ask the same question
    /// before calling it
    /// ([`ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State::configuration_held_by_campaigns`]),
    /// so neither takes the record out from under a campaign that depends on it.
    fn remove_instance_configuration(&mut self, connect_instance_id: &str) {
```

The caller that does not ask it — `src/state.rs:4770-4782` (inside `delete_instance_config`, defined at `:4757`):
```
        if policy.blocked_by_campaigns()
            && self.configuration_held_by_campaigns(region, connect_instance_id)
        {
            return InstanceConfigDeletion::HeldByCampaigns;
        }
        if policy.deletes_campaigns() {
            self.remove_instance_campaigns(region, connect_instance_id);
        }
        // The region holds the record the check above resolved, so it is in the map.
        let Some(store) = self.regions.get_mut(region) else {
            return InstanceConfigDeletion::NotConfigured;
        };
        store.remove_instance_configuration(connect_instance_id);
```

Why the guard short-circuits for RETAIN_ALL — `src/state.rs:2805-2809`:
```
    /// Whether a campaign the instance still owns BLOCKS the delete: only a request
    /// that named no policy at all leaves that decision unmade.
    fn blocked_by_campaigns(self) -> bool {
        matches!(self, Self::Unspecified)
    }
```
and `src/state.rs:2801-2803`:
```
    /// Whether the campaigns of the instance go with its configuration.
    fn deletes_campaigns(self) -> bool {
        matches!(self, Self::DeleteAll)
    }
```

The hazard the invariant names, two methods above the breaking line — `src/state.rs:4698-4707`:
```
    /// The one place that question is asked, so the operations that change the record
    /// while campaigns may hold it — the two that REMOVE it through
    /// [`RegionStore::remove_instance_configuration`], the removal of the configuration
    /// a finished job published and the removal of a job that has failed, and the one
    /// that re-starts the job ON it ([`Self::start_instance_onboarding`]) — cannot
    /// disagree about whether the record is still held: a campaign names the instance
    /// whose configuration it was created against, and a record taken out from under it
    /// would leave it pointing at a configuration no reader can resolve and no cascading
    /// delete can reach.
    fn configuration_held_by_campaigns(&self, region: &str, connect_instance_id: &str) -> bool {
```

The sibling caller that DOES ask it unconditionally, so the doc is true of it — `src/state.rs:4682-4690` (`delete_instance_onboarding`):
```
        if record.status_at(now) != ONBOARDING_STATUS_FAILED {
            return DeleteOnboardingOutcome::NotFailed;
        }
        if self.configuration_held_by_campaigns(region, connect_instance_id) {
            return DeleteOnboardingOutcome::HeldByCampaigns;
        }
        if let Some(store) = self.regions.get_mut(region) {
            store.remove_instance_configuration(connect_instance_id);
        }
```

The handler that reaches the breaking path — `src/ops/delete_connect_instance_config.rs:295-303`:
```
        let deleted = state.lock().delete_instance_config(
            &region,
            &input.connect_instance_id,
            policy,
            now,
        );
```

Test coverage, which pins the BEHAVIOUR (so the fix is doc-only) — `tests/all/connect_instance_config_deletion.rs:245-251`, the policy table whose third field is "the campaigns of the instance that row expects to survive an ACCEPTED delete" (`:236-237`):
```
fn policy_cases() -> Vec<(&'static str, Option<&'static str>, bool)> {
    vec![
        ("DELETE_ALL", Some("DELETE_ALL"), false),
        ("RETAIN_ALL", Some("RETAIN_ALL"), true),
        ("no policy at all", None, true),
    ]
}
```
and `tests/all/connect_instance_config_deletion.rs:569-575`, where a `RETAIN_ALL` delete of an instance that still owns a campaign is asserted to be served (`once_held_again: 200`, the field documented at `:548-549` as the status "while the instance still owns any"):
```
        RegistryRow {
            case: "RETAIN_ALL on an instance owning a campaign",
            instance: "A-z_0.9".to_string(),
            campaigns: 1,
            policy: Some("RETAIN_ALL"),
            once_held_again: 200,
        },
```
The suite's own header states the same rule — `tests/all/connect_instance_config_deletion.rs:15-21`:
```
//! * the request's `campaignDeletionPolicy` decides what the delete enacts on the
//!   campaigns of that instance: `DELETE_ALL` removes them and `RETAIN_ALL` retains
//!   them;
//! * a request that names NO policy has not decided, so while the instance still owns
//!   a campaign the delete is refused with HTTP 409 `InvalidStateException` and the
//!   configuration is left in place — once the campaigns go, the identical call
//!   succeeds;
```
No test reads the prose invariant on `remove_instance_configuration`, which is why the stale claim survived.

## Steps to Reproduce

1. Read `src/state.rs:3824-3830`: the doc on `RegionStore::remove_instance_configuration` — "The ONE place an instance's onboarding record is taken out of the store" — claims "Both ask the same question before calling it ([`configuration_held_by_campaigns`]), so neither takes the record out from under a campaign that depends on it".
2. Read `src/state.rs:4770-4782`: `delete_instance_config` asks `configuration_held_by_campaigns` only when `policy.blocked_by_campaigns()` is true, and then calls `store.remove_instance_configuration(connect_instance_id)` on every surviving path.
3. Read `src/state.rs:2805-2809`: `blocked_by_campaigns` is `matches!(self, Self::Unspecified)`, so a request naming `RETAIN_ALL` or `DELETE_ALL` never reaches the question.
4. Read `src/state.rs:2801-2803`: `deletes_campaigns` is `matches!(self, Self::DeleteAll)`, so a `RETAIN_ALL` request removes no campaign either — the record goes and the campaigns stay.
5. Over the wire: `StartInstanceOnboardingJob` an instance, `CreateCampaign` against it, then `DELETE /v2/connect-instance/{id}/config?campaignDeletionPolicy=RETAIN_ALL` → HTTP 200. `DescribeCampaign` still returns the campaign, while `GetConnectInstanceConfig`, `GetInstanceCommunicationLimits` and `ListConnectInstanceIntegrations` for its `connectInstanceId` all answer HTTP 404 — the campaign now points at a configuration no reader can resolve.
6. Read `src/state.rs:4704-4706`: that is the exact state the crate says the question exists to prevent ("a record taken out from under it would leave it pointing at a configuration no reader can resolve and no cascading delete can reach").
7. Compare with the sibling caller at `src/state.rs:4685-4690`: `delete_instance_onboarding` asks the question unconditionally, so the doc's universal "Both" is true of one caller and false of the other.
8. Run `cargo test -p service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2 connect_instance_config_deletion`: it passes while asserting the RETAIN_ALL delete of an instance owning a campaign is served (`tests/all/connect_instance_config_deletion.rs:569-575`, `:245-251`), confirming the behaviour is the pinned side and the doc sentence is the drifted one.
