Issue-Source: trace-sweep-divergence
Issue-Trace: es-engine-version-and-instance-catalog
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-engine-version-and-instance-catalog opensearch-tag-domain-lifecycle
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|GetCompatibleVersions|2xx->2xx|$.CompatibleVersions[*]
Issue-Key: es|ListInstanceTypeDetails|4xx->4xx|$.message
Issue-Key: es|CreateDomain|2xx->2xx|$.DomainStatus.EngineVersion
Issue-Key: es|CreateDomain|2xx->2xx|$.DomainStatus.ModifyingProperties[*].PendingValue
Issue-Key: es|DeleteDomain|2xx->2xx|$.DomainStatus.EngineVersion
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: c4b673903c4248d5fcd0e83e34a668549761db22

# es engine-version catalog regression: OpenSearch_3.9 is offered again across GetCompatibleVersions, the version refusal and domain reads (4 causes)

> _Note: this issue was identified against the code base at commit `c4b673903c4248d5fcd0e83e34a668549761db22`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCompatibleVersions

## Description
4 causes on the `es` endpoint's OpenSearch (2021-01-01) surface, all one fault: the table of engine versions the emulator believes the service offers still carries OpenSearch_3.9, a release this endpoint's recordings do not offer, and still omits the OpenSearch 3.x source rows from the upgrade matrix. The phantom release then leaks into the default EngineVersion of every domain and into the unsupported-version refusal text. A fixer must close all four causes.

This is a REGRESSION: the resolved issue 20261220T110909Z-es-engine-version-catalog-diverges-phantom-opensearch-3.md (status fixed) described these same four bindings, and all four still diverge in this replay with owned_by empty — a resolved issue covers nothing, so they are re-filed here. Note also the OPEN issue 20261222T092527Z-opensearch-engine-version-catalog-omits-opensearch-3-9.md, which asserts the OPPOSITE direction on the `opensearch` service token (its recordings DO offer OpenSearch_3.9). The two surfaces have different recorded catalogs; a fix must make each endpoint serve its own recorded version set rather than one shared constant, or the two issues will keep flipping each other.

Cause 1 of 4: GetCompatibleVersions omits the OpenSearch 3.x upgrade rows, displacing every later element.
  AWS: Smithy GetCompatibleVersions GET /2021-01-01/opensearch/compatibleVersions, code 200, output CompatibleVersions: CompatibleVersionsList of CompatibleVersionsMap{SourceVersion: VersionString, TargetVersions: VersionList}; VersionString @length 14..18 @pattern ^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$. The model fixes the shape of a version string only, so the matrix's membership and ORDER are recorded behavior only. On this endpoint the recorded matrix covers the OpenSearch 3.x line and tops out at OpenSearch_3.7: OpenSearch_3.3 -> [OpenSearch_3.5, OpenSearch_3.7]; OpenSearch_3.5 -> [OpenSearch_3.7]; OpenSearch_3.1 -> [OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7]; OpenSearch_2.19 -> [OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7], interleaved among the Elasticsearch rows at the positions shown in the evidence.
  Emulator: 200 both sides, but those source rows are absent at the positions AWS holds them and older rows sit there instead (an Elasticsearch 6.x row where OpenSearch_3.3 is expected, an OpenSearch_1.0 row where OpenSearch_2.19 is expected, and so on), so the tail of the list is displaced.
  Why: this matrix is how a client resolves which versions its domain may be upgraded to. A client looking up an OpenSearch 3.x domain finds no row for it and concludes the domain cannot be upgraded; a client that indexes positionally reads an Elasticsearch row for an OpenSearch source and issues an UpgradeDomain the service refuses.
  Fix: the compatible-version table behind the es/OpenSearch GetCompatibleVersions handler — it must enumerate the same source rows in the same order, each with the same target set, as this endpoint's supported-version set (the same set causes 2-4 read).
  Traces: es-engine-version-and-instance-catalog#task#2.

