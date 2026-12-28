Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs__servicediscovery.service-registry-with-task-network-mode-none-rejected
Issue-Key: ec2__ecs__servicediscovery.service-registry-with-task-network-mode-none-rejected|_refusal#30|AssertionError|raise AssertionError(f"expected a refusal, the call returned {result!r}")
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.servicediscovery#Route53AutoNaming_v20170314
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ec2__ecs__servicediscovery: CreateService accepts serviceRegistries on a task definition whose network mode is 'none'

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Cause 1 of 1: CreateService registers a service with Cloud Map even though its task definition uses network mode `none`.
AWS: service discovery requires a task with an addressable interface — `awsvpc` (SRV/A records from the task ENI) or `bridge`/`host` with SRV records. A revision whose networkMode is `none` cannot be registered, and CreateService with `serviceRegistries` on such a revision is refused with a 400 InvalidParameterException stating that the task definition's network mode does not support service registries.
Emulator: HTTP 200 returning an ACTIVE service carrying `serviceRegistries: [{'registryArn': 'arn:aws:servicediscovery:<region>:<account>:service/<srv-id>'}]` and a PRIMARY deployment on the `none`-mode revision.
Why: a client believes its tasks will be discoverable through Cloud Map when on real AWS the request never succeeds; the mistake surfaces only when discovery returns no endpoints.
Fix: CreateService's serviceRegistries validation (cross-check against the target revision's networkMode), in the CreateService handler.
Traces: ec2__ecs__servicediscovery.service-registry-with-task-network-mode-none-rejected.

## Evidence
Expected: a 400 InvalidParameterException refusing serviceRegistries for a networkMode 'none' task definition, with no service created.
Actual: "expected a refusal, the call returned {'service': {'serviceArn': 'arn:aws:ecs:us-west-2:000000000000:service/<cluster>/<service>-registered', 'serviceRegistries': [{'registryArn': 'arn:aws:servicediscovery:us-west-2:000000000000:service/srv-yhnh0htmpqg37w1b'}], 'status': 'ACTIVE', 'launchType': 'EC2', 'taskDefinition': '...-none:1', ...}}" (HTTP 200).

## Steps to Reproduce
1. RegisterTaskDefinition with `networkMode: none`.
2. CreatePrivateDnsNamespace + Cloud Map CreateService to get a registry ARN.
3. ECS CreateService on the `none`-mode revision with `serviceRegistries=[{registryArn: <srv arn>}]` — the emulator returns HTTP 200 with an ACTIVE service instead of a 400.
