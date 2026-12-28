Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2__wafv2.wafv2-associate-web-acl-with-a-never-created-load-balancer-rejected
Issue-Key: elbv2__wafv2.wafv2-associate-web-acl-with-a-never-created-load-balancer-rejected|run#18|AssertionError|assert code == "WAFNonexistentItemException", f"associating a never-created load balancer gave {code!r}"
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13

# elbv2__wafv2: REOPENS — AssociateWebACL refuses a never-created load balancer ARN with WAFUnavailableEntityException instead of WAFNonexistentItemException

> _Note: this issue was identified against the code base at commit `bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateWebACL

## Description
REOPENS 20261201T000415Z-elbv2-wafv2-associatewebacl-with-a-load-balancer-arn.md: its fix left the call refused.

Cause 1 of 1: AssociateWebACL answers the propagation-aware, retry-me class for an Application Load Balancer ARN that names no load balancer, instead of the terminal "your resource doesn't exist" class AWS answers for that target kind. Failing check: elbv2__wafv2.wafv2-associate-web-acl-with-a-never-created-load-balancer-rejected.

AWS:      Smithy (services/service-com-amazonaws-wafv2-awswaf-20190729/smithy-model/com-amazonaws-wafv2-awswaf-20190729.json) models AssociateWebACL with required WebACLArn and ResourceArn (both ResourceArn, @length 20..2048, pattern \\S) and declares, among others, WAFNonexistentItemException (httpError 400, "WAF couldn't perform the operation because your resource doesn't exist") and WAFUnavailableEntityException (httpError 400, the retryable "WAF couldn't retrieve a resource that you specified for this operation... you might just need to wait a few minutes"). For a load balancer ARN of the caller's own account and Region, correct in shape, whose name and id were never minted, the recorded behaviour is HTTP 400 with code WAFNonexistentItemException and the message "AWS WAF couldn\u2019t perform the operation because your resource doesn\u2019t exist." — the whole sentence is FIXED text for this error class: nothing in it is interpolated from the request or from state (note the typographic apostrophe U+2019 in both "couldn\u2019t" and "doesn\u2019t"). The same check's positive control shows the identical call succeeding against a real, active ALB, so the refusal is about that ALB's absence and not about the ARN form or the web ACL.

Emulator: the same call is refused HTTP 400 with code WAFUnavailableEntityException, carrying the other class's sentence "AWS WAF couldn\u2019t retrieve the resource that you requested. Retry your request." (crate::state::unavailable_entity_exception). The handler classifies EVERY absent association target as the retry-me class regardless of resource kind: services/service-com-amazonaws-wafv2-awswaf-20190729/src/ops/associate_web_acl.rs lines 296-320 ("An association TARGET this call could not retrieve is the propagation-aware 'couldn't retrieve the resource, retry' refusal, whatever KIND of resource the ARN names"), with WAFNonexistentItemException reserved for the WebACLArn side only (lines 332-346). A load balancer of the caller's own account is a target WAF can show the definitive absence of, which is why AWS answers the terminal class for it.

Why:      the two classes mean opposite things to a caller. WAFUnavailableEntityException is the class AWS tells callers to retry, so SDK retry wrappers and the attach-after-create loops in IaC provisioners keep retrying for their whole budget against the emulator on a load balancer that will never appear, instead of failing fast with "this load balancer does not exist"; conversely a caller that asserts the permanent class, or matches the message sentence, sees the wrong code and the wrong sentence for a genuinely absent ALB. Because the refusal also decides whether the web ACL was left holding an association, a caller cannot tell a mis-typed ARN from a propagation delay.

Fix:      the AssociateWebACL handler's target-resolution branch in the wafv2 crate (the crate::service::protected_resources::retrieved(...).is_absent() branch) — an absent target must be classified per resource kind rather than uniformly: an elasticloadbalancing ARN naming no load balancer of this account and Region is WAFNonexistentItemException carrying the fixed sentence "AWS WAF couldn\u2019t perform the operation because your resource doesn\u2019t exist.", while the retry-me class stays for targets WAF genuinely cannot retrieve. This is the direction the now-FIXED issues 20261127T105702Z-elbv2-wafv2-associatewebacl-with-a-non-existent-load.md and 20261201T000415Z-elbv2-wafv2-associatewebacl-with-a-load-balancer-arn.md already established for load balancers, and the current blanket branch has undone it. Open issue 20261225T142156Z-wafv2-associatewebacl-reports-a-missing-target-resource-as.md asks for the OPPOSITE direction from a wire fixture on a different target and must not be read as covering the load balancer case; open issue 20261228T030246Z-apigateway-wafv2-associatewebacl-refuses-an-uncreated-rest-api.md reports the same blanket branch for an API Gateway stage target. Neither carries this check's replay key, so this one is filed here: the correct behaviour is kind-dependent, not one blanket class.

Traces:   failing check elbv2__wafv2.wafv2-associate-web-acl-with-a-never-created-load-balancer-rejected (assertion in check_elbv2__wafv2_wafv2_associate_web_acl_with_a_never_created_load_balancer_rejected.py line 137). Code citations: services/service-com-amazonaws-wafv2-awswaf-20190729/src/ops/associate_web_acl.rs lines 296-320 (blanket WAFUnavailableEntityException for any absent target) and lines 332-346 (WAFNonexistentItemException reserved for the WebACLArn side).

## Evidence
Check elbv2__wafv2.wafv2-associate-web-acl-with-a-never-created-load-balancer-rejected creates a REGIONAL web ACL (DefaultAction Allow), creates an internal application load balancer and waits for State.Code='active', associates the web ACL with that real ALB (positive control — succeeds, and GetWebACLForResource names the ACL), then calls AssociateWebACL with a load balancer ARN built from the real one by replacing the name and id with an unused name and the id '0123456789abcdef' (same partition, account, Region and ARN shape).

Expected (AWS):
  Error.Code    = 'WAFNonexistentItemException'
  Error.Message = 'AWS WAF couldn\u2019t perform the operation because your resource doesn\u2019t exist.'

Actual (emulator):
  Error.Code    = 'WAFUnavailableEntityException'
  (message: the other class's fixed sentence 'AWS WAF couldn\u2019t retrieve the resource that you requested. Retry your request.', emitted by crate::state::unavailable_entity_exception at src/ops/associate_web_acl.rs:316-317; the check's message assertion at line 139 was never reached because the code assertion at line 137 failed first)

Replay assertion:
  AssertionError: associating a never-created load balancer gave 'WAFUnavailableEntityException'

The HTTP status (400) agrees; the error class diverges. The expected message is entirely fixed text for its error class — no ARN, name, id, count or timestamp is interpolated — so the divergence is not an artifact of the generated 'ghost-' name or of clocks. The check's remaining assertion (ListResourcesForWebACL must still list only the real load balancer ARN) was not reached.

## Steps to Reproduce
1. CreateWebACL(Name=<unique>, Scope='REGIONAL', DefaultAction={'Allow':{}}, VisibilityConfig=...) and note Summary.ARN.
2. CreateLoadBalancer(Name=<unique>, Type='application', Scheme='internal', Subnets=[two AZ subnets]) and poll DescribeLoadBalancers until State.Code='active'.
3. AssociateWebACL(WebACLArn=<ACL ARN>, ResourceArn=<ALB ARN>) — succeeds; GetWebACLForResource(ResourceArn=<ALB ARN>) returns that ACL's ARN.
4. Build a ghost ARN from the real one by replacing the last two ARN segments with an unused load balancer name and the id '0123456789abcdef' (same partition, account and Region), then call AssociateWebACL(WebACLArn=<ACL ARN>, ResourceArn=<ghost ARN>). AWS: HTTP 400, code WAFNonexistentItemException, message 'AWS WAF couldn\u2019t perform the operation because your resource doesn\u2019t exist.'. Emulator: HTTP 400, code WAFUnavailableEntityException with 'AWS WAF couldn\u2019t retrieve the resource that you requested. Retry your request.'.
5. Confirm nothing was attached: ListResourcesForWebACL(WebACLArn=<ACL ARN>, ResourceType='APPLICATION_LOAD_BALANCER') must still list only the real load balancer ARN.
6. Confirm the other side is unchanged: AssociateWebACL with a WebACLArn naming no web ACL must still answer WAFNonexistentItemException.
7. Re-replay elbv2__wafv2.wafv2-associate-web-acl-with-a-never-created-load-balancer-rejected.
