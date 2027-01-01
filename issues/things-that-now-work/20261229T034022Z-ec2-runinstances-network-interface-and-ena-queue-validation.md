Issue-Source: trace-sweep-divergence
Issue-Trace: dry-run-launch-r6i-large-ena-queues-per-interface-max-2
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dry-run-launch-r6i-large-ena-queues-per-interface-max-2 ec2-asgeni-traj-run-instances-ni-param-conflicts ec2-ena-queue-count-limits-m6in-16xlarge ec2-ena-queue-count-limits-m8in-32xlarge ec2-ena-queue-limits-m8i-12xlarge ec2-ena-queue-limits-m8id-48xlarge ec2-ena-queue-limits-m8idn-48xlarge ec2-m8a-metal-48xl-card-queue-pool-above-768-rejected ec2-run-instances-amd-sev-snp-refused-where-unsupported ec2-run-instances-ena-queue-limits-m8gb-4xlarge ec2-run-instances-ena-queue-limits-m8i-48xlarge ec2-run-instances-ena-queue-limits-m8idn-16xlarge ec2-run-instances-ena-queue-limits-m8in-8xlarge ec2-run-instances-m8azn-metal-12xl-ena-queue-interface-and-card-pool-limits ec2-run-instances-m8in-24xlarge-ena-queue-interface-and-card-pool-limits ec2-run-instances-rejects-burstable-type-in-cluster-placement-group ec2-trajwire-deb-deb-instance-type-casing-and-absent-ami ec2-asgeni-traj-run-instances-ni-device-index-and-placement ec2-c6in-large-dry-run-ena-queues-per-interface-and-card-total ec2-c8gn-large-dry-run-ena-queues-per-interface-and-card-total ec2-c8gn-medium-dry-run-ena-queues-per-interface-and-card-total ec2-ena-queue-flexible-extra-interface-m6in-16xlarge ec2-m8ib-large-dry-run-ena-queues-per-interface-and-card-total ec2-r8ib-large-dry-run-ena-queues-per-interface-and-card-total ec2-run-instances-dry-run-passes-an-out-of-enum-hostname-type r8in-large-four-interfaces-ena-queue-cap ec2-run-instances-market-type-enum-refused ec2-run-instances-nested-virtualization-invalid-value ec2-run-instances-placement-tenancy-enum-dry-run ec2-run-instances-shutdown-behavior-enum-refused ec2-trajwire-deb-deb-security-group-name-passed-with-subnet
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|RunInstances|4xx->4xx|$.Response.Errors.Error.Message
Issue-Related: 20261206T073215Z-ec2-launch-path-requests-that-aws-refuses-are.md
Issue-Related: 20261224T112456Z-ec2-runinstances-ena-queue-limits-and-dryrun-ordering.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: cd3c760d2390c754314869504ae2f15727c13fe5

# ec2 RunInstances network-interface and ENA-queue validation diverges from AWS (4 causes)

