Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-asgeni-traj-run-instances-ni-param-conflicts
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-asgeni-traj-run-instances-ni-param-conflicts ec2-run-instances-amd-sev-snp-refused-where-unsupported ec2-run-instances-market-type-enum-refused ec2-run-instances-nested-virtualization-invalid-value ec2-run-instances-rejects-burstable-type-in-cluster-placement-group ec2-run-instances-shutdown-behavior-enum-refused ec2-trajwire-deb-deb-instance-type-casing-and-absent-ami ec2-create-fleet-dry-run-admits-burstable-performance-outside-enum ec2-create-fleet-type-outside-allowed-values-rejected ec2-fleet-override-placement-tenancy-unrecognized ec2-instance-metadata-defaults-http-endpoint-enum ec2-instance-metadata-defaults-http-tokens-values ec2-instance-metadata-defaults-tags-option-outside-enum-refused
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|RunInstances|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateFleet|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateFleet|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifyInstanceMetadataDefaults|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyInstanceMetadataDefaults|4xx->4xx|$.Response.Errors.Error.Message
Issue-Related: 20261206T073215Z-ec2-launch-path-requests-that-aws-refuses-are.md
Issue-Related: 20261227T074755Z-ec2-dryrun-and-parameter-validation-are-ordered-wrongly.md
Issue-Related: 20261229T034022Z-ec2-runinstances-network-interface-and-ena-queue-validation.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: f6fe29250242dfd9fce32873300f4d713820e8d5

# EC2 answers DryRun before validating parameters on three operations

