Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-asgeni-traj-run-instances-ni-device-index-and-placement
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-asgeni-traj-run-instances-ni-device-index-and-placement ec2-c6in-large-dry-run-ena-queues-per-interface-and-card-total ec2-c8gn-large-dry-run-ena-queues-per-interface-and-card-total ec2-c8gn-medium-dry-run-ena-queues-per-interface-and-card-total ec2-ena-queue-flexible-extra-interface-m6in-16xlarge ec2-m8ib-large-dry-run-ena-queues-per-interface-and-card-total ec2-r8ib-large-dry-run-ena-queues-per-interface-and-card-total ec2-asgeni-traj-run-instances-ni-param-conflicts ec2-run-instances-amd-sev-snp-refused-where-unsupported ec2-run-instances-market-type-enum-refused ec2-run-instances-nested-virtualization-invalid-value ec2-run-instances-rejects-burstable-type-in-cluster-placement-group ec2-run-instances-shutdown-behavior-enum-refused ec2-trajwire-deb-deb-instance-type-casing-and-absent-ami r8in-large-four-interfaces-ena-queue-cap
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|RunInstances|4xx->4xx|$.Response.Errors.Error.Message
Issue-Related: 20261206T073215Z-ec2-launch-path-requests-that-aws-refuses-are.md
Issue-Related: 20261230T143459Z-ec2-answers-dryrun-before-validating-parameters-on-three.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 0f196ff4e6c4f60cf70107928246bbb192aaec01

# EC2 RunInstances network-interface limits and DryRun ordering diverge

> _Note: this issue was identified against the code base at commit `0f196ff4e6c4f60cf70107928246bbb192aaec01`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
Three net-new causes in the RunInstances handler's network-interface validation: its per-instance-type interface cap is applied instead of the per-network-card device-index rule, it is applied to launches AWS admits, and a network-interface parameter conflict is never reached because DryRun answers first. All three are RunInstances on service ec2 and share one root area: the network-interface pre-flight checks and the point at which DryRun is answered.

Cause 1 of 3: RunInstances reports a device index above the network card's capacity as an interface-count overflow.
AWS: refuses the launch 400 with the message whose fixed text is "The specified number '<deviceIndex>' for the device index exceeds the maximum number of network interfaces supported by the network card at network card index <cardIndex>. The maximum devices for this network card is <max>. Specify a number from 0 to <max-1>, and try again." The variable parts are the DeviceIndex taken from the request's NetworkInterface entry, the NetworkCardIndex it names, and the maximum devices published for that card of the requested instance type; the rest of the sentence is fixed. Smithy: RunInstances.NetworkInterfaces -> InstanceNetworkInterfaceSpecificationList (ec2QueryName NetworkInterface); the EC2 model declares no modeled errors for the operation, so the code/message are recorded behavior only.
Emulator: answers 400 with "Interface count 3 exceeds the limit for t3.nano" — it counts the requested interfaces against a flat per-instance-type cap and never mentions the device index, the network card index, the card's maximum, or the admissible range.
Why: a client that placed a secondary interface at too high a device index is told its interface count is wrong, so it cannot learn which card is full, what that card's maximum is, or which device indexes remain usable; retry logic keyed on that wording (or on the card index it carries) never recovers.
Fix: the RunInstances handler's network-interface validation — validate each NetworkInterface's DeviceIndex against the maximum devices of the network card it names, and emit that message, rather than comparing the interface count against a whole-instance-type cap.
Traces: ec2-asgeni-traj-run-instances-ni-device-index-and-placement#task#7 (plus #task#8 and the c6in/c8gn/m8ib/r8ib and m6in.16xlarge dry-run members of the same cluster, 8 steps).

Cause 2 of 3: DryRun is answered before the network-interface parameter combination is validated.
AWS: a NetworkInterface entry that carries both a network interface ID and a subnet is refused before DryRun is considered — 400, error code InvalidParameterCombination, message "A network interface may not specify both a network interface ID and a subnet" (entirely fixed text). Recorded behavior only: the EC2 model declares no errors for RunInstances.
Emulator: answers 412 DryRunOperation "Request would have succeeded, but DryRun flag is set.", i.e. it reports that an impossible launch would have succeeded.
Why: DryRun exists so a client can test a request without launching; an emulator that answers DryRun first tells the client its request is valid, and the client then issues the real launch and fails on a combination the pre-flight claimed was fine.
Fix: the RunInstances handler's request validation ordering — the network-interface parameter-combination checks must run before the DryRun short-circuit. The open issue "EC2 answers DryRun before validating parameters on three operations" (20261230T143459Z-ec2-answers-dryrun-before-validating-parameters-on-three.md) and "EC2 DryRun and parameter validation are ordered wrongly across five operations" (20261227T074755Z-ec2-dryrun-and-parameter-validation-are-ordered-wrongly.md) name other operations and do not cover this RunInstances path.
Traces: ec2-asgeni-traj-run-instances-ni-param-conflicts#task#7 (cluster of 9 steps, incl. ec2-run-instances-market-type-enum-refused#task#1 and ec2-run-instances-shutdown-behavior-enum-refused#task#4).

