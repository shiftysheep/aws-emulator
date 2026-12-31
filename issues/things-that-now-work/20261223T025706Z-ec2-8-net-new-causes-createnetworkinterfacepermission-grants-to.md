Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.create-network-interface-permission ec2.op-contract-delete-network-interface-permission ec2.subnet-cidr-reservation-and-eni-permission ec2.create-store-image-task-unsupported-bucket-region-rejected ec2.create-vpc-api-gateway-v2-exclusion-outside-enum-rejected ec2.ena-queue-counts-over-m6id-12xlarge-limits-rejected ec2.ena-queue-counts-over-m8gn-16xlarge-limits-rejected ec2.m6in-large-attach-above-two-ena-queues-rejected ec2.m8azn-xlarge-running-attach-queue-count-above-four-rejected ec2.m8i-flex-16xlarge-ena-queue-count-over-interface-maximum-rejected ec2.m8i-flex-xlarge-ena-queue-modify-above-two-rejected-on-stopped-instance ec2.nvme-instance-store-guest-device-path-rejected-as-an-ebs-attachment-point ec2.placement-cluster-group-members-read-one-shared-zone-and-their-group-in-guest ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.create-network-interface-permission|_client_error#8|AssertionError|raise AssertionError(f"real AWS rejects this call, but it SUCCEEDED and returned {result!r}")
Issue-Key: ec2.op-contract-delete-network-interface-permission|_error_of#6|AssertionError|raise AssertionError(f"expected a rejection, but the call SUCCEEDED and returned {result!r}")
Issue-Key: ec2.subnet-cidr-reservation-and-eni-permission|run#27|AssertionError|raise AssertionError(
Issue-Key: ec2.create-store-image-task-unsupported-bucket-region-rejected|_error#23|AssertionError|raise AssertionError(f"real AWS rejects this call, but it SUCCEEDED and returned {result!r}")
Issue-Key: ec2.create-vpc-api-gateway-v2-exclusion-outside-enum-rejected|run#7|AssertionError|assert message == expected, f"refusal message was {message!r}, expected {expected!r}"
Issue-Key: ec2.ena-queue-counts-over-m6id-12xlarge-limits-rejected|_refusal#36|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ec2.ena-queue-counts-over-m8gn-16xlarge-limits-rejected|_refusal#38|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ec2.m6in-large-attach-above-two-ena-queues-rejected|run#32|AssertionError|assert got == want, f"attaching with {odd} ENA queues answered {got!r}, expected {want!r}"
Issue-Key: ec2.m8azn-xlarge-running-attach-queue-count-above-four-rejected|run#19|AssertionError|assert got == ("InvalidParameterValue", "The ENA queue count specified must be a power of 2"), (
Issue-Key: ec2.m8i-flex-16xlarge-ena-queue-count-over-interface-maximum-rejected|run#25|AssertionError|assert got == ("InvalidParameterValue", "The ENA queue count specified must be a power of 2"), (
Issue-Key: ec2.m8i-flex-xlarge-ena-queue-modify-above-two-rejected-on-stopped-instance|run#30|AssertionError|assert odd == ("InvalidParameterValue", _NOT_POWER_MSG), f"modify to {_MAX + 1} ENA queues gave {odd!r}"
Issue-Key: ec2.nvme-instance-store-guest-device-path-rejected-as-an-ebs-attachment-point|run#44|AssertionError|assert mapping_grown[ess["SERIAL"]] == ess["NAME"], (
Issue-Key: ec2.placement-cluster-group-members-read-one-shared-zone-and-their-group-in-guest|run#51|AssertionError|assert all(v > 0.0 for v in peer_mins + outsider_mins), (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 36778dbba30cfce6841bbf5af1a07c74c5567ac9

# ec2 — 8 net-new causes: CreateNetworkInterfacePermission grants to any account, CreateStoreImageTask accepts a cross-Region bucket, the ApiGatewayV2Exclusion refusal is reworded, ENA queue card-pool and power-of-two validation, instance-store device renumbering, zero-valued guest RTT, and an m8i-flex.2xlarge flow that never settles

