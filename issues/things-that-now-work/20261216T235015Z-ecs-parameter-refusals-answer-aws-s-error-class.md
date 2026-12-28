Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-describe-capacity-providers-page-size-bounds
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-describe-capacity-providers-page-size-bounds ecs-describe-clusters-hundred-names-answered-hundred-one-rejected ecs-describe-container-instances-hundred-ids-answered-hundred-one-rejected ecs-describe-task-sets-refused-on-rolling-update-and-unknown-services ecs-list-account-settings-max-results-ten-accepted-eleven-rejected ecs-run-task-overrides-character-cap ecs-run-task-runtime-constraints-count-toward-task-definition-cap-rejected ecs-task-identifier-form-refusals ecs-untag-resource-tag-key-edges
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|DescribeCapacityProviders|4xx->4xx|$.__type
Issue-Key: ecs|DescribeCapacityProviders|4xx->4xx|$.message
Issue-Key: ecs|DescribeClusters|4xx->4xx|$.message
Issue-Key: ecs|DescribeContainerInstances|4xx->4xx|$.message
Issue-Key: ecs|DescribeTaskSets|4xx->4xx|$.message
Issue-Key: ecs|ListAccountSettings|4xx->4xx|$.message
Issue-Key: ecs|RunTask|4xx->4xx|$.message
Issue-Key: ecs|StopTask|4xx->4xx|$.message
Issue-Key: ecs|ExecuteCommand|4xx->4xx|$.message
Issue-Key: ecs|UntagResource|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ECS parameter refusals answer AWS's error class with emulator-authored messages

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCapacityProviders

## Description
NINE net-new causes, one shared fault: the emulator refuses these requests with the right HTTP status but writes its own message (and, in one case, its own exception type) instead of AWS's. An error message is a requirement, so each of these is a divergence a client that matches on message text sees. All nine must replay clean before this is closed; the eight beyond the representative are in trace_ids. The open issue 20261210T053416Z-ecs-list-and-parameter-refusals-answer-the-wrong.md covers a different set of ECS refusals; replay reports owned_by empty for every cause below, so none of them is covered by it.

