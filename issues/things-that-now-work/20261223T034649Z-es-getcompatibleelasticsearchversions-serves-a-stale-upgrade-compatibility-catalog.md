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
Issue-Commit: 51c9c430b84d22851b90f47ba559660436ebeb09

# es GetCompatibleElasticsearchVersions serves a stale upgrade-compatibility catalog

> _Note: this issue was identified against the code base at commit `51c9c430b84d22851b90f47ba559660436ebeb09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCompatibleElasticsearchVersions

## Description
Cause 1 of 1: GetCompatibleElasticsearchVersions (no domainName in the request, i.e. the service-wide catalog form) answers HTTP 200 with a CompatibleElasticsearchVersions list whose rows are a different, older catalog than the one AWS serves, and in a different order.

AWS: Smithy: GetCompatibleElasticsearchVersions, GET /2015-01-01/es/compatibleVersions, input DomainName (@httpQuery domainName, optional, @length 3-28, pattern ^[a-z][a-z0-9\-]+$), output CompatibleElasticsearchVersions: CompatibleElasticsearchVersionsList of CompatibleVersionsMap{SourceVersion, TargetVersions}; errors BaseException/ValidationException 400, DisabledOperationException 409, ResourceNotFoundException 409, InternalException 500. The model does not enumerate the version pairs, so the contents are recorded behavior only: the recording shows the current service catalog, which carries rows for the OpenSearch generations the service actually offers upgrades to today — e.g. SourceVersion 'OpenSearch_2.19' with TargetVersions ['OpenSearch_3.1','OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7','OpenSearch_3.9'], 'OpenSearch_3.1' -> ['OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7','OpenSearch_3.9'], 'OpenSearch_3.3' -> ['OpenSearch_3.5','OpenSearch_3.7','OpenSearch_3.9'], 'OpenSearch_3.5' -> ['OpenSearch_3.7','OpenSearch_3.9'] and 'OpenSearch_3.7' -> ['OpenSearch_3.9']. The general rule the recording exhibits is that each row's TargetVersions is the set of versions a domain on SourceVersion can be upgraded to, and the rows appear in the catalog's own order, so position N of the list is a specific pair.

Emulator: the emulator answers 200 but with a catalog built from a hard-coded legacy table. At the positions where AWS has OpenSearch 3.x rows it serves Elasticsearch-era rows instead ($.CompatibleElasticsearchVersions[5] expected SourceVersion 'OpenSearch_3.3', got '6.2' -> ['6.3','6.4','6.5','6.7','6.8']; [7] expected 'OpenSearch_3.5', got '6.4'; [11] expected 'OpenSearch_3.1', got '7.1'; [17] expected 'OpenSearch_2.19', got 'OpenSearch_1.0' -> ['OpenSearch_1.1','OpenSearch_1.2','OpenSearch_1.3']; [19] expected 'OpenSearch_3.7', got 'OpenSearch_1.2'). It also serves rows AWS does not have at those positions at all ([29] got 'OpenSearch_2.19' -> ['OpenSearch_3.1','OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7'] where AWS has '5.5' -> ['5.6']; [30] got 'OpenSearch_3.1' -> ['OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7']), and where it does carry an OpenSearch 3.x source version its TargetVersions set is short of the newest target the recording lists ('OpenSearch_3.9' is absent from the 'OpenSearch_2.19' and 'OpenSearch_3.1' rows). Net effect: the catalog's membership, each row's TargetVersions set, and the list order all diverge from AWS.

Why: this operation is how a client decides whether and where a domain can be upgraded before it calls UpgradeElasticsearchDomain. A client reading this emulator's answer concludes that the newest OpenSearch generations are not upgrade targets at all (so a legitimate upgrade is never attempted, or is attempted and must be rejected downstream), and a client that indexes the list positionally reads an entirely different source/target pair than AWS would return. Planning and compatibility-gating logic built against AWS is therefore wrong against the emulator, even though the call succeeds with 200.

Fix: the GetCompatibleElasticsearchVersions handler's version-compatibility catalog in the es service crate — the static source/target table it serves and the order in which it emits rows. The table must carry the full set of currently offered source versions, including the OpenSearch 2.19 and 3.x rows, and each row must carry every target version offered for that source; the filtered (domainName-supplied) form must then project out of that same table.

Traces: es-catalog-get-compatible-elasticsearch-versions#task#1 (mismatch, status 200 vs 200, keys $.CompatibleElasticsearchVersions[5], [7], [11], [17], [19], [29], [30], [31], [32]).

## Evidence
Fixture es-catalog-get-compatible-elasticsearch-versions, step task#1. Expected status 200, actual status 200; body diverges.

$.CompatibleElasticsearchVersions[5]: expected {'SourceVersion': 'OpenSearch_3.3', 'TargetVersions': ['OpenSearch_3.5','OpenSearch_3.7','OpenSearch_3.9']}, got {'SourceVersion': '6.2', 'TargetVersions': ['6.3','6.4','6.5','6.7','6.8']}
$.CompatibleElasticsearchVersions[7]: expected {'SourceVersion': 'OpenSearch_3.5', 'TargetVersions': ['OpenSearch_3.7','OpenSearch_3.9']}, got {'SourceVersion': '6.4', 'TargetVersions': ['6.5','6.7','6.8']}
$.CompatibleElasticsearchVersions[11]: expected {'SourceVersion': 'OpenSearch_3.1', 'TargetVersions': ['OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7','OpenSearch_3.9']}, got {'SourceVersion': '7.1', 'TargetVersions': ['7.4','7.7','7.8','7.9','7.10','OpenSearch_1.0','OpenSearch_1.1','OpenSearch_1.2','OpenSearch_1.3']}
$.CompatibleElasticsearchVersions[17]: expected {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1','OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7','OpenSearch_3.9']}, got {'SourceVersion': 'OpenSearch_1.0', 'TargetVersions': ['OpenSearch_1.1','OpenSearch_1.2','OpenSearch_1.3']}
$.CompatibleElasticsearchVersions[19]: expected {'SourceVersion': 'OpenSearch_3.7', 'TargetVersions': ['OpenSearch_3.9']}, got {'SourceVersion': 'OpenSearch_1.2', 'TargetVersions': ['OpenSearch_1.3']}
$.CompatibleElasticsearchVersions[29]: extra — expected {'SourceVersion': '5.5', 'TargetVersions': ['5.6']}, got {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1','OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7']}
$.CompatibleElasticsearchVersions[30]: extra — expected {'SourceVersion': '7.4', 'TargetVersions': ['7.7','7.8','7.9','7.10','OpenSearch_1.0','OpenSearch_1.1','OpenSearch_1.2','OpenSearch_1.3']}, got {'SourceVersion': 'OpenSearch_3.1', 'TargetVersions': ['OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7']}

Note the emulator's own OpenSearch_2.19 and OpenSearch_3.1 rows stop at OpenSearch_3.7 where the recording carries OpenSearch_3.9, so even the rows it does have are short a target version.

No open issue claims this cluster (divergence reported with owned_by: [] and no stub_path); the es package-catalog and GetPackageVersionHistory issues (20261213T222712Z-es-package-catalog-reads-and-package-not-found.md, 20261220T061313Z-es-getpackageversionhistory-serves-version-rows-whose-createdat-comes.md) cover different operations and do not carry this replay key.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture es-catalog-get-compatible-elasticsearch-versions, step task#1: GET /2015-01-01/es/compatibleVersions (no domainName query parameter).
3. Compare the CompatibleElasticsearchVersions list element-by-element with the recorded response: elements 5, 7, 11, 17 and 19 carry Elasticsearch/OpenSearch-1.x source versions where the recording carries OpenSearch_2.19 and OpenSearch_3.x, and elements 29-32 carry OpenSearch_3.x rows whose TargetVersions omit OpenSearch_3.9.