> _Note: this issue was identified against the code base at commit `cd3c760d2390c754314869504ae2f15727c13fe5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
Four net-new causes in RunInstances' network-interface validation: the ENA queue-count checks never run, the interface-count check fires where AWS admits the launch, and the duplicate-device-index refusal is not worded as AWS words it. All four are RunInstances request validation and all four are ec2, so they are bundled; a fixer must close ALL FOUR before submitting.

Cause 1 of 4: per-interface ENA queue count is never validated, and DryRun short-circuits first.
AWS: Smithy: RunInstances.NetworkInterfaces -> InstanceNetworkInterfaceSpecificationList, RunInstances.DryRun (xmlName dryRun). The model states no numeric bound for the per-interface ENA queue count, so recorded behavior only: AWS validates the requested EnaQueueCount for each interface against the instance type's per-interface maximum BEFORE it honours DryRun, and refuses with HTTP 400, Code 'InvalidParameterValue', Message 'The ENA queue count for an interface on network card <cardIndex> exceeds the maximum allowed value of <max>'. Fixed text: 'The ENA queue count for an interface on network card ', ' exceeds the maximum allowed value of '; variable parts: the network card index from the request's interface and the per-interface maximum published for the requested instance type (in the recorded r6i.large step, card 0 and 2).
Emulator: answers HTTP 412 with Code 'DryRunOperation' and Message 'Request would have succeeded, but DryRun flag is set.' - it reports the request as valid and never evaluates the queue count.
Why: a client probing the launch with DryRun is told the launch would succeed; the real launch then fails, and a client that relies on DryRun as a pre-flight check builds the wrong capacity plan. It also hides the queue-count limit entirely for 19 recorded launch shapes across many instance families.
Fix: RunInstances' request validation - the per-interface ENA queue-count check must be evaluated before the DryRun short-circuit in the operation handler.
Traces: dry-run-launch-r6i-large-ena-queues-per-interface-max-2#task#4 (representative; 19 steps in the cluster, including ec2-ena-queue-limits-m8i-12xlarge#task#7, ec2-run-instances-ena-queue-limits-m8i-48xlarge#task#7, ec2-m8a-metal-48xl-card-queue-pool-above-768-rejected#task#4).

Cause 2 of 4: the duplicate device-index refusal is not AWS's message.
AWS: Smithy: RunInstances.NetworkInterfaces (InstanceNetworkInterfaceSpecification carries DeviceIndex and NetworkCardIndex). Recorded behavior only: when two interface specifications share a (device index, network card index) pair, AWS refuses with HTTP 400, Code 'InvalidParameterValue' and the fixed, value-free Message 'Each network interface requires a unique combination of device index and network card index.'
Emulator: same status and code, but Message 'Value (<deviceIndex>) for parameter deviceIndex is invalid. Each network interface must be attached at a device index of its own' - a different sentence that also treats the device index alone as the conflicting key, ignoring the network card index.
Why: the message is a requirement; clients and test suites that match AWS's sentence do not match this one, and the wording misdescribes the rule, implying duplicate device indexes conflict even across different network cards.
Fix: RunInstances' network-interface validation - the duplicate-attachment refusal message in the operation's validation code.
Traces: ec2-asgeni-traj-run-instances-ni-device-index-and-placement#task#4 (9 steps in the cluster, including ec2-c6in-large-dry-run-ena-queues-per-interface-and-card-total#task#7, ec2-ena-queue-flexible-extra-interface-m6in-16xlarge#task#4).

Cause 3 of 4: an interface-count limit refusal is raised for launches AWS admits.
AWS: Smithy: RunInstances.NetworkInterfaces, RunInstances.DryRun. Recorded behavior only: for the recorded interface sets AWS finds nothing wrong and, because DryRun is set, answers HTTP 412, Code 'DryRunOperation', Message 'Request would have succeeded, but DryRun flag is set.' (fixed text, no variable parts).
Emulator: answers HTTP 400, Code 'AttachmentLimitExceeded', Message 'Interface count <n> exceeds the limit for <instanceType>' - it counts more interfaces than the request specifies (the recorded m6in.16xlarge request does not ask for 16 interfaces) and refuses the launch.
Why: the emulator refuses a launch AWS accepts, so a client cannot provision the interface layout AWS allows; the error code AttachmentLimitExceeded also sends a client down a quota-increase path that does not apply.
Fix: RunInstances' network-interface validation - how the handler counts requested interfaces per instance type (it appears to count queue or card entries rather than interface specifications).
Traces: ec2-ena-queue-flexible-extra-interface-m6in-16xlarge#task#3 (4 steps in the cluster, including ec2-run-instances-dry-run-passes-an-out-of-enum-hostname-type#task#3, r8in-large-four-interfaces-ena-queue-cap#task#3).

Cause 4 of 4: the per-network-card ENA queue pool refusal is replaced by the same spurious interface-count refusal.
AWS: Smithy: RunInstances.NetworkInterfaces. Recorded behavior only: when the sum of EnaQueueCount over all interfaces on one network card exceeds that card's pool, AWS refuses with HTTP 400, Code 'InvalidParameterValue', Message 'The sum of ENA queue counts for all interfaces on network card <cardIndex> exceeds the maximum allowed value of <max>'. Fixed text: 'The sum of ENA queue counts for all interfaces on network card ', ' exceeds the maximum allowed value of '; variable parts: the card index from the request and the card's queue-pool maximum for the requested instance type (card 0 and 240 in the recorded m6in.16xlarge step).
Emulator: answers HTTP 400 with Code 'AttachmentLimitExceeded' and Message 'Interface count <n> exceeds the limit for <instanceType>' - the wrong check wins and the card-pool rule is never reported.
Why: the client is told it asked for too many interfaces when it actually asked for too many queues on one card, so it cannot tell which parameter to change; the error code is wrong too.
Fix: RunInstances' network-interface validation - order the card-pool queue-sum check ahead of the interface-count check and emit InvalidParameterValue with AWS's sentence.
Traces: ec2-ena-queue-flexible-extra-interface-m6in-16xlarge#task#5 (10 steps in the cluster, including ec2-run-instances-market-type-enum-refused#task#1, ec2-run-instances-shutdown-behavior-enum-refused#task#4).

Related but NOT covering these: open issues 20261224T112456Z-ec2-runinstances-ena-queue-limits-and-dryrun-ordering.md, 20261223T050836Z-ec2-ena-queue-limits-unenforced-runinstances-accepts-per.md and 20261228T162551Z-ec2-7-net-new-causes-per-network-card.md describe ENA-queue gaps, but the replay reports every cluster above as unowned, so none of them carries these replay keys.

## Evidence
Cause 1 - dry-run-launch-r6i-large-ena-queues-per-interface-max-2#task#4: expected HTTP 400 / InvalidParameterValue / 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 2'; actual HTTP 412 / DryRunOperation / 'Request would have succeeded, but DryRun flag is set.' (19 affected steps).
Cause 2 - ec2-asgeni-traj-run-instances-ni-device-index-and-placement#task#4: expected message 'Each network interface requires a unique combination of device index and network card index.'; actual 'Value (0) for parameter deviceIndex is invalid. Each network interface must be attached at a device index of its own' (status 400 and code match; 9 affected steps).
Cause 3 - ec2-ena-queue-flexible-extra-interface-m6in-16xlarge#task#3: expected HTTP 412 / DryRunOperation / 'Request would have succeeded, but DryRun flag is set.'; actual HTTP 400 / AttachmentLimitExceeded / 'Interface count 16 exceeds the limit for m6in.16xlarge' (4 affected steps).
Cause 4 - ec2-ena-queue-flexible-extra-interface-m6in-16xlarge#task#5: expected HTTP 400 / InvalidParameterValue / 'The sum of ENA queue counts for all interfaces on network card 0 exceeds the maximum allowed value of 240'; actual HTTP 400 / AttachmentLimitExceeded / 'Interface count 16 exceeds the limit for m6in.16xlarge' (10 affected steps).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Inspect fixture dry-run-launch-r6i-large-ena-queues-per-interface-max-2 step task#4 (cause 1), ec2-asgeni-traj-run-instances-ni-device-index-and-placement step task#4 (cause 2), and ec2-ena-queue-flexible-extra-interface-m6in-16xlarge steps task#3 and task#5 (causes 3 and 4).
4. Each RunInstances call returns the status/code/message quoted under Evidence instead of the recorded AWS response.
