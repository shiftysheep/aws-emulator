Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: deadline__ec2.persistent-volume-throughput-above-a-quarter-of-iops-rejected-as-for-an-ebs-gp3-volume
Issue-Key: deadline__ec2.persistent-volume-throughput-above-a-quarter-of-iops-rejected-as-for-an-ebs-gp3-volume|_refusal#13|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline com.amazonaws.ec2#AmazonEC2
Issue-Commit: e2e201b53a6b34437484373e0bef44ff2a2a8349

# deadline__ec2: EC2 CreateVolume accepts a gp3 volume whose Throughput exceeds a quarter of its Iops instead of refusing it with InvalidParameterValue

> _Note: this issue was identified against the code base at commit `e2e201b53a6b34437484373e0bef44ff2a2a8349`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVolume

## Description
One cause (Cause 1 of 1): EC2 CreateVolume performs no throughput-per-IOPS validation for gp3, so a volume AWS refuses is created and returned in state 'creating'.

AWS: Smithy: CreateVolume's Iops and Throughput are plain integers with no @range and the operation declares no modeled errors, so the rule is recorded behavior only: a gp3 volume may be provisioned with at most 0.25 MiB/s of throughput per provisioned IOPS. A request above that bound is refused HTTP 400 with Code 'InvalidParameterValue' and Message "Throughput (MiBps) to iops ratio of <ratio> is too high; maximum is 0.250000 MiBps per iops" — fixed text "Throughput (MiBps) to iops ratio of ", " is too high; maximum is ", " MiBps per iops"; the variable parts are the ratio computed from the request's Throughput/Iops and the service maximum, both formatted to six decimal places — and NO volume is created. The same request at exactly a quarter of the IOPS is accepted and reads back with that Iops/Throughput pair.
Emulator: the over-ratio CreateVolume answers HTTP 200 and mints the volume: {'VolumeType': 'gp3', 'Iops': 3000, 'Throughput': 751, 'Size': 1, 'State': 'creating', 'VolumeId': 'vol-<id>', ...} — no Response error element at all.
Why: the whole point of this check is that a Deadline Cloud fleet's persistent volume takes gp3's bound, so a client validating a storage configuration against EC2 before (or instead of) CreateFleet gets a volume AWS would never provision, and the refusal path it is testing never runs. The check never reaches its Deadline Cloud assertions because this EC2 call succeeds first, so the CreateFleet side of the same rule is still unverified.
Fix: CreateVolume's request validation in the ec2 crate's volume ops (services/service-com-amazonaws-ec2-amazonec2/src/ops/create_volume.rs) — compute Throughput/Iops for gp3 and refuse with InvalidParameterValue and the message above before any volume is written to state.
Note: the OPEN wire issue 20261127T205235Z-ec2-accepts-invalid-volume-snapshot-cidr-attribute-and names this same CreateVolume ratio rule as its Cause 1 (and ModifyVolume as Cause 2) from the wire corpus; the behavioral replay does not report this check as owned by it, so it is filed here with its behavioral check id and should be closed together with that issue's cause if both are still open.
Traces: deadline__ec2.persistent-volume-throughput-above-a-quarter-of-iops-rejected-as-for-an-ebs-gp3-volume.

## Evidence
Failing check deadline__ec2.persistent-volume-throughput-above-a-quarter-of-iops-rejected-as-for-an-ebs-gp3-volume ([mismatch], service heading '### deadline__ec2'):
  AssertionError: expected the call to be refused, but it succeeded: {'AvailabilityZoneId': 'usw2-az2', 'Iops': 3000, 'Tags': [{'Key': 'sim2real', 'Value': 'smf-pv-gp3-ratio'}], 'VolumeType': 'gp3', 'MultiAttachEnabled': False, 'Throughput': 751, 'VolumeArn': 'arn:aws:ec2:...:volume/vol-...', 'TrimOnAttach': 'disabled', 'VolumeId': 'vol-...', 'Size': 1, 'SnapshotId': '', 'State': 'creating', ..., 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
The check first creates a gp3 volume with Iops=3000, Throughput=750 (exactly the bound) and asserts it reads back with that pair — that part passes — then calls CreateVolume(AvailabilityZone=<az>, Size=1, VolumeType='gp3', Iops=3000, Throughput=751) and asserts Code == 'InvalidParameterValue' with Message 'Throughput (MiBps) to iops ratio of 0.250333 is too high; maximum is 0.250000 MiBps per iops'. The ratio 0.250333 and the ids/zone shown are this run's values filling the template; the requirement is the 400 status, the code and the template's fixed text.

## Steps to Reproduce
1. Boot the emulator and pick an available Availability Zone from DescribeAvailabilityZones.
2. CreateVolume(AvailabilityZone=<az>, Size=1, VolumeType='gp3', Iops=3000, Throughput=750) -> accepted; DescribeVolumes reports Iops 3000 / Throughput 750 (correct).
3. CreateVolume(AvailabilityZone=<az>, Size=1, VolumeType='gp3', Iops=3000, Throughput=751) -> the emulator answers 200 and mints a vol- id in state 'creating'; AWS answers 400 InvalidParameterValue 'Throughput (MiBps) to iops ratio of 0.250333 is too high; maximum is 0.250000 MiBps per iops' and creates nothing.
4. Replay deadline__ec2.persistent-volume-throughput-above-a-quarter-of-iops-rejected-as-for-an-ebs-gp3-volume to confirm the fix (the check then continues into the Deadline Cloud CreateFleet side of the same rule).
