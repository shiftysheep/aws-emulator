Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs.update-service-volume-configuration-for-an-unknown-volume-name-rejected
Issue-Key: ec2__ecs.update-service-volume-configuration-for-an-unknown-volume-name-rejected|_until#42|Timeout|time.sleep(pause_s)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: b522b390b3e919458bc4575430b9d7de77e6b682

# ec2/ecs: UpdateService with a volume configuration for an unknown volume name never reaches a verdict — the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `b522b390b3e919458bc4575430b9d7de77e6b682`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
Cause 1 of 1: the ECS-on-EC2 managed-EBS flow that drives UpdateService with a volumeConfigurations entry naming a volume the task definition does not declare never settles, so the refusal is never observed.
AWS: recorded behavior only — against AWS this scenario (register a task definition with a configuredAtLaunch volume, create a service on an EC2 capacity provider, then UpdateService with a volumeConfigurations entry whose name matches no declared volume) completes and the update is refused promptly, well inside the check's 60 s budget, so the check reaches a verdict on the refusal's status, code and message.
Emulator: the check process is killed at the budget with nothing graded ("Error: Check timed out after 60.0s"). The emulator never carried the scenario to the point where UpdateService was answered — a prerequisite transition (service/task/instance reaching a steady state, or a describe converging) is never reached, so no response at all was produced for the operation under test.
Why: a client that updates an ECS service's volume configuration gets no answer within any reasonable wait: neither the refusal AWS gives for an undeclared volume name nor a success. Every assertion about this path is unverifiable, and the sibling checks that do pass cannot tell whether the refusal exists at all.
Fix: whichever state transition the flow blocks on in the ECS service/task lifecycle on EC2 capacity providers and its describe handlers (the same area as the managed-EBS volume configuration handling) — the state must advance to its terminal value so UpdateService is reached and answered.
Traces: ec2__ecs.update-service-volume-configuration-for-an-unknown-volume-name-rejected. Note the neighbouring open issue 20261217T071158Z-ec2-ecs-7-net-new-causes-managed-ebs.md covers other managed-EBS causes in this service but does not carry this check's replay key.

## Evidence
Expected: the scenario completes and UpdateService answers the volumeConfigurations entry naming an undeclared volume with an HTTP 400 InvalidParameterException-class refusal, so the check grades it.
Actual: "Error: Check timed out after 60.0s" — the check was killed at its budget with no response graded; the emulator produced no verdict for the operation.

## Steps to Reproduce
Register an ECS task definition declaring an EBS volume with configuredAtLaunch=true; create a cluster with an EC2 capacity provider and a service using that task definition; then call UpdateService with volumeConfigurations containing an entry whose name matches no volume in the task definition. Observe that the sequence does not complete within 60 s against the emulator.