Cause 1 of 9 — DescribeCapacityProviders maxResults below range: wrong exception type and message (fixture ecs-describe-capacity-providers-page-size-bounds, step task#3).
AWS: Smithy: DescribeCapacityProviders models ClientException (400) and InvalidParameterException (400); maxResults is a BoxedInteger with no modelled range, so the bound is recorded behavior only. Recorded: HTTP 400, __type 'ClientException', message 'MaxResults must be a positive number between 1-100.' — entirely fixed text (the limits 1 and 100 are AWS's, not the request's).
Emulator: HTTP 400 with __type 'InvalidParameterException' and message 'Max results can not be lesser than 1'.
Why: a client branching on __type sees InvalidParameterException where AWS raises ClientException, so retry/classification logic takes the wrong branch, and the message text does not state the 1-100 range.
Fix: DescribeCapacityProviders' input validation in the ecs service crate — raise ClientException with AWS's message.

Cause 2 of 9 — DescribeClusters over its 100-element cap (fixture ecs-describe-clusters-hundred-names-answered-hundred-one-rejected, step task#3).
AWS: recorded behavior only; Smithy: DescribeClusters.clusters -> StringList with no modelled length. Recorded message 'Clusters cannot have more than 100 elements' (fixed text; 100 is AWS's cap).
Emulator: 'clusters can have at most 100 items.' — a generic constraint sentence, not AWS's wording.
Why/Fix: as Cause 1, in DescribeClusters' validation.

Cause 3 of 9 — DescribeContainerInstances over its 100-element cap (fixture ecs-describe-container-instances-hundred-ids-answered-hundred-one-rejected, step task#3).
AWS: recorded message 'instanceIds can have at most 100 items.' — fixed text naming the member 'instanceIds'.
Emulator: 'container instances can have at most 100 items.' — names the resource instead of the member.
Why/Fix: as Cause 1, in DescribeContainerInstances' validation; the member name in the message is part of the requirement.

Cause 4 of 9 — DescribeTaskSets for an unknown service (fixture ecs-describe-task-sets-refused-on-rolling-update-and-unknown-services, step task#8).
AWS: Smithy: DescribeTaskSets models ServiceNotFoundException (400). Recorded message 'Requested Service: <serviceName>' — fixed text 'Requested Service: ' plus the service name taken from the request.
Emulator: 'Service not found.' — omits the requested service name entirely.
Why: the message is the only place the unresolved service name is echoed, so a client cannot tell which service of a batch was not found.
Fix: DescribeTaskSets' service lookup error path.

Cause 5 of 9 — ListAccountSettings maxResults over 10 (fixture ecs-list-account-settings-max-results-ten-accepted-eleven-rejected, step task#2).
AWS: recorded message 'Max Results can not be greater than 10' (fixed text, capitalised 'Max Results').
Emulator: 'Max results can not be greater than 10' — differs only in the capitalisation of 'Results', which is still a message divergence.
Fix: ListAccountSettings' validation message text.

Cause 6 of 9 — RunTask validates the network configuration before the overrides size cap, so the wrong error is raised (fixture ecs-run-task-overrides-character-cap, step task#4).
AWS: recorded message 'Container Overrides length must be at most 8192' — fixed text; 8192 is AWS's cap on the serialized overrides.
Emulator: answers 400 with "Error retrieving subnet information for [<subnetId>]: The subnet ID '<subnetId>' does not exist (ErrorCode: InvalidSubnetID.NotFound)" — it resolves the subnet first and never reaches the overrides check.
Why: a client probing the overrides limit is told its subnet is wrong, so it corrects the wrong thing; the validation ORDER, not just the text, diverges.
Fix: RunTask's input validation order in the ecs service crate — the overrides size cap must be checked before any network/subnet resolution.

Cause 7 of 9 — StopTask with a blank/ill-formed task identifier (fixture ecs-task-identifier-form-refusals, step task#2).
AWS: Smithy: StopTask.task is required. Recorded message 'Task can not be blank.' (fixed text).
Emulator: 'taskId length should be one of [32,36]' — an emulator-authored length rule.
Why/Fix: StopTask's task-identifier validation; a blank identifier must be reported as blank, not as a length violation.

Cause 8 of 9 — ExecuteCommand with the same identifier forms (fixture ecs-task-identifier-form-refusals, step task#7).
AWS: recorded message 'Task can not be blank.'
Emulator: 'The specified task was not found. Specify a valid task ID and try again.' — it treats a blank identifier as a lookup miss.
Why/Fix: ExecuteCommand's task-identifier validation must run before the lookup.

Cause 9 of 9 — UntagResource tag key over 128 characters (fixture ecs-untag-resource-tag-key-edges, step task#2).
AWS: Smithy: UntagResource.tagKeys is required (TagKeys). Recorded message 'Tag key must have length less than or equal to 128' (fixed text; 128 is AWS's limit).
Emulator: emits a generic Smithy constraint report, "1 validation error detected: Value '<key>' at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128", which echoes the whole offending key.
Why/Fix: UntagResource's tagKeys validation must raise AWS's message instead of the framework's constraint text.

## Evidence
Every cause below answers HTTP 400 on both sides; status matches and only __type/message diverge.

Representative — ecs-describe-capacity-providers-page-size-bounds#task#3 (DescribeCapacityProviders):
  Expected: {"__type": "ClientException", "message": "MaxResults must be a positive number between 1-100."}
  Actual:   {"__type": "InvalidParameterException", "message": "Max results can not be lesser than 1"}

Other causes (expected -> actual message, verbatim from replay):
- ecs-describe-clusters-hundred-names-answered-hundred-one-rejected#task#3: 'Clusters cannot have more than 100 elements' -> 'clusters can have at most 100 items.'
- ecs-describe-container-instances-hundred-ids-answered-hundred-one-rejected#task#3: 'instanceIds can have at most 100 items.' -> 'container instances can have at most 100 items.'
- ecs-describe-task-sets-refused-on-rolling-update-and-unknown-services#task#8: 'Requested Service: <serviceName from request>' -> 'Service not found.'
- ecs-list-account-settings-max-results-ten-accepted-eleven-rejected#task#2: 'Max Results can not be greater than 10' -> 'Max results can not be greater than 10'
- ecs-run-task-overrides-character-cap#task#4: 'Container Overrides length must be at most 8192' -> "Error retrieving subnet information for [<subnetId>]: The subnet ID '<subnetId>' does not exist (ErrorCode: InvalidSubnetID.NotFound)" (also ecs-run-task-overrides-character-cap#task#6 and ecs-run-task-runtime-constraints-count-toward-task-definition-cap-rejected#task#4)
- ecs-task-identifier-form-refusals#task#2 (StopTask): 'Task can not be blank.' -> 'taskId length should be one of [32,36]' (also #task#3, #task#4)
- ecs-task-identifier-form-refusals#task#7 (ExecuteCommand): 'Task can not be blank.' -> 'The specified task was not found. Specify a valid task ID and try again.' (also #task#8, #task#9)
- ecs-untag-resource-tag-key-edges#task#2 (UntagResource): 'Tag key must have length less than or equal to 128' -> "1 validation error detected: Value '<128+ char key>' at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128" (also #task#3)

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Fixture ecs-describe-capacity-providers-page-size-bounds, step task#3: call DescribeCapacityProviders with maxResults below 1. The emulator answers 400 InvalidParameterException 'Max results can not be lesser than 1'; AWS answers 400 ClientException 'MaxResults must be a positive number between 1-100.'
4. Repeat for each fixture#step binding in trace_ids and compare __type and message against the recorded response.
5. For ecs-run-task-overrides-character-cap#task#4 note the ordering defect specifically: submit RunTask with an over-cap overrides payload AND the fixture's awsvpc configuration — the emulator reports the subnet lookup failure and never evaluates the overrides cap.