> _Note: this issue was identified against the code base at commit `36778dbba30cfce6841bbf5af1a07c74c5567ac9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNetworkInterfacePermission

## Description
Eight distinct root causes in the EC2 emulator, all grounded in failing behavioural checks listed under `### ec2`. A fixer must close all eight before submitting.

Cause 1 of 8: CreateNetworkInterfacePermission grants a cross-account ENI permission to any account id.
AWS: Smithy — `CreateNetworkInterfacePermission` takes `NetworkInterfaceId` (required), `AwsAccountId`, `AwsService` and `Permission` (`InterfacePermissionType`), and declares no modeled errors (ec2Query), so the grantee check is enforced only at runtime. Recorded refusal: HTTP 400, error code `OperationNotPermitted`, message `The account <grantee account id> is not permitted to receive cross account permissions.` Fixed text: `The account ` … ` is not permitted to receive cross account permissions.`; the only variable part is the `AwsAccountId` copied from the request. AWS records no grant for the refused call, so DescribeNetworkInterfacePermissions filtered on the interface answers an empty list. The recording also shows the same operation answering `InvalidNetworkInterfaceID.NotFound` / `The interface ID '<eni id>' does not exist` for an unknown interface.
Emulator: answers HTTP 200 and mints a permission — e.g. `{'InterfacePermission': {'NetworkInterfacePermissionId': 'eni-perm-...', 'NetworkInterfaceId': 'eni-...', 'AwsAccountId': '111122223333', 'Permission': 'INSTANCE-ATTACH', 'PermissionState': {'State': 'GRANTED'}}}` — for a grantee account that is not enabled for cross-account ENI permissions, with both `INSTANCE-ATTACH` and `EIP-ASSOCIATE`.
Why: a client that treats a 200 from this call as "the grantee may now attach this ENI" is wrong, and a client testing that an unapproved account cannot be granted access sees the grant succeed — the emulator reports a cross-account sharing posture the real account does not have.
Fix: `services/service-com-amazonaws-ec2-amazonec2/src/ops/create_network_interface_permission.rs` — validate the grantee before recording anything, and refuse with `OperationNotPermitted` and the message above, leaving no permission in state.
Traces: ec2.create-network-interface-permission; ec2.op-contract-delete-network-interface-permission; ec2.subnet-cidr-reservation-and-eni-permission.

Cause 2 of 8: CreateStoreImageTask accepts a bucket in another Region.
AWS: Smithy — `CreateStoreImageTask` takes `ImageId` and `Bucket` (both required) and declares no modeled errors, so the bucket's Region is checked at runtime. AWS resolves the bucket through S3 and surfaces S3's redirect as its own refusal: HTTP 400, error code `InvalidRequest`, message beginning `The bucket is in this region: <bucket region>. Please use this region to retry the request (Service: Amazon S3; Status Code: 301; Error Code: PermanentRedirect; Request ID: ` and ending `; Proxy: null)`. The fixed text is that whole template; the variable parts are the bucket's Region (from the bucket, not the request) and the embedded S3 request/extended ids, which differ per call. No store-image task is recorded and no object lands in either bucket.
Emulator: answers HTTP 200 with `{'ObjectKey': '<ami id>.bin'}`, accepting a bucket created in a different Region than the request.
Why: a client that relies on EC2 refusing a cross-Region destination gets a task it believes is storing the AMI; the object never arrives where the caller can read it in that Region, and the misconfiguration is only discovered much later.
Fix: `services/service-com-amazonaws-ec2-amazonec2/src/ops/create_store_image_task.rs` — resolve the bucket's Region before recording the task and refuse as above, recording no task.
Traces: ec2.create-store-image-task-unsupported-bucket-region-rejected.

