Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2__logs__wafv2.sqli-query-string-request-blocked-and-logged-with-match-details-and-trace-id
Issue-Key: elbv2__logs__wafv2.sqli-query-string-request-blocked-and-logged-with-match-details-and-trace-id|run#65|AssertionError|assert _COUNTRY.fullmatch(str(req.get("country"))), (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 854e795800d59204974f83fe0339ca1339833c9d

# elbv2__logs__wafv2: WAF log records delivered to CloudWatch Logs omit httpRequest.country, so every graded request is logged without a country

> _Note: this issue was identified against the code base at commit `854e795800d59204974f83fe0339ca1339833c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutLoggingConfiguration

## Description
Cause 1 of 1 — the WAF log record a web ACL writes to its CloudWatch Logs destination has no httpRequest.country member.
AWS: WAF's logging record describes the graded request under httpRequest, and country is the two-letter ISO 3166-1 alpha-2 code of the country the request originated from (Smithy com.amazonaws.wafv2#HTTPRequest.Country, target Country: "The two-letter country code for the country that the request originated from"; the same field name appears in the WAF logging schema). When WAF cannot resolve the source address to a country — a loopback or private client address, which is exactly what a local client is — the field is present with the value "-". It is never absent: both records of two requests from the same client carry the same value, and the field is always a two-letter code or "-".
Emulator: httpRequest.country is absent from the record (read back as None) for both the ALLOWed benign request and the BLOCKed SQLi request. Everything the check grades before that point matches: the record's action/terminatingRuleId/terminatingRuleType (BLOCK/<rule>/REGULAR and ALLOW/Default_Action), terminatingRuleMatchDetails (conditionType SQL_INJECTION at QUERY_STRING with decoded matchedData), webaclId, httpSourceName 'ALB', httpRequest.args and httpRequest.httpMethod — so the record is being produced, only this member is missing.
Why: a client that aggregates WAF logs by geography (the standard dashboards, geo-match tuning, Athena/Insights queries that `stats count(*) by httpRequest.country`) gets a null/absent key for every request and cannot distinguish 'unresolved source' from 'field not emitted'. A consumer that treats the WAF log schema as fixed and indexes country fails on every record.
Fix: the WAF log-record serializer in the wafv2 crate (the httpRequest projection written to the logging destination configured by PutLoggingConfiguration) — emit country for every record, with the resolved two-letter code or "-" when the client address resolves to no country.
Traces: elbv2__logs__wafv2.sqli-query-string-request-blocked-and-logged-with-match-details-and-trace-id.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) against this checkout, service heading `elbv2__logs__wafv2`.

elbv2__logs__wafv2.sqli-query-string-request-blocked-and-logged-with-match-details-and-trace-id [mismatch]:
AssertionError: benign record country is None, expected a two-letter code or '-'
(assert _COUNTRY.fullmatch(str(req.get("country"))) with _COUNTRY = ^(?:[A-Z]{2}|-)$ over the record's httpRequest)

Setup: an ALB with a fixed-response listener, a web ACL with a SqliMatchStatement BLOCK rule on QUERY_STRING, PutLoggingConfiguration naming a CloudWatch Logs group, AssociateWebACL on the load balancer; one benign GET (?id=42 -> 200) and one injected GET (?id=1 UNION SELECT ... -> 403) are graded and read back from the group.
Expected (AWS): both records carry httpRequest.country as a two-letter code, or "-" when the source address resolves to no country, and the two records from the same client carry the SAME value.
Actual: the member is absent from both records. All earlier assertions in the same check (action, terminatingRuleId/Type, terminatingRuleMatchDetails incl. matchedData, webaclId, httpSourceName, args, httpMethod) passed.

## Steps to Reproduce
1. Boot the emulator from this checkout. Create a VPC/subnets, an internet-facing ALB with a fixed-response listener on :80, and a CloudWatch Logs group.
2. wafv2 CreateWebACL (scope REGIONAL) with a SqliMatchStatement BLOCK rule inspecting QUERY_STRING; wafv2 PutLoggingConfiguration with LogDestinationConfigs = [<log group ARN>]; wafv2 AssociateWebACL on the load balancer ARN.
3. GET http://<alb dns>/<marker>/allowed?id=42 (200) and GET http://<alb dns>/<marker>/injected?id=1%20UNION%20SELECT%20username%2C%20password%20FROM%20users (403).
4. logs FilterLogEvents on the group and parse the two records: observed httpRequest has no 'country' member. AWS: 'country' present on every record — a two-letter ISO code, or '-' for an unresolvable (e.g. loopback/private) client address, identical for two requests from one client.
5. Re-replay the check id in trace_ids.
