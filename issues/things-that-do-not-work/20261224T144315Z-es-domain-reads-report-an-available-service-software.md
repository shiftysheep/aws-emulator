Issue-Source: trace-sweep-divergence
Issue-Trace: domain-upgrade-eligibility-check-history
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: domain-upgrade-eligibility-check-history opensearch-domain-lifecycle-and-config-inspection esdef-create-domain-gp2-server-defaults esdef-create-domain-gp3-server-defaults opensearch-domain-lifecycle-workflow opensearch-domain-tagging-roundtrip opensearch-domain-version-capacity-and-software-update-management opensearch-domain-tls-policy-change-and-upgrade-eligibility
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|DescribeDomain|2xx->2xx|$.DomainStatus.ServiceSoftwareOptions.Description
Issue-Key: es|DescribeDomain|2xx->2xx|$.DomainStatus.ServiceSoftwareOptions.NewVersion
Issue-Key: es|DescribeDomain|2xx->2xx|$.DomainStatus.ServiceSoftwareOptions.UpdateAvailable
Issue-Key: es|DescribeDomain|2xx->2xx|$.DomainStatus.ServiceSoftwareOptions.UpdateStatus
Issue-Key: es|CreateDomain|2xx->2xx|$.DomainStatus.ServiceSoftwareOptions.Description
Issue-Key: es|CreateDomain|2xx->2xx|$.DomainStatus.ServiceSoftwareOptions.NewVersion
Issue-Key: es|CreateDomain|2xx->2xx|$.DomainStatus.ServiceSoftwareOptions.UpdateAvailable
Issue-Key: es|CreateDomain|2xx->2xx|$.DomainStatus.ServiceSoftwareOptions.UpdateStatus
Issue-Key: es|DeleteDomain|2xx->2xx|$.DomainStatus.ServiceSoftwareOptions.Description
Issue-Key: es|DeleteDomain|2xx->2xx|$.DomainStatus.ServiceSoftwareOptions.NewVersion
Issue-Key: es|DeleteDomain|2xx->2xx|$.DomainStatus.ServiceSoftwareOptions.UpdateAvailable
Issue-Key: es|DeleteDomain|2xx->2xx|$.DomainStatus.ServiceSoftwareOptions.UpdateStatus
Issue-Key: es|DescribeDomains|2xx->2xx|$.DomainStatusList[*].ServiceSoftwareOptions.Description
Issue-Key: es|DescribeDomains|2xx->2xx|$.DomainStatusList[*].ServiceSoftwareOptions.NewVersion
Issue-Key: es|DescribeDomains|2xx->2xx|$.DomainStatusList[*].ServiceSoftwareOptions.UpdateAvailable
Issue-Key: es|DescribeDomains|2xx->2xx|$.DomainStatusList[*].ServiceSoftwareOptions.UpdateStatus
Issue-Key: es|DescribeDomains|2xx->2xx|$.DomainStatusList[*]
Issue-Related: 20261213T222510Z-es-domain-responses-author-their-own-off-peak.md
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: c4b673903c4248d5fcd0e83e34a668549761db22

# es domain reads report an available service software update on freshly created domains (8 causes)

> _Note: this issue was identified against the code base at commit `c4b673903c4248d5fcd0e83e34a668549761db22`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
8 net-new wire causes on the `es` endpoint's OpenSearch (2021-01-01) control plane. They share ONE fault: every response that projects a DomainStatus fills ServiceSoftwareOptions as if the domain had a pending service-software release, where AWS reports a domain that is fully up to date. The same four members diverge the same way on every write and every read of a domain the caller just created, so the defect is in the ServiceSoftwareOptions the domain record carries / the DomainStatus projection, not in one handler. A fixer must close all eight causes (eight distinct fixture#step bindings, listed per cause and in Issue-Trace-Ids) before submitting.

Shared AWS behaviour cited once and referred to below as `the up-to-date projection`: Smithy (services/service-com-amazonaws-opensearch-amazonopensearchservice) ServiceSoftwareOptions{CurrentVersion: String; NewVersion: String 'The new service software version, if one is available'; UpdateAvailable: Boolean "True if you're able to update your service software version. False if you can't"; Cancellable: Boolean; UpdateStatus: DeploymentStatus enum [PENDING_UPDATE, IN_PROGRESS, COMPLETED, NOT_ELIGIBLE, ELIGIBLE]; Description: String 'A description of the service software update status'; AutomatedUpdateDate; OptionalDeployment}. The model fixes the member set and the UpdateStatus value set only — which values a just-created domain carries is recorded behavior only. The recordings show, for a domain created on the current release and for every subsequent read of it, UpdateAvailable=false, UpdateStatus='COMPLETED', NewVersion='' (the empty string, not absent) and Description='There is no software update available for this domain.' — that sentence is wholly FIXED text with no variable part. AWS's other Description form, 'Service software update <NewVersion> is available.', is the sentence for a domain that genuinely has a pending release; its only variable part is the service-software version token.

