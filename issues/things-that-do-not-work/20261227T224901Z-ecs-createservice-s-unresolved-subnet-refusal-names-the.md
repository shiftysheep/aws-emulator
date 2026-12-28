Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-service-awsvpc-subnet-count-limit
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-service-awsvpc-subnet-count-limit
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|CreateService|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 42445dcb962d888ed19f442501cf9a7db95b39d0

# ecs: CreateService's unresolved-subnet refusal names the first requested subnet instead of the subnet the account holds none of

> _Note: this issue was identified against the code base at commit `42445dcb962d888ed19f442501cf9a7db95b39d0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Cause 1 of 1: a CreateService whose awsvpcConfiguration.subnets names subnet ids the account does not all hold is refused with the right status (400) and the right error code (InvalidParameterException), but the InvalidParameterException message points at the WRONG subnet id: it names the FIRST id in the request instead of the first id Amazon VPC resolves no subnet for.

AWS: recorded behavior only — the Smithy model (services/service-com-amazonaws-ecs-amazonec2containerservicev20141113, CreateService -> errors include InvalidParameterException, httpError 400; AwsVpcConfiguration$subnets: "The IDs of the subnets associated with the task or service. There's a limit of 16 subnets that can be specified") states the error class but not the message text. The recording shows Amazon ECS relaying its own Amazon VPC lookup: HTTP 400, __type InvalidParameterException, message "Error retrieving subnet information for [<every subnet id the request named, comma+space separated, in request order>]: The subnet ID '<the first named id the account holds no subnet for>' does not exist (ErrorCode: InvalidSubnetID.NotFound)". Fixed text: "Error retrieving subnet information for [", "]: The subnet ID '", "' does not exist (ErrorCode: InvalidSubnetID.NotFound)"; variable parts: the bracketed list, taken verbatim from the request's subnets member in the order it named them, and the quoted id, which is the first of those ids that resolves to no subnet of this account in this Region. In the recorded step the request named 16 ids of which the first eight resolve, so the quoted id is the ninth, not the first.

Emulator: the bracketed list is byte-identical to the recording (so the handler did look at all 16 named ids), but the quoted id is the FIRST entry of the request's subnets list — a subnet the account does hold — rather than the first unresolvable one. Nothing else about the response diverges.

Why: the message is the only place this API tells a client WHICH subnet id is bad. A client (or a CloudFormation/CDK/Terraform provider, or a human reading the error) that parses or reads the quoted id is sent to correct a subnet that exists and is usable, and the genuinely missing subnet is never identified, so the retry fails identically forever. Because the status and error code are correct, nothing else in the response reveals the mistake.

Fix: the awsvpc subnet-existence check shared by every placement operation — crate::state::unresolved_subnet_refusal in the ecs service crate's vpc_resolution state module, which selects the id handed to subnet_lookup_message. Its predicate treats an entry as unresolvable when the EC2 store holds no subnet for it OR when the held subnet's availabilityZone is absent / does not start with the request's Region, so an id the account DOES hold is selected as 'missing' whenever the held record's availabilityZone does not satisfy that test. Hypothesis: the subnets this fixture created carry an availabilityZone the Region test rejects (or none at all), so every named id is judged unresolvable and the first one in request order is reported; the selection must be the first id that genuinely resolves to no subnet of the account, and an otherwise-resolvable subnet whose zone is unknown must not be counted as absent.

Traces: ecs-service-awsvpc-subnet-count-limit#task#4 (the only failing step of this cluster; the fixture's neighbouring awsvpc subnet-bound steps all pass, so only the id selection diverges).

## Evidence
Fixture ecs-service-awsvpc-subnet-count-limit, step task#4, operation CreateService, verdict mismatch (expected_status 400, actual_status 400).

Expected $.message:
  "Error retrieving subnet information for [subnet-00000000000000001, ... , subnet-00000000000000010]: The subnet ID 'subnet-00000000000000009' does not exist (ErrorCode: InvalidSubnetID.NotFound)"

Actual $.message:
  "Error retrieving subnet information for [subnet-00000000000000001, ... , subnet-00000000000000010]: The subnet ID 'subnet-00000000000000001' does not exist (ErrorCode: InvalidSubnetID.NotFound)"

The 16-entry bracketed list matches exactly; only the quoted id differs — the emulator quotes the first id the request named, the recording quotes the first id that resolves to no subnet. $.__type (InvalidParameterException) and the 400 status match. (Values above are from this one recording: the requirement is 'the first named id the account holds no subnet for', not these specific ids.)

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture ecs-service-awsvpc-subnet-count-limit; the divergence surfaces at step task#4.
3. Equivalently, by hand: create a VPC and N subnets in it, then call ecs:CreateService with an awsvpc task definition whose networkConfiguration.awsvpcConfiguration.subnets lists those N existing subnet ids followed by one or more ids no subnet exists for.
4. Observe the 400 InvalidParameterException: the message quotes the FIRST id in the request (an existing subnet) instead of the first id that resolves to nothing, while the bracketed list of all requested ids is correct.
