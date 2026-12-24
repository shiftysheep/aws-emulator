Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearch.disabled-operation-gating-across-readonly-apis opensearch.upgrade-domain-server-managed-progress-tracking opensearch.e2e-package-association-search-flow opensearch.associate-dissociate-packages-concurrent-race-conflict opensearch.package-dissociation-blocks-dependent-index-creation-rejected opensearch.update-index-dependency-failure-on-unavailable-package opensearch.domain-maintenance-lifecycle opensearch.visibility-timeout-ttl-service-software-rollback-window-accepted opensearch.update-vpc-endpoint-out-of-range-subnet-rejected
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch.disabled-operation-gating-across-readonly-apis|_wait_domain_active#24|Timeout|time.sleep(interval_s)
Issue-Key: opensearch.upgrade-domain-server-managed-progress-tracking|_wait_domain_active#8|Timeout|time.sleep(interval_s)
Issue-Key: opensearch.e2e-package-association-search-flow|_wait_domain_package_status#22|Timeout|time.sleep(interval_s)
Issue-Key: opensearch.associate-dissociate-packages-concurrent-race-conflict|_wait_association_gone_or_status#26|Timeout|time.sleep(interval_s)
Issue-Key: opensearch.package-dissociation-blocks-dependent-index-creation-rejected|_poll_until#12|Timeout|time.sleep(interval_s)
Issue-Key: opensearch.update-index-dependency-failure-on-unavailable-package|_wait_domain_package_dissociation_failed#16|Timeout|time.sleep(interval_s)
Issue-Key: opensearch.domain-maintenance-lifecycle|_wait_maintenance_terminal#10|Timeout|time.sleep(interval_s)
Issue-Key: opensearch.visibility-timeout-ttl-service-software-rollback-window-accepted|_wait_service_software_settled#6|Timeout|time.sleep(interval_s)
Issue-Key: opensearch.update-vpc-endpoint-out-of-range-subnet-rejected|_wait_endpoint_active#24|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 7f4a6d3e3f3a02d93221a305d22ed09b7bf1ba3d

# opensearch: 6 net-new causes — the domain-active, package-association, dissociation-failed, maintenance, service-software and VPC-endpoint waits still never converge, so nine checks reach no verdict

