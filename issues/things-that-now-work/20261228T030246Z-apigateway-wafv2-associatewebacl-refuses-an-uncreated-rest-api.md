Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__wafv2.associate-web-acl-to-an-uncreated-stage-of-an-owned-api-rejected apigateway__wafv2.associate-web-acl-with-an-uncreated-stage-rejected-then-attaches-once-created
Issue-Key: apigateway__wafv2.associate-web-acl-to-an-uncreated-stage-of-an-owned-api-rejected|run#21|AssertionError|assert got == _EXPECTED, f"associating an uncreated stage answered {got!r}"
Issue-Key: apigateway__wafv2.associate-web-acl-with-an-uncreated-stage-rejected-then-attaches-once-created|run#21|AssertionError|assert (code, message) == (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 642d45b1d38838df3710e1056299c5f34ae222ca

# apigateway__wafv2: AssociateWebACL refuses an uncreated REST API stage with WAFUnavailableEntityException instead of WAFNonexistentItemException

> _Note: this issue was identified against the code base at commit `642d45b1d38838df3710e1056299c5f34ae222ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateWebACL

## Description
Cause 1 of 1: AssociateWebACL answers the propagation-aware "couldn't retrieve the resource, retry" class for an API Gateway REST API stage ARN whose stage was never created, instead of the terminal "your resource doesn't exist" class AWS answers for that target. Failing checks: apigateway__wafv2.associate-web-acl-to-an-uncreated-stage-of-an-owned-api-rejected, apigateway__wafv2.associate-web-acl-with-an-uncreated-stage-rejected-then-attaches-once-created.

AWS: Smithy (services/service-com-amazonaws-wafv2-awswaf-20190729/smithy-model/com-amazonaws-wafv2-awswaf-20190729.json) models AssociateWebACL with required WebACLArn and ResourceArn (both ResourceArn, @length 20..2048, pattern \\S) and declares, among others, WAFNonexistentItemException (httpError 400, "WAF couldn’t perform the operation because your resource doesn't exist. If you've just created a resource that you're using in this operation, you might just need to wait a few minutes...") and WAFUnavailableEntityException (httpError 400, "WAF couldn’t retrieve a resource that you specified for this operation..."). ResourceArn's own documentation gives the REST API form as arn:partition:apigateway:region::/restapis/api-id/stages/stage-name. For a stage ARN of an EXISTING, caller-owned REST API where that stage name has never been created, the recorded behaviour is HTTP 400 with code WAFNonexistentItemException and the message "AWS WAF couldn’t perform the operation because your resource doesn’t exist." — that whole sentence is FIXED text for this error class: nothing in it is interpolated from the request or from state (note the typographic apostrophe U+2019 in both "couldn’t" and "doesn’t"). Both checks also show that the identical AssociateWebACL call succeeds once the stage is actually created, so the refusal is about the stage's absence, not about the ARN form or the web ACL.

Emulator: the same call is refused HTTP 400 with code WAFUnavailableEntityException and the message "AWS WAF couldn’t retrieve the resource that you requested. Retry your request." — the sentence belonging to the other error class. The handler resolves the association target and raises the retry-me class for EVERY absent target regardless of the resource kind: services/service-com-amazonaws-wafv2-awswaf-20190729/src/ops/associate_web_acl.rs lines 296-320 ("An association TARGET this call could not retrieve is the propagation-aware ... refusal, whatever KIND of resource the ARN names"), with WAFNonexistentItemException reserved for the WebACLArn side only (lines 332-346). An API Gateway stage of an API the account holds is a target WAF can see the definitive absence of, and AWS reports it as nonexistent.

Why: the two classes mean opposite things to a caller. WAFUnavailableEntityException is the class AWS tells callers to retry, so SDK retry wrappers and the attach-after-create loops in IaC provisioners (and in both of these checks, which retry only on WAFUnavailableEntityException/WAFOptimisticLockException) keep retrying for their whole budget against the emulator on a stage that will never appear, instead of failing fast with a clear "this stage does not exist"; conversely a caller that asserts the permanent class, or matches the message text, sees the wrong code and the wrong sentence for a genuinely absent stage.

Fix: the AssociateWebACL handler's target-resolution branch in the wafv2 crate (src/ops/associate_web_acl.rs, the crate::service::protected_resources::retrieved(...).is_absent() branch) — an absent target must be classified per resource kind rather than uniformly: an API Gateway REST API stage ARN naming a stage the (existing) REST API does not have is WAFNonexistentItemException carrying the fixed sentence "AWS WAF couldn’t perform the operation because your resource doesn’t exist.", while the retry-me class stays for targets WAF genuinely cannot retrieve. Related open issue 20261225T142156Z-wafv2-associatewebacl-reports-a-missing-target-resource-as.md asks for the opposite direction on a different target and does NOT cover the API Gateway stage case; the resolved issues 20261127T105702Z-elbv2-wafv2-associatewebacl-with-a-non-existent-load.md and 20261201T000415Z-elbv2-wafv2-associatewebacl-with-a-load-balancer-arn.md recorded the same per-kind distinction for load balancers, so the correct behaviour is kind-dependent, not one blanket class.

Traces: failing checks apigateway__wafv2.associate-web-acl-to-an-uncreated-stage-of-an-owned-api-rejected and apigateway__wafv2.associate-web-acl-with-an-uncreated-stage-rejected-then-attaches-once-created.

## Evidence
Both checks create a REGIONAL REST API with a deployed stage, create a REGIONAL web ACL, associate it with the existing stage (which succeeds and reads back through GetWebACLForResource), and then call AssociateWebACL with a stage ARN of the SAME api-id naming a stage that was never created.

Expected (AWS):
  Error.Code    = 'WAFNonexistentItemException'
  Error.Message = 'AWS WAF couldn’t perform the operation because your resource doesn’t exist.'

Actual (emulator):
  Error.Code    = 'WAFUnavailableEntityException'
  Error.Message = 'AWS WAF couldn’t retrieve the resource that you requested. Retry your request.'

Assertion text from the replay:
  AssertionError: associating an uncreated stage answered ('WAFUnavailableEntityException', 'AWS WAF couldn’t retrieve the resource that you requested. Retry your request.')
  AssertionError: associating the uncreated stage gave 'WAFUnavailableEntityException': 'AWS WAF couldn’t retrieve the resource that you requested. Retry your request.'

The expected message is entirely fixed text for the error class — no ARN, api-id, stage name, count or timestamp is interpolated — so the divergence is not an artifact of generated names or clocks. The emulator's code path is unconditional on resource kind: src/ops/associate_web_acl.rs lines 296-320 raise WAFUnavailableEntityException for any target the owning service does not hold.

## Steps to Reproduce
1. CreateRestApi (endpointConfiguration REGIONAL); on the root resource PutMethod GET (authorizationType NONE) and PutIntegration type MOCK; CreateDeployment; CreateStage stageName='live'.
2. CreateWebACL(Scope='REGIONAL', DefaultAction={'Allow':{}}, VisibilityConfig=...) and note its ARN.
3. AssociateWebACL(WebACLArn=<ACL ARN>, ResourceArn='arn:aws:apigateway:<region>::/restapis/<api-id>/stages/live') — succeeds; GetWebACLForResource on that ARN names the ACL.
4. AssociateWebACL(WebACLArn=<ACL ARN>, ResourceArn='arn:aws:apigateway:<region>::/restapis/<api-id>/stages/ghost') where stage 'ghost' was never created. AWS: HTTP 400, code WAFNonexistentItemException, message 'AWS WAF couldn’t perform the operation because your resource doesn’t exist.'. Emulator: HTTP 400, code WAFUnavailableEntityException, message 'AWS WAF couldn’t retrieve the resource that you requested. Retry your request.'.
5. Confirm nothing was attached: ListResourcesForWebACL(WebACLArn=<ACL ARN>, ResourceType='API_GATEWAY') must still list only the 'live' stage ARN.
6. CreateStage stageName='ghost' from the same deployment, then repeat the identical AssociateWebACL call — it must now succeed, and GetStage for 'ghost' must report webAclArn = <ACL ARN>.
7. Re-replay apigateway__wafv2.associate-web-acl-to-an-uncreated-stage-of-an-owned-api-rejected and apigateway__wafv2.associate-web-acl-with-an-uncreated-stage-rejected-then-attaches-once-created.
