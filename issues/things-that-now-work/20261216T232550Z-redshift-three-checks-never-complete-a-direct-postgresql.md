Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.describe-event-subscriptions-tag-filters-select-by-key-value-and-pair
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift.describe-event-subscriptions-tag-filters-select-by-key-value-and-pair|_expect_selection#13|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# redshift: DescribeEventSubscriptions tag filtering never selects the set a key/value pair names, so a client filtering by a pair never converges (1 cause, resolved)

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Filed with TWO causes. Cause 1 — a direct PostgreSQL (psycopg) session to the published `Endpoint.Address`/`Endpoint.Port`, carrying the keys of
> `redshift.primary-key-and-unique-constraints-are-informational-and-duplicates-store` and
> `redshift.varchar-width-counts-utf8-bytes-and-one-byte-over-rejected` — is NOT resolved and is not
> recorded here: it is the published-port/bound-port conflict that cannot be resolved from inside a
> service crate, and both of its keys now live with the open report
> `issues/things-that-do-not-work/20261128T090000Z-redshift-the-cluster-endpoint-publishes-a-port-the-core-does-not-bind.md`,
> which states the REQUIRED CORE CHANGE (`vendor/server/src/listeners.rs` — `bind_std`/`bind_tokio`
> lines 67-107 bind at a port the core's own range assigns, `Listeners::tcp_plaintext` line 230 takes
> no requested port, and `ResourceListener::host()`/`port()` lines 718-723 are the only address a
> service can publish). This report is therefore the one cause that WAS resolved: the tag filter
> below._

## Operation
DescribeEventSubscriptions

## Description
Cause 1 of 1 (was cause 2 of 2): the event-subscription tag-filter read never selects the set a key/value pair names, so a client that reads until the selection matches consumes its whole budget.
  AWS: `DescribeEventSubscriptions` accepts `TagKeys` and `TagValues` filters and returns promptly, selecting the subscriptions matching a key, a value, and a key/value pair respectively (a control-plane list call, answered in well under a second). `smithy_query(query="doc", operation="DescribeEventSubscriptions")`: "If you specify both tag keys and tag values in the same request, Amazon Redshift returns all event notification subscriptions that match any combination of the specified keys and values" — a combination is one of the key/value pairs the two lists span, and a subscription carries it when ONE of its tags IS that pair.
  Emulator: the two halves of the filter were tested INDEPENDENTLY — a subscription passed when some tag carried a named key and some (possibly other) tag carried a named value — so a pair filter answered with the intersection of the two single-half filters instead of the subscriptions carrying a named combination. A subscription tagged `owner=bob, environment=alice` was reported for `TagKeys=[owner]` + `TagValues=[alice]`, a pair it does not carry, and the check polling for the recorded selection never converged inside its 60 s budget.
  Fix (applied): `services/service-com-amazonaws-redshift-redshiftserviceversion20121201/src/state/tags.rs`, `TagFilter::matches` — the ONE filter every tag-filtered read of this service delegates to, so the rule reaches `DescribeEventSubscriptions`, `DescribeClusters`, `DescribeClusterSnapshots`, `DescribeClusterParameterGroups`, `DescribeClusterSubnetGroups`, `DescribeHsmConfigurations`, `DescribeHsmClientCertificates`, `DescribeSnapshotCopyGrants`, `DescribeSnapshotSchedules`, `DescribeUsageLimits` and `DescribeTags` alike. Pinned by `tests/all/tag_filter_combinations.rs`.
  Traces: redshift.describe-event-subscriptions-tag-filters-select-by-key-value-and-pair

## Evidence
redshift.describe-event-subscriptions-tag-filters-select-by-key-value-and-pair reported only "Error: Check timed out after 60.0s"; its source (GROUP = "event-subscription", SERVICES = ["redshift"]) uses no psycopg and no SQL port — it exercises CreateEventSubscription/DescribeEventSubscriptions with TagKeys/TagValues filters only. The calls were answered 200 throughout: what never settled was the SELECTION the pair filter reported, which is why the check died inside its own poll loop rather than on a status or an error code.

## Steps to Reproduce
CreateEventSubscription for several subscriptions carrying distinct tags — including one carrying a named key on one tag and a named value on ANOTHER tag — then call DescribeEventSubscriptions with TagKeys=[<key>], with TagValues=[<value>], and with both. The pair filter must report only the subscriptions carrying that key/value combination on one tag.
