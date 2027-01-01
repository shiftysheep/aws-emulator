Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wafv2.listed-managed-rule-group-versions-all-accepted-by-check-capacity
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2.listed-managed-rule-group-versions-all-accepted-by-check-capacity|_listed#2|AssertionError|assert (ctx.time_left() or 900.0) >= 60, "the time budget ran out before the listing ended"
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 59d94d33a34e9d52d81e0ec420ff75852a12a759

# wafv2 ListAvailableManagedRuleGroupVersions returns a NextMarker on a page that did not exceed the Limit, so a paging client is told more versions follow when none do

> _Note: this issue was identified against the code base at commit `59d94d33a34e9d52d81e0ec420ff75852a12a759`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAvailableManagedRuleGroupVersions

## Description
Cause 1 of 1: ListAvailableManagedRuleGroupVersions reports a continuation marker on a terminal page.

AWS: Smithy (services/service-com-amazonaws-wafv2-awswaf-20190729/smithy-model/com-amazonaws-wafv2-awswaf-20190729.json), ListAvailableManagedRuleGroupVersionsResponse$NextMarker: "When you request a list of objects with a Limit setting, if the number of objects that are still available for retrieval exceeds the limit, WAF returns a NextMarker value in the response. To retrieve the next batch of objects, provide the marker from the prior call in your next request." The request member NextMarker is documented the same way. So the presence of NextMarker is CONDITIONAL on there being objects still available beyond the Limit: a response that carried fewer versions than the requested Limit has exhausted the listing and carries no NextMarker, and a client stops there. Versions is modelled as the versions "currently available for the specified managed rule group" with no marker of its own.

Emulator: for a request naming Limit=100 against VendorName=AWS / Name=AWSManagedRulesCommonRuleSet / Scope=REGIONAL, the response carries the whole version ladder (well under 100 entries) AND a non-empty NextMarker, so a client that follows the model's rule issues a further request for a batch that does not exist. The handler does this unconditionally: services/service-com-amazonaws-wafv2-awswaf-20190729/src/ops/list_available_managed_rule_group_versions.rs sets `let next_marker = page.last().map(|release| release.name.to_string());` — the name of the LAST version of the page, "even when nothing follows it" by its own comment ("WAF answers every non-empty page with a NextMarker ... a client resumes from it and learns it reached the end from the empty page that follows"). The emulator therefore only ever signals exhaustion with an extra, empty page. That the marker was returned is what the failing check proves: the check's paging loop (`marker = page.get("NextMarker")`) only reaches its between-iterations budget assertion when the emulator handed back a marker, and it failed there ("the time budget ran out before the listing ended") instead of returning after the single page AWS would have ended the listing with. Status is 200 in both cases; no error code is involved.

Why: a client relying on AWS's contract treats a present NextMarker as "more versions exist". Every enumeration of a managed rule group's versions therefore costs an extra round trip, and generic paging code that keeps requesting while a marker is present (and does not additionally test for an empty page) will not see the listing end where AWS ends it. Version discovery is the step a caller takes to pick a version to pin in a ManagedRuleGroupStatement, so the extra, contentless page also makes the newest-first ladder look longer than the vendor offers.

Fix: the response assembly in this operation's handler — emit NextMarker only when versions remain after the page that is being returned (i.e. when the remaining slice is longer than the page), and omit it otherwise. The same `page.last()` convention is stated in the handler's comment as shared with this service's other listings, so the shared pagination helper/convention is the place to settle it; only this operation is evidenced by the failing check.

Traces: wafv2.listed-managed-rule-group-versions-all-accepted-by-check-capacity.

## Evidence
Check wafv2.listed-managed-rule-group-versions-all-accepted-by-check-capacity, failing at check_wafv2_listed_managed_rule_group_versions_all_accepted_by_check_capacity.py line 46 in _listed:

  AssertionError: the time budget ran out before the listing ended

That assertion sits AFTER `marker = page.get("NextMarker")` and is reached only on the `if not marker: return` branch being false — i.e. only because the emulator's response to
  list_available_managed_rule_group_versions(VendorName="AWS", Name="AWSManagedRulesCommonRuleSet", Scope="REGIONAL", Limit=100)
carried a NextMarker.

Expected (AWS): HTTP 200 with Versions holding the offered versions newest-first, CurrentDefaultVersion set, and NO NextMarker member, because the number of versions still available did not exceed Limit=100; the client's paging loop ends on that first response.
Actual (emulator): HTTP 200 with the same Versions/CurrentDefaultVersion plus NextMarker = the name of the last (oldest) version on the page; exhaustion is only reported by a further request that answers an empty Versions list with no marker.

Source: services/service-com-amazonaws-wafv2-awswaf-20190729/src/ops/list_available_managed_rule_group_versions.rs lines 265-271 (`let next_marker = page.last().map(|release| release.name.to_string());` and the comment stating every non-empty page is answered with a marker). Catalogue ladder: services/service-com-amazonaws-wafv2-awswaf-20190729/src/state/catalog.rs, COMMON_RULE_SET_VERSIONS (20 entries, Version_1.0 .. Version_1.22).

## Steps to Reproduce
1. Boot the emulator and point a wafv2 client at it.
2. Call ListAvailableManagedRuleGroupVersions(VendorName="AWS", Name="AWSManagedRulesCommonRuleSet", Scope="REGIONAL", Limit=100).
3. Inspect the response: Versions holds the full ladder (fewer entries than Limit) yet NextMarker is present, naming the last version on the page. AWS omits NextMarker here because no objects remain beyond the Limit.
4. Follow the marker: call again with NextMarker set to that value — the emulator answers an empty Versions list with no marker, the extra round trip AWS does not require.
5. Replay wafv2.listed-managed-rule-group-versions-all-accepted-by-check-capacity: its paging loop takes a second iteration solely because of the marker.
