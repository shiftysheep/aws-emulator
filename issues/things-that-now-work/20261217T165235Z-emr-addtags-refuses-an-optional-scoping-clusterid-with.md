Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr.add-tags-accepts-scoping-cluster-id-longer-than-256-on-a-cluster
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: emr|AddTags|ValidationException
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 4f02d7b3f9495ad1c282d5c3e25cece700799ead

# EMR AddTags refuses an optional scoping ClusterId with ValidationException instead of accepting the request and tagging the resource

> _Note: this issue was identified against the code base at commit `4f02d7b3f9495ad1c282d5c3e25cece700799ead`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddTags

## Description
One net-new root cause in the EMR service (behavioral check group `tagging`).

Cause 1 of 1: AddTags treats the optional `ClusterId` scoping member as an identifier it must resolve, and refuses the whole request when it does not resolve, instead of accepting the request and attaching the tags to `ResourceId`.

AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) `AddTags` input = `ResourceId` (required, target ResourceId, no length/pattern constraint), `Tags` (required, TagList) and `ClusterId` (OPTIONAL, target com.amazonaws.emr#ClusterId, @length min 0 max 256, no @pattern); modeled errors are `InvalidRequestException` (400) and `InternalServerException` (500) only — the model declares no refusal tied to `ClusterId` resolving to an existing cluster. Recorded behavior: AddTags accepts a scoping `ClusterId` of 256 characters AND one of 257 characters on a cluster identified by `ResourceId`, returning an empty 200 AddTagsOutput in both cases, and each request's tag is afterwards listed on the cluster by DescribeCluster beside the tags it already carried. In other words the scoping `ClusterId` is not validated against existing clusters and is not even enforced at the modeled 256-char bound; the tag write is governed by `ResourceId`.

Emulator: the AddTags call that carries the scoping `ClusterId` is refused with HTTP 400, error code (`__type`) `ValidationException` and message `clusterId '<value>' is not valid.` — fixed text `clusterId '` + the rejected value + `' is not valid.`, where the only variable part is the value echoed from the request (in the replay, the cluster's own id padded with `Z` to the length under test; that concrete padded id is a per-run input, not part of the template). Because the call is refused, the tag is never written, so the subsequent DescribeCluster tag set is missing the scoped tag as well. The check never reaches its second call (the 257-character one), so whether that one would also be refused is unknown — both must be accepted.

Why: a client that scopes AddTags with a ClusterId (as the EMR console and the CLI do when tagging a cluster-scoped resource) gets a hard 400 for a request real EMR accepts, and the tag it asked for is silently absent from the resource afterwards. Retrying does not help, since the refusal is deterministic on the input shape, and the error code the client dispatches on (`ValidationException`) is not even one of the two errors the operation models.

Fix: the AddTags handler in the EMR crate and its input validation — the optional `ClusterId` member is a scoping hint, not a lookup key: do not resolve it against cluster state and do not reject the request when it does not match a cluster or exceeds 256 characters; apply the tags to `ResourceId` and return the empty 200 AddTagsOutput.

Traces: behavioral check `emr.add-tags-accepts-scoping-cluster-id-longer-than-256-on-a-cluster`.

Note: open issues 20261217T001156Z-elasticmapreduce-emr-cluster-id-refusals-reword-aws-s-message.md, 20261217T001156Z-elasticmapreduce-emr-length-and-control-character-identifier-refusals-emit.md and 20261216T200805Z-emr-6-causes-identifier-and-pagination-refusals-take.md cover the WORDING and exception type of EMR cluster-id refusals on lookup/list operations where AWS does refuse. None of them carries this check's replay key, and none of them covers this cause: here AWS does not refuse at all, so correcting the message text would leave the divergence in place.

## Evidence
Behavioral replay against the booted emulator (summary: 292/329 checks passed, 33 mismatched, 4 errored, bootstrap_signal false; service `emr` 233/253). The failing check is net-new: not marked ALREADY FILED and not marked OWNED by any open issue.

[error] emr.add-tags-accepts-scoping-cluster-id-longer-than-256-on-a-cluster
  botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the AddTags operation: clusterId 'j-0000000000001ZZZZ…ZZZZ' is not valid.

The check's own text states the expectation it replays from the recording: "AddTags on a cluster accepts a scoping ClusterId of 256 characters and one of 257, and each request's tag is then listed on the cluster beside the tags it already carried." It performs:
  emr.add_tags(ResourceId=cluster_id, Tags=[{Key: owner, Value: data-team}])            -> accepted by the emulator
  emr.add_tags(ResourceId=cluster_id, ClusterId=<cluster_id padded with 'Z' to 256>, Tags=[{Key: scope-at-max, Value: 256}])  -> REFUSED 400 ValidationException
  emr.add_tags(ResourceId=cluster_id, ClusterId=<same, 257 chars>, Tags=[{Key: scope-over-max, Value: 257}])                  -> never reached
and then asserts DescribeCluster tags == {owner: data-team, scope-at-max: 256, scope-over-max: 257, sim2real: emr-cluster}.

Expected: HTTP 200 with an empty AddTagsOutput for both scoped calls, and all four tags present on the cluster.
Actual: HTTP 400, `__type` `ValidationException`, message `clusterId '<echoed value>' is not valid.`, and the scoped tags absent from the cluster.

## Steps to Reproduce
Boot the emulator and replay behavioral check `emr.add-tags-accepts-scoping-cluster-id-longer-than-256-on-a-cluster` (service `emr`, group `tagging`). Equivalently, by hand:
1. RunJobFlow a cluster and note its ClusterId `j-...`.
2. emr.add_tags(ResourceId=<clusterId>, Tags=[{"Key":"owner","Value":"data-team"}]) — expect 200.
3. emr.add_tags(ResourceId=<clusterId>, ClusterId=<clusterId padded with 'Z' to exactly 256 characters>, Tags=[{"Key":"scope-at-max","Value":"256"}]) — expect HTTP 200 and an empty AddTagsOutput. The emulator currently answers HTTP 400 `ValidationException` / `clusterId '<value>' is not valid.`
4. emr.add_tags(ResourceId=<clusterId>, ClusterId=<the same value plus one more 'Z', 257 characters>, Tags=[{"Key":"scope-over-max","Value":"257"}]) — expect HTTP 200 and an empty AddTagsOutput.
5. emr.describe_cluster(ClusterId=<clusterId>) — expect Cluster.Tags to contain owner=data-team, scope-at-max=256 and scope-over-max=257 alongside the tags the cluster was created with.
