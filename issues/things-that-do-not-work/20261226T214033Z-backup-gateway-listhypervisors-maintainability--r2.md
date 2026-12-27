Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 2f9fd113f0d630b817f00d042b0b889eba7a1a96

# State the hypervisor summary once: summary_as_of re-implements the member rendering its own doc says is a subset of details_as_of

_Filed: 2026-12-26T21:40:33Z_
_Operation: ListHypervisors | Class: maintainability_

> _Note: this issue was identified against the code base at commit `2f9fd113f0d630b817f00d042b0b889eba7a1a96`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StoredHypervisor::summary_as_of` — the rendering `ListHypervisors` serves each record through — documents itself as "the subset of [`Self::details_as_of`] the `Hypervisor` shape declares … so a listing and a get cannot disagree about one hypervisor", but the code under that sentence does not go through `details_as_of` at all: it rebuilds all five members (`Host`, `HypervisorArn`, `KmsKeyArn`, `Name`, `State`) from the record a second time, including a second call of the clock-derived `state_as_of(now)`. So the one rule "a hypervisor's summary is the subset of its details" is written out twice in this crate's own code and the two copies can drift: a change to how one of those five members is rendered in `details_as_of` (an absent-vs-empty choice, a different normalisation, a different clock gate on `State`) leaves the listing reporting the old rendering, which is exactly the disagreement the doc says cannot happen.

This crate already states that same rule once for its third resource: `StoredVirtualMachine::details()` builds from `self.summary()` precisely "so a read of one machine and a listing that holds it cannot disagree about it". The hypervisor pair is the one where the summary's members are a strict subset of the details' members and both take the same `now`, so the same single-source form applies verbatim: build the summary out of `details_as_of(now)` (or have `details_as_of` extend the summary), leaving every serialized member — and every existing test — byte-identical. No response changes; nothing but the duplication goes away.

## Evidence

The doc that states the rule, and the code under it that re-implements it — services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:1685-1700:

    /// This record as the `Hypervisor` summary shape `ListHypervisors` returns, as of
    /// `now`.
    ///
    /// The summary is the subset of [`Self::details_as_of`] the `Hypervisor` shape
    /// declares (`smithy_query(query="shape",shape="Hypervisor")`: `Host`,
    /// `HypervisorArn`, `KmsKeyArn`, `Name`, `State`) — read off the same record and the
    /// same clock, so a listing and a get cannot disagree about one hypervisor.
    pub fn summary_as_of(&self, now: SystemTime) -> Hypervisor {
        Hypervisor {
            host: Some(self.host.clone()),
            hypervisor_arn: Some(self.arn.clone()),
            kms_key_arn: self.kms_key_arn.clone(),
            name: Some(self.name.clone()),
            state: Some(self.state_as_of(now).to_string()),
        }
    }

The first copy of the same five members, state.rs:1668-1682:

    pub fn details_as_of(&self, now: SystemTime) -> HypervisorDetails {
        HypervisorDetails {
            host: Some(self.host.clone()),
            hypervisor_arn: Some(self.arn.clone()),
            kms_key_arn: self.kms_key_arn.clone(),
            name: Some(self.name.clone()),
            log_group_arn: self.log_group_arn.clone(),
            state: Some(self.state_as_of(now).to_string()),
            …

The single-source form this crate already uses for the same rule, state.rs:1833-1841:

    /// Every member the `VirtualMachine` summary also carries is taken FROM that summary,
    /// so a read of one machine and a listing that holds it cannot disagree about it.
    …
    pub fn details(&self) -> VirtualMachineDetails {
        let summary = self.summary();

The two call sites that make the copies observable: src/ops/list_hypervisors.rs:212 (`.map(|hypervisor| hypervisor.summary_as_of(now))`) and src/ops/get_hypervisor.rs:204 (`hypervisor.details_as_of(::std::time::SystemTime::now())`).

Test coverage both copies must keep passing unchanged: tests/all/hypervisor_listing.rs:165-167 reads the listing's `Host`, `KmsKeyArn` and `State` members per record, and tests/all/hypervisor_reads.rs:514/525 reads `/Hypervisor/KmsKeyArn` and `/Hypervisor/State` from the detail read. No suite in the crate cross-checks one rendering against the other (`grep -n "cannot disagree" tests/all` matches only hypervisor_reads.rs:210 and regional_single_resource_scope.rs:19), so nothing today catches the drift the doc rules out.

## Steps to Reproduce

1. Read services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:1685-1700 — the doc claims the summary IS the subset of `details_as_of`, while the body builds `Hypervisor` from the record itself.
2. Read state.rs:1668-1682 — `details_as_of` renders the identical five members (`Host`, `HypervisorArn`, `KmsKeyArn`, `Name`, `State`, the last through the same `state_as_of(now)`), so the rendering exists twice.
3. Compare with state.rs:1833-1841, where the virtual-machine pair states the same rule once by building `details()` from `summary()`.
4. Change any one of those five members in `details_as_of` only (e.g. report `KmsKeyArn` differently) and observe that `ListHypervisors` keeps serving the old rendering while `GetHypervisor` serves the new one — the disagreement the summary's own doc says cannot happen.
5. Verify the refactor is response-neutral: build the summary out of `details_as_of(now)` and run `cargo test -p service-com-amazonaws-backupgateway-backuponpremises-v20210101`; tests/all/hypervisor_listing.rs and tests/all/hypervisor_reads.rs must pass unchanged.
