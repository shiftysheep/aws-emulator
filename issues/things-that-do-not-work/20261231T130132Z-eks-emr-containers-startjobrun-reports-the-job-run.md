Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks__emr-containers.job-submitter-classification-shapes-the-submitter-pod
Issue-Key: eks__emr-containers.job-submitter-classification-shapes-the-submitter-pod|_poll#55|AssertionError|raise AssertionError(f"{label}: still {value!r} after {budget_s:.0f}s")
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend com.amazonaws.emrcontainers#AwsChicagoWebService
Issue-Commit: 0f8be64b33af91a1b4565a871c71c81fc0ff7b51

# eks__emr-containers: StartJobRun reports the job run RUNNING but creates no job submitter pod in the virtual cluster's namespace, so emr-job-submitter classification properties never reach the cluster

> _Note: this issue was identified against the code base at commit `0f8be64b33af91a1b4565a871c71c81fc0ff7b51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
Cause 1 of 1: a job run admitted to a virtual cluster has no in-cluster job submitter pod.
AWS: Smithy: StartJobRun (POST /virtualclusters/{virtualClusterId}/jobruns) takes configurationOverrides (ConfigurationOverrides) and returns the job run id; beyond the model, AWS documents the 'emr-job-submitter' classification, whose properties configure the job submitter pod EMR on EKS creates in the virtual cluster's Kubernetes namespace. A job run that is not in a terminal state has exactly one such pod — a pod carrying a 'job-runner' container — scheduled onto a node of the cluster (spec.nodeName set), and the classification's properties shape it: jobsubmitter.label.<key>=<value> becomes a pod label, jobsubmitter.node.selector.<label>=<value> becomes an entry of spec.nodeSelector (and the pod is placed on a node actually carrying those labels, e.g. topology.kubernetes.io/zone and node.kubernetes.io/instance-type), and jobsubmitter.logging.request.memory becomes the memory request of the submitter's logging container (the container beside job-runner).
Emulator: DescribeJobRun reports the job run in state 'RUNNING', but a GET of /api/v1/namespaces/default/pods through the cluster's Kubernetes endpoint returns no pod with a 'job-runner' container at all — the pod list for the job run is empty for the whole polling budget. The Kubernetes API itself answers (the same check already listed /api/v1/nodes successfully), so this is not an unreachable data plane: the submitter pod is simply never created, and therefore none of the emr-job-submitter properties (label, node selectors, logging container memory request) are applied anywhere.
Why: a client that submits a job run and then inspects or debugs it in the cluster — the documented and only way to see the submitter's placement, labels and logging sidecar — finds nothing, while the control plane claims the run is RUNNING. Pod-level customisation through the emr-job-submitter classification is silently accepted and silently dropped, so node-selector placement and logging-container sizing cannot be verified or relied on.
Note: this is distinct from the already-open 20261229T170000Z-emr-containers-logs-emr-containers-a-submitted-job-run-never-leaves.md, which covers the job-run state machine never leaving RUNNING and no driver logs being delivered; this cause is the absence of the submitter pod and of the classification's effect in the cluster.
Fix: the StartJobRun handler's in-cluster side — the component that materialises the job submitter pod into the virtual cluster's namespace and applies the emr-job-submitter classification properties to it — and the Kubernetes pod state the EKS data plane serves.
Traces: eks__emr-containers.job-submitter-classification-shapes-the-submitter-pod.

## Evidence
Suite reports for eks__emr-containers.job-submitter-classification-shapes-the-submitter-pod:
AssertionError: the job submitter pod of job run 00000000084wnwqcpl0od54gx: still ('RUNNING', []) after 5s
The polled value is (DescribeJobRun state, list of pods in namespace 'default' that have a 'job-runner' container and spec.nodeName set). Expected: exactly one such pod, carrying label sim2real-submitter-mark=<requested value>, spec.nodeSelector containing topology.kubernetes.io/zone=<the node's zone> and node.kubernetes.io/instance-type=m5.xlarge, running on a node labelled with both, and exactly one non-job-runner container requesting memory 300Mi. Actual: the pod list is empty ([]) while the job run state is 'RUNNING'. (The id and the 5s budget are per-run values, not part of the requirement; the requirement is that a non-terminal job run has one scheduled submitter pod shaped by the classification.)

## Steps to Reproduce
1. Create an EKS cluster with a managed node group of m5.xlarge instances and wait for a Ready node; note its topology.kubernetes.io/zone label.
2. emr-containers:CreateVirtualCluster over the cluster's 'default' namespace and create an execution role.
3. StartJobRun(virtualClusterId, clientToken, executionRoleArn, releaseLabel='emr-6.15.0-latest', jobDriver.sparkSubmitJobDriver=SparkPi, configurationOverrides.applicationConfiguration=[{classification:'emr-job-submitter', properties:{'jobsubmitter.label.<key>':'<value>', 'jobsubmitter.node.selector.topology.kubernetes.io/zone':'<zone>', 'jobsubmitter.node.selector.node.kubernetes.io/instance-type':'m5.xlarge', 'jobsubmitter.logging.request.memory':'300Mi'}}]).
4. Poll DescribeJobRun (it reports 'RUNNING') and GET /api/v1/namespaces/default/pods through the cluster endpoint with an EKS bearer token — no pod with a 'job-runner' container is ever listed.
