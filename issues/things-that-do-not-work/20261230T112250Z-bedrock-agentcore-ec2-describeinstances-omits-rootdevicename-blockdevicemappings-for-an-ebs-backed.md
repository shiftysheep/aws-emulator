Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__ec2.session-volume-kept-across-idle-instance-stop-and-reattached-on-resume
Issue-Key: bedrock-agentcore__ec2.session-volume-kept-across-idle-instance-stop-and-reattached-on-resume|run#21|AssertionError|assert len(roots) == 1, f"the instance lists {len(roots)} root volumes"
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.ec2#AmazonEC2
Issue-Commit: 8def36eb7502d5e8969b0df4f5b1f4c7822f90ed

# DescribeInstances omits RootDeviceName/BlockDeviceMappings for an EBS-backed AgentCore-managed session instance, so its root volume cannot be identified

> _Note: this issue was identified against the code base at commit `8def36eb7502d5e8969b0df4f5b1f4c7822f90ed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstances

## Description
Cause 1 of 1: an AgentCore capacity-provider instance returned by DescribeInstances (with IncludeManagedResources=true) reports no root device, so a caller cannot tell the instance's own root EBS volume apart from the provider volumes attached to it.

AWS: an EBS-backed instance returned by DescribeInstances carries both the root device's name and a block device mapping entry for it. Smithy (com.amazonaws.ec2): Instance.RootDeviceName (String, xmlName rootDeviceName) "The device name of the root device volume (for example, /dev/sda1)"; Instance.RootDeviceType (DeviceType) "The root device type used by the AMI"; Instance.BlockDeviceMappings (InstanceBlockDeviceMappingList, xmlName blockDeviceMapping) "Any block device mapping entries for the instance", whose InstanceBlockDeviceMapping carries DeviceName plus Ebs -> EbsInstanceBlockDevice{VolumeId, Status, AttachTime, DeleteOnTermination}. For an EBS-backed instance the mapping therefore contains at least one entry whose DeviceName equals the instance's RootDeviceName and whose Ebs.VolumeId names the root volume. The device name itself is whatever the launching AMI declares — it is not a fixed literal — but the invariant is that RootDeviceName is non-empty and matches exactly one BlockDeviceMappings entry that carries an Ebs.VolumeId.

Emulator: for the running instance the AgentCore capacity provider launched for a runtime session, the set of volume ids reachable through {m.Ebs.VolumeId for m in Instance.BlockDeviceMappings if m.DeviceName == Instance.RootDeviceName} is EMPTY — the replay fails with `AssertionError: the instance lists 0 root volumes`. Either RootDeviceName is absent/empty, or BlockDeviceMappings is absent/empty, or no mapping entry's DeviceName matches RootDeviceName; in every case no root volume is attributable to the instance. The instance itself is served correctly in other respects (its id matches i-[0-9a-f]{8,17} and its state reaches running), so this is a response-representation gap on the instance, not a provisioning failure.

Why: a client cannot separate an instance's root volume from its data volumes. Every workflow that enumerates DescribeVolumes for a capacity provider and then excludes the instance's root volume — exactly what the AgentCore session-volume lifecycle requires in order to find the session's provider volume, confirm it is in-use on the session's instance, and confirm it is detached-and-kept after the instance terminates — sees the root volume mixed in with the data volumes and draws the wrong conclusion. The same gap breaks any generic EC2 client that reads RootDeviceName/RootDeviceType to decide whether an instance is EBS-backed, or reads Ebs.DeleteOnTermination on the root mapping before terminating.

Fix: the DescribeInstances response serializer / instance state for managed (capacity-provider-launched) instances — the instance record must carry RootDeviceName and RootDeviceType from the AMI it was launched with, and BlockDeviceMappings must include an entry for that root device whose Ebs sub-structure names the root volume (VolumeId, Status, AttachTime, DeleteOnTermination). The root volume must also be the one the provider tags, since the check relies on the provider tag filter returning it.

Related but NOT covering this: open issue 20261229T191450Z-bedrock-agentcore-ec2-3-causes-a-session-volume.md lists this same check id under its Cause 1, but its replay key is pinned to the earlier `assert first["mounted"] is True and first["note"] == text` assertion (the agent could not write to the mount at all). The agent now mounts and writes successfully and the check advances past that assertion; it now fails later, at the root-volume enumeration, which that issue does not describe. This is the net-new cause behind it.

Traces: bedrock-agentcore__ec2.session-volume-kept-across-idle-instance-stop-and-reattached-on-resume (run.py line 462 -> check line 130).

## Evidence
Expected (AWS): DescribeInstances(IncludeManagedResources=true) on the session's running instance returns Instance.RootDeviceName set to the launching AMI's root device name and Instance.BlockDeviceMappings containing exactly one entry whose DeviceName equals that name and whose Ebs.VolumeId is the instance's root EBS volume id (vol-[0-9a-f]{8,17}), letting a caller compute exactly one root volume id for the instance.

Actual (emulator): that computation yields the empty set.
  File "check_bedrock_agentcore__ec2_session_volume_kept_across_idle_instance_stop_and_reattached_on_resume.py", line 130, in run
    assert len(roots) == 1, f"the instance lists {len(roots)} root volumes"
  AssertionError: the instance lists 0 root volumes

The helper that produced the empty set:
    def _root_ids(instance):
        root = instance.get("RootDeviceName")
        return {m["Ebs"]["VolumeId"] for m in instance.get("BlockDeviceMappings", []) if m["DeviceName"] == root and "Ebs" in m}

The steps before it all passed: the capacity provider reached READY, the agent runtime reached READY, the first InvokeAgentRuntime answered with mounted=True and the note it wrote, and the describe-instances filter on tag:bedrock-agentcore:capacity-provider-id returned exactly one non-terminated instance with a well-formed i-... id. Only the root-device representation on that instance is missing.

Smithy citation: com.amazonaws.ec2#Instance members RootDeviceName, RootDeviceType, BlockDeviceMappings -> InstanceBlockDeviceMappingList -> InstanceBlockDeviceMapping{DeviceName, Ebs} -> EbsInstanceBlockDevice{VolumeId, Status, AttachTime, DeleteOnTermination, ...}.

## Steps to Reproduce
1. Create a VPC, a subnet in a zone offering m5.large, an S3 gateway endpoint and a security group.
2. Upload an HTTP agent zip to S3 and create the operator and execution IAM roles.
3. CreateCapacityProvider with ec2Configuration.volumes = [{ebsConfiguration: {name: "workspace", sizeGiB: 1}}] and wait for status READY.
4. CreateAgentRuntime against that provider with filesystemConfigurations = [{capacityProviderVolume: {volumeName: "workspace", mountPath: "/mnt/workspace"}}] and wait for READY.
5. InvokeAgentRuntime once with a new runtimeSessionId so the provider launches a session instance.
6. Call DescribeInstances with Filters=[{Name: "tag:bedrock-agentcore:capacity-provider-id", Values: [<capacityProviderId>]}] and IncludeManagedResources=true, and take the one non-terminated instance.
7. Read Instance.RootDeviceName and Instance.BlockDeviceMappings on it and compute the volume ids of the mapping entries whose DeviceName equals RootDeviceName. AWS yields exactly one volume id; the emulator yields none.