Cause 3 of 8: the CreateVpc ApiGatewayV2Exclusion refusal message is emulator-authored.
AWS: Smithy — `CreateVpc.VpcEncryptionControl` carries `ApiGatewayV2Exclusion`, and CreateVpc declares no modeled errors, so the enum refusal is a runtime one. AWS refuses a value outside the two accepted ones with HTTP 400, error code `InvalidParameterValue` and the message `Exclusions must be one of: [enable, disable]` — the whole message is fixed text for this error class; it names neither the offending value nor the member. No VPC is created.
Emulator: answers the right code `InvalidParameterValue` but the message `Value (on) for parameter apiGatewayV2Exclusion is invalid. Valid values are enable, disable` — a generic enum-refusal template that echoes the rejected value and the member name and drops AWS's wording.
Why: a client matching the documented refusal text, or an SDK/CloudFormation handler that propagates the message as its failure reason, does not recognise the refusal even though the code matches. The message is part of the error contract.
Fix: the CreateVpc handler's `VpcEncryptionControl` validation (`services/service-com-amazonaws-ec2-amazonec2/src/ops/create_vpc.rs`) — emit this error class's own fixed message rather than the shared enum-refusal formatter.
Traces: ec2.create-vpc-api-gateway-v2-exclusion-outside-enum-rejected.

Cause 4 of 8: AttachNetworkInterface never enforces the per-network-card ENA queue pool.
AWS: Smithy — `AttachNetworkInterface.EnaQueueCount` is a plain integer with no range trait and the operation declares no modeled errors, so the ceiling is a runtime one taken from the instance type's published `NetworkInfo.NetworkCards[i].MaximumEnaQueueCount`. When an attach would push the sum of EnaQueueCounts of all interfaces on a network card above that pool, AWS refuses with HTTP 400, error code `InvalidParameterValue`, message `The sum of ENA queue counts for all interfaces on network card <card index> exceeds the maximum allowed value of <card pool>`. Fixed text: `The sum of ENA queue counts for all interfaces on network card ` … ` exceeds the maximum allowed value of `; variable parts are the card index and the pool published for the instance type. The refusal is effect-free: the interface stays `available` with no `Attachment`, and the existing attachments' queue counts are unchanged.
Emulator: accepts the attach with HTTP 200 (`{'AttachmentId': 'eni-attach-...', 'NetworkCardIndex': 0}`) even though the card is already at its pool, so the card's total exceeds the published maximum. Reproduced on two instance types with different published pools (m6id.12xlarge, pool 120; m8gn.16xlarge), so this is a missing check rather than a wrong constant. The per-interface maximum on the same path *is* enforced in the same run, which is why only the pool assertion fails.
Why: a client sizing interfaces against `MaximumEnaQueueCount` gets no refusal for an over-provisioned card and believes an attachment AWS rejects has succeeded; the instance then describes a queue allocation that cannot exist.
Fix: `services/service-com-amazonaws-ec2-amazonec2/src/ops/attach_network_interface.rs` — sum the EnaQueueCounts already attached on the target network card, add the requested one, and refuse against the type's `MaximumEnaQueueCount` with the message above, recording no attachment.
Traces: ec2.ena-queue-counts-over-m6id-12xlarge-limits-rejected; ec2.ena-queue-counts-over-m8gn-16xlarge-limits-rejected.

Cause 5 of 8: the ENA queue power-of-two rule is evaluated after the per-interface maximum, so the wrong refusal is returned.
AWS: recorded behavior only — neither AttachNetworkInterface nor ModifyNetworkInterfaceAttribute declares modeled errors. For an `EnaQueueCount` that is both not a power of two and above the per-interface maximum, AWS answers the power-of-two refusal first: HTTP 400, error code `InvalidParameterValue`, message `The ENA queue count specified must be a power of 2` — the whole message is fixed text, with no variable part. The maximum-exceeded message (`The ENA queue count for an interface on network card <card index> exceeds the maximum allowed value of <max>`) is reserved for counts that *are* powers of two but too large.
Emulator: answers the right code with the maximum-exceeded message instead, e.g. for 3 queues where the per-interface maximum is 2, for 5 where it is 4, for 33 where it is 32, and for 3 on a modify where it is 2. The two validations exist but run in the wrong order.
Why: a client that distinguishes "round this value down to a power of two" from "this instance type cannot carry this many queues" is told the wrong thing and takes the wrong corrective action; a client matching the message does not recognise the refusal at all.
Fix: the shared ENA-queue-count validation used by `attach_network_interface.rs` and `modify_network_interface_attribute.rs` — check the power-of-two rule before the per-interface maximum, on both the attach and the modify path, at launch, while running and while stopped.
Traces: ec2.m6in-large-attach-above-two-ena-queues-rejected; ec2.m8azn-xlarge-running-attach-queue-count-above-four-rejected; ec2.m8i-flex-16xlarge-ena-queue-count-over-interface-maximum-rejected; ec2.m8i-flex-xlarge-ena-queue-modify-above-two-rejected-on-stopped-instance.

