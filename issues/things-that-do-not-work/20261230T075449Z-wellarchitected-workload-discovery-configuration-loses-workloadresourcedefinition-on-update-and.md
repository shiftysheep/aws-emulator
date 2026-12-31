Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-workload-trusted-advisor-check-listings
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-workload-trusted-advisor-check-listings
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|UpdateWorkload|2xx->2xx|$.Workload.DiscoveryConfig.WorkloadResourceDefinition
Issue-Key: wellarchitected|GetWorkload|2xx->2xx|$.Workload.DiscoveryConfig.WorkloadResourceDefinition
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: bab69719bb4662becb694befccdd735a690e4638

# Workload discovery configuration loses WorkloadResourceDefinition on update and on read

> _Note: this issue was identified against the code base at commit `bab69719bb4662becb694befccdd735a690e4638`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateWorkload

## Description
Two net-new causes with one root: a workload's DiscoveryConfig.WorkloadResourceDefinition is not carried, so neither the write nor the subsequent read reports it.

Cause 1 of 2: UpdateWorkload answers 200 without the WorkloadResourceDefinition it was just given.
AWS: Smithy UpdateWorkload (200) -> UpdateWorkloadOutput.Workload; Workload.DiscoveryConfig is a WorkloadDiscoveryConfig with members TrustedAdvisorIntegrationStatus and WorkloadResourceDefinition (a list; "The mode to use for identifying resources associated with the workload. You can specify WORKLOAD_METADATA, APP_REGISTRY, or both."). A request that sets the resource definition is echoed back with it — the recorded reply carries DiscoveryConfig.WorkloadResourceDefinition = ['WORKLOAD_METADATA'].
Emulator: DiscoveryConfig is present but WorkloadResourceDefinition is absent (got None), so the member the request wrote is missing from the response.
Why: a client reads the returned Workload to confirm its discovery settings took effect; it concludes the resource-definition mode was never applied and either retries forever or silently runs with AWS's default.
Fix: the discovery-config merge on the workload record — crate::state::WorkloadRecord::apply_discovery_config, invoked at services/service-com-amazonaws-wellarchitected-wellarchitectedapiservicelambda/src/ops/update_workload.rs:420 — and/or the projection crate::state::WorkloadRecord::to_workload that builds the answer at update_workload.rs:451-453; the member must survive both.
Traces: wellarchitected-workload-trusted-advisor-check-listings#task#4.

Cause 2 of 2: GetWorkload reports the same workload without WorkloadResourceDefinition, so the setting is lost in state, not only in one reply.
AWS: Smithy GetWorkload (200) -> GetWorkloadOutput.Workload with the same WorkloadDiscoveryConfig; a read after the update reports WorkloadResourceDefinition = ['WORKLOAD_METADATA'].
Emulator: $.Workload.DiscoveryConfig.WorkloadResourceDefinition is missing (got None) on the read as well.
Why: the workload is durably configured without the discovery mode the client set, so resource discovery behaves differently from the configuration the client believes it stored, and nothing in the API ever shows the discrepancy.
Fix: the stored WorkloadRecord's discovery configuration in crate::state — the field must record WorkloadResourceDefinition and every workload projection must serialize it.
Traces: wellarchitected-workload-trusted-advisor-check-listings#task#5.

Neither cluster is reported as owned by an open issue or blocked by a stub.

## Evidence
Cause 1 — cluster service=wellarchitected|UpdateWorkload|status=200->200|keys=$.Workload.DiscoveryConfig.WorkloadResourceDefinition, fixture wellarchitected-workload-trusted-advisor-check-listings step task#4, verdict mismatch, expected_status 200, actual_status 200. Detail: "$.Workload.DiscoveryConfig.WorkloadResourceDefinition: missing (expected ['WORKLOAD_METADATA'], got None)".

Cause 2 — cluster service=wellarchitected|GetWorkload|status=200->200|keys=$.Workload.DiscoveryConfig.WorkloadResourceDefinition, same fixture, step task#5. Detail: "$.Workload.DiscoveryConfig.WorkloadResourceDefinition: missing (expected ['WORKLOAD_METADATA'], got None)".

Both replies are 200 with DiscoveryConfig present, so only the WorkloadResourceDefinition member is dropped.

## Steps to Reproduce
Replay the wire fixture wellarchitected-workload-trusted-advisor-check-listings, steps task#4 and task#5. By hand: CreateWorkload, then UpdateWorkload with DiscoveryConfig {TrustedAdvisorIntegrationStatus: ENABLED, WorkloadResourceDefinition: ['WORKLOAD_METADATA']} and read Workload.DiscoveryConfig in the reply — AWS echoes WorkloadResourceDefinition ['WORKLOAD_METADATA'], the emulator omits the member. Then GetWorkload for the same WorkloadId: AWS still reports ['WORKLOAD_METADATA'], the emulator again omits it.
