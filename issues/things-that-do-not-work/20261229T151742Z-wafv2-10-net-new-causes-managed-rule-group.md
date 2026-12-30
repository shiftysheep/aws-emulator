Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wafv2.check-capacity-acfp-group-without-its-config-rejected wafv2.create-webacl-anti-ddos-reference-without-its-config-rejected wafv2.anti-ddos-challenge-enabled-without-exempt-uri-regex-rejected wafv2.anti-ddos-sixth-exempt-uri-regex-rejected wafv2.ai-security-guardrails-setting-count-other-than-one-rejected wafv2.data-protection-field-keys-on-a-whole-body-field-rejected wafv2.get-event-without-web-acl-arn-rejected-unlike-event-actor wafv2.list-events-by-web-acl-without-scope-or-arn-rejected wafv2.list-events-by-web-acl-duplicate-filter-name-rejected wafv2.regex-pattern-longer-than-200-characters-rejected wafv2.regex-update-with-a-lookahead-rejected-and-the-edge-keeps-the-stored-pattern wafv2.web-acl-kb-8-body-limit-outside-load-balancer-rejected
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2.check-capacity-acfp-group-without-its-config-rejected|_refused#6|AssertionError|raise AssertionError(f"the request was accepted, answering {answer!r}")
Issue-Key: wafv2.create-webacl-anti-ddos-reference-without-its-config-rejected|run#7|AssertionError|raise AssertionError("CreateWebACL accepted an anti-DDoS reference without its config")
Issue-Key: wafv2.anti-ddos-challenge-enabled-without-exempt-uri-regex-rejected|_refusal#16|AssertionError|raise AssertionError(f"the request was expected to be refused but answered {got!r}")
Issue-Key: wafv2.anti-ddos-sixth-exempt-uri-regex-rejected|_refusal#18|AssertionError|raise AssertionError(f"the request was expected to be refused but answered {got!r}")
Issue-Key: wafv2.ai-security-guardrails-setting-count-other-than-one-rejected|run#7|AssertionError|assert got == ("WAFInvalidParameterException", _EXACTLY_ONE), (
Issue-Key: wafv2.data-protection-field-keys-on-a-whole-body-field-rejected|_refusal#10|AssertionError|raise AssertionError(f"the update was expected to be refused, but it returned {result!r}")
Issue-Key: wafv2.get-event-without-web-acl-arn-rejected-unlike-event-actor|run#15|AssertionError|assert without_arn == ("AccessDeniedException", missing), (
Issue-Key: wafv2.list-events-by-web-acl-without-scope-or-arn-rejected|run#14|AssertionError|assert no_arn == ("AccessDeniedException", without_arn), (
Issue-Key: wafv2.list-events-by-web-acl-duplicate-filter-name-rejected|_refused#13|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {answer!r}")
Issue-Key: wafv2.regex-pattern-longer-than-200-characters-rejected|_refusal#6|AssertionError|raise AssertionError(f"the over-long pattern was accepted: {sorted(answer)!r}")
Issue-Key: wafv2.regex-update-with-a-lookahead-rejected-and-the-edge-keeps-the-stored-pattern|run#22|AssertionError|assert message == EXPECTED_MESSAGE, f"lookahead refusal message {message!r}"
Issue-Key: wafv2.web-acl-kb-8-body-limit-outside-load-balancer-rejected|_refusal#4|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 18be1bd45226ffc1234c0651c33b2683fba1ab31

# wafv2: 10 net-new causes — managed-rule-group config, anti-DDoS client-side-action, data-protection, event-request, regex-length and association-config refusals are missing or mis-worded

