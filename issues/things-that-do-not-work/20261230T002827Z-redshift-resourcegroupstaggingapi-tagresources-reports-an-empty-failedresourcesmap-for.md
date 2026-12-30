Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift__resourcegroupstaggingapi.tag-resources-on-a-missing-parameter-group-rejected-beside-one-that-lands
Issue-Key: redshift__resourcegroupstaggingapi.tag-resources-on-a-missing-parameter-group-rejected-beside-one-that-lands|run#14|AssertionError|assert sorted(failed) == [absent_arn], (
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Commit: 441cb91ec7a9446989755e29c04c9a79a9c37f91

# redshift__resourcegroupstaggingapi: TagResources reports an empty FailedResourcesMap for a Redshift parameter-group ARN that does not exist

> _Note: this issue was identified against the code base at commit `441cb91ec7a9446989755e29c04c9a79a9c37f91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResources

## Description
Cause 1 of 1: a TagResources batch naming one existing and one nonexistent Redshift cluster parameter group reports no per-resource failure at all — FailedResourcesMap comes back empty instead of carrying the absent ARN.
AWS: TagResources is a partial-success API: ARNs that cannot be tagged are reported per resource in FailedResourcesMap, keyed by the ResourceARN, with a FailureInfo carrying StatusCode, ErrorCode and ErrorMessage (the resource's own service fault, not a request-level refusal), while the ARNs that can be tagged are tagged. Recorded behavior for a Redshift parameter group: StatusCode 404, ErrorCode "ResourceNotFoundFault", ErrorMessage "parametergroup (<parameterGroupName>) was not found." — the sentence is fixed text and <parameterGroupName> is the name parsed out of the requested ARN. The call itself still answers HTTP 200.
Emulator: TagResources(ResourceARNList=[<existing parametergroup arn>, <absent parametergroup arn>], Tags={...}) answers 200 with FailedResourcesMap holding 0 entries — the absent group is not listed, so the request is reported as wholly successful.
Why: a client relying on the partial-success contract concludes every ARN in the batch was tagged. It cannot tell a typo'd or deleted resource from a tagged one, retries and compliance sweeps that key off FailedResourcesMap never flag the resource, and the silent acceptance can also leave a tag indexed against an ARN that names nothing.
Fix: the TagResources handler's per-resource path for redshift ARNs in the resourcegroupstaggingapi service crate — resolve each ARN against Redshift's own state and, when the parameter group does not exist, add a FailedResourcesMap entry for that ARN with StatusCode 404, ErrorCode ResourceNotFoundFault and the sentence above, while still tagging the ARNs that resolve.
Traces: the failing check id below.

## Evidence
redshift__resourcegroupstaggingapi.tag-resources-on-a-missing-parameter-group-rejected-beside-one-that-lands (mismatch): after CreateClusterParameterGroup(<present>, family redshift-2.0) the check calls TagResources with ResourceARNList=[arn:<partition>:redshift:<region>:<account>:parametergroup:<present>, arn:<partition>:redshift:<region>:<account>:parametergroup:<present>-never].
  expected: HTTP 200 with FailedResourcesMap == { <absent arn>: { StatusCode: 404, ErrorCode: "ResourceNotFoundFault", ErrorMessage: "parametergroup (<absent name>) was not found." } }, the existing group tagged.
  actual:   AssertionError "FailedResourcesMap holds 0 entr(ies); the missing group listed: False" — no per-resource failure reported.
(The group names are this run's values; the defect is the missing FailedResourcesMap entry for an ARN that resolves to nothing.)

## Steps to Reproduce
1. Boot the emulator. CreateClusterParameterGroup(ParameterGroupName=<name>, ParameterGroupFamily='redshift-2.0', Description=...).
2. Build two ARNs of the form arn:<partition>:redshift:<region>:<account>:parametergroup:<name> — one for the group just created, one for a name that was never created (e.g. <name>-never).
3. Call resourcegroupstaggingapi TagResources(ResourceARNList=[<present arn>, <absent arn>], Tags={'sim2real-batch': <value>}) and inspect FailedResourcesMap: the emulator returns it empty. Expect exactly one entry, keyed by the absent ARN, with StatusCode 404, ErrorCode 'ResourceNotFoundFault' and ErrorMessage "parametergroup (<absent name>) was not found."
4. Confirm the present group did get the tag (Redshift DescribeTags and GetResources) and that no parameter group was created for the absent name.
5. Re-replay redshift__resourcegroupstaggingapi.tag-resources-on-a-missing-parameter-group-rejected-beside-one-that-lands.
