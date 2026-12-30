Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks__emr-containers.create-virtual-cluster-absent-namespace-rejected eks__emr-containers.virtual-cluster-second-on-same-namespace-rejected eks__emr-containers.job-submitter-annotation-override-on-submitter-pod eks__emr-containers.job-submitter-classification-shapes-the-submitter-pod
Issue-Key: eks__emr-containers.create-virtual-cluster-absent-namespace-rejected|_refusal#31|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {answer!r}")
Issue-Key: eks__emr-containers.virtual-cluster-second-on-same-namespace-rejected|run#9|AssertionError|assert refused == expected, (
Issue-Key: eks__emr-containers.job-submitter-annotation-override-on-submitter-pod|_submitter_pod#20|AssertionError|raise AssertionError(f"no submitter pod for the job run within {POD_SEEN_S}s: {last}")
Issue-Key: eks__emr-containers.job-submitter-classification-shapes-the-submitter-pod|_poll#55|AssertionError|raise AssertionError(f"{label}: still {value!r} after {budget_s:.0f}s")
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend com.amazonaws.emrcontainers#AwsChicagoWebService
Issue-Commit: 6dd8c415b7c6c1662cda403bd0952b754e616442

# eks__emr-containers: 3 net-new causes — CreateVirtualCluster never checks the namespace exists on the EKS cluster, the duplicate-namespace refusal is mis-worded, and StartJobRun creates no job submitter pod

> _Note: this issue was identified against the code base at commit `6dd8c415b7c6c1662cda403bd0952b754e616442`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVirtualCluster

## Description
Three net-new root causes grounded in behavioral checks the replay report lists under '### eks__emr-containers' and marks neither ALREADY FILED nor OWNED by an open issue's replay key. None is a REOPENS: no call here is refused that a fixed issue claimed to fix.