Emulator (shared): every DomainStatus it serves carries UpdateAvailable=true, UpdateStatus='ELIGIBLE', a NewVersion string synthesised from the domain's engine version in the form 'OpenSearch_<major>_<minor>_R<date>', and the update-available Description sentence filled with that synthesised version. Statuses match (200 both sides); the divergence is entirely in the body.

Cause 1 of 8: DescribeDomain on a domain whose upgrade eligibility is being checked.
  AWS: the up-to-date projection, as above, under $.DomainStatus.ServiceSoftwareOptions.
  Emulator: Description 'Service software update <engine-derived version> is available.', NewVersion that same token, UpdateAvailable true, UpdateStatus 'ELIGIBLE'.
  Why: a client that polls DescribeDomain to decide whether it must call StartServiceSoftwareUpdate is told an update is pending on a domain that has none, so it starts an update AWS would refuse, or reports the domain as out of compliance.
  Fix: the ServiceSoftwareOptions the domain record stores at create time and the DescribeDomain DomainStatus projection that serves it.
  Traces: domain-upgrade-eligibility-check-history#task#2 (cluster also covers domain-upgrade-eligibility-check-history#task#7 and opensearch-domain-lifecycle-and-config-inspection#task#2).

Cause 2 of 8: CreateDomain's own 200 response already carries the wrong projection (gp2 server defaults).
  AWS: the up-to-date projection in the CreateDomain response's DomainStatus.
  Emulator: the update-available projection, with the synthesised NewVersion.
  Why: the create response is the first thing a client reads; it immediately records a pending-update state for a brand-new domain.
  Fix: the ServiceSoftwareOptions installed by the CreateDomain handler.
  Traces: esdef-create-domain-gp2-server-defaults#task#2 (cluster also covers esdef-create-domain-gp3-server-defaults#task#3 and #task#4). NOTE: this cluster ALSO reports $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours expected 5, got 6 — that member is already owned by the open issue 20261213T222510Z-es-domain-responses-author-their-own-off-peak.md and is NOT claimed here; only the ServiceSoftwareOptions members are net-new in this cluster.

Cause 3 of 8: CreateDomain with gp3 server defaults, same projection fault.
  AWS: the up-to-date projection.
  Emulator: the update-available projection.
  Why: as cause 2, on the other storage-default create path, showing the fault is not conditioned on the EBS defaults.
  Fix: as cause 2.
  Traces: esdef-create-domain-gp3-server-defaults#task#1 (the off-peak Hours and ModifyingProperties[Name="OffPeakWindowOptions"].PendingValue members in this cluster belong to 20261213T222510Z and are not claimed here).

Cause 4 of 8: DescribeDomain read-back of that gp3 domain.
  AWS: the up-to-date projection.
  Emulator: the update-available projection.
  Why: the wrong state is durable, not a create-time artefact — the read path a client actually polls repeats it.
  Fix: the DescribeDomain DomainStatus projection reading the same stored record.
  Traces: esdef-create-domain-gp3-server-defaults#task#2.

Cause 5 of 8: CreateDomain in the lifecycle/config-inspection fixture, on a different engine version.
  AWS: the up-to-date projection.
  Emulator: the update-available projection, with the NewVersion token derived from this domain's (different) engine version — confirming the token is synthesised per-domain rather than read from a release table.
  Why: as cause 2.
  Fix: as cause 2.
  Traces: opensearch-domain-lifecycle-and-config-inspection#task#14 (cluster also covers opensearch-domain-lifecycle-workflow#setup#1, opensearch-domain-tagging-roundtrip#setup#1 and opensearch-domain-version-capacity-and-software-update-management#setup#1).

Cause 6 of 8: DeleteDomain's returned DomainStatus carries the same wrong projection.
  AWS: DeleteDomain returns the deleted domain's DomainStatus (DELETE /2021-01-01/opensearch/domain/{DomainName}, code 200) with the up-to-date projection.
  Emulator: the update-available projection.
  Why: the teardown read a client uses to confirm what it deleted reports a pending update that never existed.
  Fix: the same stored ServiceSoftwareOptions as serialised by the DeleteDomain handler.
  Traces: opensearch-domain-lifecycle-and-config-inspection#teardown#17 (cluster also covers opensearch-domain-lifecycle-workflow#teardown#4, opensearch-domain-tagging-roundtrip#teardown#10 and opensearch-domain-version-capacity-and-software-update-management#teardown#13).

