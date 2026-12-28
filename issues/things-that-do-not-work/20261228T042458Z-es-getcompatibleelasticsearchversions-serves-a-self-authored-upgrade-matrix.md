Issue-Source: trace-sweep-divergence
Issue-Trace: es-catalog-get-compatible-elasticsearch-versions
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-catalog-get-compatible-elasticsearch-versions
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es|GetCompatibleElasticsearchVersions|2xx->2xx|$.CompatibleElasticsearchVersions[*]
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13

# es GetCompatibleElasticsearchVersions serves a self-authored upgrade matrix in the wrong row order and short of the newest releases

> _Note: this issue was identified against the code base at commit `bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCompatibleElasticsearchVersions

## Description
The legacy Elasticsearch Service (`es`) upgrade-path plane answers GetCompatibleElasticsearchVersions from a version-compatibility matrix the emulator authors itself rather than from the published one. The response status, the wire shape and the member names are all correct; the ROWS are wrong — they come back in a different order than the service publishes them, and where a row for the same SourceVersion does appear in both, its TargetVersions set stops short of the newest engine release. 1 cause follows; a fixer must close it before submitting.

Cause 1 of 1: the unfiltered compatibility matrix diverges in row order and row content (fixture `es-catalog-get-compatible-elasticsearch-versions`, step `task#1`).

AWS: Smithy (services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json) — GetCompatibleElasticsearchVersions, GET /2015-01-01/es/compatibleVersions, success code 200; input {DomainName @httpQuery domainName, @length(3,28), @pattern ^[a-z][a-z0-9\-]+$}; output {CompatibleElasticsearchVersions: CompatibleElasticsearchVersionsList}, a LIST (not a map) of CompatibleVersionsMap {SourceVersion, TargetVersions}. Modeled errors: BaseException(400, httpError defaulted), DisabledOperationException(409), InternalException(500), ResourceNotFoundException(409), ValidationException(400). The operation's own doc: "Returns a list of upgrade compatible Elastisearch versions. You can optionally pass a DomainName to get all upgrade compatible Elasticsearch versions for that specific domain." A request naming no domain is answered with one row per engine release an upgrade can START from, each listing every release it can move ONTO, in the order the service publishes the matrix. The model does not state the matrix's membership or its ordering, so for the concrete rows this is recorded behavior only: the recording shows the published matrix covering the legacy Elasticsearch lines through the current OpenSearch 3.x line, with OpenSearch_3.9 reachable as a target from OpenSearch_2.19, OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5 and OpenSearch_3.7, and a terminal row OpenSearch_3.7 -> [OpenSearch_3.9].

Emulator: 200 with the right shape, but the list positionally disagrees with the published one at nine positions — [5], [7], [11], [17], [19] and [29]..[32]. At every one of those the SourceVersion the emulator serves is a DIFFERENT release from the one the published matrix has there: position [5] carries 6.2 where the published matrix has OpenSearch_3.3; [7] carries 6.4 where it has OpenSearch_3.5; [11] carries 7.1 where it has OpenSearch_3.1; [17] carries OpenSearch_1.0 where it has OpenSearch_2.19; [19] carries OpenSearch_1.2 where it has OpenSearch_3.7; and at the tail the emulator's rows run OpenSearch_2.19 then OpenSearch_3.1 at [29]/[30] where the published matrix has 5.5 then 7.4. The emulator's rows are ordered ascending by engine release (legacy 5.x/6.x/7.x lines first, then the OpenSearch lines), which the published matrix is not. Independently of the order, the row content is short of the newest release: where the emulator does serve OpenSearch_2.19 it gives TargetVersions [OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7], while the published row for OpenSearch_2.19 is [OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7, OpenSearch_3.9] — OpenSearch_3.9 is absent as an upgrade target, and the published terminal row OpenSearch_3.7 -> [OpenSearch_3.9] has no counterpart in what the emulator serves.

