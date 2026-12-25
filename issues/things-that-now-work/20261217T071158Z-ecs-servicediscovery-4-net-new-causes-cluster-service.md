Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__servicediscovery.cluster-default-namespace-new-name-provisions-cloud-map-http-namespace ecs__servicediscovery.cluster-default-namespace-arn-deleted-in-cloud-map-rejected ecs__servicediscovery.namespace-holding-service-connect-service-delete-rejected ecs__servicediscovery.service-connect-without-namespace-registers-in-cluster-default-namespace
Issue-Key: ecs__servicediscovery.cluster-default-namespace-new-name-provisions-cloud-map-http-namespace|run#12|AssertionError|assert ns_arn.startswith(prefix), f"the cluster names namespace {ns_arn!r}, not a Cloud Map namespace ARN here"
Issue-Key: ecs__servicediscovery.cluster-default-namespace-arn-deleted-in-cloud-map-rejected|_refusal#14|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {answer!r}")
Issue-Key: ecs__servicediscovery.namespace-holding-service-connect-service-delete-rejected|_until#14|Timeout|time.sleep(2)
Issue-Key: ecs__servicediscovery.service-connect-without-namespace-registers-in-cluster-default-namespace|_wait_for#15|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.servicediscovery#Route53AutoNaming_v20170314
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ecs__servicediscovery: 4 net-new causes — cluster Service Connect defaults are stored verbatim instead of provisioning a Cloud Map namespace, a deleted namespace ARN is accepted, and namespace/service-connect coupling never settles

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Four net-new root causes in the ECS <-> Cloud Map coupling for cluster Service Connect defaults.

Cause 1 of 4: a cluster's `serviceConnectDefaults.namespace` given as a NAME is stored verbatim instead of provisioning a Cloud Map HTTP namespace and reporting its ARN.
AWS: when CreateCluster/UpdateCluster is given a namespace name that does not exist, ECS creates a Cloud Map HTTP namespace with that name and the cluster reads back `serviceConnectDefaults.namespace` as the namespace ARN (`arn:aws:servicediscovery:<region>:<account>:namespace/<ns-id>`).
Emulator: the cluster reads back the bare name — "the cluster names namespace 'sim2real-xsvc-scnew-…', not a Cloud Map namespace ARN here" — and no namespace is created in Cloud Map.
Why: a client that resolves the cluster default through Cloud Map finds nothing, and Service Connect services created without an explicit namespace have no namespace to join.
Fix: the CreateCluster/UpdateCluster serviceConnectDefaults handling (provision-or-resolve the namespace and store its ARN) in cluster state.
Traces: ecs__servicediscovery.cluster-default-namespace-new-name-provisions-cloud-map-http-namespace.

Cause 2 of 4: a cluster accepts a `serviceConnectDefaults.namespace` ARN for a namespace that has been deleted in Cloud Map.
AWS: the namespace ARN is resolved at the call; a deleted namespace is refused with a 400 InvalidParameterException naming the namespace, and no cluster default is set.
Emulator: HTTP 200 with the cluster reading back `serviceConnectDefaults: {'namespace': 'arn:aws:servicediscovery:…:namespace/ns-7yztrvlptlz1cuhp'}` for a namespace that no longer exists.
Why: the cluster carries a dangling default; every Service Connect service created from it points at nothing, with no error at configuration time.
Fix: CreateCluster/UpdateCluster validation of serviceConnectDefaults against Cloud Map state.
Traces: ecs__servicediscovery.cluster-default-namespace-arn-deleted-in-cloud-map-rejected.

Cause 3 of 4: deleting a Cloud Map namespace that still holds a Service Connect service is never refused observably.
AWS: DeleteNamespace for a namespace with registered services is refused (ResourceInUse), so the ECS service's registration keeps the namespace alive.
Emulator: the check is killed at its 60 s budget with nothing graded — the Service Connect registration never materialises in Cloud Map, so the in-use condition cannot arise.
Why: a client can delete a namespace that AWS protects, silently breaking discovery for the services in it.
Fix: Service Connect registration into Cloud Map (so namespace in-use accounting exists) and the DeleteNamespace in-use check.
Traces: ecs__servicediscovery.namespace-holding-service-connect-service-delete-rejected.

Cause 4 of 4: a Service Connect service created without a namespace never registers in the cluster's default namespace.
AWS: with no `namespace` in the service's serviceConnectConfiguration, ECS registers it in the cluster's `serviceConnectDefaults` namespace and the Cloud Map service appears there.
Emulator: the check is killed at its 60 s budget with nothing graded — no registration appears in the default namespace.
Why: the cluster default has no effect, so clients relying on it get unroutable services.
Fix: the Service Connect reconciliation path's namespace resolution (service namespace -> cluster default).
Traces: ecs__servicediscovery.service-connect-without-namespace-registers-in-cluster-default-namespace.

## Evidence
1: "the cluster names namespace 'sim2real-xsvc-scnew-35744c3b5e55', not a Cloud Map namespace ARN here".
2: expected a 400 for a deleted namespace ARN; actual HTTP 200 with `{'cluster': {... 'serviceConnectDefaults': {'namespace': 'arn:aws:servicediscovery:us-west-2:000000000000:namespace/ns-7yztrvlptlz1cuhp'}}}`.
3/4: "Error: Check timed out after 60.0s" — the Service Connect registration never appears in Cloud Map.

## Steps to Reproduce
1. CreateCluster with `serviceConnectDefaults={'namespace': '<new-name>'}` and read DescribeClusters — the bare name is returned and no Cloud Map namespace exists (cause 1).
2. Create a Cloud Map HTTP namespace, delete it, then CreateCluster with its ARN as the service-connect default — accepted (cause 2).
3. Create a service with serviceConnectConfiguration in a namespace and call DeleteNamespace (cause 3).
4. Create a service with serviceConnectConfiguration and no namespace against a cluster that has a default, then list the Cloud Map services in that namespace (cause 4).
