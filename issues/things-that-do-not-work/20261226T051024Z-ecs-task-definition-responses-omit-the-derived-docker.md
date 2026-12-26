Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers ecs-register-task-definition-awsvpc-refuses-container-hostname ecs-register-task-definition-health-check-bounds ecs-register-task-definition-refuses-success-dependency-on-essential-container ecs-register-task-definition-refuses-system-control-outside-namespaced-prefixes ecs-register-task-definition-restart-attempt-period-bounds ecs-register-task-definition-restart-policy-ignored-exit-codes-limit ecs-task-definition-fault-injection-network-mode ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected ecs-task-set-epoch-millisecond-timestamps
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[*]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[*]
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 5e9fbd9bf02a0e23ecb0d8137157438b8628ecd8

# ECS task definition responses omit the derived docker-remote-api requiresAttributes entry

> _Note: this issue was identified against the code base at commit `5e9fbd9bf02a0e23ecb0d8137157438b8628ecd8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
4 net-new causes, all one defect seen from four response paths: the emulator never derives the container-agent Docker Remote API capability attribute that AWS puts into TaskDefinition.requiresAttributes, so neither the RegisterTaskDefinition response, nor the task definition it stores (replayed by DescribeTaskDefinition), carries that entry. Status is 200 on both sides in every cause; only the body diverges, so no error code or message is in play.

Cause 1 of 4: RegisterTaskDefinition answers 200 with a requiresAttributes list that does not contain the derived docker-remote-api capability entry (fixture ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers, step task#3).
AWS: Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): RegisterTaskDefinition output TaskDefinition.requiresAttributes -> RequiresAttributes, a list of Attribute whose name member is required and is documented as a 1-128 character name. The model does not enumerate the derived names, so the name set is recorded behavior only: the recording shows AWS deriving, for the submitted containerDefinitions/networkMode, an Attribute whose name is 'com.amazonaws.ecs.capability.docker-remote-api.<minimum agent Docker Remote API version the submitted fields require>' — the prefix 'com.amazonaws.ecs.capability.docker-remote-api.' is fixed text and the trailing version is computed from the request (the recorded instance is 1.21 and is not itself a requirement).
Emulator: the entry is absent from the answered requiresAttributes. Replay detail verbatim: '$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]: missing (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}, got None)'.
Why: requiresAttributes is the contract a client or scheduler reads to decide which container instances can run the task. With the derived entry absent, every container instance looks like a valid placement candidate, and clients that pre-flight placement, diff task-definition revisions (CDK/CloudFormation drift detection) or assert on golden RegisterTaskDefinition bodies disagree with AWS for every such registration.
Fix: the requiresAttributes derivation in the ecs crate's RegisterTaskDefinition handler — the mapping from containerDefinitions/networkMode and the per-feature fields to capability attribute names — and the task-definition state it writes.
Traces: ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers#task#3 (cluster also covers ecs-register-task-definition-awsvpc-refuses-container-hostname#task#3, ecs-register-task-definition-health-check-bounds#task#8 and #task#9, ecs-register-task-definition-refuses-success-dependency-on-essential-container#task#3, ecs-register-task-definition-refuses-system-control-outside-namespaced-prefixes#task#3, ecs-register-task-definition-restart-attempt-period-bounds#task#4 and #task#5, ecs-register-task-definition-restart-policy-ignored-exit-codes-limit#task#3, ecs-task-definition-fault-injection-network-mode#task#1 and #task#5).

Cause 2 of 4: DescribeTaskDefinition replays a stored task definition whose requiresAttributes likewise lacks the derived docker-remote-api entry (fixture ecs-register-task-definition-awsvpc-refuses-container-hostname, step task#4).
AWS: same model members as Cause 1; DescribeTaskDefinition returns the same TaskDefinition shape, so the derived attribute must be readable back from the registered revision.
Emulator: entry absent on the describe path too. Replay detail verbatim: '$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]: missing (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}, got None)'.
Why: the gap is persistent, not a serializer slip on the register response — a client that re-reads the revision later (deployment tooling, drift detection) sees a definition that claims no container-instance capability requirement at all.
Fix: the stored task-definition state written by RegisterTaskDefinition, which DescribeTaskDefinition serves; the derivation must happen at registration so the describe path inherits it.
Traces: ecs-register-task-definition-awsvpc-refuses-container-hostname#task#4 (cluster also covers ecs-register-task-definition-health-check-bounds#task#10/#task#11, ecs-register-task-definition-refuses-success-dependency-on-essential-container#task#4, ecs-register-task-definition-refuses-system-control-outside-namespaced-prefixes#task#4, ecs-register-task-definition-restart-attempt-period-bounds#task#6/#task#7, ecs-register-task-definition-restart-policy-ignored-exit-codes-limit#task#4, ecs-task-definition-fault-injection-network-mode#task#2/#task#6).

Cause 3 of 4: RegisterTaskDefinition answers 200 with requiresAttributes empty where AWS returns the derived entry as the list's first element (fixture ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected, step task#2).
AWS: as Cause 1; here the recorded list's element [0] is the derived docker-remote-api attribute, so for this definition the derived capability is the whole list.
Emulator: nothing at that position. Replay detail verbatim: '$.taskDefinition.requiresAttributes[0]: missing (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}, got None)'.
Why: same client consequence as Cause 1, on a definition carrying placement constraints — placement pre-flight and golden-body assertions diverge.
Fix: same derivation in the RegisterTaskDefinition handler; this cause confirms the list is emitted empty (not merely missing one member) for definitions whose only requirement is the derived capability.
Traces: ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected#task#2 (cluster also covers ecs-task-set-epoch-millisecond-timestamps#task#4).

Cause 4 of 4: DescribeTaskDefinition serves the same definition with requiresAttributes[0] absent (fixture ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected, step task#5).
AWS: as Cause 2.
Emulator: '$.taskDefinition.requiresAttributes[0]: missing (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}, got None)'.
Why: as Cause 2 — the registered revision reads back without the capability requirement.
Fix: as Cause 2 (task-definition state).
Traces: ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected#task#5 (cluster also covers ecs-task-set-epoch-millisecond-timestamps#task#8).

NOTE on the nearest open issue: 20261221T070049Z-ecs-registertaskdefinition-omits-the-derived-docker-remote-api.md reports the same derivation gap but is keyed to fixture pipes-ecs-target-placement-expression-length-bound#setup#5. Replay reports owned_by EMPTY for all four clusters here, so that issue carries none of these replay keys and closing it will not exercise these steps.

## Evidence
Replay of trace set simparity-wire-aws-v1 (193 fixtures, 2138 steps, 67 mismatched). All four clusters: expected_status 200, actual_status 200 — body-only divergence, verdict mismatch, owned_by empty, stub_path empty.

Cause 1 — ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers#task#3, RegisterTaskDefinition, key service=ecs|RegisterTaskDefinition|status=200->200|keys=$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"], affected_count 11.
  Expected: requiresAttributes contains {'name': 'com.amazonaws.ecs.capability.docker-remote-api.<derived version>'}. Actual: None at that selector.

Cause 2 — ecs-register-task-definition-awsvpc-refuses-container-hostname#task#4, DescribeTaskDefinition, same selector, affected_count 10.

Cause 3 — ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected#task#2, RegisterTaskDefinition, key ...|keys=$.taskDefinition.requiresAttributes[0], affected_count 2.
  Expected: requiresAttributes[0] = {'name': 'com.amazonaws.ecs.capability.docker-remote-api.<derived version>'}. Actual: None.

Cause 4 — ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected#task#5, DescribeTaskDefinition, key ...|keys=$.taskDefinition.requiresAttributes[0], affected_count 2.

Fixed vs variable: 'com.amazonaws.ecs.capability.docker-remote-api.' is fixed text; the trailing version is derived from the submitted definition and the recorded 1.21 is one instance of it, not a literal requirement.

Smithy cited: TaskDefinition.requiresAttributes -> RequiresAttributes (list of Attribute; Attribute.name required, 1-128 chars); RegisterTaskDefinition/DescribeTaskDefinition both return TaskDefinition. The derived name set is recorded behavior only (the model documents the member but not the derivation).

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Call replay_wire_corpus() for trace set simparity-wire-aws-v1.
3. Cause 1: fixture ecs-awsvpc-task-definition-refuses-extra-hosts-and-dns-servers, step task#3 — RegisterTaskDefinition; read taskDefinition.requiresAttributes in the 200 body and look for the derived com.amazonaws.ecs.capability.docker-remote-api.<version> attribute.
4. Cause 2: fixture ecs-register-task-definition-awsvpc-refuses-container-hostname, step task#4 — DescribeTaskDefinition on the revision just registered; the same attribute is absent, showing the gap is in the derivation/state.
5. Cause 3: fixture ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected, step task#2 — RegisterTaskDefinition; requiresAttributes[0] is absent where AWS returns the derived entry.
6. Cause 4: same fixture, step task#5 — DescribeTaskDefinition; requiresAttributes[0] is still absent.
7. Re-replay all four steps to confirm the fix; each must answer 200 with the derived capability attribute present in requiresAttributes.