Cause 6 of 8: attaching an EBS volume renumbers the guest's NVMe instance-store device.
AWS: recorded behavior only — the model says nothing about guest device nodes. The recording shows that an instance-store NVMe namespace keeps the same guest device node for the life of the instance, identified by its NVMe serial (`AWS<hex>`): attaching an EBS volume to the instance adds a new NVMe device and never moves the instance store's existing one.
Emulator: the instance store's device node moves when an EBS volume is attached — the namespace with serial `AWS9A55B777647458A00` is `nvme1n1` before the attach and `nvme2n1` after it, i.e. the attached EBS volume is inserted ahead of the instance store in the guest's enumeration.
Why: a guest that pins its scratch filesystem to the instance-store device node it discovered at boot (fstab, a systemd mount unit, or a provisioning script) loses or mis-mounts that device as soon as any EBS volume is attached — the serial-to-node mapping a client is entitled to treat as stable is not.
Fix: the guest block-device enumeration in the instance data plane — assign NVMe device nodes so that an existing namespace keeps its node across a later attachment, rather than re-deriving the whole ordering on each attach.
Traces: ec2.nvme-instance-store-guest-device-path-rejected-as-an-ebs-attachment-point.

Cause 7 of 8: in-guest ICMP round trips always report a minimum and average of 0.000 ms.
AWS: recorded behavior only — the model says nothing about guest networking. The recording shows that a guest pinging another instance in the same VPC reports a positive minimum round-trip time on every round, both to a placement-group peer and to an ungrouped instance.
Emulator: every ping round reports success with no loss but `min` and `avg` of `0.000` — six rounds in a row across both targets. The reachability answer is right; the measured latency is identically zero, so no round trip is actually timed.
Why: a client that uses the guest's own measurements to tell a cluster-placement peer from an ordinary instance (the whole point of a cluster placement group) cannot: every target looks identical and infinitely fast. Any guest workload that reads ping output as a latency signal gets a value that cannot occur on real hardware.
Fix: the guest ICMP/ping data path — carry and report a real elapsed round-trip time rather than a zero.
Traces: ec2.placement-cluster-group-members-read-one-shared-zone-and-their-group-in-guest.

Cause 8 of 8: the m8i-flex.2xlarge ENA-queue refusal flow still never settles.
AWS: recorded behavior only — the flow is the same per-interface-maximum refusal flow as cause 5, on instance type m8i-flex.2xlarge, built only from describes, a launch and refusal calls that AWS answers promptly; sibling checks of this family complete inside the same budget.
Emulator: the check reaches no assertion at all — `the check timed out: its process outlived its 60s budget and was killed`, so some call or state transition in the m8i-flex.2xlarge path never returns or never reaches a terminal state. Hypothesis: a poll in the launch/describe path for this instance type never converges.
Why: a client exercising this instance type hangs instead of getting either a launch or a refusal, and no part of the ENA-queue contract for it is observable.
Fix: whichever EC2 handler in the m8i-flex.2xlarge launch/describe path does not settle — identify it from the hang and make it answer or refuse.
Traces: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected. REOPENS in effect: the open issue 20261221T061940Z-ec2-4-net-new-causes-invalidparameterdependency-message-brackets.md lists this same check id under its Cause 3, but it does not carry this check's replay key and the suite does not report it as owned, so the hang is still outstanding and is restated here rather than left unrun.

