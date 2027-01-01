Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-ipam-transit-gateway-and-instance-association-error-paths
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-ipam-transit-gateway-and-instance-association-error-paths ec2-run-instances-placement-tenancy-enum-dry-run ec2-trajwire-deb-deb-security-group-name-passed-with-subnet r8in-large-four-interfaces-ena-queue-cap ec2-trajwire-deb-deb-launch-then-attach-device-mistakes ec2-volume-snapshot-copy-lifecycle
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|AssociateIamInstanceProfile|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|AssociateIamInstanceProfile|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|AttachVolume|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|AttachVolume|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateSnapshot|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateSnapshot|4xx->4xx|$.Response.Errors.Error.Message
Issue-Related: 20261230T143459Z-ec2-answers-dryrun-before-validating-parameters-on-three.md
Issue-Related: 20270101T003429Z-ec2-runinstances-network-interface-limits-and-dryrun-ordering.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 0f196ff4e6c4f60cf70107928246bbb192aaec01

# EC2 refusals swap malformed-id and not-found classes and reword parameter refusals

> _Note: this issue was identified against the code base at commit `0f196ff4e6c4f60cf70107928246bbb192aaec01`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateIamInstanceProfile, RunInstances, AttachVolume, CreateSnapshot

## Description
Four net-new refusal-fidelity causes on service ec2: the emulator decides identifier refusals on the wrong axis (form vs. existence) and words two parameter refusals with its own text. Two of them are exact inverses of each other — a malformed volume id is answered as not-found, and a well-formed but absent volume id is answered as malformed — which is the shared fault: identifier validation and state lookup are ordered and classified wrongly.

Cause 1 of 4: AssociateIamInstanceProfile validates the IAM instance profile name before the instance id.
AWS: refuses the request on the instance id first — 400, error code InvalidInstanceID.Malformed, message "The instance ID '<instanceId>' is malformed", where the fixed text is "The instance ID '" ... "' is malformed" and the quoted id is taken verbatim from the request's InstanceId. Smithy: AssociateIamInstanceProfile.InstanceId targets InstanceId and is required, IamInstanceProfile targets IamInstanceProfileSpecification; the EC2 model declares no modeled errors, so the code and message are recorded behavior only.
Emulator: answers 400 InvalidParameterValue with "Value (<name>) for parameter iamInstanceProfile.name is invalid. Invalid IAM Instance Profile name" — it reports the profile name and never evaluates the instance id.
Why: a client that passed a bad instance id is told its IAM profile name is wrong, so it corrects the wrong field and retries forever; error-code branching on InvalidInstanceID.Malformed never fires.
Fix: the AssociateIamInstanceProfile handler's validation order — validate/resolve InstanceId before the IamInstanceProfile members.
Traces: ec2-ipam-transit-gateway-and-instance-association-error-paths#task#1.

Cause 2 of 4: RunInstances answers a rejected Placement tenancy with a non-AWS error code and wording.
AWS: 400, error code InvalidParameterValue, message "Value (<tenancy>) for parameter tenancy is invalid." — the fixed text is "Value (" ... ") for parameter tenancy is invalid." with the tenancy string taken from the request's Placement.Tenancy. Smithy: RunInstances.Placement -> Placement; no modeled errors, so code/message are recorded behavior only.
Emulator: answers 400 with error code InvalidTenancy and message "Invalid value '<tenancy>' for Tenancy." — an error code AWS does not emit and a different message template (quotes instead of parentheses, member name capitalised).
Why: clients and SDK retry/branch logic key on the error code; InvalidTenancy is unknown to them, so a parameter error is handled as an unclassified failure. Related open issues (20261230T143459Z-ec2-parameter-refusals-answer-non-aws-error-codes.md, 20261230T224049Z-ec2-ten-request-validation-refusals-answer-the-wrong.md) cover other operations and do not name this RunInstances tenancy path.
Fix: the RunInstances handler's Placement validation and the error mapping it uses.
Traces: ec2-run-instances-placement-tenancy-enum-dry-run#task#3 (cluster of 4, incl. ec2-trajwire-deb-deb-security-group-name-passed-with-subnet#task#5 and r8in-large-four-interfaces-ena-queue-cap#task#4).