Cause 7 of 8: DescribeDomains (the batch read) repeats it per list element.
  AWS: DescribeDomains POST /2021-01-01/opensearch/domain-info returns DomainStatusList; each element carries the up-to-date projection under $.DomainStatusList[i].ServiceSoftwareOptions.
  Emulator: $.DomainStatusList[0].ServiceSoftwareOptions carries the update-available projection.
  Why: the batch read is what inventory/compliance tooling uses, so the false pending-update state is reported for every domain at once.
  Fix: the shared DomainStatus projection used by DescribeDomains.
  Traces: opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#2.

Cause 8 of 8: DescribeDomains on the freshly created domain in the lifecycle fixture diverges as a WHOLE element.
  AWS: DescribeDomains returns one DomainStatus element for the requested domain; the recorded element is the full created-domain projection (AIMLOptions, AccessPolicies, AdvancedSecurityOptions, AutoTuneOptions, ChangeProgressDetails, ClusterConfig, DeploymentStrategyOptions, DomainEndpointOptions, ServiceSoftwareOptions, ... ) for a domain with no pending software update.
  Emulator: the replay reports the entire $.DomainStatusList[0] as diverging rather than a member list, and the report truncates the `got` side, so the exact member set cannot be read off the report. Hypothesis: it is the same ServiceSoftwareOptions projection as cause 7 (the only other DescribeDomains cluster in this corpus isolates exactly those four members on the same operation); a fixer must diff the full element against the recorded one and close whatever else it shows.
  Why: a client reading the batch describe of the domain it just created cannot rely on any member of that element.
  Fix: the DescribeDomains DomainStatus projection (start from the shared ServiceSoftwareOptions defect above, then diff the remaining members).
  Traces: opensearch-domain-lifecycle-and-config-inspection#task#3.

Related open issues that do NOT cover these causes (the replay reports owned_by empty and stub_path empty for all eight clusters): 20261213T222510Z-es-domain-responses-author-their-own-off-peak.md (the OffPeakWindow default hour and the UpgradeDomain UpgradeId on some of the same responses — it says nothing about ServiceSoftwareOptions and carries no replay key for the six other bindings here), 20261224T134041Z-opensearch-2-net-new-service-software-causes-a.md (the `opensearch` token: a STARTED update not resting in PENDING_UPDATE and ListScheduledActions — a different surface and a different state transition, not the at-rest projection of a domain with no update at all).

The version tokens quoted in the evidence ('OpenSearch_2_17_R20270727', 'OpenSearch_2_19_R20270727', 'OpenSearch_2_11_R20270727') are one run's synthesised values, not requirements; the requirement is UpdateAvailable=false / UpdateStatus='COMPLETED' / NewVersion='' / Description='There is no software update available for this domain.' on a domain with no pending release.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, /__admin/health 200 and the data listener accepting; 135 fixtures, 811 steps, 672 passed, 139 mismatched, 0 blocked, 0 errored, score 82.9%, 25 divergence clusters). All eight clusters below report verdict `mismatch`, expected status 200 / actual status 200, stub_path empty and owned_by empty.

1. domain-upgrade-eligibility-check-history#task#2 — DescribeDomain, affected_count 3 (also #task#7, opensearch-domain-lifecycle-and-config-inspection#task#2). Key `service=es|DescribeDomain|status=200->200|keys=$.DomainStatus.ServiceSoftwareOptions.Description,...NewVersion,...UpdateAvailable,...UpdateStatus`. detail: Description expected 'There is no software update available for this domain.', got 'Service software update OpenSearch_2_17_R20270727 is available.'; NewVersion expected '', got 'OpenSearch_2_17_R20270727'; UpdateAvailable expected False, got True; UpdateStatus expected 'COMPLETED', got 'ELIGIBLE'.

2. esdef-create-domain-gp2-server-defaults#task#2 — CreateDomain, affected_count 3 (also esdef-create-domain-gp3-server-defaults#task#3, #task#4). Same four ServiceSoftwareOptions mismatches with NewVersion 'OpenSearch_2_19_R20270727'; the cluster additionally flags OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours expected 5, got 6 (owned elsewhere, see description).

