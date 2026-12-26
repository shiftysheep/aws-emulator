Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-webacl-resource-association-workflow
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-webacl-resource-association-workflow
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|AssociateWebACL|4xx->4xx|$.Message
Issue-Key: wafv2|AssociateWebACL|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 9597254165f11244d52a32d5d0e4988738f98821

# wafv2: AssociateWebACL reports a missing target resource as WAFNonexistentItemException instead of WAFUnavailableEntityException

> _Note: this issue was identified against the code base at commit `9597254165f11244d52a32d5d0e4988738f98821`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateWebACL

## Description
Cause 1 of 1: AssociateWebACL classifies an unreachable/absent association TARGET (the ResourceArn side) as the web-ACL-not-found error, so both the error type and its message are the wrong ones for that error class.

AWS: Smithy (services/service-com-amazonaws-wafv2-awswaf-20190729) models AssociateWebACL with required WebACLArn and ResourceArn (both ResourceArn, @length 20..2048, pattern \\S) and distinguishes two client errors for the two sides of the association: WAFNonexistentItemException (httpError 400) is documented "WAF couldn't perform the operation because your resource doesn't exist", while WAFUnavailableEntityException (httpError 400) is documented "WAF couldn't retrieve a resource that you specified for this operation. If you've just created a resource that you're using in this operation, you might just need to wait a few minutes..." — i.e. the retryable, propagation-sensitive class AWS uses when the ASSOCIATION TARGET named by ResourceArn cannot be retrieved. The recording shows AWS answering HTTP 400 with __type 'WAFUnavailableEntityException' and Message 'AWS WAF couldn\u2019t retrieve the resource that you requested. Retry your request.' for this step. That whole sentence is FIXED text for this error class: it has no variable parts at all — no resource name, ARN, id or limit is interpolated, so nothing in it is taken from the request or from emulator state (note the typographic apostrophe U+2019 in "couldn\u2019t", which AWS uses in both WAF error sentences).

Emulator: the same step is answered HTTP 400 (so the status is right) but with __type 'WAFNonexistentItemException' and Message 'AWS WAF couldn\u2019t perform the operation because your resource doesn\u2019t exist.' — the sentence belonging to the other error class. The emulator is collapsing "target resource cannot be retrieved" into "item does not exist", i.e. it runs one not-found lookup over the association and raises the web-ACL-missing error for a failure on the ResourceArn side.

Why: a client cannot tell a permanent failure from a propagation delay. WAFUnavailableEntityException is the class AWS tells callers to RETRY ("Retry your request." / "you might just need to wait a few minutes"), so SDK retry wrappers, Terraform/CloudFormation-style provisioners and any caller that attaches a freshly created ALB/API-Gateway-stage target branch on the error type: against AWS they back off and the association eventually succeeds, against the emulator they see WAFNonexistentItemException, treat the target as genuinely absent and fail the deployment permanently. Callers matching the message text see the wrong sentence for the same reason.

Fix: the AssociateWebACL handler's resource-resolution/validation path in the wafv2 service crate — the lookup of the ResourceArn association target must raise WAFUnavailableEntityException with the fixed sentence 'AWS WAF couldn\u2019t retrieve the resource that you requested. Retry your request.', keeping WAFNonexistentItemException for a WebACLArn that names no existing web ACL. Note the OPEN issue 20261221T153422Z-cognito-idp-iam-wafv2-associatewebacl-on-a-user.md also touches AssociateWebACL, but it concerns the AccessDeniedException message relayed from a Cognito user pool target and does not cover this error-class mix-up.

Traces: wafv2-webacl-resource-association-workflow#task#3.

## Evidence
Fixture wafv2-webacl-resource-association-workflow, step task#3, operation AssociateWebACL. Expected status 400, actual status 400 (status agrees; the body diverges).

Expected (recorded AWS response):
  $.__type  = 'WAFUnavailableEntityException'
  $.Message = 'AWS WAF couldn\u2019t retrieve the resource that you requested. Retry your request.'

Actual (emulator):
  $.__type  = 'WAFNonexistentItemException'
  $.Message = 'AWS WAF couldn\u2019t perform the operation because your resource doesn\u2019t exist.'

Both divergences are on the error class, not on any per-run value: the expected message is entirely fixed text for this error class (no ARN, name, id, count or timestamp is interpolated into it), so the mismatch is not an artifact of generated names or clocks. Replay reports verdict 'mismatch', divergence_key service=wafv2|AssociateWebACL|status=400->400|keys=$.Message,$.__type, affected_count 1.

## Steps to Reproduce
1. CreateWebACL (Scope=REGIONAL, DefaultAction=Allow, no rules) and note its ARN.
2. Call AssociateWebACL(WebACLArn=<that ACL's ARN>, ResourceArn=<a well-formed regional resource ARN for an association target that the account does not have / cannot be retrieved>).
3. Inspect the error body: AWS answers HTTP 400 with __type 'WAFUnavailableEntityException' and Message 'AWS WAF couldn\u2019t retrieve the resource that you requested. Retry your request.'; the emulator answers HTTP 400 with __type 'WAFNonexistentItemException' and Message 'AWS WAF couldn\u2019t perform the operation because your resource doesn\u2019t exist.'
4. Also confirm the other side still behaves: AssociateWebACL with a WebACLArn that names no existing web ACL must keep returning WAFNonexistentItemException.
5. Re-replay fixture wafv2-webacl-resource-association-workflow step task#3 to confirm the fix.
