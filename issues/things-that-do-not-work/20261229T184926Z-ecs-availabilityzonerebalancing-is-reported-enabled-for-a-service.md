Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|UpdateService|2xx->2xx|$.service.availabilityZoneRebalancing
Issue-Key: ecs|DescribeServices|2xx->2xx|$.services[*].availabilityZoneRebalancing
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# ecs: availabilityZoneRebalancing is reported ENABLED for a service configured DISABLED

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
2 causes. The emulator does not carry a service's `availabilityZoneRebalancing` setting through UpdateService, reporting the ENABLED default in place of the configured DISABLED on both the update response and the subsequent describe.

Cause 1 of 2: UpdateService's response reports availabilityZoneRebalancing ENABLED for a service whose setting is DISABLED.
  AWS: Smithy: `AvailabilityZoneRebalancing` is an enum with values ENABLED | DISABLED; it is a member of both `CreateServiceRequest` and `UpdateServiceRequest` and of the `Service` shape returned in `UpdateServiceResponse.service`. The value a service reports is the one it was created or last updated with, and an UpdateService that does not set the member leaves it unchanged. Recorded behavior: the response carries `DISABLED`.
  Emulator: `$.service.availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')` on a 200 — the configured value is replaced by the opposite enum member, which is what the emulator would emit if it defaulted the member on every update rather than reading it from service state.
  Why: availabilityZoneRebalancing controls whether ECS relaunches tasks to even out AZ distribution. A client (or an operator auditing a service that deliberately opted out, e.g. because its tasks hold AZ-local state) is told rebalancing is on when the service has it off, and a read-modify-write of the service shape writes ENABLED back.
  Fix: UpdateService's state update/serializer for the service — the member must be read from stored service state and only overwritten when the request sets it.
  Traces: ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events#task#5 (4 affected steps, incl. ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#15 and #task#17).

Cause 2 of 2: DescribeServices reports the same wrong value for the service afterwards.
  AWS: Smithy: DescribeServices returns the same `Service` shape, so `availabilityZoneRebalancing` must read back as configured. Recorded behavior: `DISABLED`.
  Emulator: `$.services[0].availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')` on a 200.
  Why: the wrong value is persisted, not merely mis-serialised on the update response, so a client cannot recover the true setting by re-describing the service.
  Fix: the service state written by UpdateService (and DescribeServices' read of it).
  Traces: ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events#task#6 (2 affected steps, incl. ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#16).

## Evidence
Replay of simparity-wire-aws-v1 (score 95.0%). Two clusters, both verdict=mismatch with expected_status==actual_status==200:
- UpdateService, ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events#task#5, 4 affected steps: `$.service.availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')`
- DescribeServices, ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events#task#6, 2 affected steps: `$.services[0].availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')`
Smithy: com.amazonaws.ecs#AvailabilityZoneRebalancing = [ENABLED, DISABLED]; member of CreateServiceRequest, UpdateServiceRequest and the Service output shape.

## Steps to Reproduce
1. Replay fixture ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events against the emulator.
2. At step task#5 (UpdateService) read `$.service.availabilityZoneRebalancing`: it is 'ENABLED' where the recording has 'DISABLED'.
3. At step task#6 (DescribeServices) read `$.services[0].availabilityZoneRebalancing`: still 'ENABLED', confirming the wrong value is persisted.
4. The same divergence appears at ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair steps task#15, task#16 and task#17.