3. esdef-create-domain-gp3-server-defaults#task#1 — CreateDomain, affected_count 1. Same four ServiceSoftwareOptions mismatches (NewVersion 'OpenSearch_2_19_R20270727'), plus the off-peak members owned elsewhere.

4. esdef-create-domain-gp3-server-defaults#task#2 — DescribeDomain, affected_count 1. Same four ServiceSoftwareOptions mismatches.

5. opensearch-domain-lifecycle-and-config-inspection#task#14 — CreateDomain, affected_count 4 (also opensearch-domain-lifecycle-workflow#setup#1, opensearch-domain-tagging-roundtrip#setup#1, opensearch-domain-version-capacity-and-software-update-management#setup#1). Same four mismatches with NewVersion 'OpenSearch_2_11_R20270727'.

6. opensearch-domain-lifecycle-and-config-inspection#teardown#17 — DeleteDomain, affected_count 4 (also opensearch-domain-lifecycle-workflow#teardown#4, opensearch-domain-tagging-roundtrip#teardown#10, opensearch-domain-version-capacity-and-software-update-management#teardown#13). Same four mismatches.

7. opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#2 — DescribeDomains, affected_count 1. Same four mismatches, keyed $.DomainStatusList[0].ServiceSoftwareOptions.*, NewVersion 'OpenSearch_2_17_R20270727'.

8. opensearch-domain-lifecycle-and-config-inspection#task#3 — DescribeDomains, affected_count 1. Key `service=es|DescribeDomains|status=200->200|keys=$.DomainStatusList[0]`; detail reports the whole element as diverging and is truncated by the report before the `got` side.

Smithy consulted: ServiceSoftwareOptions (members and docs as quoted), DeploymentStatus enum [PENDING_UPDATE, IN_PROGRESS, COMPLETED, NOT_ELIGIBLE, ELIGIBLE]; CreateDomain POST /2021-01-01/opensearch/domain (200) -> DomainStatus; DescribeDomain GET /2021-01-01/opensearch/domain/{DomainName} (200) -> DomainStatus (required); DescribeDomains POST /2021-01-01/opensearch/domain-info (200) -> DomainStatusList (required); DeleteDomain DELETE /2021-01-01/opensearch/domain/{DomainName} (200) -> DomainStatus. The model fixes the member set and the status value set; the at-rest values are recorded behavior.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from this checkout, then replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Cause 1: replay domain-upgrade-eligibility-check-history#task#2 — GET /2021-01-01/opensearch/domain/<name> on the es endpoint; read $.DomainStatus.ServiceSoftwareOptions. UpdateAvailable is true, UpdateStatus 'ELIGIBLE', NewVersion a synthesised 'OpenSearch_x_y_R<date>' token and Description the 'is available' sentence; the recording has false / 'COMPLETED' / '' / 'There is no software update available for this domain.'.
3. Causes 2-3: replay esdef-create-domain-gp2-server-defaults#task#2 and esdef-create-domain-gp3-server-defaults#task#1 — POST /2021-01-01/opensearch/domain with server defaults; read the same four members in the create response.
4. Cause 4: replay esdef-create-domain-gp3-server-defaults#task#2 — DescribeDomain on that domain; the same four members diverge, so the state is stored wrong, not only serialised wrong.
5. Cause 5: replay opensearch-domain-lifecycle-and-config-inspection#task#14 — CreateDomain on a different engine version; note the NewVersion token tracks the engine version, i.e. it is synthesised per domain.
6. Cause 6: replay opensearch-domain-lifecycle-and-config-inspection#teardown#17 — DELETE /2021-01-01/opensearch/domain/<name>; the returned DomainStatus repeats the four members.
7. Cause 7: replay opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#2 — POST /2021-01-01/opensearch/domain-info; $.DomainStatusList[0].ServiceSoftwareOptions repeats them.
8. Cause 8: replay opensearch-domain-lifecycle-and-config-inspection#task#3 — POST /2021-01-01/opensearch/domain-info for the just-created domain and diff the whole $.DomainStatusList[0] element against the recorded one.
9. Confirm the fix by re-replaying all eight bindings: domain-upgrade-eligibility-check-history#task#2, esdef-create-domain-gp2-server-defaults#task#2, esdef-create-domain-gp3-server-defaults#task#1, esdef-create-domain-gp3-server-defaults#task#2, opensearch-domain-lifecycle-and-config-inspection#task#14, opensearch-domain-lifecycle-and-config-inspection#teardown#17, opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#2 and opensearch-domain-lifecycle-and-config-inspection#task#3.
