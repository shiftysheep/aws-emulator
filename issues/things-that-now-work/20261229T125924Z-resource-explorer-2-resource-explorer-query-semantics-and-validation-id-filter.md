Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resource-explorer-2.list-resources-tag-filter-without-tags-view-rejected resource-explorer-2.search-untagged-queue-after-index-matches-tag-none resource-explorer-2.untagged-queue-searchable-then-leaves-tag-none-once-tagged resource-explorer-2.search-repeated-region-filter-matches-nothing resource-explorer-2.search-empty-query-returns-exactly-the-view-filter-set resource-explorer-2.update-view-free-text-filter-rejected resource-explorer-2.tag-resource-aws-prefixed-key-rejected resource-explorer-2.list-resources-next-token-length-bound
Issue-Shape-Id: com.amazonaws.resourceexplorer2#ResourceExplorer
Issue-Key: resource-explorer-2.list-resources-tag-filter-without-tags-view-rejected|_wait_for#17|AssertionError|raise AssertionError(f"timed out waiting for {what}; last answer {last!r}")
Issue-Key: resource-explorer-2.search-untagged-queue-after-index-matches-tag-none|_wait_for#7|AssertionError|raise AssertionError(f"timed out waiting for {what}; last answer {last!r}")
Issue-Key: resource-explorer-2.untagged-queue-searchable-then-leaves-tag-none-once-tagged|_until#19|AssertionError|raise AssertionError(f"condition unmet after {limit_s:.0f}s; final result {result!r}")
Issue-Key: resource-explorer-2.search-repeated-region-filter-matches-nothing|_wait_for#26|AssertionError|raise AssertionError(f"not reached within {budget_s:.0f}s; last value {value!r}")
Issue-Key: resource-explorer-2.search-empty-query-returns-exactly-the-view-filter-set|_until#9|AssertionError|raise AssertionError(f"{label}: not reached in {cap:.0f}s, last read {value!r}")
Issue-Key: resource-explorer-2.update-view-free-text-filter-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {out!r}")
Issue-Key: resource-explorer-2.tag-resource-aws-prefixed-key-rejected|_refused#11|AssertionError|raise AssertionError(f"expected the request to be refused, it was accepted: {reply!r}")
Issue-Key: resource-explorer-2.list-resources-next-token-length-bound|_wait_for#3|AssertionError|raise AssertionError(f"never observed: {what}; last read {last!r}")
Issue-Finder-Service: com.amazonaws.resourceexplorer2#ResourceExplorer
Issue-Trace-Services: com.amazonaws.resourceexplorer2#ResourceExplorer
Issue-Commit: d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351

# Resource Explorer query semantics and validation: id: filter, comma-separated filter values, free-text view filters, reserved aws: tag keys, and an index stuck in CREATING

> _Note: this issue was identified against the code base at commit `d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Search/ListResources/UpdateView/TagResource/GetIndex

## Description
Five distinct root causes in the resource-explorer-2 emulator, all grounded in failing behavioral checks of this service. They are independent and each needs its own fix; none is covered by an open issue (the three open resource-explorer-2 issues are about GetIndex after a CloudFormation deploy, the GetIndex no-index message, and the ListSupportedResourceTypes catalogue).

=== Cause 1 of 5: the `id:` filter does not match a resource's full ARN ===
AWS: recorded behavior only (the search query syntax is prose at https://docs.aws.amazon.com/resource-explorer/latest/userguide/using-search-query-syntax.html; the Smithy model says nothing about query grammar — Search.QueryString is just a @sensitive string of length 0-1280). Three independent recordings show that a query whose term is `id:<the resource's full ARN>` returns exactly that resource, through both Search and ListResources (including through a view that includes no `tags` property).
Emulator: the same query returns an empty result set. `state.rs` maps the `id` filter to `resource_id_of_arn(&resource.arn)` (state.rs:974-976 — "whatever follows the last `/` or `:`"), i.e. only the trailing segment (for `arn:aws:sqs:<region>:<account>:<name>` only `<name>`), and `value_matches` (state.rs:1395-1402) then compares the whole filter value — the full ARN the request sent — against that one segment, so it never matches. The tag: filter in the same check DID find the queue immediately beforehand, so the resource is indexed; only the `id:` filter fails.
Why: a client that locates one known resource by `id:<arn>` — the normal way to confirm a resource is indexed, and what the console does — gets an empty page and concludes the resource does not exist, with a 200 and no error to signal the misinterpretation.
Fix: the search-grammar filter resolution in the Resource Explorer state module (the `id` arm of `filter_fields`): the `id` filter must match the resource's full ARN as well as the ARN's resource-id portion.
Traces: resource-explorer-2.list-resources-tag-filter-without-tags-view-rejected, resource-explorer-2.search-untagged-queue-after-index-matches-tag-none, resource-explorer-2.untagged-queue-searchable-then-leaves-tag-none-once-tagged.

