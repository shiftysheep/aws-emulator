Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs__servicediscovery.service-registry-with-task-network-mode-none-rejected
Issue-Key: ec2__ecs__servicediscovery.service-registry-with-task-network-mode-none-rejected|run#31|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.servicediscovery#Route53AutoNaming_v20170314
Issue-Commit: 197bd17188aa05c32f66cde91859fb986581c53f

# ec2__ecs__servicediscovery: CreateService's serviceRegistries-on-networkMode-'none' refusal is re-worded (REOPENS a fixed issue)

> _Note: this issue was identified against the code base at commit `197bd17188aa05c32f66cde91859fb986581c53f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
REOPENS 20261217T071158Z-ec2-ecs-servicediscovery-createservice-accepts-serviceregistries-on-a.md: its fix left the call refused. That issue reported CreateService accepting serviceRegistries on a networkMode 'none' task definition (HTTP 200, ACTIVE service); the emulator now refuses the call, but with its own prose instead of AWS's sentence, so the same check still fails. This is not a new defect - it is the remaining half of that fix.

Cause 1 of 1: the InvalidParameterException message for serviceRegistries on a networkMode 'none' revision is the emulator's own wording and carries a registry ARN AWS does not put in it.
AWS: ECS CreateService with serviceRegistries against a task definition whose networkMode is 'none' is refused with HTTP 400 and error code InvalidParameterException, message "The task definition must specify either 'awsvpc', 'host', or 'bridge' for networkMode when a value is specified for serviceRegistries. " - fixed text, including the trailing space, with NO variable part: the sentence names the three acceptable modes and nothing from the request. Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): CreateService declares InvalidParameterException with errorKind client and httpError 400 (defaulted); the message text itself is recorded/documented behaviour.
Emulator: the code is right and the status is right, but the message is re-worded and augmented - "The specified serviceRegistries value is not supported when specifying 'none' for networkMode. Change to 'awsvpc', 'host' or 'bridge' for networkMode, which are the supported network modes for service discovery. Registry: arn:aws:servicediscovery:<region>:<account>:service/<srv-id>". The trailing "Registry: <arn>" clause is invented (the ARN shown in any one run is a per-run value; the defect is that the clause exists at all), the mode list drops the Oxford comma AWS uses, and the sentence structure differs from AWS's end to end.
Why: a client or operator that matches ECS refusal text - log scrapers, retry classifiers, and support tooling that keys off the documented sentence - does not recognise this refusal, and a message that names a registry ARN suggests the registry is at fault when the task definition's network mode is. The surrounding contract still holds (the awsvpc control service is created with its registries, the registry-less 'none' service is ACTIVE with no registries, and DescribeServices reports the refused name as MISSING), so the wording is the only remaining divergence.
Fix: the CreateService handler's serviceRegistries/networkMode validation, where the InvalidParameterException message is formatted - emit AWS's fixed sentence verbatim and drop the appended registry clause.
Traces: ec2__ecs__servicediscovery.service-registry-with-task-network-mode-none-rejected.

## Evidence
Check ec2__ecs__servicediscovery.service-registry-with-task-network-mode-none-rejected, verdict [mismatch].

Expected (code, message):
  ('InvalidParameterException', "The task definition must specify either 'awsvpc', 'host', or 'bridge' for networkMode when a value is specified for serviceRegistries. ")

Actual (code, message):
  ('InvalidParameterException', "The specified serviceRegistries value is not supported when specifying 'none' for networkMode. Change to 'awsvpc', 'host' or 'bridge' for networkMode, which are the supported network modes for service discovery. Registry: arn:aws:servicediscovery:us-west-2:000000000000:service/srv-oel7w2xc2l5ljc42")

The region, account and srv- id in the actual message are per-run values; the divergence is the sentence itself and the appended "Registry: <arn>" clause, which AWS's message does not contain.

## Steps to Reproduce
1. RegisterTaskDefinition twice in one cluster: one revision with networkMode 'none', one with 'awsvpc'.
2. CreatePrivateDnsNamespace + Cloud Map CreateService to obtain a registry ARN.
3. ECS CreateService on the awsvpc revision with serviceRegistries=[{registryArn: <arn>}] - accepted, registries read back (control).
4. ECS CreateService on the 'none' revision WITHOUT serviceRegistries - ACTIVE with an empty serviceRegistries (control).
5. ECS CreateService on the 'none' revision WITH serviceRegistries=[{registryArn: <arn>}]: the emulator returns InvalidParameterException with its own sentence plus a 'Registry: <arn>' clause instead of AWS's fixed "The task definition must specify either 'awsvpc', 'host', or 'bridge' for networkMode when a value is specified for serviceRegistries. ".
6. Re-replay ec2__ecs__servicediscovery.service-registry-with-task-network-mode-none-rejected to confirm the fix.
