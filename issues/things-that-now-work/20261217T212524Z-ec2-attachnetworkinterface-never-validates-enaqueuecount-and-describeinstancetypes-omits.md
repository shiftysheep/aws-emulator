Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.attach-beyond-the-ena-queue-pool-rejected-until-an-interface-detaches ec2.attach-ena-queue-count-over-m8gn-12xlarge-maximum-rejected ec2.attach-interface-ena-queue-count-over-type-maximum-rejected ec2.attach-interface-past-m8a-8xlarge-ena-queue-pool-rejected ec2.attach-network-interface-ena-queue-count-above-instance-maximum-rejected ec2.attach-network-interface-ena-queue-count-not-a-power-of-two-rejected ec2.attach-network-interface-ena-queue-count-over-eight-rejected-while-eight-fills-the-card ec2.attach-network-interface-ena-queue-count-over-interface-maximum-rejected ec2.attach-network-interface-ena-queue-count-over-max-rejected ec2.attach-network-interface-m8idn-xlarge-ena-queue-count-over-four-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.attach-beyond-the-ena-queue-pool-rejected-until-an-interface-detaches|_attach_refusal#27|AssertionError|raise AssertionError(f"the attachment was expected to be refused but made {made['AttachmentId']!r}")
Issue-Key: ec2.attach-ena-queue-count-over-m8gn-12xlarge-maximum-rejected|run#19|AssertionError|assert done is None, (
Issue-Key: ec2.attach-interface-ena-queue-count-over-type-maximum-rejected|_refusal#19|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ec2.attach-interface-past-m8a-8xlarge-ena-queue-pool-rejected|_refused#25|AssertionError|raise AssertionError(f"expected AWS to refuse the call; it answered {answer!r}")
Issue-Key: ec2.attach-network-interface-ena-queue-count-above-instance-maximum-rejected|_refused#18|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {out!r}")
Issue-Key: ec2.attach-network-interface-ena-queue-count-not-a-power-of-two-rejected|run#21|AssertionError|raise AssertionError(f"attach with EnaQueueCount={odd} was accepted: {resp!r}")
Issue-Key: ec2.attach-network-interface-ena-queue-count-over-eight-rejected-while-eight-fills-the-card|_denied#17|AssertionError|raise AssertionError(f"the attach was expected to be refused, yet it succeeded: {reply!r}")
Issue-Key: ec2.attach-network-interface-ena-queue-count-over-interface-maximum-rejected|_rejection#24|AssertionError|raise AssertionError(f"the attachment should have been refused, it returned {result!r}")
Issue-Key: ec2.attach-network-interface-ena-queue-count-over-max-rejected|run#22|AssertionError|assert card.get("MaximumEnaQueueCountPerInterface") == _MAX_QUEUES, (
Issue-Key: ec2.attach-network-interface-m8idn-xlarge-ena-queue-count-over-four-rejected|run#4|AssertionError|assert card.get("MaximumEnaQueueCountPerInterface") == _PER_INTERFACE_MAX, (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# EC2 AttachNetworkInterface never validates EnaQueueCount and DescribeInstanceTypes omits the ENA queue maxima (4 causes)

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachNetworkInterface

## Description
Four net-new root causes around flexible ENA queues on EC2. All are in the ec2 service and were found by replaying the behavioral suite. (The open issue 20261117T185234Z-ec2-7-net-new-over-permissive-causes-describeaddressesattribute.md covers other over-permissive operations; none of these checks is listed under it.)

Cause 1 of 4: AttachNetworkInterface accepts an EnaQueueCount above the instance type's per-interface maximum.
AWS: Smithy: AttachNetworkInterface.EnaQueueCount is an Integer member of AttachNetworkInterfaceRequest; the instance type's ceiling is published by DescribeInstanceTypes as NetworkInfo.NetworkCards[].MaximumEnaQueueCountPerInterface ('The maximum number of the ENA queues for each interface.'). The EC2 model declares no operation errors (ec2Query refusals are recorded behavior), and the recording shows the attach REFUSED with a 4xx client error when the requested count exceeds that maximum; nothing is attached.
Emulator: the attach returns HTTP 200 with an AttachmentId and NetworkCardIndex (e.g. {'AttachmentId': 'eni-attach-...', 'NetworkCardIndex': 0}) for counts above the type maximum — 128 queues on an m8gn.12xlarge (maximum 64 per interface) is accepted.
Why: a client that sizes queues from DescribeInstanceTypes and relies on EC2 to reject an over-sized request gets an attachment real AWS would never create; capacity-planning and error-handling paths are never exercised, and the interface state afterwards does not exist on AWS.
Fix: the AttachNetworkInterface handler's validation (the EnaQueueCount branch), which must compare the requested count to the instance type's per-interface maximum before mutating interface state.
Traces: ec2.attach-ena-queue-count-over-m8gn-12xlarge-maximum-rejected, ec2.attach-interface-ena-queue-count-over-type-maximum-rejected, ec2.attach-network-interface-ena-queue-count-above-instance-maximum-rejected, ec2.attach-network-interface-ena-queue-count-over-interface-maximum-rejected, ec2.attach-network-interface-ena-queue-count-over-eight-rejected-while-eight-fills-the-card.

