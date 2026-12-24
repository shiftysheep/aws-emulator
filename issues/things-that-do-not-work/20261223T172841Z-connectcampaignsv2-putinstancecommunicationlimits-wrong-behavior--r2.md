Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: eb720b5e8829df45921fca58df6ea198aec1851d

# The instance-mutation audit census claims "the only exits no suite drives are the ones no request reaches", but two audited handler exits reachable over the wire are driven by no suite

_Filed: 2026-12-23T17:28:41Z_
_Operation: PutInstanceCommunicationLimits | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `eb720b5e8829df45921fca58df6ea198aec1851d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/instance_mutation_audit.rs` is this crate's home for the rule "a call asked to change a Connect instance leaves EXACTLY ONE structured record naming the operation, the caller, the instance and how the call ended". The doc over its row table makes TWO explicit completeness claims: that a (operation, outcome) pair "the service reaches from more than one state is driven once per state, so some pairs carry several rows", and — after naming the two neighbouring suites that own the pairs it hands off — that "The only exits no suite drives are the ones no request reaches: a handler's backstop on a body the boundary validator refuses first."

Two exits that DO call the shared audit helper, and that a well-formed request really reaches, are driven by none of the four suites that read the audit trail:

1. `PutInstanceCommunicationLimits` / `ResourceNotFoundException` reached from the store's own onboarding half (`put_instance_communication_limits.rs:276-304`, the `if !stored` arm). The table's only two `ResourceNotFoundException` rows for this operation use `Setup::Fresh` — a state in which "the service holds no record of the instance, and neither does the account's Connect instance registry" (`:46-48`), so the REGISTRY arm at `:234-250` answers and the `!stored` arm is never entered. Reaching it needs `Setup::Registered` or `Setup::Onboarding` (registry holds the instance, this service holds no finished onboarding), and no row for `/communication-limits` uses either.

