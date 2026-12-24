Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.disabled-image-leaves-default-listing-and-keeps-its-snapshot ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.disabled-image-leaves-default-listing-and-keeps-its-snapshot|run#23|AssertionError|assert got == expected, f"expected {expected!r}, got {got!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: fe777cee7f39a63683dcaa7311f26bfd1d6276a6

# ec2: 2 net-new causes — DeleteSnapshot's in-use refusal drops the ", including some disabled AMIs." clause, and the m8i-flex.2xlarge ENA-queue flow never settles inside a client session

> _Note: this issue was identified against the code base at commit `fe777cee7f39a63683dcaa7311f26bfd1d6276a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteSnapshot

## Description
TWO net-new root causes in the ec2 emulator (crate services/service-com-amazonaws-ec2-amazonec2). Neither failing check is marked "ALREADY FILED" or "OWNED by" in the suite report.

=== Cause 1 of 2: DeleteSnapshot's InvalidSnapshot.InUse message omits the disabled-AMI clause when the holding AMI is disabled ===
Failing check: ec2.disabled-image-leaves-default-listing-and-keeps-its-snapshot.

AWS:      Smithy (com.amazonaws.ec2#AmazonEC2): DeleteSnapshot takes only SnapshotId (required) and DryRun and declares NO modeled errors (ec2Query carries its refusals as top-level <Errors><Error><Code>/<Message>), so the error code and sentence are recorded behavior only. DisableImage's own documentation states the consequence this message reports: "Sets the AMI state to disabled ... A disabled AMI does not appear in DescribeImages API calls by default" — i.e. the AMI still exists and still holds its backing snapshot while being invisible to a default DescribeImages. Recorded behavior: deleting a snapshot that a registered AMI still references is refused with HTTP 400, error code InvalidSnapshot.InUse, and when at least one of the holding AMIs is in state 'disabled' the message is "The snapshot <snapshot-id> is currently in use by <image-id>, including some disabled AMIs." The fixed text is "The snapshot ", " is currently in use by " and the trailing clause ", including some disabled AMIs."; the variable parts are the snapshot id from the request and the id(s) of the holding image(s) taken from the emulator's own state. The trailing clause is what tells the caller the blocking AMI is one a default DescribeImages will not show.
Emulator: answers the right code but the short form of the message — code InvalidSnapshot.InUse with "The snapshot <snapshot-id> is currently in use by <image-id>", with the ", including some disabled AMIs." clause absent, even though the only holder is an AMI that DisableImage has just put into state 'disabled' (the same check confirms the AMI is listed as 'disabled' under DescribeImages IncludeDisabled=true and absent from the default listing). The replay records: expected ('InvalidSnapshot.InUse', 'The snapshot <snap-id> is currently in use by <ami-id>, including some disabled AMIs.'), got ('InvalidSnapshot.InUse', 'The snapshot <snap-id> is currently in use by <ami-id>').
Why:      an operator (or cleanup automation) deleting a snapshot is told it is held by an AMI, then looks that AMI up with a default DescribeImages and finds nothing — the clause AWS adds is the only signal that the holder is hidden because it is disabled and must be found with IncludeDisabled or re-enabled/deregistered first. Without it the refusal looks like a stale reference and the caller retries or gives up instead of acting on the disabled AMI.
Fix:      the ec2 crate's DeleteSnapshot handler — the in-use check that builds the InvalidSnapshot.InUse message must append ", including some disabled AMIs." whenever any of the AMIs it found holding the snapshot is in state 'disabled', and keep the existing wording when none is.
Traces:   ec2.disabled-image-leaves-default-listing-and-keeps-its-snapshot.

=== Cause 2 of 2: the m8i-flex.2xlarge per-interface ENA-queue flow reaches no verdict — the check is killed at its 60 s budget ===
Failing check: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.

AWS:      Smithy (com.amazonaws.ec2#AmazonEC2): DescribeInstanceTypes reports InstanceTypeInfo.NetworkInfo.NetworkCards[] of shape NetworkCardInfo, whose members include MaximumEnaQueueCountPerInterface and DefaultEnaQueueCountPerInterface; RunInstances takes NetworkInterfaces[].EnaQueueCount and DescribeInstances reports it back on the interface's Attachment. EC2's ec2Query model declares no per-operation errors, so the refusal itself is recorded behavior only: a RunInstances naming one interface with EnaQueueCount above the type's published per-interface maximum is refused HTTP 400 with code InvalidParameterValue and the sentence "The ENA queue count for an interface on network card <card-index> exceeds the maximum allowed value of <maximum>" — fixed text apart from the network-card index from the request and the published per-interface maximum from the instance-type catalog — and leaves no instance behind; the identical launch AT the maximum is accepted and the attachment reads the value back. Every stage (refusal, launch, describe read-back, terminate-to-terminated) answers inside one short client session.
Emulator: nothing is graded at all — the replay reports "Error: the check timed out: its process outlived its 60s budget and was killed". Neither the over-maximum refusal nor the at-the-maximum launch, attachment read-back or teardown is reached. Hypothesis (neither the model nor the recording says which call held the budget): the only unbounded waits in the flow are the poll for the launched instance to become readable through DescribeInstances and the terminate-to-terminated poll, so one of those states never arrives.
Why:      a client sizing flexible ENA queues on this instance type gets no answer it can act on — an over-provisioned launch may be silently accepted, the applied queue count cannot be read off the attachment, and create-then-poll automation hangs until its own deadline instead of failing fast.
Fix:      the ec2 crate's RunInstances ENA-queue validation, the DescribeInstanceTypes network-card data it reads the per-interface maximum from, and whatever in the launch → DescribeInstances → TerminateInstances path does not reach a terminal, readable state promptly. The open issue 20261223T125832Z-ec2-the-m8i-flex-2xlarge-flexible-ena-queue.md describes this same scenario and the suite report does not mark this check as owned by it, so it is named here rather than relied on; 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md and 20261220T002419Z-ec2-3-net-new-causes-createfleet-s-launch.md own only the sibling type-by-type ENA-queue checks and do not cover this one.
Traces:   ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.

## Evidence
Suite simparity-behavioral-aws-v1: 2344/3271 passed (71.7%); mismatched 726, errored 201. Service ec2: 1472/2004 (73%) with 532 failures, of which exactly two are marked neither "ALREADY FILED" nor "OWNED by" — the two bundled here.

Cause 1 — [mismatch] ec2.disabled-image-leaves-default-listing-and-keeps-its-snapshot
  AssertionError: expected ('InvalidSnapshot.InUse', 'The snapshot snap-00000000000000090 is currently in use by ami-0000001003702d000, including some disabled AMIs.'), got ('InvalidSnapshot.InUse', 'The snapshot snap-00000000000000090 is currently in use by ami-0000001003702d000')
  (the ids above are one run's values and fill the template; the requirement is the fixed text "The snapshot <id> is currently in use by <image-id>, including some disabled AMIs.")
  Expected (AWS): after RegisterImage from a completed snapshot and DisableImage on that AMI — the AMI reads state 'disabled' under DescribeImages(IncludeDisabled=True) and is absent from the default listing (per the DisableImage documentation), DeleteSnapshot on its backing snapshot is refused HTTP 400 InvalidSnapshot.InUse with the message ENDING in ", including some disabled AMIs.", the snapshot stays State 'completed', and EnableImage returns true and restores the AMI to the default listing.
  Actual (emulator): same code, message truncated before the disabled-AMI clause. (The disabled/default-listing stages and the retained snapshot passed; only the message diverged.)

Cause 2 — [mismatch] ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed
  Nothing graded: no assertion was reached.
  Expected (AWS): DescribeInstanceTypes(['m8i-flex.2xlarge']).NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface is the published per-interface maximum; RunInstances with NetworkInterfaces[0].EnaQueueCount above it is refused HTTP 400 InvalidParameterValue "The ENA queue count for an interface on network card <card-index> exceeds the maximum allowed value of <maximum>" and leaves no instance; the same launch at the maximum succeeds and DescribeInstances reports Attachment.EnaQueueCount equal to the launched value; the instance then terminates to 'terminated'. All of it inside one short client session.
  Actual (emulator): the client process was killed at the 60 s budget before any of those answers was graded.

## Steps to Reproduce
Boot the emulator from this checkout and point a boto3 ec2 client at it.

Cause 1 (DeleteSnapshot in-use message):
1. ec2.create_volume in a zone, wait available; ec2.create_snapshot(VolumeId=<vol>) and wait with the snapshot_completed waiter.
2. ec2.register_image(Name=<n>, Architecture='x86_64', VirtualizationType='hvm', RootDeviceName='/dev/xvda', BlockDeviceMappings=[{'DeviceName': '/dev/xvda', 'Ebs': {'SnapshotId': <snap>}}]) and wait with the image_available waiter.
3. ec2.disable_image(ImageId=<ami>) — expect Return true; confirm ec2.describe_images(Owners=['self'], Filters=[{'Name':'name','Values':[<n>]}], IncludeDisabled=True) reports the AMI as 'disabled' and that the same describe WITHOUT IncludeDisabled does not list it.
4. ec2.delete_snapshot(SnapshotId=<snap>) — expect HTTP 400, Error.Code 'InvalidSnapshot.InUse' and Error.Message "The snapshot <snap> is currently in use by <ami>, including some disabled AMIs.". The emulator answers the same code with the message truncated after "<ami>".
5. ec2.describe_snapshots(SnapshotIds=[<snap>]) — expect State 'completed'; ec2.enable_image(ImageId=<ami>) — expect Return true and the AMI back in the default listing.

Cause 2 (m8i-flex.2xlarge ENA queues):
1. ec2.describe_instance_type_offerings(LocationType='availability-zone', Filters=[{'Name':'instance-type','Values':['m8i-flex.2xlarge']}]) and pick a subnet in an offered zone.
2. ec2.describe_instance_types(InstanceTypes=['m8i-flex.2xlarge']) and read NetworkInfo.NetworkCards[0].MaximumEnaQueueCountPerInterface.
3. ec2.run_instances(..., InstanceType='m8i-flex.2xlarge', NetworkInterfaces=[{'DeviceIndex':0,'SubnetId':<subnet>,'Groups':[<sg>],'EnaQueueCount': <maximum>*2}]) — expect InvalidParameterValue "The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of <maximum>" and no instance left behind.
4. Repeat with EnaQueueCount=<maximum> — expect success; poll ec2.describe_instances(InstanceIds=[<id>]) and assert the primary interface's Attachment.EnaQueueCount equals <maximum>.
5. ec2.terminate_instances(InstanceIds=[<id>]) and poll until State.Name == 'terminated'.
Time the whole sequence: against the emulator the client's 60 s session is consumed before anything is graded.

Re-replay ec2.disabled-image-leaves-default-listing-and-keeps-its-snapshot and ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected to confirm the fix.
