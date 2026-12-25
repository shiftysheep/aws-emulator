Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__servicediscovery.service-connect-without-namespace-registers-in-cluster-default-namespace
Issue-Key: ecs__servicediscovery.service-connect-without-namespace-registers-in-cluster-default-namespace|run#16|KeyError|assert deployment["serviceConnectConfiguration"]["namespace"] == default_arn, (
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.servicediscovery#Route53AutoNaming_v20170314
Issue-Commit: e64faf43ad29f361fe52acbaefedcf3d5c3b4045

# ecs__servicediscovery: a Service Connect configuration with no namespace is echoed back without one instead of resolving the cluster's default namespace

> _Note: this issue was identified against the code base at commit `e64faf43ad29f361fe52acbaefedcf3d5c3b4045`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Cause 1 of 1: CreateService with a serviceConnectConfiguration that omits `namespace` does not resolve the cluster's serviceConnectDefaults namespace — the deployment reads back a serviceConnectConfiguration with no `namespace` member at all.
AWS: Smithy ServiceConnectConfiguration.namespace is optional ("The namespace name or full Amazon Resource Name (ARN) of the Cloud Map namespace for use with Service Connect"); when it is omitted, ECS uses the cluster's `serviceConnectDefaults.namespace` and the service's PRIMARY deployment reads back `serviceConnectConfiguration.namespace` as the resolved Cloud Map namespace ARN (arn:aws:servicediscovery:<region>:<account>:namespace/<ns-id>) of that default, with one serviceConnectResources entry whose discoveryName is the task definition's port mapping name and whose discoveryArn is the Cloud Map service created in that default namespace (and nothing created in any other namespace).
Emulator: DescribeServices returns the deployment with a serviceConnectResources entry present but a serviceConnectConfiguration that has no `namespace` key — the check fails with KeyError: 'namespace' at `deployment["serviceConnectConfiguration"]["namespace"]`. The request's configuration is echoed verbatim rather than resolved against the cluster default.
Why: a client that relies on the cluster default (the documented way to avoid repeating the namespace on every service) cannot tell from the API which namespace the service joined, and tooling that reads deployment.serviceConnectConfiguration.namespace to locate the Cloud Map registration crashes or finds nothing; the registration cannot be verified or cleaned up by ARN.
Fix: the CreateService/UpdateService Service Connect path — resolve an omitted serviceConnectConfiguration.namespace from the cluster's serviceConnectDefaults to the Cloud Map namespace ARN and store the resolved value on the deployment, instead of persisting the request as given.
Note: the open issue 20261217T071158Z-ecs-servicediscovery-4-net-new-causes-cluster-service.md lists this check id as its cause 4, but the replay report does NOT mark this check OWNED — its recorded key was a 60 s timeout in _wait_for and the failure is now a graded KeyError at run line 168: the Service Connect resource does materialise now, while the resolved namespace is still absent, so this is the surviving, differently-keyed divergence.
Traces: ecs__servicediscovery.service-connect-without-namespace-registers-in-cluster-default-namespace.

## Evidence
Expected: deployments[0]['serviceConnectConfiguration']['namespace'] == the cluster's serviceConnectDefaults namespace ARN, deployments[0]['serviceConnectResources'][0]['discoveryName'] == the port mapping name ('ledger'), and Cloud Map GetService for that discoveryArn reporting Name 'ledger' in the default namespace. Actual: "KeyError: 'namespace'" raised at `assert deployment["serviceConnectConfiguration"]["namespace"] == default_arn` — the serviceConnectConfiguration returned on the deployment carries no namespace member.

## Steps to Reproduce
1. Create two Cloud Map HTTP namespaces (a default and an unrelated one). 2. CreateCluster with serviceConnectDefaults={'namespace': <default-ns-arn>} and wait for ACTIVE. 3. RegisterTaskDefinition (awsvpc, FARGATE) with a named portMapping 'ledger'. 4. CreateService with serviceConnectConfiguration={'enabled': True, 'services': [{'portName': 'ledger', 'clientAliases': [{'port': 7070}]}]} and NO namespace. 5. DescribeServices and read services[0]['deployments'][0]['serviceConnectConfiguration'] — there is no 'namespace' key; AWS reports the cluster's default namespace ARN.