Cause 2 of 4: the unsupported-version refusal advertises OpenSearch_3.9 as supported.
  AWS: ListInstanceTypeDetails takes EngineVersion as an httpLabel (GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion}; VersionString @length 14..18 with the pattern above). A pattern-legal version the service does not offer is refused HTTP 400 with the message 'Unsupported Version: <EngineVersion>, allowed Versions are: [<supported versions, newest first>]'. Fixed text: 'Unsupported Version: ', ', allowed Versions are: [' and the closing ']'. Variable parts: the EngineVersion taken from the request path, and the service's own supported-version list rendered newest-first and comma-separated. On this endpoint the recorded list begins OpenSearch_3.7, OpenSearch_3.5, OpenSearch_3.3, OpenSearch_3.1, OpenSearch_2.19, ... and ends Elasticsearch_1.5.
  Emulator: same 400 and the same fixed text, but the list it substitutes begins 'OpenSearch_3.9, OpenSearch_3.7, ...' — it names a release this endpoint does not offer as supported. Everything after that element matches.
  Why: the refusal is the documented way to enumerate what the service accepts, so a client that parses it offers OpenSearch_3.9 and every CreateDomain / UpgradeDomain / ListInstanceTypeDetails built on that choice then diverges.
  Fix: the supported-engine-version set read by the version validator that composes this refusal — the same set as causes 1, 3 and 4.
  Traces: es-engine-version-and-instance-catalog#task#6.

Cause 3 of 4: CreateDomain defaults EngineVersion to the phantom release, and the ModifyingProperties sequence diverges with it.
  AWS: CreateDomainRequest.EngineVersion is optional (VersionString, @length 14..18, same pattern). Omitted, AWS creates the domain on the newest version the service offers and echoes it in DomainStatus.EngineVersion; on this endpoint that is OpenSearch_3.7, and DomainStatus.ModifyingProperties carries an EngineVersion entry whose PendingValue is that same version string.
  Emulator: DomainStatus.EngineVersion comes back 'OpenSearch_3.9', and at the ModifyingProperties position AWS fills with the pending EngineVersion the emulator serves a DomainEndpointOptions document instead, so the ModifyingProperties membership/order diverges too. 200 both sides.
  Why: the client reads back an engine version the service never served, so version-gated feature checks and pinned-version comparisons are decided on a phantom value, and the ModifyingProperties entry a client polls for the pending engine-version change is not there.
  Fix: CreateDomain's default-engine-version resolution (select the newest version this endpoint actually offers) and the ModifyingProperties builder in the DomainStatus serializer.
  Traces: opensearch-tag-domain-lifecycle#setup#1.

Cause 4 of 4: DeleteDomain echoes the same phantom engine version.
  AWS: DeleteDomain DELETE /2021-01-01/opensearch/domain/{DomainName}, code 200, returns the deleted domain's DomainStatus, whose EngineVersion is the version the domain was created on (OpenSearch_3.7 in the recording).
  Emulator: DomainStatus.EngineVersion is 'OpenSearch_3.9'. 200 both sides.
  Why: the phantom version persists through the whole domain lifecycle, so the teardown read a client uses to confirm what it deleted reports a release that does not exist.
  Fix: the stored domain record's engine version (same default-resolution defect as cause 3) as serialised by the DeleteDomain handler.
  Traces: opensearch-tag-domain-lifecycle#teardown#11.

The version strings quoted are the recording's catalog values; the requirement is that each endpoint's engine-version set, the matrix rows derived from it and the refusal list rendered from it all agree with that endpoint's recorded catalog, not any one literal.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true; 135 fixtures, 811 steps, 672 passed, 139 mismatched, score 82.9%, 25 divergence clusters). All four clusters report verdict `mismatch`, stub_path empty and owned_by empty.

