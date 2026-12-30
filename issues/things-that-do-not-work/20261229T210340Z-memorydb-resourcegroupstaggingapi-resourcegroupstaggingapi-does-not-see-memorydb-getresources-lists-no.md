Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: memorydb__resourcegroupstaggingapi.memorydb-user-and-acl-listed-by-tag-until-untagged memorydb__resourcegroupstaggingapi.tag-resources-on-an-absent-memorydb-arn-rejected-beside-a-tagged-one memorydb__resourcegroupstaggingapi.tag-resources-unknown-memorydb-user-arn-rejected-beside-tagged-resources
Issue-Key: memorydb__resourcegroupstaggingapi.memorydb-user-and-acl-listed-by-tag-until-untagged|run#17|AssertionError|assert got == both, f"GetResources by tag listed {sorted(got)!r}, expected {sorted(both)!r}"
Issue-Key: memorydb__resourcegroupstaggingapi.tag-resources-on-an-absent-memorydb-arn-rejected-beside-a-tagged-one|run#12|AssertionError|assert set(failed) == {absent_arn}, (
Issue-Key: memorydb__resourcegroupstaggingapi.tag-resources-unknown-memorydb-user-arn-rejected-beside-tagged-resources|run#20|AssertionError|assert tagged["FailedResourcesMap"] == failure, (
Issue-Finder-Service: com.amazonaws.memorydb#AmazonMemoryDB
Issue-Trace-Services: com.amazonaws.memorydb#AmazonMemoryDB com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Commit: 33b9e6974ec82f90afa3dcfbeeccaa36591ff688

# resourcegroupstaggingapi does not see MemoryDB: GetResources lists no tagged MemoryDB resource and TagResources/UntagResources report no failure for absent MemoryDB ARNs

> _Note: this issue was identified against the code base at commit `33b9e6974ec82f90afa3dcfbeeccaa36591ff688`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResources,TagResources,UntagResources

## Description
The Resource Groups Tagging API emulator is not joined to MemoryDB's tag state in either direction: it discovers no MemoryDB resource by tag, and it reports every MemoryDB ARN as successfully tagged whether or not the resource exists. Two causes.