Cause 1 of 3: CreateVirtualCluster accepts a containerProvider naming a Kubernetes namespace the EKS cluster does not have, and registers a virtual cluster on it.
AWS: Smithy (services/service-com-amazonaws-emrcontainers-awschicagowebservice/smithy-model/com-amazonaws-emrcontainers-awschicagowebservice.json) models CreateVirtualCluster as POST /virtualclusters -> 200 {id, name, arn} with errors ValidationException (400) and ResourceNotFoundException (400). Recorded behavior: when containerProvider.info.eksInfo.namespace names a namespace absent from the referenced EKS cluster, the call is refused with ValidationException and the message 'Required resource <namespace> not found on the cluster. This could be due EMR on EKS not having access to this specific namespace in the cluster. Make sure the namespace is set up properly: https://docs.aws.amazon.com/emr/latest/EMR-on-EKS-DevelopmentGuide/setting-up-cluster-access.html. ' — everything but '<namespace>' is fixed text (note the trailing space), and the namespace is taken from the request; nothing is created (ListVirtualClusters never shows the refused name). Creating the namespace on the cluster and re-sending the identical request then succeeds and the virtual cluster reads back RUNNING, bound to that namespace.
Emulator: the request is accepted with 200 and a virtual cluster id/name/arn are returned for a namespace that does not exist on the cluster, so no refusal is produced at all.
Why: a client that mistypes a namespace, or that registers before the namespace and its RBAC exist, gets a virtual cluster that can never run a job; the failure surfaces much later as unexplained job failures instead of at registration, and the documented remedy link is never shown.
Fix: the emr-containers crate's CreateVirtualCluster handler must resolve containerProvider.info.eksInfo.namespace against the referenced EKS cluster's namespaces (the eks crate's served data plane/state) before admitting the virtual cluster, and refuse with ValidationException carrying AWS's fixed sentence and the requested namespace.
Traces: eks__emr-containers.create-virtual-cluster-absent-namespace-rejected.

Cause 2 of 3: the refusal of a SECOND virtual cluster on a namespace already mapped carries the emulator's own wording instead of AWS's sentence.
AWS: recorded behavior — a second CreateVirtualCluster for the same EKS cluster and namespace is refused with ValidationException and the message 'Unable to create VirtualCluster for clusterId=<eks cluster name> and namespace=<namespace>. A virtual cluster already exists for this cluster and namespace.' The fixed text is 'Unable to create VirtualCluster for clusterId=' / ' and namespace=' / '. A virtual cluster already exists for this cluster and namespace.'; the cluster name and namespace are taken from the request. The message does NOT disclose the holding virtual cluster's id. After the first virtual cluster is terminated, the namespace is free and re-registering returns a new id.
Emulator: the error class is right but the message reads 'A virtual cluster already exists in the namespace <namespace> of container provider <eks cluster name>: <holder id>' — different sentence, different field order, and it leaks the existing virtual cluster id.
Why: a client that branches on the refusal text (or that logs/parses it) does not recognise the conflict, and the wording a caller is told to act on does not match AWS's documented message.
Fix: the emr-containers crate's CreateVirtualCluster handler (its namespace-uniqueness validation) must emit AWS's ValidationException sentence with clusterId and namespace interpolated from the request and no id of the holding cluster.
Traces: eks__emr-containers.virtual-cluster-second-on-same-namespace-rejected.

Cause 3 of 3: StartJobRun reports a RUNNING job run but creates no job submitter pod in the virtual cluster's namespace, so nothing about the submitter is observable.
AWS: Smithy models StartJobRun as POST /virtualclusters/{virtualClusterId}/jobruns -> 200 {id, name, arn, virtualClusterId} with configurationOverrides.applicationConfiguration. Recorded behavior: EMR on EKS creates, in the virtual cluster's namespace, a Kubernetes Job named for the job run id and a job submitter pod owned by it — ownerReferences == [{kind: 'Job', name: <jobRunId>, controller: true}] — carrying the label 'emr-containers.amazonaws.com/job.id' = <jobRunId>; properties of the 'emr-job-submitter' classification shape that pod: 'jobsubmitter.annotation.<key>' lands as the annotation <key> on the pod (and NOT as a label), 'jobsubmitter.label.<key>' lands as the label <key> (and not as an annotation), and the classification's other properties shape the pod's placement and containers. This in-cluster half is recorded behavior only — no Smithy shape covers the pod. The requirement is that the submitter pod exists, is owned by the run's Job, is labelled with the job id, and carries exactly the annotations/labels the emr-job-submitter classification named; the job run id, pod name and namespace are per-run values.
Emulator: DescribeJobRun reports the run RUNNING and echoes the stored applicationConfiguration, but the namespace holds no pod of the run at all — 'no submitter pod for the job run within 300s: 0 pods, none of the job run' and 'the job submitter pod of job run <id>: still ("RUNNING", []) after 5s'. The control plane accepts and advances the run while the data plane creates nothing.
Why: a client that configures the submitter through the emr-job-submitter classification (the documented way to annotate, label or place the submitter) cannot see any of it take effect, and anything that watches for the submitter pod or its Job — log collection, admission policy, scheduling checks — never observes it.
Fix: the emr-containers crate's StartJobRun handler and its job-run state must materialise the run in the EKS cluster's served data plane: a Kubernetes Job named for the job run id plus its submitter pod in the virtual cluster's namespace, owned by that Job, labelled emr-containers.amazonaws.com/job.id=<jobRunId>, with the emr-job-submitter classification's jobsubmitter.annotation.* / jobsubmitter.label.* properties rendered onto the pod's annotations and labels respectively.
Traces: eks__emr-containers.job-submitter-annotation-override-on-submitter-pod, eks__emr-containers.job-submitter-classification-shapes-the-submitter-pod.

## Evidence
Cause 1 — [mismatch] eks__emr-containers.create-virtual-cluster-absent-namespace-rejected:
  Actual (emulator): 'expected a refusal, the call succeeded' — HTTP 200 with {'id': '<vc id>', 'name': '<requested name>', 'arn': 'arn:aws:emr-containers:<region>:<account>:/virtualclusters/<vc id>'} for a containerProvider naming a namespace absent from the cluster.
  Expected (AWS): ValidationException 'Required resource <namespace> not found on the cluster. This could be due EMR on EKS not having access to this specific namespace in the cluster. Make sure the namespace is set up properly: https://docs.aws.amazon.com/emr/latest/EMR-on-EKS-DevelopmentGuide/setting-up-cluster-access.html. ' and nothing created; after the namespace is created on the cluster the identical request succeeds and reads back RUNNING on that namespace.

Cause 2 — [mismatch] eks__emr-containers.virtual-cluster-second-on-same-namespace-rejected:
  Actual (emulator): ('ValidationException', 'A virtual cluster already exists in the namespace default of container provider <eks cluster name>: <existing vc id>').
  Expected (AWS): ('ValidationException', 'Unable to create VirtualCluster for clusterId=<eks cluster name> and namespace=default. A virtual cluster already exists for this cluster and namespace.').

Cause 3 — [mismatch] eks__emr-containers.job-submitter-annotation-override-on-submitter-pod and [mismatch] eks__emr-containers.job-submitter-classification-shapes-the-submitter-pod:
  Actual (emulator): 'no submitter pod for the job run within 300s: 0 pods, none of the job run'; and 'the job submitter pod of job run <jobRunId>: still (\'RUNNING\', []) after 5s' — the run is RUNNING with an empty pod set.
  Expected (AWS): a pod in the virtual cluster's namespace with ownerReferences [('Job', <jobRunId>, true)] and label 'emr-containers.amazonaws.com/job.id' = <jobRunId>, whose metadata.annotations contain the key named by 'jobsubmitter.annotation.<key>' (and not the key named by jobsubmitter.label.*) and whose metadata.labels contain the key named by 'jobsubmitter.label.<key>'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. Cause 1, by hand: create an EKS cluster (API_AND_CONFIG_MAP, creator admin bootstrap) and admit one virtual cluster on an existing namespace as a control; then call emr-containers CreateVirtualCluster with containerProvider {id: <cluster>, type: 'EKS', info: {eksInfo: {namespace: '<a namespace that does not exist>'}}} and observe HTTP 200 instead of the ValidationException; create the namespace via the cluster's Kubernetes API and re-send the identical request to confirm the positive control.
3. Cause 2, by hand: register a virtual cluster on namespace 'default' of an EKS cluster, then CreateVirtualCluster again for the same cluster and namespace with a new name and clientToken; compare the ValidationException message with AWS's 'Unable to create VirtualCluster for clusterId=... and namespace=... .' sentence.
4. Cause 3, by hand: StartJobRun on a RUNNING virtual cluster with configurationOverrides.applicationConfiguration = [{classification: 'emr-job-submitter', properties: {'jobsubmitter.annotation.<k>': '<v>', 'jobsubmitter.label.<k2>': 'lbl'}}]; then `kubectl get pods -n <namespace> -o json` and look for a pod owned by Job <jobRunId> labelled emr-containers.amazonaws.com/job.id=<jobRunId> — none exists.
5. Re-replay all four check ids to confirm the fix.
