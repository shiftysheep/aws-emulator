Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wafv2.contains-word-search-string-with-a-non-word-character-rejected wafv2.cookie-match-pattern-naming-two-selectors-rejected wafv2.custom-keys-with-lone-ip-key-rejected wafv2.challenge-sdk-injection-needs-a-cloudfront-acl-with-targeted-bot-control-else-rejected wafv2.describe-managed-rule-group-expired-version-rejected wafv2.get-event-cloudfront-scope-on-regional-acl-rejected wafv2.associate-webacl-resource-in-another-region-rejected wafv2.ipset-update-oversized-address-list-rejected wafv2.revenue-summary-currency-mode-with-two-values-rejected wafv2.revenue-time-series-lowercase-currency-mode-rejected
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2.contains-word-search-string-with-a-non-word-character-rejected|_refusal#12|AssertionError|raise AssertionError(f"the request was accepted, but it should have been refused: {result!r}")
Issue-Key: wafv2.cookie-match-pattern-naming-two-selectors-rejected|_refusal#12|AssertionError|raise AssertionError(f"the request was accepted, but it should have been refused: {result!r}")
Issue-Key: wafv2.custom-keys-with-lone-ip-key-rejected|_refusal#3|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: wafv2.challenge-sdk-injection-needs-a-cloudfront-acl-with-targeted-bot-control-else-rejected|_refusal#5|AssertionError|raise AssertionError(f"the update was expected to be refused but succeeded: {result!r}")
Issue-Key: wafv2.describe-managed-rule-group-expired-version-rejected|run#13|AssertionError|assert unknown == ("WAFNonexistentItemException", _MISSING), (
Issue-Key: wafv2.get-event-cloudfront-scope-on-regional-acl-rejected|run#10|AssertionError|assert got == (
Issue-Key: wafv2.associate-webacl-resource-in-another-region-rejected|run#17|AssertionError|assert code == "WAFInvalidParameterException", (
Issue-Key: wafv2.ipset-update-oversized-address-list-rejected|run#14|AssertionError|assert (code, message) == ("WAFLimitsExceededException", LIMIT_MESSAGE), (
Issue-Key: wafv2.revenue-summary-currency-mode-with-two-values-rejected|_refusal#9|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {answer!r}")
Issue-Key: wafv2.revenue-time-series-lowercase-currency-mode-rejected|run#8|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: e35d31dd1af54e4bb84b0d2c968d4d6806306a1e

# wafv2: 10 net-new control-plane refusal causes — four requests WAF refuses are accepted 200, and six refusals carry the wrong class or not WAF's sentence

