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
Issue-Commit: b5fe25d9be262cba6648a15f1e794bd3b92c802c

# es engine-version catalog stops at OpenSearch_3.7, so GetCompatibleElasticsearchVersions omits the newest release

> _Note: this issue was identified against the code base at commit `b5fe25d9be262cba6648a15f1e794bd3b92c802c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCompatibleElasticsearchVersions

## Description
The legacy Elasticsearch Service (`es`) plane serves an engine-version upgrade matrix built from a catalog that is one release behind the recorded service: its newest engine version is OpenSearch_3.7, so no row in the matrix names OpenSearch_3.9 as an upgrade target and the rows for the newest OpenSearch 3.x source versions are absent entirely. ONE cause follows.

Cause 1 of 1: GetCompatibleElasticsearchVersions returns an upgrade matrix with no OpenSearch_3.9 target and no rows for the newest OpenSearch 3.x sources (fixture `es-catalog-get-compatible-elasticsearch-versions`, step `task#1`).

AWS: Smithy (services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json): GetCompatibleElasticsearchVersions GET /2015-01-01/es/compatibleVersions, success code 200; input {DomainName @httpQuery domainName, @length 3..28, @pattern ^[a-z][a-z0-9\-]+$}; output {CompatibleElasticsearchVersions -> CompatibleElasticsearchVersionsList}, a list of CompatibleVersionsMap = {SourceVersion -> ElasticsearchVersionString @pattern ^[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$|^OS_[0-9]{1,2}\.[0-9]{1,2}$, TargetVersions -> ElasticsearchVersionList}; modelled errors BaseException (400, httpError defaulted), DisabledOperationException (409), InternalException (500), ResourceNotFoundException (409), ValidationException (400). Note this plane's version vocabulary is the legacy one: bare Elasticsearch releases ("6.2", "7.1") and OpenSearch releases as "OpenSearch_<major>.<minor>" — NOT the opensearch plane's "Elasticsearch_6.2" form. The model constrains neither the matrix's membership nor the version strings beyond that pattern, so the matrix contents are recorded behavior only: the recording answers 200 with one row per currently offered engine version, each listing every newer release that version can be upgraded to, and the newest offered release is OpenSearch_3.9. The recorded matrix therefore contains, among others, the rows OpenSearch_3.7 -> [OpenSearch_3.9], OpenSearch_3.5 -> [OpenSearch_3.7, OpenSearch_3.9], OpenSearch_3.3 -> [OpenSearch_3.5, OpenSearch_3.7, OpenSearch_3.9], OpenSearch_3.1 -> [OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7, OpenSearch_3.9] and OpenSearch_2.19 -> [OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7, OpenSearch_3.9].

Emulator: the status is right (200) and the wire shape is right, but the matrix body is a different set of rows. Five recorded rows are absent and four rows the recording does not contain are served. Every absent row is one whose TargetVersions reach OpenSearch_3.9, and the emulator's own newest-source row is truncated one release short: it serves OpenSearch_2.19 -> [OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7] where the recording has that source reaching OpenSearch_3.9. Net effect: no row anywhere in the emulator's matrix names OpenSearch_3.9 as a target, and the sources OpenSearch_3.3 / OpenSearch_3.5 / OpenSearch_3.7 have no row at all. Because the rows after the truncation point shift, the comparator also reports positional displacement (older Elasticsearch 6.x/7.x and OpenSearch 1.x rows appearing where the recording has the 3.x rows).

Why: a client that asks which versions a domain may be upgraded to is told the newest reachable release is OpenSearch_3.7. An UpgradeDomain to the newest release is therefore never attempted, or is planned as an unsupported path; a client already running one of the newest 3.x releases finds its own SourceVersion missing from the matrix and concludes no upgrade path exists at all. Discovery-driven upgrade tooling pins the whole account a release behind what AWS offers.

Fix: the `es` engine-version catalog that backs the compatible-version matrix, and the GetCompatibleElasticsearchVersions handler that derives rows from it — the catalog must carry the full offered version set up to the newest release, and every source version must list all newer reachable versions including the newest one, with the rows in the recorded order. Not the serializer: the list/structure shape and the member types are already correct, and the status is already 200.

Traces: es-catalog-get-compatible-elasticsearch-versions#task#1.

Related but NOT covering: the open issue `20261230T045630Z-opensearch-engine-version-catalog-stops-at-opensearch-3.md` reports the same catalog-one-release-behind family on the `opensearch` service token (different service, different model, /2021-01-01/ URIs, output member CompatibleVersions, and the "Elasticsearch_6.2" version vocabulary). If the two planes share one engine-version catalog store, one fix may close both, but that issue carries no replay key for this `es` fixture and the replay reports this cluster with owned_by [] and an empty stub_path, so it is filed net-new here. Also related but not covering: `20261230T103358Z-es-package-catalog-plane-regressed-truncated-describepackages-list.md` and `20270101T035916Z-es-upgradedomain-upgradeid-form-and-the-server-assigned.md` concern the es package catalog and UpgradeDomain, not the engine-version catalog.

Note on values: the concrete version strings above are the recorded corpus' values, quoted to show WHICH rows and WHICH targets diverge. The requirement is that the published matrix carry every offered source version with all of its newer reachable targets — not that these literal strings be hard-coded.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, bootstrap_signal false, emulator_detail '/__admin/health answered 200 and the :33253 data listener accepts'; fixtures_replayed 45, steps_total 381, steps_passed 227, steps_mismatched 154, steps_errored 0, steps_blocked 0, score_pct 59.6, divergence_count 5.

The cluster filed here is the ONE divergence with an empty owned_by and an empty stub_path:

  fixture_id: es-catalog-get-compatible-elasticsearch-versions
  step_key:   task#1
  service:    es
  operation:  GetCompatibleElasticsearchVersions
  verdict:    mismatch
  expected_status 200, actual_status 200
  affected:   ['es-catalog-get-compatible-elasticsearch-versions#task#1'] (affected_count 1)
  stub_path:  ""   owned_by: []
  divergence_key: service=es|GetCompatibleElasticsearchVersions|status=200->200|keys=$.CompatibleElasticsearchVersions[11],$.CompatibleElasticsearchVersions[17],$.CompatibleElasticsearchVersions[19],$.CompatibleElasticsearchVersions[29],$.CompatibleElasticsearchVersions[30],$.CompatibleElasticsearchVersions[31],$.CompatibleElasticsearchVersions[32],$.CompatibleElasticsearchVersions[5],$.CompatibleElasticsearchVersions[7]

Expected vs actual, exactly as the replay reported it:
  $.CompatibleElasticsearchVersions[5]: missing (expected {'SourceVersion': 'OpenSearch_3.3', 'TargetVersions': ['OpenSearch_3.5', 'OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': '6.2', 'TargetVersions': ['6.3', '6.4', '6.5', '6.7', '6.8']})
  $.CompatibleElasticsearchVersions[7]: missing (expected {'SourceVersion': 'OpenSearch_3.5', 'TargetVersions': ['OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': '6.4', 'TargetVersions': ['6.5', '6.7', '6.8']})
  $.CompatibleElasticsearchVersions[11]: missing (expected {'SourceVersion': 'OpenSearch_3.1', 'TargetVersions': ['OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': '7.1', 'TargetVersions': ['7.4', '7.7', '7.8', '7.9', '7.10', 'OpenSearch_1.0', 'OpenSearch_1.1', 'OpenSearch_1.2', 'OpenSearch_1.3']})
  $.CompatibleElasticsearchVersions[17]: missing (expected {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1', 'OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': 'OpenSearch_1.0', 'TargetVersions': ['OpenSearch_1.1', 'OpenSearch_1.2', 'OpenSearch_1.3']})
  $.CompatibleElasticsearchVersions[19]: missing (expected {'SourceVersion': 'OpenSearch_3.7', 'TargetVersions': ['OpenSearch_3.9']}, got {'SourceVersion': 'OpenSearch_1.2', 'TargetVersions': ['OpenSearch_1.3']})
  $.CompatibleElasticsearchVersions[29]: extra (expected {'SourceVersion': '5.5', 'TargetVersions': ['5.6']}, got {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1', 'OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7']})
  $.CompatibleElasticsearchVersions[30]: extra (expected {'SourceVersion': '7.4', 'TargetVersions': ['7.7', '7.8', '7.9', '7.10', 'OpenSearch_1.0', 'OpenSearch_1.1', 'OpenSearch_1.2', 'OpenSearch_1.3']}, got {'SourceVersion': 'OpenSearch_3.1', 'TargetVersions': ['OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7']})
  $.CompatibleElasticsearchVersions[31]: extra (expected {'SourceVersion': '6.5', ...)

Reading of that evidence: the four rows the emulator serves where the recording has none (positions [29]..[32]) are its own OpenSearch_2.19 / OpenSearch_3.1 / ... rows, each with its TargetVersions stopping at OpenSearch_3.7; the five recorded rows it lacks are exactly the ones whose TargetVersions reach OpenSearch_3.9. The emulator's OpenSearch_2.19 row -> ['OpenSearch_3.1','OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7'] versus the recorded OpenSearch_2.19 row -> [..., 'OpenSearch_3.9'] is the clearest single witness: the catalog's head release is OpenSearch_3.7 where the recorded service offers OpenSearch_3.9.

Model consulted: services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json — GetCompatibleElasticsearchVersions (GET /2015-01-01/es/compatibleVersions, code 200, input DomainName @httpQuery domainName @length 3..28 @pattern ^[a-z][a-z0-9\-]+$, output CompatibleElasticsearchVersions), CompatibleElasticsearchVersionsList (list of CompatibleVersionsMap), CompatibleVersionsMap {SourceVersion, TargetVersions}, ElasticsearchVersionList, ElasticsearchVersionString (@pattern ^[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$|^OS_[0-9]{1,2}\.[0-9]{1,2}$). The model does not enumerate the matrix, hence 'recorded behavior only' for its membership.

## Steps to Reproduce
1. git clone the project repo and boot the emulator built from that checkout.
2. Replay the wire corpus `simparity-wire-aws-v1`.
3. Replay fixture `es-catalog-get-compatible-elasticsearch-versions`, step `task#1`: GET /2015-01-01/es/compatibleVersions.
4. Observe the response is 200 with a CompatibleElasticsearchVersions matrix in which (a) no row lists 'OpenSearch_3.9' in TargetVersions anywhere, (b) the OpenSearch_2.19 row ends at 'OpenSearch_3.7', and (c) there is no row at all for sources 'OpenSearch_3.3', 'OpenSearch_3.5' or 'OpenSearch_3.7'. The replay flags $.CompatibleElasticsearchVersions[5], [7], [11], [17] and [19] as missing recorded rows and [29]..[32] as rows served that the recording does not have.
5. The step re-replays green only when the es engine-version catalog carries the full offered version set up to the newest release and every source version's TargetVersions list all newer reachable releases, in the recorded row order — re-replay es-catalog-get-compatible-elasticsearch-versions#task#1 to confirm.