2. `DeleteInstanceOnboardingJob` / `InvalidStateException` reached from the campaigns-dependency state (`delete_instance_onboarding_job.rs:320-341`, the `HeldByCampaigns` arm). The table drives that pair twice — from `Setup::Onboarding` (job IN_PROGRESS) and `Setup::Onboarded` (job SUCCEEDED), both of which are the `NotFailed` arm at `:303-319` — and never from the third state the store distinguishes: a job the clock settled FAILED on an instance that still owns a campaign. `Setup::HeldByCampaigns` is built as an ONBOARDED instance plus a campaign (`settled_job` at `:76-87` maps it to `ONBOARDING_STATUS_SUCCEEDED`), so the one row that uses it against `/onboarding` is the onboarding START, not the job remover. The FAILED-plus-campaigns state is reachable over the wire: onboard an instance, create a campaign against it, `DeleteConnectInstanceConfig?campaignDeletionPolicy=RETAIN_ALL` (which by `CampaignDeletionPolicy`'s own doc leaves "the campaigns ... exactly as they are" while the configuration record goes), then `StartInstanceOnboardingJob` on a KMS key that resolves to nothing — the record is freshly created, so `start_instance_onboarding`'s HeldByCampaigns guard (`state.rs:4251-4257`) does not fire because `onboarded_instance` resolves nothing — and the job settles FAILED while the retained campaign still holds the instance.

There is no wire divergence today: both exits do call `crate::state::audit_onboarding_change`, which is why this is LOW. The defect is that the one suite written so that no instance-mutation outcome can go unaudited announces that it assigns every reachable exit while leaving two unassigned. The fix is to add the two rows (a `Setup::Registered`/`Setup::Onboarding` row for `PUT /communication-limits`, and a FAILED-plus-campaigns fixture row for `DELETE /onboarding`) or to qualify the claim; no handler, response or existing assertion changes.

This is NOT the already-fixed `20261221T113119Z-connectcampaignsv2-deleteinstanceonboardingjob-wrong-behavior--r4`: that issue cited three missing (operation, outcome) PAIRS — `DeleteInstanceOnboardingJob`/`accepted`, `DeleteConnectInstanceConfig`/`InvalidStateException` and `StartInstanceOnboardingJob`/`ConflictException` — all three of which are now present in the table (`:423-433`, `:396-406`, `:235-245`), and its fix also added the "driven once per state" and "only exits no suite drives" sentences this issue measures the table against.

## Evidence

The two completeness claims — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/instance_mutation_audit.rs:179-196 (doc of `rows()`):

```
/// The table: one row per (operation, outcome) pair this service can answer an
/// instance-scoped call with once a handler has seen the request, plus the reporting
/// calls that must leave nothing.
///
/// The rows differ along the operation called and along the outcome it ends in —
/// accepted, and each modelled refusal that operation can answer — which is what the
/// rule generalises over. A pair the service reaches from more than one state is driven
/// once per state, so some pairs carry several rows.
///
/// Two neighbouring suites own the pairs this table hands off: the exits decided
/// BEFORE the instance is looked up — the server fault, and the bad request a handler
/// weighs on the body itself — belong to
/// `instance_mutation_audit_refusal_paths.rs`, and the remaining pairs of the two
/// INTEGRATION mutators — the conflict the store's own ceiling answers and the accepted
/// exit of `DeleteConnectInstanceIntegration` — to `integration_mutation_audit.rs`. The
/// only exits no suite drives are the ones no request reaches: a handler's backstop on
/// a body the boundary validator refuses first.
fn rows() -> Vec<Row> {
```

restated in the module header — instance_mutation_audit.rs:10-15:

```
//! * a call that is asked to change a Connect instance leaves EXACTLY ONE structured
//!   record naming the operation, the access key id the request presented, the
//!   instance the request named and how the call ended — the accepted outcome when the
//!   instance changed, and the name of the modelled error otherwise — so an attempt is
//!   as visible when it was refused as when it succeeded, whichever operation was
//!   called;
```

UNDRIVEN EXIT 1 — src/ops/put_instance_communication_limits.rs:276-304, the store's own onboarding-half refusal, which audits:

```
        // The call was asked to change what this service holds for the instance, so it
        // leaves one audit record naming the caller, the instance and how it ended —
        // never the limits themselves.
        crate::state::audit_onboarding_change(
            ctx.parts(),
            Self::NAME,
            &input.connect_instance_id,
            if stored {
                "accepted"
            } else {
                "ResourceNotFoundException"
            },
        );
        if !stored {
            // Instance-wide limits are configuration of the instance, so an instance
            // with no finished onboarding job has nothing to configure.
```

and the only two rows that drive this pair, both on a setup whose registry arm answers first — instance_mutation_audit.rs:257-270 and :285-295:

```
        Row {
            case: "instance limits refused: no configuration",
            instance: "audit-limits-missing",
            setup: Setup::Fresh,
            method: "PUT",
            path: "/communication-limits",
```
```
        Row {
            case: "instance limits refused: more limits than the list admits, no configuration",
            instance: "audit-limits-too-many-missing",
            setup: Setup::Fresh,
```

with `Setup::Fresh` defined at instance_mutation_audit.rs:46-48 as:

```
    /// Nothing at all: the service holds no record of the instance, and neither does
    /// the account's Connect instance registry.
    Fresh,
```

so the arm that answers is the REGISTRY one — src/ops/put_instance_communication_limits.rs:234-250 — and not the `!stored` arm above.

UNDRIVEN EXIT 2 — src/ops/delete_instance_onboarding_job.rs:320-341, the campaigns-dependency refusal, which audits:

```
            // The campaigns of the instance depend on the configuration this record IS,
            // and the request named nothing to become of them — this operation takes no
            // such parameter — so the record stays: the refusal is the same conflict the
            // other remover of that record answers, worded the same way, and nothing of
            // the record was written. Only the audit record of the attempt is left.
            crate::state::DeleteOnboardingOutcome::HeldByCampaigns => {
                crate::state::audit_onboarding_change(
                    ctx.parts(),
                    Self::NAME,
                    &input.connect_instance_id,
                    "InvalidStateException",
                );
```

reached only when the record has already settled FAILED — src/state.rs:4318-4337:

```
        if record.status_at(now) != ONBOARDING_STATUS_FAILED {
            return DeleteOnboardingOutcome::NotFailed;
        }
        if self.configuration_held_by_campaigns(region, connect_instance_id) {
            return DeleteOnboardingOutcome::HeldByCampaigns;
        }
```

while the table's two `DeleteInstanceOnboardingJob`/`InvalidStateException` rows are both `NotFailed` states — instance_mutation_audit.rs:445-466:

```
        Row {
            case: "onboarding job delete refused: job in progress",
            ...
            setup: Setup::Onboarding,
            ...
            record: Some(("DeleteInstanceOnboardingJob", "InvalidStateException")),
        },
        Row {
            case: "onboarding job delete refused: job succeeded",
            ...
            setup: Setup::Onboarded,
            ...
            record: Some(("DeleteInstanceOnboardingJob", "InvalidStateException")),
        },
```

and `Setup::HeldByCampaigns` — the only setup that gives an instance a campaign — is a SUCCEEDED job, so it cannot reach this arm: instance_mutation_audit.rs:76-87:

```
    fn settled_job(self) -> Option<(Value, &'static str)> {
        match self {
            Self::Onboarded | Self::HeldByCampaigns => {
                Some((service_key_config(), ONBOARDING_STATUS_SUCCEEDED))
            }
```

That the FAILED-plus-campaigns state is reachable over the wire — src/state.rs:2484-2486 (`CampaignDeletionPolicy::RetainAll`):

```
    /// [`CAMPAIGN_DELETION_POLICY_RETAIN_ALL`]: the configuration goes, the campaigns
    /// stay exactly as they are.
    RetainAll,
```

and src/state.rs:4251-4257, whose guard does not fire for an instance with no record at all:

```
        if self
            .onboarded_instance(region, connect_instance_id, now)
            .is_some_and(|existing| !existing.is_on_config(&encryption_config))
            && self.configuration_held_by_campaigns(region, connect_instance_id)
        {
            return Err(OnboardingStartRefused::HeldByCampaigns);
        }
```

Test coverage surveyed (why this is LOW and test-only): `grep -rn 'records_for\|audit_capture' tests/all` returns exactly four modules — `instance_mutation_audit.rs`, `instance_mutation_audit_refusal_paths.rs` (header: "the exits ... decided BEFORE the instance is looked up"), `integration_mutation_audit.rs` (header:3-9, scoped to "the two Connect-instance INTEGRATION mutators ... `PutConnectInstanceIntegration` and `DeleteConnectInstanceIntegration`") and `connect_instance_registry_gate.rs`:1288-1324 (`the_refused_onboarding_job_delete_records_the_error_it_answered_with`, whose rows deregister the instance so the REGISTRY arm answers). Neither of the two exits above is driven in any of them, so what is missing is the census rows, not the behaviour.

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/instance_mutation_audit.rs:179-196: the table is declared to drive a pair "once per state" and "The only exits no suite drives are the ones no request reaches: a handler's backstop on a body the boundary validator refuses first."
2. Read src/ops/put_instance_communication_limits.rs:276-304: the `!stored` arm audits `"ResourceNotFoundException"` after the store reports the instance is not onboarded — a second, distinct exit from the registry arm at :234-250 which audits the same outcome.
3. Run `grep -n 'case: \|setup: \|path: ' tests/all/instance_mutation_audit.rs` and read the four `/communication-limits` mutation rows (:246-295): their setups are `Onboarded`, `Fresh`, `Onboarded`, `Fresh`. With `Setup::Fresh` defined at :46-48 as "the service holds no record of the instance, and neither does the account's Connect instance registry", the registry arm answers both 404 rows, so the `!stored` arm at :289 is entered by no row. No row for that path uses `Setup::Registered` (:49-51) or `Setup::Onboarding` (:52-54), the states that reach it.
4. Read src/ops/delete_instance_onboarding_job.rs:320-341: the `HeldByCampaigns` arm audits `"InvalidStateException"`, and src/state.rs:4327-4332 shows it is reached only after the record has settled FAILED.
5. Read the table's two `DeleteInstanceOnboardingJob`/`InvalidStateException` rows (:445-455 `Setup::Onboarding`, :456-466 `Setup::Onboarded`) — both are the `NotFailed` arm — and instance_mutation_audit.rs:76-87, where `Setup::HeldByCampaigns` maps to `ONBOARDING_STATUS_SUCCEEDED`, so no fixture in the suite produces a FAILED job on an instance that still owns a campaign.
6. Reach that state over the wire: onboard an instance, `CreateCampaign` against it, `DELETE /v2/connect-instance/{id}/config?campaignDeletionPolicy=RETAIN_ALL` (state.rs:2484-2486: "the configuration goes, the campaigns stay exactly as they are"), then `PUT /v2/connect-instance/{id}/onboarding` with a KMS key that resolves to nothing — state.rs:4251-4257's guard does not fire because `onboarded_instance` now resolves nothing — and wait for the job to settle FAILED. `DELETE /v2/connect-instance/{id}/onboarding` then takes the `HeldByCampaigns` arm.
7. Run `grep -rn 'records_for\|audit_capture' services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all` — only four modules read the audit trail, and none drives either exit, so the claim at :193-195 is false.