=== Cause 2 of 5: comma-separated values of one filter are not OR'ed ===
AWS: recorded behavior only (same query-syntax reference). A single filter whose value is a comma-separated list matches a resource that satisfies ANY of the listed values: `region:<other-region>,<the resource's region>` returns the resource that sits in the second Region, and `tag:rex-set=<a>,rex-set=<b>` returns the resources carrying either tag. Separate repeated filters still AND (two different `region:` filters match nothing), which the emulator already gets right.
Emulator: a comma-separated value is treated as one opaque literal. `value_matches` (state.rs:1395-1402) compares the entire string `eu-west-1,us-west-2` for case-insensitive equality (or prefix, for a trailing `*`) against each field, so nothing matches: Search answered `Resources: []` with `Count {TotalResources: 0, Complete: true}` for `tag:sim2real=<marker> region:<other>,<own>`, and returned an empty set for the multi-valued `tag:` query, while the single-valued forms of both queries matched in the same checks.
Why: a client that narrows a search to several Regions, resource types or tags in one filter — the documented way to express OR — silently gets zero results instead of the union, and cannot tell this from "nothing matches".
Fix: the search-grammar value matching in the Resource Explorer state module: split a filter's value on commas and match if any value matches, keeping distinct filter terms ANDed.
Traces: resource-explorer-2.search-repeated-region-filter-matches-nothing, resource-explorer-2.search-empty-query-returns-exactly-the-view-filter-set.

=== Cause 3 of 5: UpdateView accepts a view filter that holds free-form text ===
AWS: a view's Filters.FilterString takes filter prefixes with optional operators only, not free-form text; a filter string carrying a bare keyword is refused with HTTP 400 `ValidationException` and the message `The provided filter is not valid for the specified view. Invalid filter string: <term>` — the sentence up to and including `Invalid filter string: ` is fixed text, and `<term>` is the offending free-form term taken from the request's filter string. Smithy: UpdateView errors include ValidationException (httpError 400); UpdateView.Filters targets the @sensitive SearchFilter.
Emulator: the call is ACCEPTED with HTTP 200 and the free-text filter is stored and echoed back (`Filters: {FilterString: "resourcetype:sqs:queue orders"}`). `src/ops/update_view.rs:174-223` states the filter string is "stored verbatim" and performs no filter-string validation at all (only IncludedProperty names and view existence are checked).
Why: a client that mistypes or over-specifies a view filter gets a view that AWS would never have created; every later Search/ListResources through that view then silently answers from a filter real AWS rejected, and the client never sees the 400 it is written to handle.
Fix: validation of SearchFilter.FilterString, shared by the operations that write a view's filter (UpdateView's handler, alongside CreateView's), using the free-form-term detection already present in the state module's search grammar.
Traces: resource-explorer-2.update-view-free-text-filter-rejected.

=== Cause 4 of 5: TagResource accepts a tag key in the reserved `aws:` namespace ===
AWS: a tag key beginning with `aws:` (case-insensitive) is reserved; TagResource refuses the whole request with the error code `BadRequestException` and the message `Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)` (entirely fixed text — no value from the request appears in it), and NONE of the request's tags is written. This code is not in the model's error list for TagResource (Smithy: TagResource errors are AccessDenied/Conflict/InternalServer/Throttling/Unauthorized/Validation), so it is recorded behavior only: a 4xx client refusal carrying that code and message.
Emulator: the request is accepted — HTTP 200 with an empty body — and both `aws:team` and the sibling `stage` key are merged into the view's tag map. `src/ops/tag_resource.rs:231-255` checks only ARN ownership and the 50-tag quota before inserting every pair; there is no reserved-prefix check.
Why: a client that relies on AWS rejecting reserved keys ends up with resources carrying `aws:`-prefixed tags that cannot exist in AWS, and a tool that tests the refusal path (or that expects the whole request to be atomic) sees a success where AWS fails the call.
Fix: TagResource's input validation (and the shared tagging rule in the state module, so a view's and an index's tags cannot disagree): refuse the request before any write when any key starts with `aws:` case-insensitively.
Traces: resource-explorer-2.tag-resource-aws-prefixed-key-rejected.

=== Cause 5 of 5: a created index never reaches ACTIVE for a polling client ===
AWS: after CreateIndex the index is `CREATING` and the asynchronous indexing task moves it to `ACTIVE`; GetIndex is the operation a client polls to learn when the index is usable (GetIndex output member `State`, IndexState), so a poll that outlives the creation always observes ACTIVE.
Emulator: GetIndex kept answering `State: CREATING` for the whole of this check's poll window (the check polls `GetIndex().State` every 5 s, up to 60 reads) and ACTIVE was never observed — `AssertionError: never observed: index ACTIVE; last read 'CREATING'`. The handler does call `settle` (src/ops/get_index.rs:228) and `INDEX_SETTLE_DELAY` is 500 ms (state.rs:77), so the transition should be materialised by the first poll. Hypothesis: the index this poll reads is being re-created or re-settled by concurrent index churn in the same Region (the index is an account/Region singleton shared by every check), or the record GetIndex reads is keyed under a Region whose `settles_at` is reset, leaving `CREATING` latched for this caller.
Why: a client that waits for ACTIVE before querying — the documented sequence — hangs forever instead of proceeding, so every subsequent call in its workflow is never made.
Fix: the index lifecycle in the Resource Explorer state module (`settle` / `insert_index`) and GetIndex's handler — a CREATING index must reach ACTIVE for every subsequent reader once its settle instant has passed, including when the Region's index record is replaced.
Traces: resource-explorer-2.list-resources-next-token-length-bound.

