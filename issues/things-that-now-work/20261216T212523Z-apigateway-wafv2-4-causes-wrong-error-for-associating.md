Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__wafv2.associate-web-acl-to-an-uncreated-stage-of-an-owned-api-rejected apigateway__wafv2.associate-web-acl-with-an-uncreated-stage-rejected-then-attaches-once-created apigateway__wafv2.deleting-an-associated-stage-drops-it-from-the-web-acl-and-frees-the-acl-to-delete apigateway__wafv2.bot-control-common-blocks-an-http-library-agent-and-its-signal-label-drives-a-custom-status apigateway__wafv2.wafv2-atp-password-less-login-blocked-only-when-login-path-carries-the-stage
Issue-Key: apigateway__wafv2.associate-web-acl-to-an-uncreated-stage-of-an-owned-api-rejected|run#21|AssertionError|assert got == _EXPECTED, f"associating an uncreated stage answered {got!r}"
Issue-Key: apigateway__wafv2.associate-web-acl-with-an-uncreated-stage-rejected-then-attaches-once-created|run#21|AssertionError|assert (code, message) == (
Issue-Key: apigateway__wafv2.deleting-an-associated-stage-drops-it-from-the-web-acl-and-frees-the-acl-to-delete|_until_empty#22|AssertionError|raise AssertionError(f"{len(seen)} resource(s) still listed after {budget_s}s")
Issue-Key: apigateway__wafv2.bot-control-common-blocks-an-http-library-agent-and-its-signal-label-drives-a-custom-status|_until#32|Timeout|time.sleep(pause)
Issue-Key: apigateway__wafv2.wafv2-atp-password-less-login-blocked-only-when-login-path-carries-the-stage|_until#51|AssertionError|raise AssertionError(f"{what} not observed within {bound_s:.0f}s; last {seen[-3:]!r}")
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# apigateway__wafv2: 4 causes — wrong error for associating an uncreated stage, stage delete leaves the ACL association, Bot Control and ATP rule groups never block

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateWebACL

## Description
Four distinct root causes. A fixer must close all four.

Cause 1 of 4: AssociateWebACL on a stage ARN whose stage does not exist answers the wrong error.
AWS: associating a web ACL with an API Gateway stage ARN that names no stage is refused WAFNonexistentItemException with 'AWS WAF couldn't perform the operation because your resource doesn't exist.' (AWS writes the apostrophe as U+2019), the ACL's resource list does not gain the ghost ARN and keeps the live sibling; once the stage is created the same call is accepted. WAFUnavailableEntityException ('AWS WAF couldn't retrieve the resource that you requested. Retry your request.') is the transient, retryable refusal, not the answer for a resource that does not exist. Both messages are fixed text.
Emulator: answers WAFUnavailableEntityException with the retrieve/retry message, which callers treat as 'retry later' — so a permanent condition is reported as transient and retry loops spin until they give up.
Why: a client cannot distinguish 'the stage does not exist' from 'WAF is momentarily unavailable', and code that branches on WAFNonexistentItemException never runs.
Fix: the resource-existence check in the wafv2 AssociateWebACL handler for apigateway stage ARNs, and the error it raises.
Traces: apigateway__wafv2.associate-web-acl-to-an-uncreated-stage-of-an-owned-api-rejected, apigateway__wafv2.associate-web-acl-with-an-uncreated-stage-rejected-then-attaches-once-created.

Cause 2 of 4: deleting an associated stage does not drop it from the web ACL.
AWS: when a REST API stage associated with a web ACL is deleted, the ACL stops listing it (ListResourcesForWebACL no longer returns it) and the ACL becomes deletable, while a sibling stage on the same API keeps its own association; reading the deleted ACL afterwards gives WAFNonexistentItemException.
Emulator: after the stage is deleted the ACL still lists one resource for 180 s, so the association is never released and the ACL cannot be freed.
Why: a stale association blocks DeleteWebACL (WAFAssociatedItemException) forever and leaves the ACL protecting a resource that no longer exists.
Fix: the cascade from apigateway DeleteStage into the wafv2 association store.
Traces: apigateway__wafv2.deleting-an-associated-stage-drops-it-from-the-web-acl-and-frees-the-acl-to-delete.

Cause 3 of 4: the Bot Control managed rule group does not block an HTTP-library user agent.
AWS: a web ACL with AWSManagedRulesBotControlRuleSet (common inspection level) blocks a request whose User-Agent is a bare HTTP library, and the signal label it adds drives a custom status in a later rule; the answers arrive within the request budget.
Emulator: the check is killed after its 60 s budget (Check timed out after 60.0s) — neither the block nor the label-driven custom status is observed. Recorded behavior only: nothing was answered in time.
Why: traffic AWS blocks is either served or left unanswered, so a bot-protection configuration cannot be validated at all.
Fix: the AWSManagedRulesBotControlRuleSet evaluation (and its labels) in the wafv2 rule engine on the apigateway stage path.
Traces: apigateway__wafv2.bot-control-common-blocks-an-http-library-agent-and-its-signal-label-drives-a-custom-status.

Cause 4 of 4: the account-takeover-prevention rule group never blocks a password-less login.
AWS: with AWSManagedRulesATPRuleSet configured with a LoginPath that includes the stage prefix, a login POST that carries a username but no password is blocked; the same request to a path outside the configured LoginPath is served.
Emulator: the stage keeps answering 200 with the integration body for 30 s of polling — the refusal is never observed.
Why: the ATP protection is accepted on the web ACL but inspects nothing, so a configuration that defends a login endpoint in AWS defends nothing here.
Fix: the AWSManagedRulesATPRuleSet request-inspection (LoginPath matching and the missing-credential rule) in the wafv2 rule engine.
Traces: apigateway__wafv2.wafv2-atp-password-less-login-blocked-only-when-login-path-carries-the-stage.

## Evidence
Cause 1: AssertionError: associating an uncreated stage answered ('WAFUnavailableEntityException', 'AWS WAF couldn\u2019t retrieve the resource that you requested. Retry your request.'); expected ('WAFNonexistentItemException', 'AWS WAF couldn\u2019t perform the operation because your resource doesn\u2019t exist.'). Second check: associating the uncreated stage gave 'WAFUnavailableEntityException' with the same retrieve/retry message.
Cause 2: AssertionError: 1 resource(s) still listed after 180.0s.
Cause 3: Error: Check timed out after 60.0s.
Cause 4: AssertionError: a username-only login POST refused with LoginPath '/<stage>/login' not observed within 30s; last [(200, {...}, '{"served": "served-..."}'), (200, ...), (200, ...)].

## Steps to Reproduce
Cause 1: create a REGIONAL web ACL, associate it with a live stage ARN, then AssociateWebACL with arn:aws:apigateway:<region>::/restapis/<api>/stages/<stage that was never created>; read the error code and ListResourcesForWebACL.
Cause 2: associate a web ACL with a stage, DeleteStage, then poll ListResourcesForWebACL for the stage ARN and try DeleteWebACL.
Cause 3: attach AWSManagedRulesBotControlRuleSet (common) to the stage's web ACL and GET the stage with a bare HTTP-library User-Agent.
Cause 4: attach AWSManagedRulesATPRuleSet with LoginPath '/<stage>/login' and POST a body carrying only a username to that path and to a path outside it.