> _Note: this issue was identified against the code base at commit `7f4a6d3e3f3a02d93221a305d22ed09b7bf1ba3d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
SIX net-new root causes on service `opensearch`, each grounded in failing behavioral checks the suite report marked neither ALREADY FILED nor OWNED. This bundle must close SIX causes before submitting; each cause below names its own failing check ids, and `trace_ids` lists all nine checks a fixer must re-replay.

Context a fixer needs: the resolved issue 20261212T145606Z-opensearch-7-net-new-causes-associatepackages-refuses-an.md carried the replay keys of exactly these nine checks (plus associate-packages-duplicate-in-batch-conflict-rejected, which now passes) and is marked fixed, but the nine are still failing and the report no longer marks them OWNED, so they are unowned work again. They do NOT fail on a refusal — each is killed at the runner's 60 s budget inside a polling wait — so this is not a REOPENS of a refused call; it is the same convergence surface still not converging after that fix. The open issue 20261215T195838Z-opensearch-3-net-new-causes-a-created-package.md covers three DIFFERENT checks (delete-package-then-describe..., get-index-returns-schema-members..., list-applications-summary...) and does not carry any replay key below; 20261207T151038Z-opensearch-3-net-new-causes-a-started-restart.md covers the maintenance-window-expiry, unicode-analyzer and index-block checks, which the report marked OWNED and which were skipped.

Honest scope note: in all nine checks the runner died inside the wait loop, so the only emulator-side fact is that the state being polled for is never reported inside a client's read window. The waits that hang are named per cause below (the helper the previous filing recorded for each check is the same one in each case).

=== Cause 1 of 6: a just-created domain is never observed active (Processing false with an endpoint published), so every flow behind it stalls ===
Failing checks: opensearch.disabled-operation-gating-across-readonly-apis, opensearch.upgrade-domain-server-managed-progress-tracking (both hang in _wait_domain_active).
AWS: Smithy: DescribeDomain answers DomainStatus whose Created ("True if domain creation is complete"), Processing ("True if OpenSearch Service is processing configuration changes. False if the configuration is active") and Endpoint ("Domain-specific endpoint used to submit index, search, and data upload requests") are exactly what a create-then-wait client polls. Recorded behavior: a single-node t3.small.search domain leaves its creating state and is reported Created=true, Processing=false with Endpoint published, after which read-only API gating and UpgradeDomain progress tracking can be exercised.
Emulator: the readiness poll never observes that state inside the client's window and the check is cut at its budget with no response ever compared.
Why: every client follows create → wait-for-active → use; on this emulator that wait does not terminate, so the whole surface behind an active domain (operation gating, upgrades) is unreachable.
Fix: the CreateDomain handler's provisioning hand-off and the domain settle pass behind the DescribeDomain projection — a read of a just-created domain must resolve its own owed transition rather than waiting on a wall-clock span a later call materialises.
Traces: opensearch.disabled-operation-gating-across-readonly-apis, opensearch.upgrade-domain-server-managed-progress-tracking.

=== Cause 2 of 6: an associated package's DomainPackageStatus never reaches ACTIVE ===
Failing checks: opensearch.e2e-package-association-search-flow (_wait_domain_package_status), opensearch.associate-dissociate-packages-concurrent-race-conflict (_wait_association_gone_or_status), opensearch.package-dissociation-blocks-dependent-index-creation-rejected (_poll_until).
AWS: Smithy: AssociatePackage (POST /2021-01-01/packages/associate/{PackageID}/{DomainName}) answers DomainPackageDetails whose DomainPackageStatus targets DomainPackageStatus (ASSOCIATING | ASSOCIATION_FAILED | ACTIVE | DISSOCIATING | DISSOCIATION_FAILED); DissociatePackage answers the same shape. Recorded behavior: an association leaves ASSOCIATING and comes to rest at ACTIVE, ListPackagesForDomain then lists it, its content is mounted at analyzers/<PackageID>, and a dissociation leaves the domain's package list.
Emulator: ListPackagesForDomain / DescribeDomain never report the association settled, and all three checks are cut inside that wait.
Why: a client must see ACTIVE before it can reference a package from an index's analysis settings; it never does, so package association, the dissociation race and the dependent-index refusal are all unverifiable.
Fix: the AssociatePackage/DissociatePackage handlers' owed status transitions and the package-association settle pass behind every domain-package read path.
Traces: opensearch.e2e-package-association-search-flow, opensearch.associate-dissociate-packages-concurrent-race-conflict, opensearch.package-dissociation-blocks-dependent-index-creation-rejected.

=== Cause 3 of 6: a failed dissociation never surfaces as DISSOCIATION_FAILED ===
Failing check: opensearch.update-index-dependency-failure-on-unavailable-package (_wait_domain_package_dissociation_failed).
AWS: Smithy: DomainPackageStatus includes DISSOCIATION_FAILED and DomainPackageDetails carries ErrorDetails. Recorded behavior: dissociating a package an index still depends on leaves the domain package at DISSOCIATION_FAILED with error details, and UpdateIndex against the now-unavailable package is then refused with a dependency failure.
Emulator: the wait for DISSOCIATION_FAILED never sees it and the check is cut at its budget, so the UpdateIndex dependency-failure leg behind it never runs.
Fix: the DissociatePackage handler's failure path and the status it must publish on the domain-package record.
Traces: opensearch.update-index-dependency-failure-on-unavailable-package.

=== Cause 4 of 6: a started domain maintenance action never reaches a terminal GetDomainMaintenanceStatus Status ===
Failing check: opensearch.domain-maintenance-lifecycle (_wait_maintenance_terminal).
AWS: Smithy: GetDomainMaintenanceStatus (GET /2021-01-01/opensearch/domain/{DomainName}/domainMaintenance?maintenanceId=) answers Status targeting MaintenanceStatus (PENDING | IN_PROGRESS | COMPLETED | FAILED | TIMED_OUT) plus StatusMessage, NodeId, Action, CreatedAt and UpdatedAt. Recorded behavior: a started action moves PENDING/IN_PROGRESS → a terminal COMPLETED (or FAILED) and ListDomainMaintenances reports it there.
Emulator: the poll never observes a terminal Status inside the client's window.
Why: a client that waits for a maintenance action to finish before the next change hangs forever.
Fix: the StartDomainMaintenance handler's owed transition and the maintenance settle pass behind GetDomainMaintenanceStatus / ListDomainMaintenances.
Traces: opensearch.domain-maintenance-lifecycle.

=== Cause 5 of 6: the domain's service software never settles, so the rollback window is never observable ===
Failing check: opensearch.visibility-timeout-ttl-service-software-rollback-window-accepted (_wait_service_software_settled).
AWS: Smithy: DomainStatus.ServiceSoftwareOptions reports "the current status of the domain's service software" (its UpdateStatus, AutomatedUpdateDate, Cancellable and UpdateAvailable members). Recorded behavior: after a service-software update is started the options settle to a state where the rollback window is reported and an accepted rollback can be requested.
Emulator: the wait for a settled ServiceSoftwareOptions never completes and the check is cut at its budget.
Fix: the StartServiceSoftwareUpdate / service-software state transitions and the settle pass behind the DescribeDomain ServiceSoftwareOptions projection.
Traces: opensearch.visibility-timeout-ttl-service-software-rollback-window-accepted.

=== Cause 6 of 6: a created VPC endpoint is never observed ACTIVE, so UpdateVpcEndpoint's out-of-range-subnet refusal is unreachable ===
Failing check: opensearch.update-vpc-endpoint-out-of-range-subnet-rejected (_wait_endpoint_active).
AWS: Smithy: VpcEndpointStatus is CREATING | CREATE_FAILED | ACTIVE | UPDATING | UPDATE_FAILED | DELETING | DELETE_FAILED; UpdateVpcEndpoint (POST /2021-01-01/opensearch/vpcEndpoints/update) models ValidationException (400) among its errors. Recorded behavior: CreateVpcEndpoint's endpoint leaves CREATING for ACTIVE, and only then does UpdateVpcEndpoint with an out-of-range subnet get refused with ValidationException.
Emulator: DescribeVpcEndpoints never reports the endpoint ACTIVE inside the client's window, so the refusal this check exists to pin is never exercised.
Fix: the CreateVpcEndpoint handler's owed status transition and the VPC-endpoint settle pass behind DescribeVpcEndpoints.
Traces: opensearch.update-vpc-endpoint-out-of-range-subnet-rejected.

## Evidence
All nine checks are reported as:
  Error: Check timed out after 60.0s
with no emulator response compared — each died inside its polling wait. The wait each one hangs in (recorded as the per-check replay key of the now-resolved 20261212T145606Z filing, and unchanged here):
  opensearch.disabled-operation-gating-across-readonly-apis        -> _wait_domain_active (DescribeDomain: Processing false + Endpoint)
  opensearch.upgrade-domain-server-managed-progress-tracking       -> _wait_domain_active
  opensearch.e2e-package-association-search-flow                   -> _wait_domain_package_status (ACTIVE)
  opensearch.associate-dissociate-packages-concurrent-race-conflict-> _wait_association_gone_or_status
  opensearch.package-dissociation-blocks-dependent-index-creation-rejected -> _poll_until (association status)
  opensearch.update-index-dependency-failure-on-unavailable-package-> _wait_domain_package_dissociation_failed (DISSOCIATION_FAILED)
  opensearch.domain-maintenance-lifecycle                          -> _wait_maintenance_terminal (MaintenanceStatus terminal)
  opensearch.visibility-timeout-ttl-service-software-rollback-window-accepted -> _wait_service_software_settled
  opensearch.update-vpc-endpoint-out-of-range-subnet-rejected      -> _wait_endpoint_active (VpcEndpointStatus ACTIVE)

Expected (AWS, recorded) in every case: the polled resource leaves its transient state and is reported in its settled/terminal state (DomainStatus Created=true & Processing=false with Endpoint; DomainPackageStatus ACTIVE or DISSOCIATION_FAILED; MaintenanceStatus COMPLETED/FAILED; settled ServiceSoftwareOptions; VpcEndpointStatus ACTIVE) within a normal client poll window.
Actual (emulator): the settled state is never reported to the polling client; the create/start call answers, but the transition it owes is not resolvable from the reads the client gets, so the flow never reaches its assertion. Nine checks — six distinct waits — produce no verdict at all, so the behaviors behind them (read-only API gating, UpgradeDomain progress, package association and dissociation, the dependent-index dependency failure, the maintenance lifecycle, the service-software rollback window, and the UpdateVpcEndpoint subnet refusal) are entirely unverified on this emulator.

## Steps to Reproduce
1. git clone the repo and run run_behavioral_suite so the emulator is built and serving.
2. Cause 1: CreateDomain(DomainName=<name>, EngineVersion=OpenSearch_2.11, ClusterConfig={InstanceType:t3.small.search, InstanceCount:1}, EBSOptions=gp3/10) then poll DescribeDomain for DomainStatus with Created=true, Processing=false and Endpoint present. Observe the poll never terminates. Replay: opensearch.disabled-operation-gating-across-readonly-apis, opensearch.upgrade-domain-server-managed-progress-tracking.
3. Cause 2: CreatePackage over an S3 object, AssociatePackage(PackageID, DomainName), then poll ListPackagesForDomain for DomainPackageStatus ACTIVE. Observe ACTIVE is never reported. Replay: opensearch.e2e-package-association-search-flow, opensearch.associate-dissociate-packages-concurrent-race-conflict, opensearch.package-dissociation-blocks-dependent-index-creation-rejected.
4. Cause 3: with an index depending on the package, DissociatePackage and poll for DomainPackageStatus DISSOCIATION_FAILED. Observe it is never reported. Replay: opensearch.update-index-dependency-failure-on-unavailable-package.
5. Cause 4: StartDomainMaintenance on the domain, then poll GetDomainMaintenanceStatus(DomainName, MaintenanceId) for a terminal Status. Observe PENDING/IN_PROGRESS never becomes terminal. Replay: opensearch.domain-maintenance-lifecycle.
6. Cause 5: start a service-software update and poll DescribeDomain for settled ServiceSoftwareOptions / the rollback window. Observe it never settles. Replay: opensearch.visibility-timeout-ttl-service-software-rollback-window-accepted.
7. Cause 6: CreateVpcEndpoint for the domain and poll DescribeVpcEndpoints for VpcEndpointStatus ACTIVE; only then call UpdateVpcEndpoint with an out-of-range subnet. Observe ACTIVE is never reported, so the ValidationException is never reached. Replay: opensearch.update-vpc-endpoint-out-of-range-subnet-rejected.