Cause 3 of 4: AttachVolume treats a malformed volume id as a missing volume.
AWS: refuses the malformed identifier on form — 400, error code InvalidParameterValue, message "The volume ID '<volumeId>' is malformed", fixed text around the id copied from the request's VolumeId. Smithy: AttachVolume.VolumeId targets VolumeId and is required; no modeled errors (recorded behavior only).
Emulator: answers 400 InvalidVolume.NotFound "The volume '<volumeId>' does not exist." — it skips the form check and reports the state lookup instead.
Why: a client distinguishes a typo (fix the id) from a deleted/absent volume (stop polling); with the classes swapped it waits for a volume that can never appear.
Fix: the AttachVolume handler's identifier validation — check the volume-id form before resolving it in state.
Traces: ec2-trajwire-deb-deb-launch-then-attach-device-mistakes#task#11.

Cause 4 of 4: CreateSnapshot reports a well-formed but absent volume id as malformed.
AWS: 400, error code InvalidVolume.NotFound, message "The volume '<volumeId>' does not exist." — fixed text with the requested VolumeId quoted. Smithy: CreateSnapshot.VolumeId targets VolumeId and is required; no modeled errors (recorded behavior only).
Emulator: answers 400 InvalidVolumeID.Malformed "Value ( <volumeId> ) for parameter VOLUME is invalid." — it rejects a valid vol-<17 hex> identifier as malformed, and its message pads the value with spaces and names the member "VOLUME" instead of using AWS's not-found sentence. This is the exact inverse of cause 3.
Why: the client is told to fix a correctly formed id, and never learns the volume is absent, so the snapshot workflow aborts on a non-existent syntax problem.
Fix: the CreateSnapshot handler's volume-id validation (services/service-com-amazonaws-ec2-amazonec2/src/ops/create_snapshot.rs) — accept the canonical vol- identifier form and fall through to the state lookup's not-found refusal.
Traces: ec2-volume-snapshot-copy-lifecycle#task#1.

## Evidence
Cause 1 — fixture ec2-ipam-transit-gateway-and-instance-association-error-paths step task#1, AssociateIamInstanceProfile, status 400 expected and 400 actual:
  expected code 'InvalidInstanceID.Malformed', message "The instance ID 'i-0123456789abcdef0' is malformed"
  actual   code 'InvalidParameterValue', message 'Value (sim2real-probe-ec2-iam-profile-9303189d) for parameter iamInstanceProfile.name is invalid. Invalid IAM Instance Profile name'

Cause 2 — fixture ec2-run-instances-placement-tenancy-enum-dry-run step task#3, RunInstances, 400/400:
  expected code 'InvalidParameterValue', message 'Value (shared) for parameter tenancy is invalid.'
  actual   code 'InvalidTenancy', message "Invalid value 'shared' for Tenancy."
  affected_count 4

Cause 3 — fixture ec2-trajwire-deb-deb-launch-then-attach-device-mistakes step task#11, AttachVolume, 400/400:
  expected code 'InvalidParameterValue', message "The volume ID 'vol-0123456789abcdef0' is malformed"
  actual   code 'InvalidVolume.NotFound', message "The volume 'vol-0123456789abcdef0' does not exist."

Cause 4 — fixture ec2-volume-snapshot-copy-lifecycle step task#1, CreateSnapshot, 400/400:
  expected code 'InvalidVolume.NotFound', message "The volume 'vol-0b40dcc22096bb199' does not exist."
  actual   code 'InvalidVolumeID.Malformed', message 'Value ( vol-0b40dcc22096bb199 ) for parameter VOLUME is invalid.'

(The quoted identifiers, profile name and tenancy value are the values those recordings happened to send; the requirement is the message template plus the error code, with those parts taken from the request.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Cause 1: replay fixture ec2-ipam-transit-gateway-and-instance-association-error-paths, step task#1 — AssociateIamInstanceProfile with a malformed InstanceId and a profile name; compare $.Response.Errors.Error.Code.
3. Cause 2: replay fixture ec2-run-instances-placement-tenancy-enum-dry-run, step task#3 — RunInstances with a rejected Placement.Tenancy; expect InvalidParameterValue / 'Value (<tenancy>) for parameter tenancy is invalid.'
4. Cause 3: replay fixture ec2-trajwire-deb-deb-launch-then-attach-device-mistakes, step task#11 — AttachVolume with a malformed VolumeId; expect InvalidParameterValue / "The volume ID '<id>' is malformed".
5. Cause 4: replay fixture ec2-volume-snapshot-copy-lifecycle, step task#1 — CreateSnapshot for a well-formed volume id that does not exist; expect InvalidVolume.NotFound / "The volume '<id>' does not exist."
