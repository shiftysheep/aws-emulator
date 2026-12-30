Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__eks.cluster-create-list-delete-recorded-as-management-events cloudtrail__eks.delete-cluster-of-unknown-name-rejected-and-recorded-with-its-error
Issue-Key: cloudtrail__eks.cluster-create-list-delete-recorded-as-management-events|_listed#17|KeyError|request_ids.add(page["ResponseMetadata"]["RequestId"])
Issue-Key: cloudtrail__eks.delete-cluster-of-unknown-name-rejected-and-recorded-with-its-error|_await_event#12|AssertionError|raise AssertionError(f"no {event_name} event reached the event history in {cap:.0f}s")
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# cloudtrail__eks: 2 causes — EKS responses carry no request id, and no EKS API call is ever recorded in CloudTrail event history

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCluster

## Description
Two net-new root causes in the EKS/CloudTrail surface.

Cause 1 of 2: EKS responses carry no request id.
AWS: EKS (Smithy: sdkId `EKS`, protocol restJson1, endpointPrefix `eks`) returns a request id header on every response, success or failure; botocore surfaces it as `ResponseMetadata.RequestId` and a CloudTrail record of the same call carries it as `requestID`, which is how a call is joined to its audit record. Recorded behavior only for the header's name/format: a non-empty opaque id on every response.
Emulator: the header is absent, so `ResponseMetadata` has no `RequestId` key at all — a plain `KeyError: 'RequestId'` when a client reads it, on `ListClusters` pages and on `CreateCluster`. No request id means the response cannot be correlated with anything.
Why: any client that logs or reports a request id for support, that retries idempotently keyed on it, or that joins a call to its audit record, crashes or loses attribution on every EKS call.
Fix: the EKS crate's response serialization — the common response-header path that must emit the request-id header on every operation's success and error responses.
Traces: cloudtrail__eks.cluster-create-list-delete-recorded-as-management-events (KeyError 'RequestId' on a ListClusters page's ResponseMetadata).

Cause 2 of 2: no EKS API call reaches CloudTrail event history.
AWS: EKS management calls are recorded by CloudTrail under eventSource `eks.amazonaws.com` (Smithy: awsService.cloudTrailEventSource = `eks.amazonaws.com`) and are returned by LookupEvents within the event-history delivery delay. A refused `DeleteCluster` of a name that was never created is recorded as eventName `DeleteCluster`, `readOnly: false`, `errorCode: ResourceNotFoundException`, no `errorMessage`, `awsRegion` the caller's Region, `recipientAccountId` the caller's account, and `responseElements` `{clusterName: <the requested name>, message: "No cluster found for name: <that name>."}` — the message's fixed text is `No cluster found for name: ` and a trailing `.`, with the cluster name taken from the request. An accepted `ListClusters` is recorded with `readOnly: true`, no errorCode, and `requestParameters.maxResults` echoing the submitted page size.
Emulator: the refusals themselves are correct (DeleteCluster and DescribeCluster of the unknown name both answer ResourceNotFoundException with that message), but event history never lists the call: LookupEvents on EventName=DeleteCluster returns nothing for the whole budget, and the accepted ListClusters control record is equally absent.
Why: an account cannot audit EKS at all — no EKS create/delete/refusal is observable in event history, so compliance rules, security detections and any CloudTrail-driven automation keyed on eks.amazonaws.com never fire.
Fix: the CloudTrail recording path for the EKS crate's operations (emitting an AwsApiCall record with eventSource eks.amazonaws.com, the request parameters, and errorCode/responseElements on a refusal) and its ingestion into event history.
Traces: cloudtrail__eks.delete-cluster-of-unknown-name-rejected-and-recorded-with-its-error; cloudtrail__eks.cluster-create-list-delete-recorded-as-management-events.

## Evidence
Cause 1 — Verdict error, detail: `request_ids.add(page["ResponseMetadata"]["RequestId"]) ... KeyError: 'RequestId'` in check_cloudtrail__eks_cluster_create_list_delete_recorded_as_management_events.py:149. Expected: ResponseMetadata.RequestId present (a non-empty id) on every EKS response. Actual: the key does not exist — no request-id header was sent.

Cause 2 — Verdict mismatch, detail: `AssertionError: no DeleteCluster event reached the event history in 30s` from check_cloudtrail__eks_delete_cluster_of_unknown_name_rejected_and_recorded_with_its_error.py:58, after `delete_cluster`/`describe_cluster` of the unknown name were both correctly refused with (`ResourceNotFoundException`, `No cluster found for name: <name>.`). Expected: a LookupEvents record {eventSource: eks.amazonaws.com, eventName: DeleteCluster, readOnly: false, errorCode: ResourceNotFoundException, errorMessage: null, awsRegion: <region>, recipientAccountId: <account>} with responseElements {clusterName: <name>, message: "No cluster found for name: <name>."}, plus a ListClusters record with readOnly true and requestParameters.maxResults echoing the page size. Actual: no record for either call.

## Steps to Reproduce
Cause 1:
1. Call eks.list_clusters(maxResults=67) (or eks.create_cluster(...)).
2. Read response["ResponseMetadata"]["RequestId"] — present on AWS, KeyError against the emulator.

Cause 2:
1. Call eks.list_clusters(maxResults=59) and keep its request id; call eks.delete_cluster(name=<a name never created>) and observe the ResourceNotFoundException.
2. Poll cloudtrail.lookup_events(LookupAttributes=[{AttributeKey: EventName, AttributeValue: DeleteCluster}], StartTime=<5 minutes ago>).
3. AWS returns the refused DeleteCluster record (errorCode ResourceNotFoundException, readOnly false, responseElements naming the cluster and the refusal message) and a ListClusters record; the emulator returns no EKS records at all.
