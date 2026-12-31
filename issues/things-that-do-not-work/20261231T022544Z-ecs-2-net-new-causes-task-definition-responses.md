Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-register-task-definition-refuses-references-to-undeclared-containers
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-register-task-definition-refuses-references-to-undeclared-containers ecs-task-set-external-deployment-workflow ecs-taskset-basic-lifecycle ecs-taskset-lifecycle ecs-taskset-lifecycle-ec2 ecs-taskset-multiple-primary-switch ecs-taskset-primary-promotion
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.revision
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.taskDefinitionArn
Issue-Key: ecs|UpdateServicePrimaryTaskSet|2xx->2xx|$.taskSet.serviceArn
Issue-Related: 20261229T184926Z-ecs-task-definition-responses-omit-the-derived-requiresattributes--r2.md
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: ad85106e5c967c3921d0572f73b0c8d2c820ce51

# ecs: 2 net-new causes — task-definition responses mint the wrong revision/ARN and UpdateServicePrimaryTaskSet reports a cluster-qualified serviceArn

> _Note: this issue was identified against the code base at commit `ad85106e5c967c3921d0572f73b0c8d2c820ce51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
2 causes. Both are ECS responses that return an identity value (a task-definition revision/ARN, a task set's serviceArn) that does not match the one AWS returns for the same request, so every reference a client builds from the response names a resource AWS does not have.

Cause 1 of 2: RegisterTaskDefinition mints a family's first ACCEPTED revision as revision 3, and returns the matching ':3' taskDefinitionArn.
  AWS: Smithy: TaskDefinition.revision is documented "The revision of the task in a particular family. ... When you register a task definition for the first time, the revision is 1. Each time that you register a new revision of a task definition in the same family, the revision value always increases by one." Recorded behavior shows the number is allocated only to a registration AWS ACCEPTS: the two preceding registrations in this fixture are refused (400 ClientException, a dependsOn naming a container that is not declared), so the next accepted registration is revision 1 and its taskDefinitionArn ends ':1'. The requirement is the relationship — the Nth accepted registration in a family is revision N and its ARN ends ':<N>' — not the literal family name, account or region in the recording. The response also omits the derived requiresAttributes entry 'com.amazonaws.ecs.capability.docker-remote-api.1.21'; that part is already owned by the open issue 20261229T184926Z-ecs-task-definition-responses-omit-the-derived-requiresattributes--r2.md.
  Emulator: HTTP 200 with $.taskDefinition.revision = 3 where 1 is required, and $.taskDefinition.taskDefinitionArn ending ':3' instead of ':1'. The emulator allocates the family counter per ATTEMPT, so the two registrations it wrongly accepted (that acceptance itself is owned by 20261229T184926Z-ecs-registertaskdefinition-and-gateway-listing-enum-validation-diverges.md) consumed revisions 1 and 2.
  Why: a client stores the returned ARN and uses it for CreateService/UpdateService/RunTask. On AWS that ARN is ':1'; against the emulator it is ':3', so the client pins every later call to a revision that does not exist on AWS, and 'latest revision' arithmetic is off by the number of refused attempts.
  Fix: the RegisterTaskDefinition handler's state mutation — the family's revision counter must be advanced only after validation succeeds, so a refused registration consumes no number; the response serializer then reports the allocated revision and builds the ARN from it.
  Note: the open issue 20261229T184926Z-ecs-task-definition-revision-numbering-advances-for-registrations.md describes this same root cause and even names this step in its prose, but its Issue-Trace-Ids carry bare fixture ids with no '#step' half, so this cluster's replay key is NOT bound to it and the replay reports it unowned — it is filed here so the fix is gated on a step that actually exercises it.
  Traces: ecs-register-task-definition-refuses-references-to-undeclared-containers#task#4 (RegisterTaskDefinition, expected 200 / actual 200, field-level mismatch).

Cause 2 of 2: UpdateServicePrimaryTaskSet returns taskSet.serviceArn in the cluster-qualified long form instead of the service ARN AWS returns there.
  AWS: Smithy: TaskSet.serviceArn is "The Amazon Resource Name (ARN) of the service the task set exists in"; the model constrains nothing further, so recorded behavior only. The recording shows this operation's response carrying the service ARN WITHOUT a cluster-name segment — arn:aws:ecs:<region>:<account>:service/<service-name> — while TaskSet.clusterArn separately carries the cluster. The requirement is the ARN's shape (resource part 'service/<service-name>', one segment); the region, account and the generated service/cluster names in the recording are environment values.
  Emulator: HTTP 200 whose $.taskSet.serviceArn inserts the cluster name before the service name — resource part 'service/<cluster-name>/<service-name>' — e.g. '...:service/<cluster>/<service>' where '...:service/<service>' is required. Hypothesis: one shared long-form service-ARN builder is used for every response, so this operation does not reproduce the form its recorded response uses.
  Why: a client that feeds the returned serviceArn straight back into DescribeServices/UpdateService, or stores it as the service's identity, carries an ARN string that differs from AWS's for the same service, and any equality check against an ARN obtained from AWS (or from another ECS call) fails.
  Fix: the UpdateServicePrimaryTaskSet handler's response serializer / the task-set-to-wire projection that fills serviceArn.
  Traces: ecs-task-set-external-deployment-workflow#task#10 (representative of 8 affected steps: ecs-taskset-basic-lifecycle#task#9, ecs-taskset-lifecycle#task#9, ecs-taskset-lifecycle-ec2#task#9, ecs-taskset-multiple-primary-switch#task#8 and #task#10, ecs-taskset-primary-promotion#task#6 and #task#8).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 2308 steps, 2215 passed, 92 mismatched, score 96.0%, emulator_up=true, bootstrap_signal=false, 33 divergence clusters. 31 clusters carry an owned_by open issue and were skipped; these are the 2 with owned_by == [].

Cause 1 — cluster index 21, verdict=mismatch, service=ecs, operation=RegisterTaskDefinition, expected_status=200, actual_status=200, fixture ecs-register-task-definition-refuses-references-to-undeclared-containers step task#4:
  $.taskDefinition.revision: value_mismatch (expected 1, got 3)
  $.taskDefinition.taskDefinitionArn: value_mismatch (expected '...:task-definition/<family>:1', got '...:task-definition/<family>:3')
  $.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]: missing (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}, got None)
  Context from the same fixture: task#1/task#2 expected 400 ClientException "Cannot depend on container + 'ghost' because it does not exist" but answered 200 (owned elsewhere), which is what consumed revisions 1 and 2.

Cause 2 — cluster index 33, verdict=mismatch, service=ecs, operation=UpdateServicePrimaryTaskSet, expected_status=200, actual_status=200, fixture ecs-task-set-external-deployment-workflow step task#10, affected_count=8:
  $.taskSet.serviceArn: value_mismatch (expected 'arn:aws:ecs:<region>:<account>:service/<service-name>', got 'arn:aws:ecs:<region>:<account>:service/<cluster-name>/<service-name>')
  The same mismatch repeats in ecs-taskset-basic-lifecycle#task#9, ecs-taskset-lifecycle#task#9, ecs-taskset-lifecycle-ec2#task#9, ecs-taskset-multiple-primary-switch#task#8 and #task#10, ecs-taskset-primary-promotion#task#6 and #task#8 — i.e. every UpdateServicePrimaryTaskSet in the corpus, so it is the operation's serializer and not one fixture's data.

## Steps to Reproduce
Cause 1:
1. Replay fixture ecs-register-task-definition-refuses-references-to-undeclared-containers. Steps task#1 and task#2 register task definitions whose containerDefinitions[].dependsOn names an undeclared container; AWS refuses both with 400 ClientException.
2. Step task#4 registers a valid definition in the same family. Inspect the RegisterTaskDefinition response: $.taskDefinition.revision must be 1 and $.taskDefinition.taskDefinitionArn must end ':1'. The emulator answers revision 3 and an ARN ending ':3'.

Cause 2:
1. Replay fixture ecs-task-set-external-deployment-workflow up to step task#10 (UpdateServicePrimaryTaskSet on an EXTERNAL-deployment service), or any of ecs-taskset-basic-lifecycle#task#9, ecs-taskset-lifecycle#task#9, ecs-taskset-lifecycle-ec2#task#9, ecs-taskset-multiple-primary-switch#task#8/#task#10, ecs-taskset-primary-promotion#task#6/#task#8.
2. Inspect $.taskSet.serviceArn in the 200 response: it must be arn:aws:ecs:<region>:<account>:service/<service-name>. The emulator returns arn:aws:ecs:<region>:<account>:service/<cluster-name>/<service-name>.
