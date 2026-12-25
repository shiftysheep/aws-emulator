Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-alarm-echoes-declared-period cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-workflow
Issue-Key: cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-alarm-echoes-declared-period|_assert_children_are_real_stacks#28|AssertionError|assert (labels[:4] == [repo["registryId"], "dkr", "ecr", ctx.region] and len(labels) > 4
Issue-Key: cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-workflow|_assert_children_are_real_stacks#28|AssertionError|assert (labels[:4] == [repo["registryId"], "dkr", "ecr", ctx.region] and len(labels) > 4
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 300feb49c350b7cd891abab1f21ce7efc1a91acf

# cloudformation__cloudwatch__ecr__ecs__elbv2__logs: ECR repositoryUri for a nested-stack-created AWS::ECR::Repository is a bare <host>:<port>/<name>, carrying no <registryId>.dkr.ecr.<region> registry authority

> _Note: this issue was identified against the code base at commit `300feb49c350b7cd891abab1f21ce7efc1a91acf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRepositories

## Description
One net-new root cause, grounded in both surviving failing checks of this service group (neither is marked ALREADY FILED nor OWNED in this run's report).

Cause 1 of 1: the ECR repository that the nested microservice-platform stack's ServiceStack child declares (AWS::ECR::Repository) is read back through ECR itself with a repositoryUri that is not a registry DNS name at all. Failing checks: cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-alarm-echoes-declared-period, cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-workflow.

AWS: Smithy: com.amazonaws.ecr#Repository$repositoryUri — "The URI for the repository. You can use this URI for container image push and pull operations." On AWS that URI is always the registry authority followed by a single path segment naming the repository: <registryId>.dkr.ecr.<region>.<domain>/<repositoryName>, i.e. the host splits on '.' into [registryId, 'dkr', 'ecr', <region>, ...<domain labels>] with at least one non-empty domain label after the region, and the path component equals Repository$repositoryName exactly. registryId is the same value the response reports in Repository$registryId and region is the request's region; the trailing domain labels are the deployment's own domain (on commercial AWS, amazonaws.com), so the domain itself is not the requirement — the leading <registryId>.dkr.ecr.<region>. labels and the single <repositoryName> path segment are. The same shape is required of CreateRepository's and DescribeRepositories' repositoryUri, since clients concatenate it with ':<tag>' or '@<digest>' to form image references used in ECS task definitions.

Emulator: DescribeRepositories answers repositoryUri as the emulator's bare listener authority plus the repository name — of the general form '<host>:<port>/<repositoryName>'. There are no 'dkr'/'ecr'/<region> labels, no registryId label, and the host carries a port, so splitting the authority on '.' never yields [registryId, 'dkr', 'ecr', <region>, ...]. The check's assertion fails with the tuple (repositoryUri, repositoryName), the first element being the host:port/name form and the second the plain repository name. registryId is reported correctly in the response body but is absent from the URI.

Why: every container workflow derives an image reference from repositoryUri. A client that pushes to, or pins an ECS task definition image to, '<repositoryUri>@<digest>' gets a reference with no registry host, so docker/ECS cannot resolve a registry, and any client that parses the URI to recover the account id or the region (a very common way to discover the registry for a `docker login`/GetAuthorizationToken flow) recovers nothing. The nested-stack platform scenario cannot even get past verifying its child stacks' resources, so every later assertion in those two checks (cross-stack reference resolution, log-group retention, the CloudWatch alarm echoing its declared period, the rollback path) is never reached.

Fix: the ECR repository state/serializer that mints repositoryUri — the ECR CreateRepository and DescribeRepositories handlers and the shared repository-URI construction behind them — must compose the URI from the repository's registryId, the literal 'dkr.ecr', the request region and the deployment domain, with the repository name as the single path segment, instead of echoing the emulator's listener host:port. The CloudFormation AWS::ECR::Repository resource's attributes (RepositoryUri) must be fed from that same value.

Traces: cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-alarm-echoes-declared-period (fails at step 'children', _assert_children_are_real_stacks, assertion on repositoryUri label structure); cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-workflow (same step, same assertion).

Related already-filed issues, named here because none of them carries either of these checks' replay keys and this run's report therefore does not mark these checks as owned: 20261124T024116Z-ecr-repositoryuri-is-served-as-the-emulator-s.md and 20261129T200734Z-ecr-repositoryuri-is-published-on-the-unserved-localhost.md describe the same ECR defect reached through the plain ecr service; 20261225T014942Z-ecr-public-iam-createrepository-describerepositories-publish-repositoryuri-as.md and 20261224T162420Z-ecr-public-publishes-registryuri-repositoryuri-on-the-unreachable--r2.md are the ECR Public analogue; 20261221T054321Z-ecr-getauthorizationtoken-proxyendpoint-is-the-emulator-listener-address.md is the same substitution on GetAuthorizationToken$proxyEndpoint. 20261213T071006Z-cloudformation-cloudwatch-ecr-ecs-elbv2-logs-the-nested--r3.md is filed against this same service group but for the ALB DNSName, a different member.

## Evidence
Suite run: 658/775 passed. Service cloudformation__cloudwatch__ecr__ecs__elbv2__logs scored 0/2 (0%), 2 failed; neither failure is marked ALREADY FILED or OWNED.

[mismatch] cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-alarm-echoes-declared-period
  File "...alarm_echoes_declared_period.py", line 129, in <lambda>
    legs.step("children", lambda: _assert_children_are_real_stacks(ctx, parent, repo_name, state))
  File "...alarm_echoes_declared_period.py", line 781, in _assert_children_are_real_stacks
    assert (labels[:4] == [repo["registryId"], "dkr", "ecr", ctx.region] and len(labels) > 4
  AssertionError: ('127.0.0.1:43351/sim2real-xsvc-repo-b518957276d6', 'sim2real-xsvc-repo-b518957276d6')

[mismatch] cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-workflow
  File "...platform_workflow.py", line 785, in _assert_children_are_real_stacks
    assert (labels[:4] == [repo["registryId"], "dkr", "ecr", ctx.region] and len(labels) > 4
  AssertionError: ('127.0.0.1:36213/sim2real-xsvc-repo-dfaa03499af2', 'sim2real-xsvc-repo-dfaa03499af2')

The check's own comment states the requirement: "repositoryUri is <registryId>.dkr.ecr.<region>.<domain>/<name>; the domain is the target's."

Expected (AWS): DescribeRepositories(repositoryNames=[<name>]).repositories[0].repositoryUri has an authority whose '.'-separated labels begin [<that repository's registryId>, 'dkr', 'ecr', <request region>] followed by at least one further non-empty domain label, and whose single path segment equals repositoryName.

Actual (emulator): repositoryUri is '<emulator-host>:<port>/<repositoryName>' — authority labels do not begin with registryId/'dkr'/'ecr'/<region>. The host, port, generated repository name and registry id differ per run and are not part of the requirement; the label structure is.

## Steps to Reproduce
1. Create a parent CloudFormation stack (platform-parent.yaml) with three AWS::CloudFormation::Stack children: a network child, a service child and an observability child.
2. The service child declares an AWS::ECR::Repository (logical id ImageRepository) with ImageScanningConfiguration.ScanOnPush true and a lifecycle policy expiring untagged images, plus an ECS cluster, task definition and service.
3. Wait for the parent and all three children to reach CREATE_COMPLETE.
4. Call ecr.describe_repositories(repositoryNames=[<the declared repository name>]) and read repositories[0].
5. Split repositoryUri on the first '/' into authority and path, and split the authority on '.'.
   -> AWS: the first four labels are [repositories[0].registryId, 'dkr', 'ecr', <region>], at least one further non-empty domain label follows, and the path equals repositories[0].repositoryName.
   -> Emulator: the authority is the emulator's '<host>:<port>' with no such labels (e.g. '127.0.0.1:43351/sim2real-xsvc-repo-<id>'), so the assertion fails and the nested-stack scenario never reaches its later legs.
