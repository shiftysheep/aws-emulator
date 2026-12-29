Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.create-fleet-instant-instances-entry-names-the-template-and-override-it-launched ec2.create-fleet-minimal-request-defaults-to-maintain-and-fulfils-capacity ec2.create-fleet-members-read-back-from-describe-fleets ec2.describe-fleets-single-item-pages-hold-each-own-fleet-once ec2.create-fleet-default-version-follows-the-default-pointer
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.create-fleet-instant-instances-entry-names-the-template-and-override-it-launched|run#43|AssertionError|assert pairs.get("aws:ec2launchtemplate:id") == lt_id, "the instance does not carry its launch template id tag"
Issue-Key: ec2.create-fleet-minimal-request-defaults-to-maintain-and-fulfils-capacity|run#26|AssertionError|assert set(mine) == {launched_id}, (
Issue-Key: ec2.create-fleet-members-read-back-from-describe-fleets|run#30|AssertionError|assert fleet.get("TargetCapacitySpecification") == capacity, (
Issue-Key: ec2|DescribeFleets|InvalidParameterValue
Issue-Key: ec2.create-fleet-default-version-follows-the-default-pointer|run#24|AssertionError|assert seen == (_FIRST_TYPE, "1"), f"$Default with default 1 launched (type, version tag) {seen!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# EC2 fleets: launched instances carry no fleet/launch-template system tags, DescribeFleets loses TargetCapacitySpecification and rejects a tag filter (5 causes)

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFleet

## Description
Five net-new root causes in the ec2 service, all on the CreateFleet/DescribeFleets surface.

Cause 1 of 5: an instance launched by a fleet carries no 'aws:ec2:fleet-id' system tag.
AWS: recorded behavior only — EC2 tags every instance a fleet launches with aws:ec2:fleet-id=<fleet-id> (the FleetId the CreateFleet response returned).
Emulator: the instance's tag set is {} ('the instance should carry aws:ec2:fleet-id=<fleet-id>; its tags are {}').
Why: a client that finds a fleet's instances by the aws:ec2:fleet-id tag (the documented way) finds none, so scale-in, cost attribution and cleanup all miss every instance.
Fix: the CreateFleet handler's instance-launch path (system-tag application) and the instance state it writes.
Traces: ec2.create-fleet-instant-tagged-delete-terminates is OWNED elsewhere; grounded here by ec2.create-fleet-instant-instances-entry-names-the-template-and-override-it-launched, which reports 'the instance does not carry its launch template id tag'.

Cause 2 of 5: a fleet's instances do not carry the launch template's own TagSpecifications.
AWS: recorded behavior only — instances launched from a launch template inherit the template's instance TagSpecifications.
Emulator: 'instances carrying the template's tag are [], expected only the fleet's one'.
Why: tag-based discovery and policy (cost allocation, tag-condition IAM) see untagged instances.
Fix: the CreateFleet launch path, which must merge the template's TagSpecifications into the instances it creates.
Traces: ec2.create-fleet-minimal-request-defaults-to-maintain-and-fulfils-capacity.

Cause 3 of 5: DescribeFleets returns a zeroed TargetCapacitySpecification.
AWS: Smithy: CreateFleetRequest.TargetCapacitySpecification is required and DescribeFleets echoes it (TotalTargetCapacity, OnDemandTargetCapacity, SpotTargetCapacity, DefaultTargetCapacityType, TargetCapacityUnitType); the recording reads back the capacities the request asked for.
Emulator: reads back {'TotalTargetCapacity': 0, 'OnDemandTargetCapacity': 0, 'SpotTargetCapacity': 0, 'DefaultTargetCapacityType': 'spot', 'TargetCapacityUnitType': 'units'} — the requested capacity is lost.
Why: a client reconciling desired against actual capacity sees 0 and either scales wrongly or treats the fleet as empty.
Fix: the fleet state written by CreateFleet and the DescribeFleets serializer.
Traces: ec2.create-fleet-members-read-back-from-describe-fleets.

Cause 4 of 5: DescribeFleets refuses a 'tag:<key>' filter.
AWS: recorded behavior only — DescribeFleets supports tag filters; the recording pages fleets with Filters=[{'Name': 'tag:<key>', ...}].
Emulator: code InvalidParameterValue, message "The filter 'tag:<key>' is invalid" (HTTP 400) — the call never returns a page.
Why: every client that lists its own fleets by tag is refused outright.
Fix: the DescribeFleets handler's filter table (tag filters).
Traces: ec2.describe-fleets-single-item-pages-hold-each-own-fleet-once.

Cause 5 of 5: a fleet whose launch template version is the '$Default' alias launches the wrong version.
AWS: recorded behavior only — $Default resolves to the template's current default version, so the instance runs that version's instance type and tags.
Emulator: '$Default with default 1 launched (type, version tag) ('t3.micro', None)' — the version-identifying tag is absent and the default pointer is not followed.
Why: moving a template's default version does not change what the fleet launches, so a client's rollout through $Default is silently a no-op.
Fix: the CreateFleet handler's launch-template version resolution.
Traces: ec2.create-fleet-default-version-follows-the-default-pointer.

## Evidence
Replayed assertions:
- "the instance does not carry its launch template id tag" (ec2.create-fleet-instant-instances-entry-names-the-template-and-override-it-launched)
- "instances carrying the template's tag are [], expected only the fleet's one" (ec2.create-fleet-minimal-request-defaults-to-maintain-and-fulfils-capacity)
- "TargetCapacitySpecification read back as {'TotalTargetCapacity': 0, 'OnDemandTargetCapacity': 0, 'SpotTargetCapacity': 0, 'DefaultTargetCapacityType': 'spot', 'TargetCapacityUnitType': 'units'}" (ec2.create-fleet-members-read-back-from-describe-fleets)
- "botocore.exceptions.ClientError: An error occurred (InvalidParameterValue) when calling the DescribeFleets operation: The filter 'tag:sim2real' is invalid" (ec2.describe-fleets-single-item-pages-hold-each-own-fleet-once)
- "$Default with default 1 launched (type, version tag) ('t3.micro', None)" (ec2.create-fleet-default-version-follows-the-default-pointer)

## Steps to Reproduce
1. CreateLaunchTemplate with instance TagSpecifications and two versions; CreateFleet(Type='instant', TargetCapacitySpecification={'TotalTargetCapacity':1,'DefaultTargetCapacityType':'on-demand'}).
2. DescribeInstances on the returned InstanceIds and read Tags — no aws:ec2:fleet-id, no launch-template id tag and none of the template's own tags.
3. DescribeFleets(FleetIds=[fleet]) and read TargetCapacitySpecification — all capacities are 0.
4. DescribeFleets(Filters=[{'Name':'tag:<key>','Values':[v]}]) — refused with InvalidParameterValue "The filter 'tag:<key>' is invalid".
5. ModifyLaunchTemplate to move DefaultVersion, then CreateFleet with Version='$Default' — the launched instance does not match the new default version.