> _Note: this issue was identified against the code base at commit `e35d31dd1af54e4bb84b0d2c968d4d6806306a1e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebACL

## Description
Ten net-new root causes on the wafv2 control plane, each grounded in a failing behavioral check of wafv2. Related open issues which do NOT carry these replay keys: 20261217T011258Z-wafv2-event-query-operations-mis-validate-timewindow-eventcategory-and.md, 20261217T011258Z-wafv2-malformed-resource-arns-are-refused-as-validationexception-instead.md, 20261217T011258Z-wafv2-omits-two-modelled-refusals-and-words-two.md and 20261026T120000Z-wafv2-two-refusals-carry-the-right-class-but-not-wafs-own-sentence.md.

Cause 1 of 10: a CONTAINS_WORD ByteMatchStatement whose SearchString holds a non-word character is accepted.
AWS: for PositionalConstraint CONTAINS_WORD the search string may hold only alphanumerics and underscores; CreateWebACL and UpdateWebACL both refuse any other character with WAFInvalidParameterException (a modelled 400) and the message `Error reason: Invalid search string '<search string>' for CONTAINS_WORD constraint on field '<field to match>'. Only alphanumeric characters and underscores are allowed., field: BYTE_MATCH_STATEMENT, parameter: ByteMatchStatement` — fixed text with the request's SearchString and FieldToMatch key (e.g. 'singleHeader') filled in. No web ACL is created and a refused update leaves the stored rule and the lock token untouched. The same string is legal under CONTAINS.
Emulator: both calls return 200; the ACL is created and listed, and the update rewrites the rule.
Why: a rule that WAF would reject is stored and evaluated, so the protection a client thinks it configured behaves differently from production, where the deploy fails.
Fix: ByteMatchStatement validation in the CreateWebACL/UpdateWebACL (and CheckCapacity/rule-group) request validator.
Traces: wafv2.contains-word-search-string-with-a-non-word-character-rejected.

Cause 2 of 10: a CookieMatchPattern naming two selectors is accepted.
AWS: CookieMatchPattern takes exactly one of All, IncludedCookies and ExcludedCookies; one naming two is refused with WAFInvalidParameterException and the message `Error reason: EXACTLY_ONE_CONDITION_REQUIRED, field: COOKIE_MATCH_PATTERN, parameter: CookieMatchPattern` (entirely fixed text), the stored pattern is unchanged and the lock token is not rotated (Smithy: UpdateWebACL errors include WAFInvalidParameterException, modelled 400; docs: API_CookieMatchPattern).
Emulator: UpdateWebACL returns 200 with a NextLockToken and stores the two-selector pattern.
Why: the ambiguity is resolved silently and arbitrarily by the emulator, so which cookies are inspected differs from AWS — and the client is given a fresh lock token for a web ACL AWS would have left alone.
Fix: the union/exactly-one precondition for CookieMatchPattern (and its header/JSON-body siblings) in the rule-statement validator.
Traces: wafv2.cookie-match-pattern-naming-two-selectors-rejected.

Cause 3 of 10: a CUSTOM_KEYS rate-based rule whose only key is IP is accepted.
AWS: under AggregateKeyType CUSTOM_KEYS, IP and ForwardedIP may not stand alone; CreateWebACL refuses such a rule with WAFInvalidParameterException and the message `Error reason: The parameter value isn't supported., field: null, parameter: IP or ForwardedIP can't be independent keys for CUSTOM_KEYS when type is CUSTOM_KEYS` (fixed text; `field: null` is literal) and creates no web ACL. The same key beside a second key (e.g. HTTPMethod) is accepted and read back in order.
Emulator: CreateWebACL returns 200 and the web ACL exists under that name.
Why: the rule the client gets aggregates differently from the one AWS would have refused, so rate limiting is applied on a key AWS does not support, and the name the client expected to be free is taken.
Fix: RateBasedStatement.CustomKeys validation in the CreateWebACL/UpdateWebACL validator.
Traces: wafv2.custom-keys-with-lone-ip-key-rejected.

Cause 4 of 10: AssociationConfig.ChallengeJavascriptSdkInjection is accepted on a web ACL whose Bot Control is not TARGETED.
AWS: ChallengeJavascriptSdkInjection {CLOUDFRONT: {}} may be set only on a CLOUDFRONT web ACL that holds a qualifying rule — Bot Control at InspectionLevel TARGETED. Setting it while Bot Control is COMMON, and lowering Bot Control to COMMON while the setting is in place, are both refused with WAFInvalidOperationException (a modelled 400 on UpdateWebACL) whose message begins `ChallengeJavascriptSdkInjection requires at least one qualifying` and ends `lowering its InspectionLevel.`, and the refused update leaves both the injection setting and the inspection level as they were.
Emulator: UpdateWebACL returns 200 with a NextLockToken, so the setting is stored (or kept) with Bot Control at COMMON.
Why: the client believes the challenge SDK will be injected at the edge when the configuration cannot support it, and the refusal that would have told them to raise the inspection level never arrives.
Fix: the UpdateWebACL/CreateWebACL precondition that cross-checks AssociationConfig.ChallengeJavascriptSdkInjection against the ACL's scope and its managed-rule-group inspection level.
Traces: wafv2.challenge-sdk-injection-needs-a-cloudfront-acl-with-targeted-bot-control-else-rejected.

Cause 5 of 10: DescribeManagedRuleGroup refuses a version that was never published with the wrong error class.
AWS: a VersionName that the vendor never published for the group is refused with WAFNonexistentItemException and WAF's own sentence `AWS WAF couldn’t perform the operation because your resource doesn’t exist.` (apostrophe U+2019) — distinct from WAFExpiredManagedRuleGroupVersionException, which is the refusal for a version that WAS published and has expired (Smithy: DescribeManagedRuleGroup declares both WAFNonexistentItemException and WAFExpiredManagedRuleGroupVersionException, modelled 400s).
Emulator: it answers WAFInvalidParameterException with `Error reason: the version must be one the vendor offers for this managed rule group, as ListAvailableManagedRuleGroupVersions reports them, field: MANAGED_RULE_SET, parameter: Version_0.0` — an emulator-authored sentence under a class WAF reserves for malformed input.
Why: a client cannot tell 'this version never existed' from 'you sent a bad parameter'; retry and fallback logic keyed on WAFNonexistentItemException (pin to the current default version) never fires.
Fix: the version-resolution branch of the DescribeManagedRuleGroup handler — classify an unknown-but-well-formed version key as WAFNonexistentItemException with WAF's sentence.
Traces: wafv2.describe-managed-rule-group-expired-version-rejected.

Cause 6 of 10: GetEvent with the CLOUDFRONT scope and a regional web ACL ARN names the wrong field.
AWS: GetEvent resolves WebAclArn under the requested Scope, so a regional ARN sent with Scope CLOUDFRONT is refused as an invalid ARN: WAFInvalidParameterException with `Error reason: The ARN isn't valid. A valid ARN begins with arn: and includes other information separated by colons or slashes., field: RESOURCE_ARN, parameter: <the WebAclArn sent>` — fixed text plus the request's ARN. (Smithy: GetEvent input Scope/EventId/WebAclArn all required; errors WAFInvalidParameterException and WAFNonexistentItemException, modelled 400s.)
Emulator: it refuses the Scope itself — `Error reason: The scope is not valid., field: SCOPE_VALUE, parameter: CLOUDFRONT` — although CLOUDFRONT is a valid Scope value; the ARN, which is what does not belong to that scope, is never named.
Why: the client is told a legal enum value is illegal and is pointed at the wrong request member, so the actual mistake (an ARN from the other scope) is invisible.
Fix: the GetEvent handler's ARN/scope resolution order — validate the enum, then resolve the ARN within the scope and report RESOURCE_ARN.
Traces: wafv2.get-event-cloudfront-scope-on-regional-acl-rejected.