Why: this operation is what an upgrade planner calls to decide whether a domain can move to a given release and, when it cannot do so directly, which intermediate release to hop through. A client reading the emulator's answer is told that the newest release is not reachable from any source version at all, so it either abandons a supported upgrade or picks a stale target; and because the matrix is a positional list, a client that indexes into it (rather than searching it by SourceVersion) reads the target set of one engine release as if it belonged to another, producing an upgrade plan from the wrong row. Neither failure surfaces as an error — the call succeeds, so nothing in the client's error path catches it.

Fix: the `es` compatible-version catalog this operation reads, not the handler's control flow and not the serializer. `crate::state::compatible_versions_catalog()` (reached from the no-domain branch of the handler, and from the no-stored-version fallback) and the per-release `crate::state::compatible_versions_map(version)` it shares with the domain-narrowed branch derive their rows from the service's engine-release table; that table must carry the published matrix's full membership — including the newest OpenSearch 3.x release as an upgrade target and as its own terminal source row — and must emit the rows in the order the service publishes them rather than sorted by release. The domain-narrowed branch reads the same table, so a client that passes DomainName gets the same short target set for its domain's release until the table is corrected.

Traces: es-catalog-get-compatible-elasticsearch-versions#task#1.

Related but NOT covering (named for the fixer, not a duplicate): the open issue `20261227T111946Z-es-package-catalog-diverges-describepackages-serves-a-truncated.md` reports the same genus of fault — an emulator-authored catalog served in place of the published one — on this service's PACKAGE plane (DescribePackages / GetPackageVersionHistory). It owns those two clusters; the replay marks THIS cluster owned_by [] and stub_path "", so it is unowned and required in addition. Different state (engine releases vs. the package catalog) and a different operation.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, bootstrap_signal false, /__admin/health answered 200 and the data listener accepts. The cluster reports stub_path "" and owned_by [] — not blocked by an unimplemented operation and not owned by any open issue.

divergence_key: service=es|GetCompatibleElasticsearchVersions|status=200->200|keys=$.CompatibleElasticsearchVersions[11],$.CompatibleElasticsearchVersions[17],$.CompatibleElasticsearchVersions[19],$.CompatibleElasticsearchVersions[29],$.CompatibleElasticsearchVersions[30],$.CompatibleElasticsearchVersions[31],$.CompatibleElasticsearchVersions[32],$.CompatibleElasticsearchVersions[5],$.CompatibleElasticsearchVersions[7]
verdict: mismatch; expected_status 200, actual_status 200; fixture_id es-catalog-get-compatible-elasticsearch-versions; step_key task#1; affected_count 1 (affected: es-catalog-get-compatible-elasticsearch-versions#task#1).

