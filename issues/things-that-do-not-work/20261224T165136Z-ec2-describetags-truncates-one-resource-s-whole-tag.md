Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.create-tags-overwrites-a-key-and-describe-tags-pages-by-max-results ec2.tags-validation-boundaries
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.create-tags-overwrites-a-key-and-describe-tags-pages-by-max-results|run#29|AssertionError|assert len(by_resource["Tags"]) == len(expected_keys), (
Issue-Key: ec2.tags-validation-boundaries|run#13|AssertionError|assert unknown_code == "InvalidID", (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: e64faf43ad29f361fe52acbaefedcf3d5c3b4045

# ec2: DescribeTags truncates one resource's whole tag set at MaxResults, and CreateTags refuses an unknown VPC id with InvalidVpcID.NotFound instead of InvalidID (2 causes)

> _Note: this issue was identified against the code base at commit `e64faf43ad29f361fe52acbaefedcf3d5c3b4045`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTags

## Description
Two net-new root causes in the ec2 service's tagging surface. Both are reached through ordinary CreateTags/DescribeTags calls; neither is covered by the open issue 20261217T212524Z-ec2-tagging-key-pair-launch-template-and-gateway.md (that one is about refusal MESSAGE text on CreateImage/CopyImage/CreateKeyPair/CreateSecurityGroup/DeleteLaunchTemplate and about CreateTags against an unissued launch-template id, where the emulator already answers InvalidID).

Cause 1 of 2: DescribeTags with a single resource-id filter pages its result set per tag instead of per resource, so a resource holding more tags than MaxResults comes back truncated.
AWS: Smithy: DescribeTags is @paginated (inputToken NextToken, outputToken NextToken, items Tags, pageSize MaxResults) and DescribeTagsRequest.MaxResults is documented "This value can be between 5 and 1000" (no modeled errors on the operation). Recorded behavior for the scoping rule: with Filters=[{Name:'resource-id',Values:[<id>]}] there is only ever one resource to page through, so AWS returns that resource's ENTIRE tag set in one page whatever MaxResults says, and sets no NextToken. The same operation DOES page normally when the filter is not resource-scoped (a key filter over N matching rows with MaxResults=5 yields a 5-row page plus a NextToken, then the remainder, with no row repeated across pages).
Emulator: the resource-scoped read with MaxResults=5 returned only 5 of the resource's 20 tags ("expected all 20 of the resource's tags in one page, got 5").
Why: a client that reads a resource's tags by resource-id filter and does not follow a token — the documented shape of that call — silently sees a subset of the tags, so tag-driven logic (cost allocation, access conditions, inventory reconciliation) operates on a truncated tag set and can conclude a tag is absent when it is set.
Fix: the DescribeTags handler's pagination: the page unit is the resource matched by the resource-id filter, not the individual tag row; a resource-scoped page must emit the resource's whole tag set and no NextToken.
Traces: ec2.create-tags-overwrites-a-key-and-describe-tags-pages-by-max-results.

Cause 2 of 2: CreateTags naming a well-formed but never-issued VPC id is refused with the typed per-resource not-found code instead of the generic id error.
AWS: Smithy: CreateTags declares no operation errors (errors: []), so the code and message are recorded behavior only. The recording shows CreateTags refuse an unknown resource id with code InvalidID and message "The ID '<resource-id>' is not valid" — fixed text "The ID '" ... "' is not valid", the only variable part being the resource id copied from the request's Resources member. The refusal must leave no tag on any other resource, and must not wedge a subsequent legitimate CreateTags on a real resource.
Emulator: answers code InvalidVpcID.NotFound ("expected InvalidID for an unknown VPC id, got InvalidVpcID.NotFound"), i.e. the per-resource-type typed lookup error rather than CreateTags' generic id error. Note the emulator already answers InvalidID for an unissued launch-template id on the same operation, so the classification is inconsistent across resource types inside one handler.
Why: a client that branches on the error code of a tagging call — retry/ignore on InvalidID, treat a typed NotFound as a resource-lifecycle event — takes the wrong branch, and any code matching the message text sees neither AWS's sentence nor a stable one.
Fix: CreateTags' resource-resolution path: an unresolvable id in Resources is refused as InvalidID with AWS's "The ID '<id>' is not valid" text, for every resource type, rather than delegating to each type's typed not-found error.
Traces: ec2.tags-validation-boundaries.

## Evidence
Cause 1 — check ec2.create-tags-overwrites-a-key-and-describe-tags-pages-by-max-results, [mismatch]:
  AssertionError: expected all 20 of the resource's tags in one page, got 5
  (the call: describe_tags(Filters=[{'Name':'resource-id','Values':[<sg-id>]}], MaxResults=5) on a security group carrying 20 tags; the same check's assertions that MaxResults=4 is refused with InvalidParameterValue and that a key filter pages 5+5 without overlap are the surrounding context.)
  Expected: Tags of length 20 in the single page, and no NextToken on a resource-id-filtered read.
  Actual: Tags of length 5.

Cause 2 — check ec2.tags-validation-boundaries, [mismatch]:
  AssertionError: expected InvalidID for an unknown VPC id, got InvalidVpcID.NotFound
  (the call: create_tags(Resources=['vpc-0123456789abcdef0'], Tags=[{'Key':'k','Value':'v'}]) — a well-formed id that was never allocated.)
  Expected: code InvalidID, message "The ID 'vpc-0123456789abcdef0' is not valid" (the id is the request's value; the rest of the sentence is fixed).
  Actual: code InvalidVpcID.NotFound.
  The rest of that check passed: the reserved 'aws:' key refusal (InvalidParameterValue, "Value ( aws:reserved-key ) for parameter key is invalid. Tag keys starting with 'aws:' are reserved for internal use") and the positive controls before and after each refusal.

## Steps to Reproduce
Cause 1:
1. CreateVpc, then CreateSecurityGroup in it with a Name tag.
2. CreateTags on the group until it carries 20 distinct keys (one overwrite of an existing key must replace the value, not add a row).
3. Call DescribeTags(Filters=[{'Name':'resource-id','Values':[<group-id>]}], MaxResults=5).
4. Observe 5 Tags returned; AWS returns all 20 in one page with no NextToken.
5. Control: DescribeTags(Filters=[{'Name':'key','Values':[<10 unique keys>]}], MaxResults=5) must page 5 + 5 with a NextToken and no overlap.

Cause 2:
1. CreateVpc and tag it successfully (positive control).
2. Call CreateTags(Resources=['vpc-0123456789abcdef0'], Tags=[{'Key':'k','Value':'v'}]).
3. Read Error.Code/Error.Message: expected InvalidID / "The ID 'vpc-0123456789abcdef0' is not valid"; the emulator answers InvalidVpcID.NotFound.
4. Confirm no tag 'k' landed on the real VPC and that a further CreateTags on the real VPC still succeeds.
