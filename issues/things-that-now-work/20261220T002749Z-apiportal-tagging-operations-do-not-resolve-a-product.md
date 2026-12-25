Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apiportal.sharing-policy-invalid-document-rejected-keeps-replaced-policy
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal|TagResource|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: ce83b55101b80cb59277a4289eefcfbcca61fc45

# apiportal tagging operations do not resolve a product sharing-policy ARN, so TagResource on <productArn>/sharingpolicy is refused 404

> _Note: this issue was identified against the code base at commit `ce83b55101b80cb59277a4289eefcfbcca61fc45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
The ARN-addressed tagging surface of the API Portal control plane resolves only product and product-page ARNs, so the sharing-policy sub-resource — which this same emulator already stores tags for — is not addressable by ARN at all and every tagging call against it is refused as a missing resource. 1 cause, 1 failing behavioral check.

Cause 1 of 1: TagResource against a product sharing policy's ARN (`<productArn>/sharingpolicy`) is refused 404 ResourceNotFoundException instead of writing the tags onto the policy.
  AWS: Smithy (services/service-com-amazonaws-apiportal-apiportalcontrolservice/smithy-model/com-amazonaws-apiportal-apiportalcontrolservice.json): TagResource is POST /tags/{resourceArn} (success 204) with resourceArn -> ResourceArn (@required, @httpLabel, @length 20..2048, @pattern ^arn:aws[a-z\-]*:[a-z0-9\-]+:[a-z0-9\-]*:([0-9]{12})?:.+$) and tags -> Tags (@required, @length 1..50); the operation doc reads "Adds or updates tags on an API Portal resource" — i.e. ANY taggable API Portal resource, not just products. PutProductSharingPolicy (PUT /products/{productId}/sharingpolicy) takes its own `tags` member and GetProductSharingPolicy reports them, so the sharing policy is a tag-carrying resource in its own right, addressed by the ARN of the product sub-resource it is (`arn:aws:apiportal:<region>:<account>:products/<productId>/sharingpolicy`). AWS therefore accepts TagResource / UntagResource / ListTagsForResource on that ARN: TagResource answers 204 and the added keys merge with the keys the put supplied, UntagResource removes the named keys, and the policy's tag set stays separate from the owning product's. Recorded behavior only for the exact ARN suffix and for the fact that tagging the policy must not disturb the product's own tags — the check asserts exactly that.
  Emulator: TagResource(resourceArn="<productArn>/sharingpolicy", tags={"stage":"blue"}) is refused HTTP 404 ResourceNotFoundException with message `Resource not found` on a product that demonstrably HAS a sharing policy (the preceding PutProductSharingPolicy with tags={"tier":"gold"} succeeded and GetProductSharingPolicy read those tags back). The refusal comes from the handler's ARN resolution, which tries only product and product-page records and falls through to the modeled 404 for everything else. Note the message wording too: the generic tagging not-found sentence here is `Resource not found`, while the fixed sentence AWS returns from the tagging APIs is `Resource was not found` (whole sentence fixed text, no variable parts) — the wording divergence on the ListTagsForResource path is already carried by open issue 20261219T214748Z-apiportal-listtagsforresource-not-found-refusal-returns-a-product.md, which does NOT cover this cause: that issue is about which sentence an unresolvable ARN is refused with, whereas here the ARN must not be refused at all.
  Why: a client that tags a product's sharing policy the way AWS allows — to mark the policy's own lifecycle (tier/stage/owner) independently of the product — gets a hard 404 and concludes the policy does not exist, even though the policy exists and already carries tags the same emulator served back. Tag-based tooling (cost allocation, Resource Groups, tag-condition IAM policies, Terraform/CFN drift detection) cannot read or write any tag on the sub-resource, and a caller cannot distinguish "this ARN names nothing" from "this service's tagging path does not know this resource type". Any workflow that puts a sharing policy with tags and then adjusts those tags via the tagging API is broken end to end (TagResource, UntagResource and ListTagsForResource all share the same resolution).
  Fix: the tagging ARN-resolution in services/service-com-amazonaws-apiportal-apiportalcontrolservice/src/state/tagging.rs (`tags_for_resource`) and src/state.rs (`product_by_arn_mut` / `product_page_by_arn_mut` and `resource_not_found_message`) must also resolve the sharing-policy ARN form to the `SharingPolicy` record in src/state/sharing_policy.rs, and the three handlers src/ops/tag_resource.rs, src/ops/untag_resource.rs and src/ops/list_tags_for_resource.rs must route a tag write/read to that record's own `tags` map rather than falling through to ResourceNotFoundException.
  Traces: behavioral check apiportal.sharing-policy-invalid-document-rejected-keeps-replaced-policy (errors at the TagResource step, after the put/get/replace/malformed-refusal assertions on the sharing policy all passed).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, check apiportal.sharing-policy-invalid-document-rejected-keeps-replaced-policy — verdict [error]:

  botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the TagResource operation: Resource not found

The call that raised it is `ap.tag_resource(resourceArn=policy_arn, tags={"stage": "blue"})` where `policy_arn = f"{product_arn}/sharingpolicy"`.

Everything the check asserts BEFORE that line passed against the emulator, which is what proves the resource exists:
  - CreateProduct returned a productArn matching ^arn:aws[a-z-]*:apiportal:<region>:<account>:products/<productId>$
  - GetProductSharingPolicy on the new product -> (ResourceNotFoundException, 'Sharing policy does not exist') as expected
  - PutProductSharingPolicy(policyDocument=<valid resource policy>, tags={'tier': 'gold'}) -> accepted; GetProductSharingPolicy read the document back and reported tags == {'tier': 'gold'}
  - a second put replaced the document; a malformed document ('{not json') -> (BadRequestException, 'Sharing policy is invalid') and the replaced policy was kept
So the sharing policy exists and carries tags, yet its ARN resolves to nothing in the tagging path.

Expected: TagResource on the sharing-policy ARN succeeds (HTTP 204, no body), after which ListTagsForResource on that ARN reports {'tier': 'gold', 'stage': 'blue'}, UntagResource(tagKeys=['tier']) leaves {'stage': 'blue'}, and ListTagsForResource on the PRODUCT ARN still reports only the product's own tags.
Actual: HTTP 404 ResourceNotFoundException, message 'Resource not found' (the fixed generic sentence; AWS's tagging not-found sentence is 'Resource was not found', also fixed text with no variable parts).

Code evidence (commit of this checkout):
  services/service-com-amazonaws-apiportal-apiportalcontrolservice/src/ops/tag_resource.rs lines 169-180: resolves `store.product_by_arn_mut(...)` else `store.product_page_by_arn_mut(...)` else returns ResourceNotFoundException — no sharing-policy branch.
  services/service-com-amazonaws-apiportal-apiportalcontrolservice/src/state/tagging.rs lines 46-52 (`tags_for_resource`): same two-branch resolution, with a comment asserting every other API Portal resource is still scaffolded — which is no longer true of the sharing policy, whose record (src/state/sharing_policy.rs lines 48-57) already owns a `tags` map.
  services/service-com-amazonaws-apiportal-apiportalcontrolservice/src/state.rs lines 100-111 (`resource_not_found_message`): recognises product-page, product-api-page and product ARNs only; a sharing-policy ARN falls through to the generic RESOURCE_NOT_FOUND_MESSAGE.

## Steps to Reproduce
Against the emulator's apiportal endpoint:
1. CreateProduct(displayName=<name>, description='sharing policy subject', tags={'sim2real': <name>}) -> note productId and productArn.
2. PutProductSharingPolicy(productId=<productId>, policyDocument=<a valid IAM resource policy granting apiportal:GetProduct on the product ARN>, tags={'tier': 'gold'}).
3. GetProductSharingPolicy(productId=<productId>) -> confirms the policy exists and reports tags {'tier': 'gold'}.
4. TagResource(resourceArn='<productArn>/sharingpolicy', tags={'stage': 'blue'})  (POST /tags/<url-encoded ARN>).
   Observe HTTP 404 ResourceNotFoundException 'Resource not found' where AWS answers HTTP 204.
5. Also affected by the same resolution gap: ListTagsForResource and UntagResource on that same ARN, and the follow-on assertion that tagging the policy leaves the product's own tags untouched.

Or replay behavioral check apiportal.sharing-policy-invalid-document-rejected-keeps-replaced-policy.
