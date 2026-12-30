Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resourcegroupstaggingapi__workspaces.ip-group-tags-surface-in-get-resources-and-untag-withdraws-them resourcegroupstaggingapi__workspaces.tagging-api-tags-ip-group-visible-to-workspaces-describe-tags resourcegroupstaggingapi__workspaces.tag-resources-unknown-ip-group-arn-rejected-beside-applied-entry
Issue-Key: resourcegroupstaggingapi__workspaces.ip-group-tags-surface-in-get-resources-and-untag-withdraws-them|_until#12|AssertionError|raise AssertionError(f"{what}: last read was {answer!r}")
Issue-Key: resourcegroupstaggingapi__workspaces.tagging-api-tags-ip-group-visible-to-workspaces-describe-tags|run#11|AssertionError|assert seen == {"sim2real": CHECK, _STAGE: stage}, (
Issue-Key: resourcegroupstaggingapi__workspaces.tag-resources-unknown-ip-group-arn-rejected-beside-applied-entry|_only_failure#15|AssertionError|assert list(failed) == [arn], f"{op} reported failures for {sorted(failed)!r}, expected only the unknown ARN"
Issue-Finder-Service: com.amazonaws.workspaces#WorkspacesService
Issue-Trace-Services: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126 com.amazonaws.workspaces#WorkspacesService
Issue-Commit: 94dbd04fac4549311ed1db249de9cd50eeecff6c

# resourcegroupstaggingapi__workspaces: 3 causes — GetResources never lists WorkSpaces IP groups, TagResources/UntagResources never reach the group's own tags, and an unknown IP-group ARN is reported as tagged

