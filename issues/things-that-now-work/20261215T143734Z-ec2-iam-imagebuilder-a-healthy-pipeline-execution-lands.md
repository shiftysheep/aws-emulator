Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__iam__imagebuilder.ibp-pipeline-run-against-a-missing-security-group-fails-and-a-valid-one-builds
Issue-Key: ec2__iam__imagebuilder.ibp-pipeline-run-against-a-missing-security-group-fails-and-a-valid-one-builds|run#14|AssertionError|assert state["status"] == "BUILDING", f"the valid pipeline's build is {state!r}"
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.imagebuilder#imagebuilder
Issue-Commit: 1dfc5f4a3de1d15e09cd304a61ab83e79fd0f83f

# ec2__iam__imagebuilder: a healthy pipeline execution lands on AVAILABLE with no observable in-flight BUILDING status, so CancelImageCreation can never settle a build on CANCELLED

> _Note: this issue was identified against the code base at commit `1dfc5f4a3de1d15e09cd304a61ab83e79fd0f83f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartImagePipelineExecution

## Description
Cause 1 of 1: a build started by StartImagePipelineExecution over a VALID infrastructure configuration (real subnet, real security group, real instance profile) is already in the terminal AVAILABLE status on the first GetImage after the start, so the in-flight BUILDING phase is never observable and the cancel path (CancelImageCreation -> CANCELLED) can never be exercised.
Failing check id: ec2__iam__imagebuilder.ibp-pipeline-run-against-a-missing-security-group-fails-and-a-valid-one-builds.

AWS: Smithy com.amazonaws.imagebuilder — ImageState.status targets the enum ImageStatus with values PENDING, CREATING, BUILDING, TESTING, DISTRIBUTING, INTEGRATING, AVAILABLE, CANCELLED, FAILED, DEPRECATED, DELETED, DISABLED, documented "The status of the image. A new image moves through build, test, and distribution statuses during creation, and ends in the AVAILABLE, FAILED, or CANCELLED state." StartImagePipelineExecution (PUT /StartImagePipelineExecution, 200) returns an imageBuildVersionArn for a build that has just been queued; GetImage on that ARN therefore reports a non-terminal status — in particular BUILDING while the build instance is launched and the component document runs — for the duration of the build, and only then AVAILABLE. CancelImageCreation (PUT /CancelImageCreation, 200) is modeled for exactly that in-flight window: cancelling a build that is still running drives the image to the terminal ImageStatus CANCELLED (recorded behavior: the valid pipeline's build is observed BUILDING, is cancelled, and settles on CANCELLED, never AVAILABLE).

Emulator: the very first GetImage issued immediately after StartImagePipelineExecution on the healthy pipeline returns state {'status': 'AVAILABLE'} — the build is materialised in its terminal state with no observable BUILDING (or any other non-terminal) status, so the subsequent CancelImageCreation has nothing to cancel and the image can never reach CANCELLED. Note the sibling, now-resolved issue 20261115T043558Z-ec2-iam-imagebuilder-image-builder-image-builds-never-run-startimagepipelineexecution-lands.md: its FAILED-on-bad-infrastructure cause now holds (the missing-security-group build does end FAILED and lastRunStatus settles on FAILED, the check gets past those assertions), but the positive control — the SAME recipe over the real security group — still completes instantly, so the healthy path of the build state machine is still missing its in-flight phase. A resolved issue does not cover this failure; it is filed here as the remaining defect.

Why: a client that starts a pipeline execution and then polls GetImage for build progress sees a build that was never running. Waiters keyed on BUILDING/TESTING/DISTRIBUTING never observe a transition, progress reporting is impossible, and any code path that cancels an in-progress build (CancelImageCreation, then waiting for CANCELLED) is unreachable — the emulator either reports AVAILABLE or refuses the cancel, so a client's cancel-and-clean-up logic silently produces a finished AMI instead of a cancelled build.

Fix: the StartImagePipelineExecution handler and the image state it writes (the imagebuilder service's image build lifecycle), which must create the image in a non-terminal ImageStatus and advance it to AVAILABLE only after an observable build window, plus the CancelImageCreation handler, which must move such an in-flight image to the terminal CANCELLED status.

Traces: ec2__iam__imagebuilder.ibp-pipeline-run-against-a-missing-security-group-fails-and-a-valid-one-builds.

## Evidence
Check ec2__iam__imagebuilder.ibp-pipeline-run-against-a-missing-security-group-fails-and-a-valid-one-builds, verdict mismatch.

Expected (AWS): after StartImagePipelineExecution on a pipeline whose infrastructure configuration names the real subnet/security group/instance profile, GetImage(imageBuildVersionArn)['image']['state']['status'] reports the non-terminal BUILDING status while the build runs; CancelImageCreation(imageBuildVersionArn=<that ARN>) is accepted (200) and the image then settles on terminal status CANCELLED.

Actual (emulator): the first GetImage after the start already reports state {'status': 'AVAILABLE'} —
  AssertionError: the valid pipeline's build is {'status': 'AVAILABLE'}
  (check line 45: assert state["status"] == "BUILDING")
The check's poll predicate accepts BUILDING or any terminal status, so the very first sample is the one shown: the emulator produced a terminal build with no in-flight phase, and the CancelImageCreation/CANCELLED assertions that follow are never reached.

The earlier phase of the same check now passes (the build over securityGroupIds=["sg-0123456789abcdef0"] does end FAILED and GetImagePipeline.lastRunStatus settles on FAILED), which isolates the remaining divergence to the healthy build's state machine.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite (run_behavioral_suite) and look at the ### ec2__iam__imagebuilder section.
2. Create a VPC, subnet and security group in EC2; create an IAM role + instance profile for Image Builder; create an imagebuilder component and image recipe over an AWS-managed parent image.
3. Call CreateInfrastructureConfiguration with the REAL subnetId and securityGroupIds, then CreateImagePipeline over that recipe and infrastructure configuration (imageTestsConfiguration.imageTestsEnabled=false, status=ENABLED).
4. Call StartImagePipelineExecution(imagePipelineArn=<pipeline>) and immediately GetImage(imageBuildVersionArn=<returned ARN>): observe image.state.status == "AVAILABLE" instead of a non-terminal status such as BUILDING.
5. Call CancelImageCreation on that ARN and poll GetImage to a terminal status: the image never reports CANCELLED.
6. Replay check ec2__iam__imagebuilder.ibp-pipeline-run-against-a-missing-security-group-fails-and-a-valid-one-builds to confirm the fix.