Cause 7 of 10: AssociateWebACL with a resource ARN from another Region is classified as an unavailable entity.
AWS: a syntactically valid ResourceArn whose Region is not the web ACL's is refused with WAFInvalidParameterException and the message `Error reason: The ARN isn't valid. A valid ARN begins with arn: and includes other information separated by colons or slashes., field: RESOURCE_ARN, parameter: <the ResourceArn sent>` — the ARN is not a thing WAF could ever resolve in this Region, so it is a parameter error, not a transient one (Smithy: AssociateWebACL declares both WAFInvalidParameterException and WAFUnavailableEntityException as modelled 400s).
Emulator: it answers WAFUnavailableEntityException with the sentence `AWS WAF couldn’t retrieve the resource that you requested. Retry your request.`
Why: WAFUnavailableEntityException is the documented 'retry me' class — every client, and the suite's own helpers, back off and retry on it. A permanently wrong ARN therefore turns into a retry loop that ends in a timeout instead of an immediate, actionable parameter error.
Fix: the ResourceArn resolution in the AssociateWebACL handler — an ARN whose partition/Region/account does not match the web ACL's must be refused as RESOURCE_ARN, reserving WAFUnavailableEntityException for a resource that exists but is not yet resolvable.
Traces: wafv2.associate-webacl-resource-in-another-region-rejected.

Cause 8 of 10: the UpdateIPSet over-limit refusal does not name the exceeded limit.
AWS: an UpdateIPSet whose Addresses list is far past the per-set address quota is refused with WAFLimitsExceededException (a modelled 400 on UpdateIPSet) whose message names the limit that was exceeded: `AWS WAF couldn’t perform the operation because you exceeded your resource limit NUM_IP_ADDRESS_IN_IPSET` — fixed text ending in the quota's own name (apostrophe U+2019).
Emulator: the class is right but the message is the generic catch-all sentence `WAF couldn’t perform the operation because you exceeded your resource limit. For example, the maximum number of WebACL objects that you can create for an Amazon Web Services account. For more information, see WAF quotas in the WAF Developer Guide.` — it begins 'WAF' rather than 'AWS WAF' and names no limit.
Why: the quota name is the only machine-readable part of the refusal. A client that cannot read NUM_IP_ADDRESS_IN_IPSET cannot tell an address-count overflow from any other WAF quota and cannot route the request for a quota increase.
Fix: the limit-check branch of the UpdateIPSet/CreateIPSet handler — raise WAFLimitsExceededException with the per-limit sentence instead of the shape's default documentation text.
Traces: wafv2.ipset-update-oversized-address-list-rejected.

Cause 9 of 10: GetRevenueStatisticsSummary accepts a CurrencyMode filter carrying two values.
AWS: the CurrencyMode monetization filter takes exactly one value; REAL alone reads the same as no filter and TEST alone is accepted, but both together are refused with WAFInvalidParameterException and the message `CurrencyMode filter allows only one value, got: [REAL, TEST]` — fixed text plus the request's values rendered as a bracketed, comma-space separated list (Smithy: GetRevenueStatisticsSummary input Filters @length 1..20; errors WAFInvalidParameterException, modelled 400).
Emulator: the request is answered 200 with a full RevenueBreakdown, so a filter AWS refuses silently selects some unspecified subset.
Why: the client gets numbers it believes are filtered one way while production refuses the same request — a reporting discrepancy that surfaces only in real billing data.
Fix: monetization-filter validation shared by GetRevenueStatisticsSummary/TimeSeries — the per-filter cardinality rule.
Traces: wafv2.revenue-summary-currency-mode-with-two-values-rejected.

Cause 10 of 10: the lower-case CurrencyMode refusal is worded as an enum list instead of naming the rejected value.
AWS: CurrencyMode values are matched case-sensitively, and the same word in lower case is refused as an unknown VALUE: WAFInvalidParameterException with `Error reason: Invalid value 'test' for filter 'CurrencyMode'. Allowed: [REAL, TEST], field: SCOPE_VALUE, parameter: test` — fixed text with the rejected value (twice: inside the reason's quotes and as the parameter) and the filter name taken from the request, and the field clause SCOPE_VALUE.
Emulator: it answers `Error reason: CurrencyMode takes one of REAL, TEST, field: null, parameter: test` — a different reason sentence that quotes neither the rejected value nor the filter name, and `field: null` where AWS names SCOPE_VALUE.
Why: the refusal is the only feedback a client has for a filter typo; a message that neither quotes the offending value nor names the field cannot be mapped back to the request member that must be corrected, and anything matching on the field clause mis-routes it.
Fix: the monetization-filter value validator's message template (reason sentence and field clause) for GetRevenueStatisticsTimeSeries and its siblings.
Traces: wafv2.revenue-time-series-lowercase-currency-mode-rejected.

## Evidence
Cause 1 — wafv2.contains-word-search-string-with-a-non-word-character-rejected [mismatch]:
  AssertionError: the request was accepted, but it should have been refused: {'Summary': {...}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  Expected: ('WAFInvalidParameterException', "Error reason: Invalid search string 'bad-bot' for CONTAINS_WORD constraint on field 'singleHeader'. Only alphanumeric characters and underscores are allowed., field: BYTE_MATCH_STATEMENT, parameter: ByteMatchStatement"). 'bad-bot'/'singleHeader' are the request's values.

Cause 2 — wafv2.cookie-match-pattern-naming-two-selectors-rejected [mismatch]:
  AssertionError: the request was accepted, but it should have been refused: {'NextLockToken': '<uuid>', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  Expected: ('WAFInvalidParameterException', 'Error reason: EXACTLY_ONE_CONDITION_REQUIRED, field: COOKIE_MATCH_PATTERN, parameter: CookieMatchPattern') for MatchPattern {'All': {}, 'IncludedCookies': ['session']}.

Cause 3 — wafv2.custom-keys-with-lone-ip-key-rejected [mismatch]:
  AssertionError: expected a refusal, but the call succeeded: {'Name': 'sim2real-behav-wafloneip-<run>', 'Id': ..., 'ARN': ...}
  Expected: ('WAFInvalidParameterException', "Error reason: The parameter value isn't supported., field: null, parameter: IP or ForwardedIP can't be independent keys for CUSTOM_KEYS when type is CUSTOM_KEYS") for CustomKeys [{'IP': {}}].

Cause 4 — wafv2.challenge-sdk-injection-needs-a-cloudfront-acl-with-targeted-bot-control-else-rejected [mismatch]:
  AssertionError: the update was expected to be refused but succeeded: {'NextLockToken': '<uuid>', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  Expected: WAFInvalidOperationException whose message starts 'ChallengeJavascriptSdkInjection requires at least one qualifying' and ends 'lowering its InspectionLevel.'

Cause 5 — wafv2.describe-managed-rule-group-expired-version-rejected [mismatch]:
  AssertionError: describing a version never published answered ('WAFInvalidParameterException', 'Error reason: the version must be one the vendor offers for this managed rule group, as ListAvailableManagedRuleGroupVersions reports them, field: MANAGED_RULE_SET, parameter: Version_0.0')
  Expected: ('WAFNonexistentItemException', 'AWS WAF couldn’t perform the operation because your resource doesn’t exist.')

Cause 6 — wafv2.get-event-cloudfront-scope-on-regional-acl-rejected [mismatch]:
  AssertionError: GetEvent with the CLOUDFRONT scope on a regional web ACL gave ('WAFInvalidParameterException', 'Error reason: The scope is not valid., field: SCOPE_VALUE, parameter: CLOUDFRONT')
  Expected: ('WAFInvalidParameterException', "Error reason: The ARN isn't valid. A valid ARN begins with arn: and includes other information separated by colons or slashes., field: RESOURCE_ARN, parameter: <the regional web ACL ARN>")

Cause 7 — wafv2.associate-webacl-resource-in-another-region-rejected [mismatch]:
  AssertionError: associating the other-Region pool ARN returned code 'WAFUnavailableEntityException', expected 'WAFInvalidParameterException'
  (message must be the RESOURCE_ARN clause followed by the refused ResourceArn)

Cause 8 — wafv2.ipset-update-oversized-address-list-rejected [mismatch]:
  AssertionError: an update of 20000 addresses answered ('WAFLimitsExceededException', 'WAF couldn’t perform the operation because you exceeded your resource limit. For example, the maximum number of WebACL objects that you can create for an Amazon Web Services account. For more information, see WAF quotas in the WAF Developer Guide.')
  Expected: ('WAFLimitsExceededException', 'AWS WAF couldn’t perform the operation because you exceeded your resource limit NUM_IP_ADDRESS_IN_IPSET'). 20000 is well past the quota, not the quota itself.

Cause 9 — wafv2.revenue-summary-currency-mode-with-two-values-rejected [mismatch]:
  AssertionError: the request was expected to be refused but returned {'TotalAmount': '0.000000', 'VerifiedAmount': '0.000000', 'UnverifiedAmount': '0.000000', 'Currency': 'USDC', 'TotalSettled': 0, 'TotalMonetizeServed': 0}
  Expected: ('WAFInvalidParameterException', 'CurrencyMode filter allows only one value, got: [REAL, TEST]')

Cause 10 — wafv2.revenue-time-series-lowercase-currency-mode-rejected [mismatch]:
  AssertionError: a lower-case CurrencyMode value gave ('WAFInvalidParameterException', 'Error reason: CurrencyMode takes one of REAL, TEST, field: null, parameter: test')
  Expected: ('WAFInvalidParameterException', "Error reason: Invalid value 'test' for filter 'CurrencyMode'. Allowed: [REAL, TEST], field: SCOPE_VALUE, parameter: test")

## Steps to Reproduce
Cause 1: CreateWebACL (Scope REGIONAL) with a rule whose ByteMatchStatement has PositionalConstraint CONTAINS_WORD and SearchString b'bad-bot' on FieldToMatch SingleHeader — it returns 200; repeat as UpdateWebACL on an existing ACL, also 200.
Cause 2: UpdateWebACL with a Cookies FieldToMatch whose MatchPattern is {'All': {}, 'IncludedCookies': ['session']} — 200 with a NextLockToken.
Cause 3: CreateWebACL with a RateBasedStatement (AggregateKeyType CUSTOM_KEYS, CustomKeys [{'IP': {}}]) — 200.
Cause 4: Create a CLOUDFRONT web ACL whose Bot Control managed rule group is at InspectionLevel COMMON, then UpdateWebACL adding AssociationConfig {'ChallengeJavascriptSdkInjection': {'CLOUDFRONT': {}}} — 200.
Cause 5: DescribeManagedRuleGroup(VendorName='AWS', Name='AWSManagedRulesCommonRuleSet', Scope='REGIONAL', VersionName='Version_0.0') — WAFInvalidParameterException instead of WAFNonexistentItemException.
Cause 6: Create a REGIONAL web ACL, then GetEvent(Scope='CLOUDFRONT', EventId=<uuid>, WebAclArn=<the regional ARN>) — the refusal names SCOPE_VALUE/CLOUDFRONT instead of RESOURCE_ARN/<arn>.
Cause 7: Create a REGIONAL web ACL in region A and AssociateWebACL with a resource ARN whose region is B — WAFUnavailableEntityException instead of WAFInvalidParameterException.
Cause 8: CreateIPSet then UpdateIPSet with 20000 /32 addresses — the WAFLimitsExceededException message does not name NUM_IP_ADDRESS_IN_IPSET.
Cause 9: GetRevenueStatisticsSummary(Scope='CLOUDFRONT', Currency='USDC', TimeWindow=<3 days>, Filters=[{'Name': 'CurrencyMode', 'Values': ['REAL', 'TEST']}]) against us-east-1 — 200 instead of a refusal.
Cause 10: GetRevenueStatisticsTimeSeries with Filters=[{'Name': 'CurrencyMode', 'Values': ['test']}] — the refusal message is worded differently from AWS's.
Or replay the checks named in trace_ids.