Related open issues that do NOT cover these causes (named so a fixer does not close them twice): 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md and 20261219T224535Z-ec2-3-causes-runinstances-ignores-the-published-m8a.md cover other members of the ENA-queue family but carry none of the replay keys above; 20261216T234432Z-ebs-ec2-s3-5-net-new-causes-createstoreimagetask.md and 20261217T035410Z-ec2-s3-ec2-7-net-new-causes-in-the-s3.md are filed under other service tokens (ebs__ec2__s3, ec2__s3) and do not cover the cross-Region bucket refusal of cause 2.

## Evidence
Cause 1 — CreateNetworkInterfacePermission to an unapproved account.
  expected: ('OperationNotPermitted', 'The account 111122223333 is not permitted to receive cross account permissions.'), and DescribeNetworkInterfacePermissions on the ENI == []
  got (ec2.create-network-interface-permission, Permission='INSTANCE-ATTACH'):
    AssertionError: real AWS rejects this call, but it SUCCEEDED and returned {'InterfacePermission': {'NetworkInterfacePermissionId': 'eni-perm-000000000000000b3', 'NetworkInterfaceId': 'eni-000000000000000b2', 'AwsAccountId': '111122223333', 'Permission': 'INSTANCE-ATTACH', 'PermissionState': {'State': 'GRANTED'}}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  got (ec2.op-contract-delete-network-interface-permission, Permission='EIP-ASSOCIATE'):
    AssertionError: expected a rejection, but the call SUCCEEDED and returned {'InterfacePermission': {... 'Permission': 'EIP-ASSOCIATE', 'PermissionState': {'State': 'GRANTED'}}, ...}
  got (ec2.subnet-cidr-reservation-and-eni-permission):
    AssertionError: expected the grant to an unauthorized account to be refused, but it SUCCEEDED and returned {'InterfacePermission': {'NetworkInterfacePermissionId': 'eni-perm-000000000000000ad', ...}}

Cause 2 — CreateStoreImageTask(ImageId=<ami>, Bucket=<bucket created in another region>).
  expected: ('InvalidRequest', message startswith 'The bucket is in this region: <other region>. Please use this region to retry the request (Service: Amazon S3; Status Code: 301; Error Code: PermanentRedirect; Request ID: ' and endswith '; Proxy: null)'), plus DescribeStoreImageTasks(ImageIds=[<ami>]) == [] and no object in the bucket
  got: AssertionError: real AWS rejects this call, but it SUCCEEDED and returned {'ObjectKey': 'ami-0000001003702d000.bin', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

Cause 3 — CreateVpc(VpcEncryptionControl={'Mode':'monitor','ApiGatewayV2Exclusion':'on'}).
  expected: ('InvalidParameterValue', 'Exclusions must be one of: [enable, disable]')
  got:      ('InvalidParameterValue', 'Value (on) for parameter apiGatewayV2Exclusion is invalid. Valid values are enable, disable')

Cause 4 — AttachNetworkInterface(EnaQueueCount=1) onto a network card already at its published pool.
  expected: ('InvalidParameterValue', 'The sum of ENA queue counts for all interfaces on network card 0 exceeds the maximum allowed value of <pool>'), interface stays 'available' with no Attachment
  got (m6id.12xlarge, pool 120): AssertionError: expected a refusal, but the call succeeded: {'AttachmentId': 'eni-attach-000000000000000b2', 'NetworkCardIndex': 0, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  got (m8gn.16xlarge):           AssertionError: expected a refusal, but the call succeeded: {'AttachmentId': 'eni-attach-000000000000000b6', 'NetworkCardIndex': 0, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

Cause 5 — a non-power-of-two EnaQueueCount that is also over the per-interface maximum.
  expected in every case: ('InvalidParameterValue', 'The ENA queue count specified must be a power of 2')
  m6in.large, attach with 3:                     got ('InvalidParameterValue', 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 2')
  m8azn.xlarge, running attach with 5:           got ('InvalidParameterValue', 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 4')
  m8i-flex.16xlarge, 33 queues:                  got ('InvalidParameterValue', 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 32')
  m8i-flex.xlarge, modify to 3 while stopped:    got ('InvalidParameterValue', 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 2')

Cause 6 — instance-store NVMe node across an EBS attach.
  AssertionError: attaching an EBS volume must not move the instance store: serial 'AWS9A55B777647458A00' was 'nvme1n1' and is now 'nvme2n1'

Cause 7 — in-guest ping minima.
  AssertionError: every ping round must report a positive minimum round trip measured in the guest on i-..., to its group peer i-... and to the ungrouped i-..., but the minima were peer=[0.0, 0.0, 0.0] outsider=[0.0, 0.0, 0.0] ([{'target': 'peer', 'ok': '1', 'loss': '0', 'min': '0.000', 'avg': '0.000'}, {'target': 'outsider', 'ok': '1', 'loss': '0', 'min': '0.000', 'avg': '0.000'}, ... six rounds, all zero])

Cause 8 — m8i-flex.2xlarge ENA-queue flow.
  Error: the check timed out: its process outlived its 60s budget and was killed (no assertion reached)

## Steps to Reproduce
Replay the behavioral suite and re-run the 14 check ids in trace_ids.

Cause 1: CreateNetworkInterface in a subnet, then CreateNetworkInterfacePermission(NetworkInterfaceId=<eni>, AwsAccountId='111122223333', Permission='INSTANCE-ATTACH') — expect OperationNotPermitted 'The account 111122223333 is not permitted to receive cross account permissions.'; observe HTTP 200 and a GRANTED permission. Repeat with Permission='EIP-ASSOCIATE'. Then DescribeNetworkInterfacePermissions filtered on network-interface-permission.network-interface-id=<eni> and observe the leaked grant. Control that still behaves: the same call with NetworkInterfaceId='eni-00000000000000000' answers InvalidNetworkInterfaceID.NotFound.

Cause 2: build a snapshot via the EBS direct APIs, RegisterImage over it, create one bucket in the request Region and one in another Region, then CreateStoreImageTask(ImageId=<ami>, Bucket=<other-region bucket>) — expect InvalidRequest with the PermanentRedirect-wrapped message; observe HTTP 200 and an ObjectKey. Then DescribeStoreImageTasks(ImageIds=[<ami>]) and ListObjectsV2 on both buckets.

Cause 3: CreateVpc(CidrBlock='10.42.0.0/16', VpcEncryptionControl={'Mode':'monitor','ApiGatewayV2Exclusion':'on'}) and read Error.Code and Error.Message.

Cause 4: launch a small instance, stop it, ModifyInstanceAttribute to m6id.12xlarge (per-interface 32, card pool 120); ModifyNetworkInterfaceAttribute to set the primary to 32 queues; AttachNetworkInterface a second ENI with EnaQueueCount = pool - 32 = 88; then AttachNetworkInterface a third ENI with EnaQueueCount=1 — expect the card-pool refusal, observe HTTP 200. Repeat on m8gn.16xlarge.

Cause 5: on m6in.large (per-interface max 2) AttachNetworkInterface with EnaQueueCount=3; on m8azn.xlarge (max 4) attach with 5 while running; on m8i-flex.16xlarge (max 32) use 33; on m8i-flex.xlarge (max 2) ModifyNetworkInterfaceAttribute to 3 while stopped. Each must answer 'The ENA queue count specified must be a power of 2'.

Cause 6: launch an instance type with an NVMe instance store, record the guest's serial-to-device-node mapping (lsblk), AttachVolume an EBS volume, and re-read the mapping — the instance store's node must not change.

Cause 7: create a cluster placement group, launch two members plus one ungrouped instance in the same subnet, and run three ping rounds from one member to its peer and to the outsider, reading min/avg from the guest's ping output.

Cause 8: run the m8i-flex.2xlarge per-interface-maximum flow and observe that it never completes within the 60 s budget.