Cause 1 of 2: GetResources returns no MemoryDB resources for a tag the resources carry.
AWS: Smithy: GetResources input TagFilters -> TagFilterList and ResourceTypeFilters -> ResourceTypeFilterList, output ResourceTagMappingList -> ResourceTagMappingList of {ResourceARN, Tags...}. Recorded behavior (https://docs.aws.amazon.com/memorydb/latest/devguide/tagging-resources.html and https://docs.aws.amazon.com/resourcegroupstagging/latest/APIReference/API_GetResources.html): a MemoryDB user and ACL created with a tag are listed by GetResources filtered on that tag — both ARNs with no ResourceTypeFilters, only the user's ARN under ResourceTypeFilters=['memorydb:user'], only the ACL's under ['memorydb:acl'] — and after UntagResource through MemoryDB removes the key from the user, the listing narrows to the ACL alone.
Emulator: GetResources with that TagFilter returns an empty ResourceTagMappingList (HTTP 200), even though MemoryDB's own ListTags shows the tag on both resources.
Why: tag-based discovery is the standard way clients inventory resources across services; an empty answer reads as "nothing is tagged", so cleanup, cost-allocation and policy sweeps silently skip every MemoryDB resource.
Fix: the GetResources handler / the tagging API's resource index — MemoryDB-tagged resources (at least memorydb:user, memorydb:acl, memorydb:parametergroup) must be enumerable from the same tag state MemoryDB's TagResource/ListTags write, with ResourceTypeFilters honoured.
Traces: memorydb__resourcegroupstaggingapi.memorydb-user-and-acl-listed-by-tag-until-untagged.

Cause 2 of 2: TagResources and UntagResources return an empty FailedResourcesMap for ARNs that name no MemoryDB resource.
AWS: Smithy: TagResources/UntagResources output FailedResourcesMap -> map of ResourceARN to FailureInfo {StatusCode, ErrorCode, ErrorMessage}; the operations are partial-success and report each unusable ARN there rather than failing the request (https://docs.aws.amazon.com/resourcegroupstagging/latest/APIReference/API_TagResources.html). Recorded behavior: in a request mixing live and absent MemoryDB ARNs, the live ones are tagged (readable through MemoryDB ListTags) and each absent one appears in FailedResourcesMap keyed by its ARN with StatusCode 400 and MemoryDB's own not-found error — for a parameter-group ARN, ErrorCode 'ParameterGroupNotFoundFault' and ErrorMessage "<group-name> is not present"; for a user ARN, ErrorCode 'UserNotFoundFault' and ErrorMessage "<user-name> is either not present or not available". The fixed text is "is not present" / "is either not present or not available"; the variable part is the resource name taken from the submitted ARN. UntagResources reports the same map. Nothing is created under the absent name.
Emulator: both calls return FailedResourcesMap == {} — every ARN, including ones naming no resource, is reported as succeeded; the existence of the MemoryDB resource behind the ARN is never checked.
Why: a client that reads FailedResourcesMap to learn which ARNs it must fix, retry or re-create is told all 20 ARNs of a batch succeeded, so typos and deleted resources pass unnoticed and the tags it believes are set do not exist.
Fix: the TagResources/UntagResources handlers — resolve each ARN against the owning service's state and populate FailedResourcesMap with that service's not-found ErrorCode, StatusCode 400 and its message, while still applying the tags of the ARNs that did resolve.
Traces: memorydb__resourcegroupstaggingapi.tag-resources-on-an-absent-memorydb-arn-rejected-beside-a-tagged-one, memorydb__resourcegroupstaggingapi.tag-resources-unknown-memorydb-user-arn-rejected-beside-tagged-resources.

## Evidence
Cause 1 — expected GetResources(TagFilters=[{'Key': '<key>', 'Values': ['<marker>']}]) to list ['arn:aws:memorydb:<region>:<account>:acl/<acl>', 'arn:aws:memorydb:<region>:<account>:user/<user>']; actual [] (empty ResourceTagMappingList).
Cause 2 — TagResources(ResourceARNList=[<live parametergroup ARN>, <absent parametergroup ARN>], Tags={...}) expected FailedResourcesMap {'<absent ARN>': {'StatusCode': 400, 'ErrorCode': 'ParameterGroupNotFoundFault', 'ErrorMessage': '<group-name> is not present'}}; actual {}. TagResources and UntagResources over [<user ARN>, <ARN of a user that was never created>, <parametergroup ARN>] expected FailedResourcesMap {'<ghost user ARN>': {'StatusCode': 400, 'ErrorCode': 'UserNotFoundFault', 'ErrorMessage': '<ghost-name> is either not present or not available'}}; actual {} for both.

## Steps to Reproduce
Cause 1: memorydb CreateUser(UserName=<u>, AccessString='on ~app:* +get', AuthenticationMode={'Type':'iam'}, Tags=[{'Key':'<key>','Value':'<marker>'}]) and CreateACL(ACLName=<a>, UserNames=[<u>], Tags=<same>); then resourcegroupstaggingapi GetResources(TagFilters=[{'Key':'<key>','Values':['<marker>']}]) — expect both ARNs; repeat with ResourceTypeFilters=['memorydb:user'] and ['memorydb:acl']; then memorydb UntagResource on the user and re-list — expect only the ACL.
Cause 2: create a MemoryDB parameter group (and a user), build a second ARN of the same shape with a name nothing was created under, and call resourcegroupstaggingapi TagResources(ResourceARNList=[<live ARN>, <absent ARN>], Tags={'k':'v'}) and then UntagResources(ResourceARNList=[...], TagKeys=['k']) — expect FailedResourcesMap to contain exactly the absent ARN with StatusCode 400 and MemoryDB's not-found ErrorCode/ErrorMessage, the live ARNs' tags visible through memorydb ListTags, and memorydb DescribeParameterGroups/ListTags on the absent name still answering its not-found fault.
