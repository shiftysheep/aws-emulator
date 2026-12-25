Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 861709e36fcc07234f69a48cae2cfae2f4f0482a

# The "an instance is onboarded exactly when its job is SUCCEEDED" predicate is written twice in state.rs, 23 lines apart

_Filed: 2026-12-24T10:18:42Z_
_Operation: PutInstanceCommunicationLimits | Class: maintainability_

> _Note: this issue was identified against the code base at commit `861709e36fcc07234f69a48cae2cfae2f4f0482a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` declares one home for the rule that decides whether a Connect instance is onboarded to Campaigns in a region: `onboarded_instance`, whose own documentation calls itself "The one place \"is this instance onboarded?\" is decided". `is_onboarded` duly reads it (`self.onboarded_instance(..).is_some()`), but the mutable sibling `onboarded_instance_mut` — the resolver every write of an onboarded instance's configuration goes through, reached from `PutInstanceCommunicationLimits` via `put_instance_communication_limits` — does NOT read it: it re-spells the same filter expression inline. Its own doc even asserts the opposite ("The record [`Self::onboarded_instance`] resolves, mutably ... The same predicate decides it"), so the comment claims one predicate where the code holds two copies of it. The two copies are character-for-character identical today, which is exactly why they can drift: a change to what counts as onboarded (for example, treating a settled-but-unread job, or a second terminal status, as onboarded) applied at one copy would leave the readers (`CreateCampaign`'s gate, `GetConnectInstanceConfig`, `GetInstanceCommunicationLimits`, `ListConnectInstanceIntegrations`, `DeleteConnectInstanceConfig`) and the writer (`PutInstanceCommunicationLimits`) disagreeing about the same instance. No response and no existing test changes if the mutable path reads the predicate from the one place (for example a `StoredInstanceOnboarding` method both filters call).

## Evidence

Both copies, in the same crate and the same impl block, 23 lines apart:

services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:4349-4361
```
    /// The one place "is this instance onboarded?" is decided, so `CreateCampaign`'s
    /// gate ([`Self::is_onboarded`]) and `GetConnectInstanceConfig`'s projection
    /// cannot disagree. ...
    pub fn onboarded_instance(
        ...
    ) -> Option<&StoredInstanceOnboarding> {
        self.instance_onboarding(region, connect_instance_id)
            .filter(|record| record.status_at(now) == ONBOARDING_STATUS_SUCCEEDED)
    }
```

services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:4370-4384
```
    /// The record [`Self::onboarded_instance`] resolves, mutably — for a caller that
    /// configures the onboarded instance. The same predicate decides it, so an
    /// instance that is not a campaign target yet is not configurable either.
    fn onboarded_instance_mut(
        ...
    ) -> Option<&mut StoredInstanceOnboarding> {
        self.regions
            .get_mut(region)?
            .instance_onboarding
            .get_mut(connect_instance_id)
            .filter(|record| record.status_at(now) == ONBOARDING_STATUS_SUCCEEDED)
    }
```

`grep -n ONBOARDING_STATUS_SUCCEEDED src/state.rs` reports exactly these two filter sites (4360 and 4383) beside the constant (2525) and its one producer (2994, `StoredInstanceOnboarding::status_at`).

The write path that reaches the duplicate copy: src/state.rs:4393-4407 (`put_instance_communication_limits` → `self.onboarded_instance_mut(region, connect_instance_id, now)`), called from src/ops/put_instance_communication_limits.rs:269-274 (`state.lock().put_instance_communication_limits(...)`).

Test coverage both copies already have, so a de-duplication must leave them green:
- `tests/all/instance_communication_limits.rs:20` — "with no finished onboarding job — never onboarded, or a job still `IN_PROGRESS`" (drives the PUT, i.e. the `onboarded_instance_mut` copy, and the GET, i.e. the `onboarded_instance` copy);
- `tests/all/instance_onboarding.rs`, `tests/all/shared_connect_instance_gate.rs`, `tests/all/connect_instance_registry_gate.rs` — the readers' copy through `CreateCampaign`/`GetConnectInstanceConfig`/`ListConnectInstanceIntegrations`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs at line 4353 and read `onboarded_instance`, whose doc states it is "The one place \"is this instance onboarded?\" is decided".
2. Read `onboarded_instance_mut` at line 4373: its doc says "The same predicate decides it", but the body re-spells `.filter(|record| record.status_at(now) == ONBOARDING_STATUS_SUCCEEDED)` instead of resolving through the stated one place.
3. Run `grep -n ONBOARDING_STATUS_SUCCEEDED src/state.rs`: the predicate appears at both 4360 and 4383 — two copies of one rule.
4. Note the consequence: editing what counts as onboarded at either site alone makes the readers (CreateCampaign's gate, GetConnectInstanceConfig) and the writer (PutInstanceCommunicationLimits) resolve the same instance differently.
