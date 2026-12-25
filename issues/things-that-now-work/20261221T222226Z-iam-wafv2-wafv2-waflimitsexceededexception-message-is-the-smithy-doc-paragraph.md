Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__wafv2.ai-security-eleventh-distinct-guardrails-role-rejected
Issue-Key: iam__wafv2.ai-security-eleventh-distinct-guardrails-role-rejected|run#20|AssertionError|assert message == limit_message, f"refusal message was {message!r}"
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 8c0a7d5055ba539be81a5bcd8ce48565b3e6e259

# wafv2 WAFLimitsExceededException message is the Smithy doc paragraph instead of WAF's own sentence

> _Note: this issue was identified against the code base at commit `8c0a7d5055ba539be81a5bcd8ce48565b3e6e259`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebACL

## Description
Cause 1 of 1: the WAFLimitsExceededException raised when a web ACL names more distinct AI-security guardrails roles than the service allows carries the error shape's documentation paragraph as its Message rather than the sentence WAF returns.
AWS: CreateWebACL refuses a web ACL that names more than ten distinct IAM roles across its AWSManagedRulesAISecurityRuleSet guardrails statements (eleven statements sharing ten roles is accepted; eleven distinct roles is refused — recorded behavior only for the cap, which no model member states). The refusal is HTTP 400 with error code WAFLimitsExceededException (Smithy: WAFLimitsExceededException, errorKind client, httpError 400, members Message + SourceType) and the Message is the single fixed sentence "AWS WAF couldn\u2019t perform the operation because you exceeded your resource limit" — all fixed text, with no variable part substituted from the request or from state. Note the model's `doc` for this shape is a different, longer paragraph ("WAF couldn\u2019t perform the operation because you exceeded your resource limit. For example, the maximum number of WebACL objects ... see WAF quotas in the WAF Developer Guide."): that is documentation, not the wire message.
Emulator: the code is correct (WAFLimitsExceededException) but the Message is that documentation paragraph verbatim: 'WAF couldn\u2019t perform the operation because you exceeded your resource limit. For example, the maximum number of WebACL objects that you can create for an Amazon Web Services account. For more information, see WAF quotas in the WAF Developer Guide.' It both drops the leading "AWS " of the service name and appends two sentences of prose AWS never sends.
Why: clients and test suites match on the refusal sentence (and operators read it in logs); a message that is the doc paragraph rather than WAF's wording fails exact-message assertions and, because it describes the WebACL-count quota, misdirects an operator towards the wrong limit when the request actually exceeded the per-ACL distinct-guardrails-role limit. This is the same class of defect as open issue 20261026T120000Z-wafv2-two-refusals-carry-the-right-class-but-not-wafs-own-sentence.md (right class, wrong sentence), but on a different error shape and operation, so it is not covered by it.
Fix: the wafv2 error serializer / the shared error construction for WAFLimitsExceededException (and the CreateWebACL guardrails-role limit check that raises it) — populate Message with WAF's own sentence instead of defaulting to the Smithy shape documentation.
Traces: iam__wafv2.ai-security-eleventh-distinct-guardrails-role-rejected

## Evidence
iam__wafv2.ai-security-eleventh-distinct-guardrails-role-rejected
The control passes: eleven AI-security statements naming ten distinct roles (the eleventh reusing the first) is accepted and reads back the same role ARNs in priority order. The eleventh distinct role is then correctly refused with code WAFLimitsExceededException, so only the wording diverges.
Expected Message: 'AWS WAF couldn\u2019t perform the operation because you exceeded your resource limit'
Actual Message: 'WAF couldn\u2019t perform the operation because you exceeded your resource limit. For example, the maximum number of WebACL objects that you can create for an Amazon Web Services account. For more information, see WAF quotas in the WAF Developer Guide.'
AssertionError: refusal message was 'WAF couldn\u2019t perform the operation because you exceeded your resource limit. For example, the maximum number of WebACL objects that you can create for an Amazon Web Services account. For more information, see WAF quotas in the WAF Developer Guide.'
That actual text is character-for-character the HTML-stripped `doc` of com.amazonaws.wafv2#WAFLimitsExceededException in the service's Smithy model.

## Steps to Reproduce
1. IAM: create eleven roles, each trusted by wafv2.amazonaws.com for sts:AssumeRole; collect their eleven distinct ARNs.
2. wafv2: CreateWebACL(Scope='REGIONAL', DefaultAction={'Allow':{}}, VisibilityConfig={...}) with eleven Rules, each a ManagedRuleGroupStatement for VendorName='AWS', Name='AWSManagedRulesAISecurityRuleSet' with ManagedRuleGroupConfigs=[{'AWSManagedRulesAISecurityRuleSet':{'BedrockGuardrails':{'ProtectRequestOnly':{'RoleArn': <arn_i>}}}}], where the first ten rules use ten distinct roles and the eleventh reuses the first — accepted, and GetWebACL reads the roles back in priority order (control).
3. Repeat step 2 under a new name with all eleven distinct role ARNs, one per rule.
4. Observe the ClientError: the code is WAFLimitsExceededException as AWS returns, but Message is the documentation paragraph above instead of 'AWS WAF couldn\u2019t perform the operation because you exceeded your resource limit'.
5. Confirm the refused ACL's name is absent from ListWebACLs and the accepted ten-role ACL is present (both hold in the emulator).