> _Note: this issue was identified against the code base at commit `18be1bd45226ffc1234c0651c33b2683fba1ab31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebACL

## Description
10 net-new causes in the wafv2 emulator's refusal surface. Each is an input class real WAF refuses (or refuses with a specific sentence) and this emulator either accepts with 200 or refuses with another code/message. They are listed separately because each needs its own validator or its own message text; a fixer must close all ten before submitting.

Cause 1 of 10: a managed rule group that requires its own ManagedRuleGroupConfigs is accepted without one.
AWS: Smithy: ManagedRuleGroupStatement.ManagedRuleGroupConfigs is an optional list in the model, so this is model + recorded behavior: the ACFP group (AWSManagedRulesACFPRuleSet) and the anti-DDoS group (AWSManagedRulesAntiDDoSRuleSet) require their own entry, and a reference without it is refused with WAFInvalidParameterException (modeled on CheckCapacity, CreateWebACL and UpdateWebACL, httpError 400) and message "Error reason: REQUIRED_FIELD_MISSING, field: MANAGED_RULE_GROUP_CONFIG, parameter: ManagedRuleGroupStatement". The whole sentence is fixed text — no value from the request appears in it.
Emulator: CheckCapacity(Scope=REGIONAL, Rules=[rule referencing AWSManagedRulesACFPRuleSet with no ManagedRuleGroupConfigs]) answers HTTP 200 with {"Capacity": 50}; CreateWebACL with a rule referencing AWSManagedRulesAntiDDoSRuleSet and no ManagedRuleGroupConfigs answers HTTP 200 and creates the web ACL.
Why: a client that forgets the group's required configuration gets a sized, created and listed web ACL that real WAF would never have accepted; the mistake surfaces only in production, and capacity planning done against the emulator prices a configuration AWS rejects.
Fix: the shared managed-rule-group statement validation reached by the CheckCapacity, CreateWebACL and UpdateWebACL handlers — it must require the group-specific ManagedRuleGroupConfig entry for the groups that declare one.
Traces: wafv2.check-capacity-acfp-group-without-its-config-rejected, wafv2.create-webacl-anti-ddos-reference-without-its-config-rejected

Cause 2 of 10: anti-DDoS challenges ENABLED with no ExemptUriRegularExpressions is accepted.
AWS: Smithy: ClientSideAction.UsageOfAction (required enum) and ClientSideAction.ExemptUriRegularExpressions (optional list). Recorded behavior for the cross-member rule: with UsageOfAction=ENABLED at least one exempt URI regex is required, and UpdateWebACL/CreateWebACL refuse otherwise with WAFInvalidParameterException and the message "Error reason: AWSManagedRulesAntiDDoSRuleSet managed rule group config must have at least one RegularExpression in ExemptUriRegularExpressions if UsageOfAction for Challenge is ENABLED, field: MANAGED_RULE_GROUP_CONFIG, parameter: <statement echo>". The reason clause and the `field:` token are fixed text; `<statement echo>` is the request's own ManagedRuleGroupStatement rendered member-by-member with absent members as `null`, e.g. ManagedRuleGroupStatement(vendorName=<vendor>, name=<group>, version=null, excludedRules=null, scopeDownStatement=null, managedRuleGroupConfigs=[ManagedRuleGroupConfig(..., aWSManagedRulesAntiDDoSRuleSet=AWSManagedRulesAntiDDoSRuleSet(clientSideActionConfig=ClientSideActionConfig(challenge=ClientSideAction(usageOfAction=ENABLED, sensitivity=null, exemptUriRegularExpressions=null)), sensitivityToBlock=null), ...)], ruleActionOverrides=null) — every one of those values comes from the request, none from a recording.
Emulator: UpdateWebACL with that rule answers HTTP 200 with a NextLockToken and stores the rule.
Why: a web ACL that cannot exist in AWS is accepted, so the deployment that fails at AWS passes here; worse, the client believes challenge enforcement is configured when the configuration AWS requires is absent.
Fix: anti-DDoS ClientSideAction validation in the managed-rule-group config validator used by the CreateWebACL/UpdateWebACL handlers.
Traces: wafv2.anti-ddos-challenge-enabled-without-exempt-uri-regex-rejected

Cause 3 of 10: a sixth ExemptUriRegularExpressions entry is accepted while challenges are ENABLED.
AWS: recorded behavior: with UsageOfAction=ENABLED no more than five exempt URI regexes are allowed, and the sixth is refused with WAFInvalidParameterException and "Error reason: AWSManagedRulesAntiDDoSRuleSet managed rule group config must have less than or equal to five RegularExpressions in ExemptUriRegularExpressions if UsageOfAction for Challenge is ENABLED, field: MANAGED_RULE_GROUP_CONFIG, parameter: <statement echo>", where the echo carries the sent regexes as Regex(regexString=<value>) entries taken from the request. With UsageOfAction=DISABLED the count is not checked.
Emulator: UpdateWebACL with six exempt regexes and UsageOfAction=ENABLED answers HTTP 200 with a NextLockToken.
Why: the documented five-regex ceiling is invisible to clients testing against the emulator, so a web ACL sized and written here is rejected by AWS on the first real deploy.
Fix: same validator as cause 2 — the count ceiling is a second rule on the same member.
Traces: wafv2.anti-ddos-sixth-exempt-uri-regex-rejected

Cause 4 of 10: the BedrockGuardrails exactly-one refusal carries WAF's class but not WAF's sentence.
AWS: Smithy: AWSManagedRulesAISecurityRuleSet.BedrockGuardrails (BedrockGuardrails union-like structure with Disable and ProtectRequestOnly). Recorded behavior: a configuration naming none, or both, of the settings is refused with WAFInvalidParameterException and the message "Error reason: EXACTLY_ONE_CONDITION_REQUIRED, field: BEDROCK_GUARDRAILS, parameter: BedrockGuardrails" — all three segments are fixed text.
Emulator: refuses with the right code, WAFInvalidParameterException, but the message "Error reason: You have used none or multiple values for a field that requires exactly one value., field: BEDROCK_GUARDRAILS, parameter: BedrockGuardrails" — the reason is rendered as the enum's prose description instead of the enum token EXACTLY_ONE_CONDITION_REQUIRED.
Why: callers and tooling that key off the reason token (log scrapers, retry classifiers, assertion suites) do not recognise the refusal; it is the same class of divergence already filed as 20261026T120000Z-wafv2-two-refusals-carry-the-right-class-but-not-wafs-own-sentence (that issue names other operations and does not cover BedrockGuardrails).
Fix: the WAFInvalidParameterException message builder for the AI-security managed-rule-group config path — emit the reason token, not its documentation sentence.
Traces: wafv2.ai-security-guardrails-setting-count-other-than-one-rejected

Cause 5 of 10: a BODY data-protection field with FieldKeys is accepted.
AWS: Smithy: FieldToProtect.FieldType (enum, includes BODY) and FieldToProtect.FieldKeys (optional list). Recorded behavior for the cross-member rule: a BODY field protects the whole body and takes no keys, so UpdateWebACL with FieldKeys on a BODY field is refused with WAFInvalidParameterException and "Error reason: Your request in not valid., field: null, parameter: FieldToProtect(fieldType=BODY, fieldKeys=[<key>])" — the reason clause (with AWS's own "in not valid" wording) and `field: null` are fixed text; the rendered FieldToProtect carries the field type and key list from the request. The same field without keys is accepted.
Emulator: UpdateWebACL with DataProtectionConfig {Field: {FieldType: BODY, FieldKeys: [<key>]}, Action: SUBSTITUTION} answers HTTP 200 with a NextLockToken and stores the configuration.
Why: a client gets a web ACL whose data-protection configuration AWS will not accept, and in the meantime believes key-scoped body protection exists where WAF has no such concept.
Fix: FieldToProtect validation in the data-protection path of the CreateWebACL/UpdateWebACL handlers.
Traces: wafv2.data-protection-field-keys-on-a-whole-body-field-rejected

Cause 6 of 10: a missing required member on the event APIs answers ValidationException instead of WAF's AccessDeniedException.
AWS: Smithy: GetEvent.WebAclArn and GetEvent.Scope are required; ListEventsByWebACL.Scope and .WebAclArn are required; neither operation models ValidationException or AccessDeniedException, so the refusal is recorded behavior only: a request that reaches the service without one of them is refused with AccessDeniedException and the message "Critical information is missing in your request: <RequestShapeName>(<member>=<value>, ..., <missing member>=null, ...)." — the lead sentence is fixed text, the parenthesised echo names every request member in model order with the sent values and `null` for the absent ones, e.g. GetEventRequest(scope=REGIONAL, eventId=<id>, webAclArn=null) and ListEventsByWebACLRequest(scope=REGIONAL, webAclArn=null, timeWindow=null, filters=null, apiPatternFilters=null, limit=null, nextMarker=null, sortOrder=null, sortBy=null, include=null).
Emulator: both answer ValidationException with "1 validation error detected: Value null at 'webAclArn' failed to satisfy constraint: Member must not be null" — the generic framework validation, not WAF's own refusal, and a different error code entirely.
Why: a client catching AccessDeniedException (the code WAF really returns for these partial requests) sees an unmodeled ValidationException instead, so its error handling for the API-security event APIs never fires and the refusal is misclassified as a client-side shape error.
Fix: required-member handling in the GetEvent and ListEventsByWebACL handlers — refuse with WAF's AccessDeniedException and the request-echo message before the generic validator answers.
Traces: wafv2.get-event-without-web-acl-arn-rejected-unlike-event-actor, wafv2.list-events-by-web-acl-without-scope-or-arn-rejected

Cause 7 of 10: two filters with the same name are accepted by ListEventsByWebACL.
AWS: Smithy: ListEventsByWebACL.Filters (EventFilterList, length 1..8, each EventFilter has Name and Values). Recorded behavior: two filters carrying the same Name are refused with WAFInvalidParameterException and the message "Duplicate event filter name: EventCategory" — the lead text is fixed and the trailing token is the duplicated filter name from the request (rendered in WAF's own camel-case spelling of the EVENT_CATEGORY enum).
Emulator: ListEventsByWebACL with Filters=[EVENT_CATEGORY, EVENT_CATEGORY] answers HTTP 200 with {"Events": []}.
Why: a caller whose filter list is accidentally duplicated (a common templating bug) gets a silently wrong, unfiltered-looking empty answer instead of the refusal that would point at the duplicate.
Fix: filter validation in the ListEventsByWebACL handler.
Traces: wafv2.list-events-by-web-acl-duplicate-filter-name-rejected

Cause 8 of 10: a regex pattern longer than 200 characters is stored.
AWS: Smithy: Regex.RegexString @length min 1 max 200 (RegularExpressionList member of CreateRegexPatternSet/UpdateRegexPatternSet); WAFLimitsExceededException is modeled on both operations (httpError 400). AWS refuses a 201-character pattern with WAFLimitsExceededException and "AWS WAF couldn’t perform the operation because you exceeded your resource limit NUM_CHARS_IN_REGEX_PATTERN" (apostrophe U+2019; the whole sentence including the limit token is fixed text), while a 200-character pattern is accepted.
Emulator: CreateRegexPatternSet with a 201-character RegexString answers HTTP 200 and returns a Summary; the same over-long pattern on UpdateRegexPatternSet is likewise accepted.
Why: the modeled per-pattern length limit is not enforced at all, so a pattern set that AWS rejects is created here and the client only discovers the limit in production; stored state also drifts past what WAF can hold.
Fix: RegexString length validation in the CreateRegexPatternSet and UpdateRegexPatternSet handlers, raising WAFLimitsExceededException with the NUM_CHARS_IN_REGEX_PATTERN sentence.
Traces: wafv2.regex-pattern-longer-than-200-characters-rejected

Cause 9 of 10: the lookahead refusal names the wrong field token.
AWS: recorded behavior: a regex using a lookahead inside a web ACL rule statement is refused with WAFInvalidParameterException and "Error reason: The parameter contains formatting that is not valid., field: null, parameter: <the regex as sent>" — the reason clause and `field: null` are fixed text, the parameter is the request's own regex string.
Emulator: refuses with the right code but the message "Error reason: The parameter contains formatting that is not valid., field: STATEMENT, parameter: <the regex as sent>" — `field:` carries STATEMENT where WAF emits null.
Why: the refusal is correct in class and in the echoed value but not in text; a client or test asserting WAF's message (or parsing the field token to locate the offending member) reads a field name WAF never sends for this class.
Fix: the WAFInvalidParameterException message construction on the regex-syntax validation path used by the CreateWebACL/UpdateWebACL handlers.
Traces: wafv2.regex-update-with-a-lookahead-rejected-and-the-edge-keeps-the-stored-pattern

Cause 10 of 10: a KB_8 body-inspection limit is accepted for resource types that do not support it.
AWS: Smithy: AssociationConfig.RequestBody maps an associated resource type to RequestBodyAssociatedResourceTypeConfig.DefaultSizeInspectionLimit (SizeInspectionLimit enum KB_8/KB_16/KB_32/KB_48/KB_64). Recorded behavior: KB_8 is valid only for APPLICATION_LOAD_BALANCER; for API_GATEWAY, COGNITO_USER_POOL, APP_RUNNER_SERVICE and VERIFIED_ACCESS_INSTANCE, CreateWebACL and UpdateWebACL refuse with WAFInvalidParameterException and "Error reason: The parameter value isn't supported., field: ASSOCIATED_RESOURCE_TYPE, parameter: <resource type>" — the reason clause and field token are fixed text, the parameter is the offending resource-type key from the request — and nothing is stored.
Emulator: CreateWebACL with AssociationConfig.RequestBody={API_GATEWAY: {DefaultSizeInspectionLimit: KB_8}} answers HTTP 200 and creates the ACL (likewise for the other three types, and for UpdateWebACL).
Why: the per-resource-type inspection-limit matrix is unenforced, so a web ACL that AWS rejects is created and the client believes 8 KB body inspection is configured for a resource type that cannot have it.
Fix: AssociationConfig validation in the CreateWebACL and UpdateWebACL handlers.
Traces: wafv2.web-acl-kb-8-body-limit-outside-load-balancer-rejected

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 342/383 passed; wafv2 263/287 (92%), 24 failing checks, of which these 12 (10 causes) survived the already-filed/owned filter.

Cause 1 — wafv2.check-capacity-acfp-group-without-its-config-rejected: expected (WAFInvalidParameterException, "Error reason: REQUIRED_FIELD_MISSING, field: MANAGED_RULE_GROUP_CONFIG, parameter: ManagedRuleGroupStatement"); actual HTTP 200 {'Capacity': 50}. wafv2.create-webacl-anti-ddos-reference-without-its-config-rejected: same expectation; actual HTTP 200 with a created Summary ("CreateWebACL accepted an anti-DDoS reference without its config").
Cause 2 — wafv2.anti-ddos-challenge-enabled-without-exempt-uri-regex-rejected: expected the WAFInvalidParameterException "...must have at least one RegularExpression in ExemptUriRegularExpressions if UsageOfAction for Challenge is ENABLED, field: MANAGED_RULE_GROUP_CONFIG, parameter: ManagedRuleGroupStatement(...)"; actual HTTP 200 {'NextLockToken': <uuid>} ("the request was expected to be refused but answered ...").
Cause 3 — wafv2.anti-ddos-sixth-exempt-uri-regex-rejected: expected the "...less than or equal to five RegularExpressions..." refusal; actual HTTP 200 {'NextLockToken': <uuid>}.
Cause 4 — wafv2.ai-security-guardrails-setting-count-other-than-one-rejected: expected ('WAFInvalidParameterException', 'Error reason: EXACTLY_ONE_CONDITION_REQUIRED, field: BEDROCK_GUARDRAILS, parameter: BedrockGuardrails'); actual ('WAFInvalidParameterException', 'Error reason: You have used none or multiple values for a field that requires exactly one value., field: BEDROCK_GUARDRAILS, parameter: BedrockGuardrails').
Cause 5 — wafv2.data-protection-field-keys-on-a-whole-body-field-rejected: expected ('WAFInvalidParameterException', 'Error reason: Your request in not valid., field: null, parameter: FieldToProtect(fieldType=BODY, fieldKeys=[password])'); actual HTTP 200 {'NextLockToken': <uuid>}.
Cause 6 — wafv2.get-event-without-web-acl-arn-rejected-unlike-event-actor: expected ('AccessDeniedException', 'Critical information is missing in your request: GetEventRequest(scope=REGIONAL, eventId=<uuid>, webAclArn=null).'); actual ('ValidationException', "1 validation error detected: Value null at 'webAclArn' failed to satisfy constraint: Member must not be null"). wafv2.list-events-by-web-acl-without-scope-or-arn-rejected: expected ('AccessDeniedException', 'Critical information is missing in your request: ListEventsByWebACLRequest(scope=REGIONAL, webAclArn=null, timeWindow=null, filters=null, apiPatternFilters=null, limit=null, nextMarker=null, sortOrder=null, sortBy=null, include=null).'); actual the same generic ValidationException.
Cause 7 — wafv2.list-events-by-web-acl-duplicate-filter-name-rejected: expected ('WAFInvalidParameterException', 'Duplicate event filter name: EventCategory'); actual HTTP 200 {'Events': []}.
Cause 8 — wafv2.regex-pattern-longer-than-200-characters-rejected: expected {'code': 'WAFLimitsExceededException', 'message': 'AWS WAF couldn’t perform the operation because you exceeded your resource limit NUM_CHARS_IN_REGEX_PATTERN'}; actual HTTP 200 returning ['ResponseMetadata', 'Summary'] ("the over-long pattern was accepted").
Cause 9 — wafv2.regex-update-with-a-lookahead-rejected-and-the-edge-keeps-the-stored-pattern: expected message 'Error reason: The parameter contains formatting that is not valid., field: null, parameter: ^/live/(?=orders/|carts/)[a-z]+/[0-9]+$'; actual 'Error reason: The parameter contains formatting that is not valid., field: STATEMENT, parameter: ^/live/(?=orders/|carts/)[a-z]+/[0-9]+$' (code was correct).
Cause 10 — wafv2.web-acl-kb-8-body-limit-outside-load-balancer-rejected: expected ('WAFInvalidParameterException', "Error reason: The parameter value isn't supported., field: ASSOCIATED_RESOURCE_TYPE, parameter: API_GATEWAY"); actual HTTP 200 with a created web ACL Summary ("expected a refusal, but the call succeeded").

All twelve checks ran against a serving emulator (the remaining 263 wafv2 checks passed), so each is a response-content divergence, not a bootstrap or transport failure. Per-run ids, lock tokens, timestamps and request ids quoted above are environment values and are not part of any requirement.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, and point a botocore wafv2 client (Scope=REGIONAL) at it.
2. Cause 1: CheckCapacity with one rule whose ManagedRuleGroupStatement names VendorName=AWS, Name=AWSManagedRulesACFPRuleSet and NO ManagedRuleGroupConfigs → emulator answers 200 with a Capacity; AWS refuses WAFInvalidParameterException "Error reason: REQUIRED_FIELD_MISSING, field: MANAGED_RULE_GROUP_CONFIG, parameter: ManagedRuleGroupStatement". Repeat with CreateWebACL and AWSManagedRulesAntiDDoSRuleSet with no configs → emulator creates the ACL.
3. Causes 2-3: create a web ACL, then UpdateWebACL with a rule referencing AWSManagedRulesAntiDDoSRuleSet whose ClientSideActionConfig.Challenge has UsageOfAction=ENABLED and (a) no ExemptUriRegularExpressions, (b) six entries → both answer 200 with a NextLockToken; AWS refuses each with the corresponding WAFInvalidParameterException sentence naming MANAGED_RULE_GROUP_CONFIG and echoing the statement.
4. Cause 4: CreateWebACL with an AWSManagedRulesAISecurityRuleSet rule whose BedrockGuardrails is {} (or names both Disable and ProtectRequestOnly) → compare the message to 'Error reason: EXACTLY_ONE_CONDITION_REQUIRED, field: BEDROCK_GUARDRAILS, parameter: BedrockGuardrails'.
5. Cause 5: UpdateWebACL with DataProtectionConfig.DataProtections=[{Field:{FieldType:BODY, FieldKeys:['password']}, Action:SUBSTITUTION}] → emulator answers 200; AWS refuses with the FieldToProtect(fieldType=BODY, fieldKeys=[password]) message.
6. Cause 6: with parameter validation disabled, call GetEvent(Scope=REGIONAL, EventId=<uuid>) and ListEventsByWebACL(Scope=REGIONAL) → both answer ValidationException; AWS answers AccessDeniedException with the "Critical information is missing in your request: <Request>(...)" echo.
7. Cause 7: ListEventsByWebACL(Scope, WebAclArn, Filters=[{Name:'EVENT_CATEGORY',Values:['API_SECURITY']}, {Name:'EVENT_CATEGORY',Values:['API_SECURITY']}]) → 200 {'Events': []}; AWS refuses 'Duplicate event filter name: EventCategory'.
8. Cause 8: CreateRegexPatternSet with a 201-character RegexString → 200; then UpdateRegexPatternSet with the same pattern → 200. AWS refuses both with WAFLimitsExceededException NUM_CHARS_IN_REGEX_PATTERN while accepting 200 characters.
9. Cause 9: UpdateWebACL with a RegexMatchStatement whose RegexString contains a lookahead → compare the `field:` token in the message (emulator STATEMENT, AWS null).
10. Cause 10: CreateWebACL with AssociationConfig.RequestBody={'API_GATEWAY': {'DefaultSizeInspectionLimit': 'KB_8'}} (and COGNITO_USER_POOL, APP_RUNNER_SERVICE, VERIFIED_ACCESS_INSTANCE) → 200 and the ACL exists; AWS refuses with "Error reason: The parameter value isn't supported., field: ASSOCIATED_RESOURCE_TYPE, parameter: <type>" and stores nothing, while APPLICATION_LOAD_BALANCER KB_8 is accepted.
11. Re-replay the twelve check ids in trace_ids to confirm.