Cause 1 — es GetCompatibleVersions, es-engine-version-and-instance-catalog#task#2, expected 200 / actual 200, affected_count 1. Key `service=es|GetCompatibleVersions|status=200->200|keys=$.CompatibleVersions[5],[7],[11],[17]`.
  [5]: expected {'SourceVersion': 'OpenSearch_3.3', 'TargetVersions': ['OpenSearch_3.5', 'OpenSearch_3.7']}, got {'SourceVersion': 'Elasticsearch_6.2', 'TargetVersions': ['Elasticsearch_6.3','Elasticsearch_6.4','Elasticsearch_6.5','Elasticsearch_6.7','Elasticsearch_6.8']}
  [7]: expected {'SourceVersion': 'OpenSearch_3.5', 'TargetVersions': ['OpenSearch_3.7']}, got {'SourceVersion': 'Elasticsearch_6.4', 'TargetVersions': ['Elasticsearch_6.5','Elasticsearch_6.7','Elasticsearch_6.8']}
  [11]: expected {'SourceVersion': 'OpenSearch_3.1', 'TargetVersions': ['OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7']}, got {'SourceVersion': 'Elasticsearch_7.1', 'TargetVersions': ['Elasticsearch_7.4',...,'OpenSearch_1.3']}
  [17]: expected {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1','OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7']}, got {'SourceVersion': 'OpenSearch_1.0', 'TargetVersions': ['OpenSearch_1.1','OpenSearch_1.2','OpenSearch_1.3']}

Cause 2 — es ListInstanceTypeDetails, es-engine-version-and-instance-catalog#task#6, expected 400 / actual 400, affected_count 1, key `...|status=400->400|keys=$.message`:
  expected 'Unsupported Version: OpenSearch_99.99, allowed Versions are: [OpenSearch_3.7, OpenSearch_3.5, OpenSearch_3.3, OpenSearch_3.1, OpenSearch_2.19, OpenSearch_2.17, ... Elasticsearch_1.5]'
  got      'Unsupported Version: OpenSearch_99.99, allowed Versions are: [OpenSearch_3.9, OpenSearch_3.7, OpenSearch_3.5, OpenSearch_3.3, OpenSearch_3.1, OpenSearch_2.19, ... Elasticsearch_1.5]'
  (identical except for the leading, non-existent OpenSearch_3.9; 'OpenSearch_99.99' is the request path's value, not part of the fixed text.)

Cause 3 — es CreateDomain, opensearch-tag-domain-lifecycle#setup#1, expected 200 / actual 200, affected_count 1:
  $.DomainStatus.EngineVersion: expected 'OpenSearch_3.7', got 'OpenSearch_3.9'
  $.DomainStatus.ModifyingProperties[23].PendingValue: expected 'OpenSearch_3.7', got '{"CustomEndpointEnabled":false,"EnforceHTTPS":false,"TLSSecurityPolicy":"Policy-Min-TLS-1-2-2019-07"}'

Cause 4 — es DeleteDomain, opensearch-tag-domain-lifecycle#teardown#11, expected 200 / actual 200, affected_count 1:
  $.DomainStatus.EngineVersion: expected 'OpenSearch_3.7', got 'OpenSearch_3.9'

Smithy consulted (services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json): GetCompatibleVersions GET /2021-01-01/opensearch/compatibleVersions (200) -> CompatibleVersions: CompatibleVersionsList; ListInstanceTypeDetails EngineVersion httpLabel, VersionString @length 14..18 @pattern ^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$; CreateDomainRequest.EngineVersion optional VersionString -> DomainStatus; DeleteDomain -> DomainStatus. The model constrains the version string's shape only, so the offered set is recorded behavior.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from this checkout, then replay trace set simparity-wire-aws-v1.
2. Cause 1: replay es-engine-version-and-instance-catalog#task#2 — GET /2021-01-01/opensearch/compatibleVersions on the es endpoint. Walk CompatibleVersions element by element against the recording: the OpenSearch_3.3 / 3.5 / 3.1 / 2.19 source rows are not at positions [5], [7], [11], [17] and the tail is displaced.
3. Cause 2: replay es-engine-version-and-instance-catalog#task#6 — GET /2021-01-01/opensearch/instanceTypeDetails/OpenSearch_99.99. The 400 body's message lists OpenSearch_3.9 ahead of OpenSearch_3.7 inside 'allowed Versions are: [...]'.
4. Cause 3: replay opensearch-tag-domain-lifecycle#setup#1 — POST /2021-01-01/opensearch/domain with no EngineVersion. DomainStatus.EngineVersion is 'OpenSearch_3.9' and ModifyingProperties[23].PendingValue is a DomainEndpointOptions document instead of the pending EngineVersion.
5. Cause 4: replay opensearch-tag-domain-lifecycle#teardown#11 — DELETE /2021-01-01/opensearch/domain/{DomainName}; the returned DomainStatus.EngineVersion is still 'OpenSearch_3.9'.
6. Confirm the fix by re-replaying all four bindings: es-engine-version-and-instance-catalog#task#2, es-engine-version-and-instance-catalog#task#6, opensearch-tag-domain-lifecycle#setup#1 and opensearch-tag-domain-lifecycle#teardown#11 — and re-replay the opensearch-token catalog fixtures too, so the fix does not simply move the phantom release to the other endpoint.
