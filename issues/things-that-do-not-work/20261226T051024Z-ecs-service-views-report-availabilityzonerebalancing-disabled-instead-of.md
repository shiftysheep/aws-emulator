Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-service-deployment-pause-hook-continue
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-service-deployment-pause-hook-continue ecs-service-lifecycle-on-cluster ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|UpdateService|2xx->2xx|$.service.availabilityZoneRebalancing
Issue-Key: ecs|DeleteService|2xx->2xx|$.service.availabilityZoneRebalancing
Issue-Key: ecs|DescribeServices|2xx->2xx|$.services[*].availabilityZoneRebalancing
Issue-Key: ecs|DescribeServices|2xx->2xx|$.services[*]
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 5e9fbd9bf02a0e23ecb0d8137157438b8628ecd8

# ECS service views report availabilityZoneRebalancing DISABLED instead of the created service's value

> _Note: this issue was identified against the code base at commit `5e9fbd9bf02a0e23ecb0d8137157438b8628ecd8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
4 net-new causes in how the emulator reports a service's own state. Three are the same stored value answered on three operations; the fourth is a whole-service-element divergence on DescribeServices whose recorded element carries that same value. Status is 200 on both sides in every cause, so no error code or message is in play.

Cause 1 of 4: UpdateService answers 200 with service.availabilityZoneRebalancing = DISABLED where AWS answers ENABLED (fixture ecs-service-deployment-pause-hook-continue, step task#6).
AWS: Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): UpdateService.availabilityZoneRebalancing -> AvailabilityZoneRebalancing enum [ENABLED, DISABLED]; output Service.availabilityZoneRebalancing is the same enum. The model documents the defaulting rule explicitly: 'For create service requests, when no value is specified for AvailabilityZoneRebalancing, Amazon ECS defaults the value to ENABLED'; 'For update service requests, when no value is specified ... Amazon ECS defaults to the existing service's AvailabilityZoneRebalancing value.' So a service created without the member must carry ENABLED, and an UpdateService that does not set the member must echo that stored ENABLED back.
Emulator: answers DISABLED. Replay detail verbatim: '$.service.availabilityZoneRebalancing: value_mismatch (expected \'ENABLED\', got \'DISABLED\')'.
Why: a client reading the service back sees AZ rebalancing off when AWS has it on, so it either re-issues an UpdateService to 'turn it on' (a no-op redeployment in AWS) or reports drift against its template; tooling that asserts the documented create-time default disagrees with the emulator on every service created without the member.
Fix: the default applied for availabilityZoneRebalancing when CreateService omits it (the create handler and the service state it writes), plus the UpdateService handler's inheritance of the stored value when the request omits the member.
Traces: ecs-service-deployment-pause-hook-continue#task#6 (cluster also covers ecs-service-lifecycle-on-cluster#task#5 and ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive#task#11).

Cause 2 of 4: DeleteService answers 200 with service.availabilityZoneRebalancing = DISABLED (fixture ecs-service-lifecycle-on-cluster, step task#11).
AWS: DeleteService returns the same Service shape, so it carries the stored ENABLED value for a service created without the member (same model documentation as Cause 1).
Emulator: '$.service.availabilityZoneRebalancing: value_mismatch (expected \'ENABLED\', got \'DISABLED\')'.
Why: the final view a client records for the deleted service misstates a service property, so delete-time snapshots and audit trails disagree with AWS.
Fix: the same stored value — DeleteService serializes service state, so fixing the create-time default fixes this path; confirm the delete handler does not re-derive the member.
Traces: ecs-service-lifecycle-on-cluster#task#11 (cluster also covers ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive#task#13).

Cause 3 of 4: DescribeServices answers 200 with services[0].availabilityZoneRebalancing = DISABLED (fixture ecs-service-lifecycle-on-cluster, step task#12).
AWS: DescribeServices output services -> Services (list of Service), same member and same documented defaulting.
Emulator: '$.services[0].availabilityZoneRebalancing: value_mismatch (expected \'ENABLED\', got \'DISABLED\')'.
Why: the read path most clients use reports the wrong value, so every poll/describe-based reconciliation loop sees permanent drift.
Fix: as Cause 1 (service state); DescribeServices only serializes it.
Traces: ecs-service-lifecycle-on-cluster#task#12 (cluster also covers ecs-service-zero-desired-explicit-deployment-defaults-and-empty-lists-tag-change-then-inactive#task#12 and #task#14).

Cause 4 of 4: DescribeServices answers 200 with a services[0] element that does not match the recorded service at all — the comparator reports the whole element as missing/extra rather than a single field (fixture ecs-service-lifecycle-on-cluster, step task#6).
AWS: the recorded element is a full Service: availabilityZoneRebalancing ENABLED, deploymentConfiguration (bakeTimeInMinutes, deploymentCircuitBreaker with resetOnHealthyTask and thresholdConfiguration, maximumPercent/minimumHealthyPercent, strategy ROLLING), deploymentController ECS, a single PRIMARY deployment whose rolloutState is COMPLETED and stabilityStatus STABILIZING, currentServiceDeployment / currentServiceRevisions, and the service's event list. Shapes are modelled (Service, Deployment, ServiceRevision); the per-field values a service settles into after a desiredCount-0 create are recorded behavior only. Identifiers, ARNs, timestamps and event ids in the recording are per-run values and are not requirements.
Emulator: the element the emulator serves at this step diverges from the recorded one across the element as a whole. Replay detail verbatim (truncated by the reporter): '$.services[0]: missing (expected {...}, got ...)' paired with '$.services[0]: extra', i.e. an element is present but does not match. Its availabilityZoneRebalancing is DISABLED, as Cause 3 shows on a later step of this same fixture; whether any further member of the element also diverges is not resolvable from the truncated detail, so this cause must be re-replayed field-by-field rather than assumed closed by the default fix.
Why: a client reading the service immediately after the first deployment gets a service view that is not the one AWS serves, so stabilization polling and golden-body assertions on DescribeServices diverge at the very first read.
Fix: the service state DescribeServices serializes — the create-time defaults and the first-deployment snapshot (deployment rolloutState/stabilityStatus, deploymentConfiguration defaults, currentServiceDeployment/currentServiceRevisions) written by CreateService.
Traces: ecs-service-lifecycle-on-cluster#task#6.

No open issue carries these replay keys: replay reports owned_by EMPTY for all four clusters. The nearest open issues concern ECS service deployments ('20261110T175605Z-ecs-service-deployments-never-reflect-the-circuit-breaker.md', which does own the separate DescribeServices circuit-breaker cluster) and neither covers the availabilityZoneRebalancing default.

## Evidence
Replay of trace set simparity-wire-aws-v1. All four clusters: expected_status 200, actual_status 200, verdict mismatch, owned_by empty, stub_path empty.

Cause 1 — ecs-service-deployment-pause-hook-continue#task#6, UpdateService, key service=ecs|UpdateService|status=200->200|keys=$.service.availabilityZoneRebalancing, affected_count 3.
  Expected 'ENABLED', actual 'DISABLED'.
Cause 2 — ecs-service-lifecycle-on-cluster#task#11, DeleteService, key service=ecs|DeleteService|status=200->200|keys=$.service.availabilityZoneRebalancing, affected_count 2. Expected 'ENABLED', actual 'DISABLED'.
Cause 3 — ecs-service-lifecycle-on-cluster#task#12, DescribeServices, key service=ecs|DescribeServices|status=200->200|keys=$.services[0].availabilityZoneRebalancing, affected_count 3. Expected 'ENABLED', actual 'DISABLED'.
Cause 4 — ecs-service-lifecycle-on-cluster#task#6, DescribeServices, key service=ecs|DescribeServices|status=200->200|keys=$.services[0], affected_count 1. Replay reports the element both 'missing' (expected object) and 'extra' (actual object), i.e. element-level mismatch; the recorded element's availabilityZoneRebalancing is 'ENABLED' and its single PRIMARY deployment has rolloutState COMPLETED with stabilityStatus STABILIZING.

Smithy cited: UpdateService.availabilityZoneRebalancing / Service.availabilityZoneRebalancing -> AvailabilityZoneRebalancing enum [ENABLED, DISABLED]; the member's documentation states the create-request default is ENABLED and the update-request default is the existing service's value (treated as DISABLED only if never set). DescribeServices output services -> Services (list of Service).

Per-run values in the recording (cluster/service/task-definition ARNs, service-deployment and revision ids, createdAt/updatedAt epochs, event ids) are environment-specific and are NOT part of the requirement.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Call replay_wire_corpus() for trace set simparity-wire-aws-v1.
3. Cause 1: fixture ecs-service-deployment-pause-hook-continue, step task#6 — UpdateService on a service created without availabilityZoneRebalancing; read service.availabilityZoneRebalancing in the 200 body (AWS: ENABLED, emulator: DISABLED).
4. Cause 2: fixture ecs-service-lifecycle-on-cluster, step task#11 — DeleteService; read service.availabilityZoneRebalancing.
5. Cause 3: same fixture, step task#12 — DescribeServices; read services[0].availabilityZoneRebalancing.
6. Cause 4: same fixture, step task#6 — DescribeServices right after the first deployment; diff the whole services[0] element against the recorded one (availabilityZoneRebalancing, deploymentConfiguration defaults, the PRIMARY deployment's rolloutState/stabilityStatus, currentServiceDeployment/currentServiceRevisions), ignoring ARNs, ids and timestamps.
7. Re-replay all four steps after the fix; Cause 4 in particular must be re-replayed field-by-field, since the default fix alone may not close it.