Cause 3 of 3: a launch AWS admits is refused AttachmentLimitExceeded because the per-instance-type interface cap is too low and runs before DryRun.
AWS: four network interfaces on an r8ib.large are admissible, so the DryRun request is answered 412 DryRunOperation "Request would have succeeded, but DryRun flag is set." (fixed text, no variable parts). Recorded behavior only.
Emulator: answers 400 AttachmentLimitExceeded "Interface count 4 exceeds the limit for r8ib.large" — its interface cap for that instance type is below the number of interfaces the type actually supports, and the check precedes the DryRun answer.
Why: a client sizing a multi-interface launch is told the instance type cannot carry the interfaces it does carry, so a valid launch is blocked outright — not merely mis-worded. Related but distinct from the open ENA-queue issues (20261229T063001Z-ec2-2-net-new-ena-queue-causes-describeinstancetypes.md), which concern published queue defaults rather than the launch-time interface cap.
Fix: the per-instance-type network-card/interface limit table the RunInstances handler consults, and the ordering of that check relative to DryRun.
Traces: ec2-r8ib-large-dry-run-ena-queues-per-interface-and-card-total#task#6, r8in-large-four-interfaces-ena-queue-cap#task#3.

## Evidence
Cause 1 — fixture ec2-asgeni-traj-run-instances-ni-device-index-and-placement step task#7, RunInstances, status 400 expected and 400 actual:
  expected $.Response.Errors.Error.Message = "The specified number '2' for the device index exceeds the maximum number of network interfaces supported by the network card at network card index 0. The maximum devices for this network card is 2. Specify a number from 0 to 1, and try again."
  actual   $.Response.Errors.Error.Message = "Interface count 3 exceeds the limit for t3.nano"
  affected_count 8 (ec2-asgeni-traj-...#task#7/#task#8, ec2-c6in-large-...#task#7, ec2-c8gn-large-...#task#7, ec2-c8gn-medium-...#task#7, ec2-ena-queue-flexible-extra-interface-m6in-16xlarge#task#4, ec2-m8ib-large-...#task#7, ec2-r8ib-large-...#task#7)

Cause 2 — fixture ec2-asgeni-traj-run-instances-ni-param-conflicts step task#7, RunInstances:
  expected status 400, code 'InvalidParameterCombination', message 'A network interface may not specify both a network interface ID and a subnet'
  actual   status 412, code 'DryRunOperation', message 'Request would have succeeded, but DryRun flag is set.'
  affected_count 9

Cause 3 — fixture ec2-r8ib-large-dry-run-ena-queues-per-interface-and-card-total step task#6, RunInstances:
  expected status 412, code 'DryRunOperation', message 'Request would have succeeded, but DryRun flag is set.'
  actual   status 400, code 'AttachmentLimitExceeded', message 'Interface count 4 exceeds the limit for r8ib.large'
  affected_count 2 (also r8in-large-four-interfaces-ena-queue-cap#task#3)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Cause 1: replay fixture ec2-asgeni-traj-run-instances-ni-device-index-and-placement, step task#7 — RunInstances with a NetworkInterface whose DeviceIndex exceeds the maximum devices of the network card it names; compare $.Response.Errors.Error.Message.
3. Cause 2: replay fixture ec2-asgeni-traj-run-instances-ni-param-conflicts, step task#7 — RunInstances with DryRun set and a NetworkInterface carrying both NetworkInterfaceId and SubnetId; compare status and $.Response.Errors.Error.Code.
4. Cause 3: replay fixture ec2-r8ib-large-dry-run-ena-queues-per-interface-and-card-total, step task#6 (and r8in-large-four-interfaces-ena-queue-cap#task#3) — RunInstances DryRun for an r8ib.large with four network interfaces; expect 412 DryRunOperation, observe 400 AttachmentLimitExceeded.
