Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ram.ram-share-of-launch-template-rejected ec2__ram.ram-share-tracks-own-prefix-list-until-disassociated ec2__ram.ram-volume-share-swaps-view-permission-for-copy-access ec2__ram.ram-share-of-aws-managed-prefix-list-rejected
Issue-Key: ec2__ram|ListResources|NotImplemented
Issue-Key: ec2__ram.ram-share-of-aws-managed-prefix-list-rejected|_refusal#22|AssertionError|raise AssertionError(f"expected RAM to refuse the association, but it answered {result!r}")
Issue-Finder-Service: com.amazonaws.ram#AmazonResourceSharing
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ram#AmazonResourceSharing
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# ec2__ram: ListResources is an unimplemented scaffold stub, and AssociateResourceShare accepts an AWS-owned (AWS-managed prefix list) resource instead of refusing it

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResources

## Description
Two root causes exercised by the EC2/RAM cross-service checks.

Cause 1 of 2: RAM ListResources answers NotImplemented.
AWS: Smithy: ListResources is bound to the RAM service as POST /listresources with HTTP 200, input ListResourcesRequest (required resourceOwner; optional principal, resourceType, resourceArns, resourceShareArns, nextToken, maxResults with @range 1..500, resourceRegionScope), output ListResourcesResponse {resources, nextToken}, @paginated on nextToken/maxResults, modeled errors InvalidNextTokenException, InvalidParameterException, InvalidResourceTypeException, MalformedArnException, UnknownResourceException (400) and ServerInternalException/ServiceUnavailableException.
Emulator: every call is refused with error code NotImplemented and the message "operation ListResources is scaffolded but not implemented in this emulator" — the handler is an unimplemented scaffold stub.
Why: the share-inventory read path is unusable: a client can create a share and associate resources but can never enumerate what the share contains, so no lifecycle that tracks a resource into and out of a share can complete. There is no open issue for this stub.
Fix: implement the ListResources handler in the RAM crate (enumeration over share/resource-association state with the documented filters and nextToken paging).
Traces: ec2__ram.ram-share-of-launch-template-rejected, ec2__ram.ram-share-tracks-own-prefix-list-until-disassociated, ec2__ram.ram-volume-share-swaps-view-permission-for-copy-access.

Cause 2 of 2: AssociateResourceShare accepts a resource owned by another account (an AWS-managed prefix list) instead of refusing it.
AWS: Smithy: AssociateResourceShare errors include OperationNotPermittedException (400). Recorded behavior: associating an AWS-owned resource (here an AWS-managed prefix list, whose ARN carries `aws` in the account field and whose OwnerId reads "AWS") with a share this account owns is refused HTTP 400 OperationNotPermittedException with "You cannot share resources that are owned by other AWS accounts. Resource <resourceArn> is not owned by your account. Remove the resource and try again." — fixed text, with <resourceArn> taken from the request — and the resource never reaches the share.
Emulator: the call succeeds with HTTP 200 and returns a resourceShareAssociations entry for the AWS-owned ARN with status ASSOCIATING and external=true, so the share ends up holding a resource the account does not own.
Why: a share is silently built over a resource the caller has no right to share; a client that relies on RAM to reject unowned ARNs gets a share whose inventory is wrong, and never sees the ownership refusal.
Fix: the AssociateResourceShare handler's ownership check on each resourceArns entry (the account field of the ARN against the caller's account) and its OperationNotPermittedException refusal.
Traces: ec2__ram.ram-share-of-aws-managed-prefix-list-rejected.

## Evidence
Cause 1 — botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListResources operation: operation ListResources is scaffolded but not implemented in this emulator. Expected a 200 ListResourcesResponse listing the share's resources.
Cause 2 — AssertionError: expected RAM to refuse the association, but it answered HTTPStatusCode 200 with resourceShareAssociations [{'associatedEntity': 'arn:aws:ec2:<region>:aws:prefix-list/<pl-id>', 'associationType': 'RESOURCE', 'status': 'ASSOCIATING', 'external': True, ...}]; expected ('OperationNotPermittedException', 'You cannot share resources that are owned by other AWS accounts. Resource <resourceArn> is not owned by your account. Remove the resource and try again.').

## Steps to Reproduce
1. Cause 1: create a share with ram.create_resource_share(resourceArns=[<an owned ec2 resource arn>]) then ram.list_resources(resourceOwner='SELF', resourceShareArns=[<share arn>]) (or paginate list_resources).
2. Cause 2: ec2.create_managed_prefix_list(...) and share it; resolve an AWS-managed prefix list via ec2.describe_managed_prefix_lists(Filters=[{'Name':'prefix-list-name','Values':['com.amazonaws.<region>.s3']}]) and take its PrefixListArn (account field 'aws', OwnerId 'AWS'); then ram.associate_resource_share(resourceShareArn=<share arn>, resourceArns=[<that managed prefix list arn>]) and read the status/Error.Code/Error.Message.
Re-replay every check id in trace_ids.