## Evidence
Cause 1 (id: filter)
  Expected (AWS, recorded): ListResources/Search with filter string `id:arn:<partition>:sqs:<region>:<account>:<queue-name>` returns exactly that queue's ARN.
  Actual (emulator): HTTP 200 with `Resources: []` for the whole poll window — `AssertionError: timed out waiting for the queue to be listed through its id: filter on the tagless view; last answer None`; `AssertionError: timed out waiting for the untagged queue to be searchable by its ARN; last answer None`; `AssertionError: condition unmet after 30s; final result []`. A `tag:<key>=<value>` filter found the same queue seconds earlier in the first of those checks, so the resource is indexed.
  Code: state.rs:974-976 `resource_id_of_arn` ("whatever follows the last `/` or `:`") feeding the `"id"` arm of `filter_fields` (state.rs:1357), compared by `value_matches` (state.rs:1395-1402).

Cause 2 (comma-separated filter values)
  Expected (AWS, recorded): `tag:sim2real=<marker> region:<other-region>,<own-region>` returns the one queue; `tag:rex-set=<a>,rex-set=<b>` returns the views carrying either tag.
  Actual (emulator): `AssertionError: not reached within 30s; last value ([], {'TotalResources': 0, 'Complete': True})` and `AssertionError: the unfiltered view returning the members and the sibling: not reached in 13s, last read set()`. The single-valued `region:<own-region>` form of the same query matched in the same check, so only the comma form fails.

Cause 3 (free-text view filter)
  Expected (AWS): HTTP 400, code `ValidationException`, message `The provided filter is not valid for the specified view. Invalid filter string: <free-form term>`.
  Actual (emulator): HTTP 200, `{'View': {... 'Filters': {'FilterString': 'resourcetype:sqs:queue orders'}}}` — `AssertionError: expected a refusal, the call succeeded`. (`orders` is the free-form term the request sent; the ARN/name/uuid/timestamp in the captured response are per-run values, not part of the requirement.)

Cause 4 (reserved aws: tag key)
  Expected (AWS): the request refused with code `BadRequestException` and message `Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)`, and no tag from the request written.
  Actual (emulator): HTTP 200, empty body (`content-length: 2`) — `AssertionError: expected the request to be refused, it was accepted` — and both `aws:team` and `stage` are merged into the view's tags.

Cause 5 (index stuck CREATING)
  Expected (AWS): GetIndex reports `State: ACTIVE` once the creation task finishes.
  Actual (emulator): `AssertionError: never observed: index ACTIVE; last read 'CREATING'` after polling GetIndex every 5 s.

## Steps to Reproduce
All against the emulator, in one Region, with an index created via CreateIndex and polled to ACTIVE via GetIndex.

Cause 1: CreateView(ViewName=<n>, IncludedProperties=[{Name: tags}]); CreateQueue via SQS and read its QueueArn; then Search(ViewArn=<view>, QueryString="id:<that full ARN>") and ListResources(ViewArn=<view>, Filters={FilterString: "id:<that full ARN>"}). Both answer 200 with an empty Resources list; a `tag:` filter on the same queue returns it.

Cause 2: with a queue tagged `sim2real=<a>` and `sim2real-pair=<b>`, Search(ViewArn=<view>, QueryString="tag:sim2real=<a> region:<another-region>,<this-region>") — expect the queue, get `Resources: []` with `Count.TotalResources = 0`, while QueryString="tag:sim2real=<a> region:<this-region>" returns it. Likewise Search(QueryString="tag:rex-set=<a>,rex-set=<b>") returns none of the resources carrying either tag.

Cause 3: CreateView(ViewName=<n>, Filters={FilterString: "service:sqs"}); UpdateView(ViewArn=<arn>, Filters={FilterString: "resourcetype:sqs:queue orders"}). Expect 400 ValidationException; the emulator answers 200 and stores the free-text filter.

Cause 4: CreateView(ViewName=<n>, Tags={...}); TagResource(resourceArn=<view arn>, Tags={"aws:team": "billing", "stage": "beta"}). Expect BadRequestException and no tags written; the emulator answers 200 and ListTagsForResource then shows both keys.

Cause 5: CreateIndex(Tags={...}) in a Region with no index, then poll GetIndex every 5 s. Expect State to become ACTIVE; the emulator kept returning CREATING for the whole window.