> _Note: this issue was identified against the code base at commit `f6fe29250242dfd9fce32873300f4d713820e8d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
3 causes. On three EC2 operations the emulator decides the DryRun outcome BEFORE it validates the request, so a request that is malformed on its face is answered 412 DryRunOperation instead of the 400 parameter refusal AWS returns. AWS evaluates DryRun last: the dry run only reports 'would have succeeded' for a request that is otherwise valid and authorized; a request that fails parameter validation is refused with the real validation error whether or not DryRun is set. An open issue, 'EC2 DryRun and parameter validation are ordered wrongly across five operations' (20261227T074755Z-ec2-dryrun-and-parameter-validation-are-ordered-wrongly.md), and 'EC2 CreateVpcEndpoint answers DryRun before validating VpcEndpointType...' (20261228T022832Z) describe this shape on other operations; neither carries these replay keys, so they do not cover the three below.

Cause 1 of 3: RunInstances with a network interface that names BOTH a NetworkInterfaceId and a SubnetId, with DryRun set.
  AWS: recorded behavior only — the model marks RunInstances.DryRun as a dry-run flag and does not model ordering. The recording shows HTTP 400 with error code 'InvalidParameterCombination' and message 'A network interface may not specify both a network interface ID and a subnet'. The whole message is fixed text for this error class; it names no request value.
  Emulator: HTTP 412, code 'DryRunOperation', message 'Request would have succeeded, but DryRun flag is set.' — the conflicting network-interface fields are never examined.
  Why: a client that uses DryRun as a pre-flight check (the documented purpose) is told a launch that AWS will reject would have succeeded, so the conflict surfaces only on the real call, after the client has committed to it.
  Fix: the RunInstances handler must run network-interface parameter-combination validation before it short-circuits on DryRun.
  Traces: ec2-asgeni-traj-run-instances-ni-param-conflicts#task#7 (cluster also covers ec2-run-instances-amd-sev-snp-refused-where-unsupported#task#4 and #task#5, ec2-run-instances-market-type-enum-refused#task#1, ec2-run-instances-nested-virtualization-invalid-value#task#3, ec2-run-instances-rejects-burstable-type-in-cluster-placement-group#task#4, ec2-run-instances-shutdown-behavior-enum-refused#task#4 and #task#6, ec2-trajwire-deb-deb-instance-type-casing-and-absent-ami#task#4 — 9 steps).

Cause 2 of 3: CreateFleet with a Type value outside the FleetType enum, with DryRun set.
  AWS: Smithy: com.amazonaws.ec2#FleetType is an enum whose values are request, maintain, instant. The recording shows HTTP 400, code 'InvalidParameterValue', message 'FleetType must be "request", "maintain" or "instant"' — fixed text listing the three enum members, no request value interpolated.
  Emulator: HTTP 412, code 'DryRunOperation', message 'Request would have succeeded, but DryRun flag is set.'
  Why: a fleet request with an unusable Type passes pre-flight and only fails when the client stops dry-running.
  Fix: CreateFleet's validation of Type must precede the DryRun short-circuit in the CreateFleet handler.
  Traces: ec2-create-fleet-dry-run-admits-burstable-performance-outside-enum#task#4 (cluster also covers ec2-create-fleet-type-outside-allowed-values-rejected#task#2 and ec2-fleet-override-placement-tenancy-unrecognized#task#4).

Cause 3 of 3: ModifyInstanceMetadataDefaults with an HttpEndpoint value outside its enum, with DryRun set.
  AWS: Smithy: the metadata endpoint enum (com.amazonaws.ec2#InstanceMetadataEndpointState) admits disabled/enabled, and this account-default operation additionally admits 'no-preference'. The recording shows HTTP 400, code 'InvalidParameterValue', message 'Invalid value for HttpEndpoint. Expected "enabled", "disabled", or "no-preference".' — fixed text; the three admitted tokens are the requirement, the rejected value is not echoed.
  Emulator: HTTP 412, code 'DryRunOperation', message 'Request would have succeeded, but DryRun flag is set.'
  Why: an account-wide metadata default that AWS would refuse is reported as acceptable, so a client can believe an unsupported setting will apply.
  Fix: ModifyInstanceMetadataDefaults' enum validation must run before the DryRun short-circuit.
  Traces: ec2-instance-metadata-defaults-http-endpoint-enum#task#4 (cluster also covers ec2-instance-metadata-defaults-http-tokens-values#task#1 and ec2-instance-metadata-defaults-tags-option-outside-enum-refused#task#2).

## Evidence
Cause 1 — ec2-asgeni-traj-run-instances-ni-param-conflicts#task#7, RunInstances. Expected status 400, actual 412. $.Response.Errors.Error.Code expected 'InvalidParameterCombination', got 'DryRunOperation'. $.Response.Errors.Error.Message expected 'A network interface may not specify both a network interface ID and a subnet', got 'Request would have succeeded, but DryRun flag is set.'. 9 steps in cluster.
Cause 2 — ec2-create-fleet-dry-run-admits-burstable-performance-outside-enum#task#4, CreateFleet. Expected 400, actual 412. Code expected 'InvalidParameterValue', got 'DryRunOperation'. Message expected 'FleetType must be "request", "maintain" or "instant"', got 'Request would have succeeded, but DryRun flag is set.'. 3 steps in cluster.
Cause 3 — ec2-instance-metadata-defaults-http-endpoint-enum#task#4, ModifyInstanceMetadataDefaults. Expected 400, actual 412. Code expected 'InvalidParameterValue', got 'DryRunOperation'. Message expected 'Invalid value for HttpEndpoint. Expected "enabled", "disabled", or "no-preference".', got 'Request would have succeeded, but DryRun flag is set.'. 3 steps in cluster.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire fixture corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture ec2-asgeni-traj-run-instances-ni-param-conflicts, step task#7 — a RunInstances call with DryRun=true whose NetworkInterface entry sets both NetworkInterfaceId and SubnetId. Observe 412/DryRunOperation instead of 400/InvalidParameterCombination.
3. Cause 2: replay fixture ec2-create-fleet-dry-run-admits-burstable-performance-outside-enum, step task#4 — CreateFleet with DryRun=true and Type outside {request,maintain,instant}. Observe 412/DryRunOperation instead of 400/InvalidParameterValue.
4. Cause 3: replay fixture ec2-instance-metadata-defaults-http-endpoint-enum, step task#4 — ModifyInstanceMetadataDefaults with DryRun=true and an HttpEndpoint value outside {enabled,disabled,no-preference}. Observe 412/DryRunOperation instead of 400/InvalidParameterValue.
5. All three must return the validation refusal; the DryRun verdict is only reachable for an otherwise-valid request.
