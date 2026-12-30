Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-web-acl-block-custom-response-body-key-pattern
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-web-acl-block-custom-response-body-key-pattern wafv2-web-acl-block-custom-response-header-name-pattern wafv2-web-acl-block-custom-response-header-value-line-break wafv2-web-acl-data-protection-field-keys-count create-web-acl-challenge-sdk-injection-entry-count wafv2-web-acl-token-immunity-time-bounds
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|CheckCapacity|2xx->4xx|$.Capacity
Issue-Key: wafv2|CheckCapacity|2xx->4xx|status
Issue-Key: wafv2|CreateWebACL|4xx->2xx|$.Parameter
Issue-Key: wafv2|CreateWebACL|4xx->2xx|$.Reason
Issue-Related: 20261229T163715Z-wafv2-accepts-header-and-regex-values-containing-line.md
Issue-Related: 20261229T163715Z-wafv2-validation-refusals-carry-aws-s-code-but.md
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 843c57376d7c5641864bac5ddb5a86eb3e6e104a

# wafv2 web ACL validation gates misfire: CheckCapacity refuses a valid custom-response rule, empty FieldKeys is accepted, and a precondition preempts the existence check

> _Note: this issue was identified against the code base at commit `843c57376d7c5641864bac5ddb5a86eb3e6e104a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CheckCapacity

## Description
3 net-new causes in the web ACL validation layer: one gate rejects input AWS accepts, one gate is missing so AWS-invalid input is accepted, and one gate runs ahead of the existence check so the wrong error class is returned. They need three separate edits and a fixer must close all three before submitting.

Cause 1 of 3: CheckCapacity refuses a valid Block rule that carries a CustomResponse.
AWS: Smithy: CheckCapacity takes only Scope (required) and Rules (required) and returns Capacity (ConsumedCapacity, long, range min 0); CustomResponseBodies is NOT a member of CheckCapacityRequest, so a Block action whose CustomResponse references a response-body key or sets ResponseHeaders cannot be cross-checked against a body map at all. AWS sizes the rule and answers HTTP 200 with the consumed capacity (2 for the recorded single-statement rule); it does not refuse.
Emulator: answers HTTP 400 and no Capacity member at all for the same request.
Why: CheckCapacity is the operation clients call to size a ruleset BEFORE creating a web ACL, so a spurious 400 breaks capacity planning outright for every rule that uses a custom response — and because the refusal is the first step of these fixtures, nothing downstream of it can be exercised either.
Hypothesis: the handler resolves CustomResponse.CustomResponseBodyKey against a CustomResponseBodies map that CheckCapacity cannot carry, and refuses when the key is absent.
Fix: the Rules validation reached by the CheckCapacity handler — custom-response members must be accepted (and simply sized) when no response-body map is in scope.
Traces: wafv2-web-acl-block-custom-response-body-key-pattern#task#3 (cluster of 3 steps, with wafv2-web-acl-block-custom-response-header-name-pattern#task#1 and wafv2-web-acl-block-custom-response-header-value-line-break#task#1).

Cause 2 of 3: CreateWebACL accepts a SINGLE_HEADER data-protection field with an EMPTY FieldKeys list.
AWS: Smithy: FieldToProtect.FieldType (required enum) and FieldToProtect.FieldKeys (FieldToProtectKeys, @length min 0 max 100), whose documentation states the cross-member rule: "Required for SINGLE_HEADER, SINGLE_COOKIE, and SINGLE_QUERY_ARGUMENT: provide a non-empty array naming the specific headers, cookies, or query arguments to protect." An empty array for one of those field types is refused with HTTP 400, __type WAFInvalidParameterException, Reason 'Your request in not valid.' (AWS's own wording, 'in' not 'is'), Parameter 'FieldToProtect(fieldType=<type>, fieldKeys=[<keys>])' and message "Error reason: Your request in not valid., field: null, parameter: FieldToProtect(fieldType=<type>, fieldKeys=[<keys>])". Fixed text: the "Error reason: " lead, the reason sentence, ", field: null, parameter: " joiner and the FieldToProtect(...) rendering with its member names; variable: the field type and the (here empty) key list, taken from the request.
Emulator: answers HTTP 200, creates the web ACL and emits none of __type / Reason / Parameter / message.
Why: a data-protection configuration that protects nothing is accepted and read back as configured, so a caller believes a header is being redacted from its logs when neither the emulator nor AWS would ever redact it — a silent data-exposure-shaped divergence, and the deploy fails only at AWS.
Fix: FieldToProtect validation in the data-protection path of the CreateWebACL handler (and the matching UpdateWebACL path), raising WAFInvalidParameterException with the message above. Related but distinct from cause 5 of open issue 20261229T151742Z-wafv2-10-net-new-causes-managed-rule-group, which covers FieldKeys supplied on a whole-BODY field; this is the inverse rule (keys REQUIRED for the single-key field types) and is not covered by it.
Traces: wafv2-web-acl-data-protection-field-keys-count#task#2.

Cause 3 of 3: UpdateWebACL runs the ChallengeJavascriptSdkInjection managed-rule-group precondition before checking that the web ACL exists.
AWS: Smithy: both WAFNonexistentItemException and WAFInvalidOperationException are modeled on UpdateWebACL (client errors, httpError 400). AWS resolves the named resource first, so an update aimed at a web ACL that does not exist is refused with __type WAFNonexistentItemException and the message "AWS WAF couldn\u2019t perform the operation because your resource doesn\u2019t exist." (apostrophe U+2019; the whole sentence is fixed text) regardless of what else the request body would have violated.
Emulator: answers __type WAFInvalidOperationException with the SDK-injection precondition sentence ("ChallengeJavascriptSdkInjection requires at least one qualifying managed rule group in the web ACL: AWSManagedRulesBotControlRuleSet with the inspection level set to TARGETED, AWSManagedRulesATPRuleSet, or AWSManagedRulesACFPRuleSet. ...") — a body-level precondition evaluated against a resource it never looked up.
Why: a client distinguishing "the resource is gone / not yet propagated" (WAFNonexistentItemException, retryable) from "this configuration is illegal" (WAFInvalidOperationException, not retryable) is given the wrong class, so it rewrites a valid configuration instead of waiting for or re-creating the resource.
Fix: ordering in the UpdateWebACL handler — resolve Name/Id/Scope against state and raise WAFNonexistentItemException before any cross-member precondition on the request body is evaluated.
Traces: create-web-acl-challenge-sdk-injection-entry-count#task#4 (cluster of 2 steps, with wafv2-web-acl-token-immunity-time-bounds#task#9).

## Evidence
Wire corpus simparity-wire-aws-v1: 196 fixtures replayed, 988/1036 steps passed, 48 mismatched. All three clusters are net-new (no stub_path, no owned_by).

Cause 1 — fixture wafv2-web-acl-block-custom-response-body-key-pattern, step task#3, CheckCapacity: expected HTTP 200 with $.Capacity = 2; actual HTTP 400 with $.Capacity absent. Same cluster: wafv2-web-acl-block-custom-response-header-name-pattern#task#1, wafv2-web-acl-block-custom-response-header-value-line-break#task#1 (3 steps).

Cause 2 — fixture wafv2-web-acl-data-protection-field-keys-count, step task#2, CreateWebACL: expected HTTP 400 with __type 'WAFInvalidParameterException', Parameter 'FieldToProtect(fieldType=SINGLE_HEADER, fieldKeys=[])', Reason 'Your request in not valid.' and message 'Error reason: Your request in not valid., field: null, parameter: FieldToProtect(fieldType=SINGLE_HEADER, fieldKeys=[])'; actual HTTP 200 with all four members absent.

Cause 3 — fixture create-web-acl-challenge-sdk-injection-entry-count, step task#4, UpdateWebACL (400 vs 400): expected __type 'WAFNonexistentItemException' with Message 'AWS WAF couldn\u2019t perform the operation because your resource doesn\u2019t exist.'; actual __type 'WAFInvalidOperationException' with the ChallengeJavascriptSdkInjection qualifying-managed-rule-group sentence. Same cluster: wafv2-web-acl-token-immunity-time-bounds#task#9 (2 steps).

The emulator was serving throughout (emulator_up true, /__admin/health answered 200, 988 steps passed), so each of these is a response-content divergence, not a transport or bootstrap failure. The capacity value 2 is the recorded ruleset's size and SINGLE_HEADER is that recording's field type; the requirements are that CheckCapacity answers 200 with the rule's consumed capacity, that an empty FieldKeys list on any single-key field type is refused with the message template above, and that a nonexistent target is reported as WAFNonexistentItemException before any body precondition.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, point a botocore wafv2 client at it.
2. Cause 1: CheckCapacity(Scope='REGIONAL', Rules=[{'Name':'r1','Priority':1,'Statement':{...single statement...},'Action':{'Block':{'CustomResponse':{'ResponseCode':403,'CustomResponseBodyKey':'denied','ResponseHeaders':[{'Name':'x-reason','Value':'blocked'}]}}},'VisibilityConfig':{...}}]) -> emulator answers 400 with no Capacity; AWS answers 200 with the consumed capacity.
3. Cause 2: CreateWebACL(..., DataProtectionConfig={'DataProtections':[{'Field':{'FieldType':'SINGLE_HEADER','FieldKeys':[]},'Action':'SUBSTITUTION'}]}) -> emulator answers 200 and creates the ACL; AWS answers 400 WAFInvalidParameterException with Reason 'Your request in not valid.' and Parameter 'FieldToProtect(fieldType=SINGLE_HEADER, fieldKeys=[])'.
4. Cause 3: UpdateWebACL naming a Name/Id/LockToken that does not exist, with a body carrying ChallengeJavascriptSdkInjection and no qualifying managed rule group -> emulator answers WAFInvalidOperationException with the precondition sentence; AWS answers WAFNonexistentItemException 'AWS WAF couldn\u2019t perform the operation because your resource doesn\u2019t exist.'.
5. Re-replay wafv2-web-acl-block-custom-response-body-key-pattern#task#3, wafv2-web-acl-data-protection-field-keys-count#task#2 and create-web-acl-challenge-sdk-injection-entry-count#task#4 to confirm.