Cause 2 of 4: AttachNetworkInterface accepts an EnaQueueCount that is not a power of two.
AWS: recorded behavior only — the recording shows EnaQueueCount=3 refused with a client error and no attachment (ENA queue counts are powers of two).
Emulator: 'attach with EnaQueueCount=3 was accepted' — HTTP 200 with an AttachmentId.
Why: a caller gets an interface configured with a queue count the hardware cannot have, so the guest's observable queue count can never match the request.
Fix: the AttachNetworkInterface handler's validation of EnaQueueCount.
Traces: ec2.attach-network-interface-ena-queue-count-not-a-power-of-two-rejected.

Cause 3 of 4: the per-network-card ENA queue pool is not accounted, so an attach past the card's pool succeeds.
AWS: Smithy: NetworkCardInfo.MaximumEnaQueueCount ('The maximum number of the ENA queues') and AdditionalFlexibleNetworkInterfaces bound how many queues the card can hand out across its interfaces; the recording shows the attach that would exceed the pool refused until another interface detaches and returns its queues.
Emulator: the attach that exhausts the pool succeeds ('the attachment was expected to be refused but made eni-attach-...'), with no accounting of queues already handed out.
Why: a client cannot discover the card's real exhaustion boundary; it believes it has more queue capacity than AWS allows and never sees the detach-then-attach sequence AWS requires.
Fix: the AttachNetworkInterface handler and the instance/network-card state that must track queues in use per network card.
Traces: ec2.attach-beyond-the-ena-queue-pool-rejected-until-an-interface-detaches, ec2.attach-interface-past-m8a-8xlarge-ena-queue-pool-rejected.

Cause 4 of 4: DescribeInstanceTypes omits MaximumEnaQueueCountPerInterface on NetworkCards.
AWS: Smithy: NetworkCardInfo.MaximumEnaQueueCountPerInterface (int, ec2QueryName MaximumEnaQueueCountPerInterface) is published per network card; the recording has 8 for m8i.2xlarge card 0 and 4 for m8idn.xlarge card 0.
Emulator: the member is absent, so the client reads None ('m8i.2xlarge card 0 publishes a per-interface maximum of None, expected 8'; 'm8idn.xlarge card 0 reports MaximumEnaQueueCountPerInterface None, expected 4').
Why: a client that sizes EnaQueueCount from DescribeInstanceTypes has no ceiling to read and either crashes on the missing member or requests an unsupported count.
Fix: the DescribeInstanceTypes serializer/instance-type catalog entry for NetworkInfo.NetworkCards.
Traces: ec2.attach-network-interface-ena-queue-count-over-max-rejected, ec2.attach-network-interface-m8idn-xlarge-ena-queue-count-over-four-rejected.

## Evidence
Expected (AWS, from the replayed recordings): the over-sized/odd-sized attach is refused with a client error and nothing is attached; DescribeInstanceTypes publishes NetworkCards[].MaximumEnaQueueCountPerInterface (8 for m8i.2xlarge, 4 for m8idn.xlarge).
Actual (emulator): HTTP 200 + {'AttachmentId': 'eni-attach-...', 'NetworkCardIndex': 0} for EnaQueueCount=128 on m8gn.12xlarge (max 64/interface), for EnaQueueCount=3, and for attaches past the card's queue pool; DescribeInstanceTypes returns no MaximumEnaQueueCountPerInterface (None).
Failing checks: 10 listed in trace_ids, all under '### ec2'.

## Steps to Reproduce
1. RunInstances an m8gn.12xlarge (and separately an m8a.8xlarge / m8i.2xlarge / m8idn.xlarge) in a subnet; CreateNetworkInterface in the same subnet.
2. AttachNetworkInterface with EnaQueueCount=128 (above the type's per-interface maximum) — the emulator answers 200 with an AttachmentId instead of refusing.
3. Repeat with EnaQueueCount=3 (not a power of two) — accepted.
4. Attach interfaces until the network card's ENA queue pool is exhausted — the attach past the pool still succeeds.
5. DescribeInstanceTypes(InstanceTypes=['m8i.2xlarge']) and read NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface — the member is absent.