> _Note: this issue was identified against the code base at commit `94dbd04fac4549311ed1db249de9cd50eeecff6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResources

## Description
3 causes. The WorkSpaces tag plane and the Resource Groups Tagging index are disconnected in both directions, and the tagging batch does not validate a WorkSpaces resource's existence. Same family as the already-fixed per-service crossover issues (e.g. 20261117T140330Z-resourcegroupstaggingapi-ssm..., 20261216T213337Z-mq-resourcegroupstaggingapi...); none of them covers workspaces.

Cause 1 of 3: GetResources never returns a WorkSpaces IP access control group, so tags written through WorkSpaces are invisible to the tagging index.
AWS: tags set on an IP access control group (CreateIpGroup Tags, or workspaces CreateTags) make the group discoverable through GetResources with TagFilters [{Key, Values:[value]}] and ResourceTypeFilters ['workspaces:workspaceipgroup']; the ResourceTagMappingList entry carries ResourceARN 'arn:<partition>:workspaces:<region>:<account>:workspaceipgroup/<group-id>' and Tags holding every tag the group carries, and a tag removed through workspaces DeleteTags stops matching while the kept tags still do. Smithy: GetResources(TagFilters, ResourceTypeFilters) -> ResourceTagMappingList, paginated on PaginationToken. Reference: https://docs.aws.amazon.com/resourcegroupstagging/latest/APIReference/API_GetResources.html.
Emulator: GetResources answers an empty ResourceTagMappingList for the group's tag — the check polls to its deadline and reports 'GetResources by sim2real-cost-centre never listed the group's ARN: last read was {}'.
Why: tag-based inventory, cost allocation and resource-group membership find no WorkSpaces IP groups at all, so a client concludes the account has none.
Fix: the tagging index the Resource Groups Tagging API reads (its GetResources state) must be fed from the WorkSpaces IP-group tag store, with the resource type 'workspaces:workspaceipgroup' and the group's workspaceipgroup ARN.
Traces: resourcegroupstaggingapi__workspaces.ip-group-tags-surface-in-get-resources-and-untag-withdraws-them

Cause 2 of 3: TagResources/UntagResources report success for a WorkSpaces IP-group ARN but never reach the group's own tags.
AWS: a tag written to an IP group's ARN through TagResources (empty FailedResourcesMap) is read back by WorkSpaces DescribeTags(ResourceId=<group-id>) beside the tags the group was created with, and UntagResources removes exactly that key from the same view. Smithy: TagResources(ResourceARNList required, Tags required) -> FailedResourcesMap; workspaces DescribeTags(ResourceId required) -> TagList. References: https://docs.aws.amazon.com/resourcegroupstagging/latest/APIReference/API_TagResources.html, https://docs.aws.amazon.com/workspaces/latest/api/API_DescribeTags.html.
Emulator: TagResources answers an empty FailedResourcesMap (a success) but WorkSpaces DescribeTags still reads only the create-time tag — 'WorkSpaces DescribeTags should read the tag the tagging API wrote; got [\'sim2real\']'.
Why: the write is acknowledged and silently lost. A client that standardises on the tagging API to tag resources believes the group is tagged, while every WorkSpaces-side read (and every policy condition on aws:ResourceTag) sees no such tag.
Fix: the TagResources/UntagResources handlers must apply the mutation to the WorkSpaces IP-group tag store addressed by the ARN, not to a private tagging-API-only map.
Traces: resourcegroupstaggingapi__workspaces.tagging-api-tags-ip-group-visible-to-workspaces-describe-tags

Cause 3 of 3: a never-created IP-group ARN in a TagResources batch is reported as tagged instead of failing per-resource.
AWS: in a batch mixing an existing and a never-created workspaceipgroup ARN, the existing group is tagged and the unknown ARN appears in FailedResourcesMap keyed by that ARN with StatusCode 400, ErrorCode 'ResourceNotFoundException' and ErrorMessage 'The specified Ip Group could not be found.' — fixed text as quoted, the key being the ARN from the request; UntagResources behaves the same, and workspaces DescribeTags on that id answers the same code and message. Smithy: TagResources output is FailedResourcesMap (per-entry StatusCode/ErrorCode/ErrorMessage); workspaces DescribeTags/CreateTags model ResourceNotFoundException.
Emulator: FailedResourcesMap comes back empty — 'TagResources reported failures for [], expected only the unknown ARN' — so a typo'd or deleted group id is reported as successfully tagged.
Why: the per-resource failure channel is the only way a caller learns which members of a batch did not apply; with it empty, writes to nonexistent resources are silently swallowed.
Fix: the TagResources/UntagResources handlers' per-entry resolution — resolve each workspaceipgroup ARN against the WorkSpaces IP-group store and emit the ResourceNotFoundException FailureInfo entry for one that does not resolve.
Traces: resourcegroupstaggingapi__workspaces.tag-resources-unknown-ip-group-arn-rejected-beside-applied-entry

## Evidence
ip-group-tags-surface-in-get-resources-and-untag-withdraws-them — CreateIpGroup with Tags {sim2real, sim2real-cost-centre}; GetResources(TagFilters=[{Key:'sim2real-cost-centre',Values:[<value>]}], ResourceTypeFilters=['workspaces:workspaceipgroup']) expected to list arn:<partition>:workspaces:<region>:<account>:workspaceipgroup/<group-id> with both tags; got AssertionError: "GetResources by sim2real-cost-centre never listed the group's ARN: last read was {}".
tagging-api-tags-ip-group-visible-to-workspaces-describe-tags — TagResources([group ARN], Tags={sim2real-stage: <value>}) returned FailedResourcesMap {} (success), then workspaces DescribeTags expected {'sim2real': ..., 'sim2real-stage': ...}; got AssertionError: "WorkSpaces DescribeTags should read the tag the tagging API wrote; got ['sim2real']".
tag-resources-unknown-ip-group-arn-rejected-beside-applied-entry — TagResources([<real group ARN>, <ARN of a never-created group id>]) expected FailedResourcesMap keyed only by the unknown ARN with (400, 'ResourceNotFoundException', 'The specified Ip Group could not be found.'); got AssertionError: 'TagResources reported failures for [], expected only the unknown ARN'.

## Steps to Reproduce
1. workspaces CreateIpGroup with Tags [{Key:'owner',Value:<v1>},{Key:'cost-centre',Value:<v2>}]; note GroupId and build arn:aws:workspaces:<region>:<account>:workspaceipgroup/<GroupId>.
2. Cause 1: resourcegroupstaggingapi GetResources(TagFilters=[{Key:'cost-centre',Values:[<v2>]}], ResourceTypeFilters=['workspaces:workspaceipgroup']) — expect the group's ARN with both tags; observe an empty ResourceTagMappingList on every page.
3. Cause 2: TagResources(ResourceARNList=[the ARN], Tags={'stage':<v3>}) — returns {} failures; then workspaces DescribeTags(ResourceId=GroupId) — expect the 'stage' tag; observe only the create-time tags. UntagResources behaves symmetrically.
4. Cause 3: TagResources(ResourceARNList=[the ARN, same prefix + 'wsipg-0sim2real0unknown'], Tags={'route':<v4>}) — expect a FailedResourcesMap entry for the unknown ARN with 400/ResourceNotFoundException/'The specified Ip Group could not be found.'; observe an empty FailedResourcesMap.