detail, verbatim:
  $.CompatibleElasticsearchVersions[5]: missing (expected {'SourceVersion': 'OpenSearch_3.3', 'TargetVersions': ['OpenSearch_3.5', 'OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': '6.2', 'TargetVersions': ['6.3', '6.4', '6.5', '6.7', '6.8']})
  $.CompatibleElasticsearchVersions[7]: missing (expected {'SourceVersion': 'OpenSearch_3.5', 'TargetVersions': ['OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': '6.4', 'TargetVersions': ['6.5', '6.7', '6.8']})
  $.CompatibleElasticsearchVersions[11]: missing (expected {'SourceVersion': 'OpenSearch_3.1', 'TargetVersions': ['OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': '7.1', 'TargetVersions': ['7.4', '7.7', '7.8', '7.9', '7.10', 'OpenSearch_1.0', 'OpenSearch_1.1', 'OpenSearch_1.2', 'OpenSearch_1.3']})
  $.CompatibleElasticsearchVersions[17]: missing (expected {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1', 'OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': 'OpenSearch_1.0', 'TargetVersions': ['OpenSearch_1.1', 'OpenSearch_1.2', 'OpenSearch_1.3']})
  $.CompatibleElasticsearchVersions[19]: missing (expected {'SourceVersion': 'OpenSearch_3.7', 'TargetVersions': ['OpenSearch_3.9']}, got {'SourceVersion': 'OpenSearch_1.2', 'TargetVersions': ['OpenSearch_1.3']})
  $.CompatibleElasticsearchVersions[29]: extra (expected {'SourceVersion': '5.5', 'TargetVersions': ['5.6']}, got {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1', 'OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7']})
  $.CompatibleElasticsearchVersions[30]: extra (expected {'SourceVersion': '7.4', 'TargetVersions': ['7.7', '7.8', '7.9', '7.10', 'OpenSearch_1.0', 'OpenSearch_1.1', 'OpenSearch_1.2', 'OpenSearch_1.3']}, got {'SourceVersion': 'OpenSearch_3.1', 'TargetVersions': ['OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7']})
  $.CompatibleElasticsearchVersions[31]: extra (expected {'SourceVersion': '6.5', ...}) [detail clipped by the replay reporter]

Two independent facts are visible in that detail:
1. ORDER — the emulator's rows ascend by engine release (6.2 at [5], 6.4 at [7], 7.1 at [11], OpenSearch_1.0 at [17], OpenSearch_1.2 at [19], OpenSearch_2.19 at [29], OpenSearch_3.1 at [30]); the published matrix does not (OpenSearch_3.3 at [5], OpenSearch_3.1 at [11], 5.5 at [29], 7.4 at [30], 6.5 at [31]).
2. CONTENT — comparing the two appearances of the SAME SourceVersion, expected[17] OpenSearch_2.19 -> ['OpenSearch_3.1','OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7','OpenSearch_3.9'] versus got[29] OpenSearch_2.19 -> ['OpenSearch_3.1','OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7']; likewise expected[11] OpenSearch_3.1 -> [...,'OpenSearch_3.9'] versus got[30] OpenSearch_3.1 -> ['OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7']. OpenSearch_3.9 never appears in anything the emulator serves, and the published terminal row expected[19] OpenSearch_3.7 -> ['OpenSearch_3.9'] has no counterpart at all.

Handler read: services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/src/ops/get_compatible_elasticsearch_versions.rs lines 171-180 (no-domain branch returns crate::state::compatible_versions_catalog()) and lines 228-231 (domain branch: compatible_versions_map(version), else the same catalog). The module doc at lines 5-13 states both surfaces publish their releases from crate::state::engine_releases.

Model consulted: GetCompatibleElasticsearchVersions (input DomainName, output CompatibleElasticsearchVersions: CompatibleElasticsearchVersionsList, http GET /2015-01-01/es/compatibleVersions code 200, errors BaseException/DisabledOperationException/InternalException/ResourceNotFoundException/ValidationException).

Note on values: the concrete release strings above are the recorded corpus' values, quoted only to show WHICH rows and WHICH target sets diverge. The requirement is that the published matrix's membership, per-row target sets and row order be served as the service publishes them — not that these literal version strings be hard-coded.

## Steps to Reproduce
1. git clone the project repo and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1.
3. Replay fixture `es-catalog-get-compatible-elasticsearch-versions`, step `task#1` — GET /2015-01-01/es/compatibleVersions with no domainName query parameter.
4. Observe 200 with the correct CompatibleElasticsearchVersions list shape, but positions [5], [7], [11], [17], [19] and [29]..[32] carrying a different SourceVersion from the recorded response, the rows ordered ascending by engine release, and no row anywhere offering the newest OpenSearch 3.x release (OpenSearch_3.9) as an upgrade target.
5. Cross-check the content half independently of the order: find the row whose SourceVersion is OpenSearch_2.19 in both responses and compare TargetVersions — the emulator's stops at OpenSearch_3.7 where the recording continues to OpenSearch_3.9. Likewise look for a row with SourceVersion OpenSearch_3.7: the recording has one (-> [OpenSearch_3.9]), the emulator has none.
6. The step re-replays green only once crate::state::compatible_versions_catalog() (and the engine-release table behind it, shared with compatible_versions_map) serves the published matrix's full membership and per-row target sets in the published row order. Re-check the domain-narrowed path too: GET the same URI with domainName naming a stored domain reads the same table and returns the same short target set for that domain's release.
