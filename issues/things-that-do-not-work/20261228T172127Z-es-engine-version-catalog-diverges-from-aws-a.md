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
Issue-Commit: c1c9bb04c812848d9b645cf98c2ae1c2cfef81ef

# es engine-version catalog diverges from AWS: a non-existent OpenSearch_3.9 and missing OpenSearch 3.x upgrade paths

> _Note: this issue was identified against the code base at commit `c1c9bb04c812848d9b645cf98c2ae1c2cfef81ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCompatibleVersions

## Description
Four net-new wire divergences on the `es` surface share ONE root cause: the emulator's engine-version catalog is not AWS's. It carries an engine version AWS does not offer (OpenSearch_3.9) and it is missing the OpenSearch 3.x upgrade rows AWS publishes. Because that single catalog feeds the compatible-versions read, the allowed-version refusal text, and the engine version a newly created domain is stamped with, the same wrong table surfaces on four different operations. There are 4 causes to close.

Cause 1 of 4: GetCompatibleVersions omits the OpenSearch 3.x source rows (fixture es-engine-version-and-instance-catalog, step task#2).
AWS: Smithy (services/service-com-amazonaws-opensearch-amazonopensearchservice) GetCompatibleVersions -> GET /2021-01-01/opensearch/compatibleVersions, 200, output CompatibleVersions: CompatibleVersionsList of CompatibleVersionsMap {SourceVersion, TargetVersions}. The model does not enumerate the rows, so the membership is recorded behavior only: the recording returns a row for every engine version AWS still accepts as an upgrade source, including SourceVersion 'OpenSearch_3.3' -> ['OpenSearch_3.5','OpenSearch_3.7'], 'OpenSearch_3.5' -> ['OpenSearch_3.7'], 'OpenSearch_3.1' -> ['OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7'] and 'OpenSearch_2.19' -> ['OpenSearch_3.1','OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7'].
Emulator: answers 200 but the list does not contain those source rows at all; at the positions where the recording holds the OpenSearch 3.x rows the emulator holds older Elasticsearch rows (Elasticsearch_6.2, Elasticsearch_6.4, Elasticsearch_7.1) and OpenSearch_1.0 instead. The whole OpenSearch 3.x upgrade sub-graph is absent from the catalog.
Why: a client that reads the compatible-versions graph to decide whether a domain can be upgraded concludes no upgrade target exists for any OpenSearch 3.x domain, so an upgrade that AWS permits is never attempted, and an upgrade planner that enumerates targets produces an empty plan.
Fix: the engine-version catalog the GetCompatibleVersions handler reads (the service crate's static version/compatibility table), not the serializer - the shape is correct, the membership is not.

Cause 2 of 4: the unsupported-version refusal advertises OpenSearch_3.9, a version AWS does not offer (fixture es-engine-version-and-instance-catalog, step task#6).
AWS: ListInstanceTypeDetails -> GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion}; EngineVersion is a required httpLabel of target VersionString with @length 14..18 and @pattern ^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$. A syntactically valid but non-offered version is refused with HTTP 400 and the message 'Unsupported Version: <EngineVersion>, allowed Versions are: [<comma-separated allowed versions, newest first>]'. Fixed text: 'Unsupported Version: ', ', allowed Versions are: [' and the closing ']'. Variable parts: the rejected EngineVersion is taken from the request path, and the bracketed list is the service's own allowed-version catalog. The recorded list begins 'OpenSearch_3.7, OpenSearch_3.5, OpenSearch_3.3, OpenSearch_3.1, OpenSearch_2.19, ...' - OpenSearch_3.7 is the newest member.
Emulator: answers the correct 400 and the correct fixed wording, but the variable list it interpolates begins 'OpenSearch_3.9, OpenSearch_3.7, OpenSearch_3.5, ...' - it prepends OpenSearch_3.9, an engine version AWS does not offer. Every other member matches.
Why: the refusal is the authoritative discovery path for the set of accepted engine versions. A client that parses it and retries with the newest advertised version sends OpenSearch_3.9 and is refused again with the same 400, so the retry can never succeed; a validator built from that list accepts a version AWS rejects.
Fix: the same engine-version catalog as Cause 1, which the ListInstanceTypeDetails validation reads to build the allowed-version clause - remove the OpenSearch_3.9 entry rather than special-casing the message.

Cause 3 of 4: CreateDomain stamps the new domain with OpenSearch_3.9 and mis-fills the engine-version ModifyingProperties entry (fixture opensearch-tag-domain-lifecycle, step setup#1).
AWS: CreateDomainRequest.EngineVersion is documented as 'String of format Elasticsearch_X.Y or OpenSearch_X.Y to specify the engine version for the OpenSearch Service domain'; when the request omits it AWS defaults the domain to the current default engine version and echoes it in DomainStatus.EngineVersion - the recording shows 'OpenSearch_3.7'. The ModifyingProperties entry whose Name is the engine-version property carries that same engine-version string as its PendingValue (recorded PendingValue 'OpenSearch_3.7').
Emulator: answers 200 but reports DomainStatus.EngineVersion 'OpenSearch_3.9', and the ModifyingProperties entry at that position carries a PendingValue of a different property entirely - the JSON blob '{"CustomEndpointEnabled":false,"EnforceHTTPS":false,"TLSSecurityPolicy":"Policy-Min-TLS-1-2-2019-07"}' (the domain-endpoint options) instead of the engine-version string. So the default engine version is wrong AND the ModifyingProperties list is misaligned: an engine-version row is populated from the endpoint-options value.
Why: a client that creates a domain without naming an engine version and then reads back EngineVersion to pin its client library, its index mappings or its plugin set is told it is on a release that does not exist. A client that walks ModifyingProperties to learn which property is still converging reads an endpoint-options blob under the engine-version name, so property-level convergence tracking is wrong for every created domain.
Fix: the CreateDomain handler's default-engine-version selection (it must take the newest version actually in the catalog) plus the ModifyingProperties construction in the domain-status projection, which is pairing a Name with the wrong source value.

Cause 4 of 4: DeleteDomain's final domain status also reports OpenSearch_3.9 (fixture opensearch-tag-domain-lifecycle, step teardown#11).
AWS: DeleteDomain returns 200 with the deleted domain's DomainStatus, whose EngineVersion is the version the domain was running - 'OpenSearch_3.7' in the recording.
Emulator: answers 200 with DomainStatus.EngineVersion 'OpenSearch_3.9'.
Why: this is the same wrong default persisted into state at creation and then read back on the delete path, so the last observation a client records for the domain names a non-existent release. It is listed as its own cause because it is a distinct read path (the delete handler's status projection) and will still diverge if only CreateDomain's default is corrected without re-stamping stored state.
Fix: follows from Cause 3 - the stored domain's engine version; verify the delete handler projects the stored value rather than re-deriving a default.

Note: the open issue 20261226T060438Z-es-the-default-off-peak-window-start-hour.md owns the off-peak-window-hour divergences on these same domain fixtures, and 20261226T115124Z-es-listinstancetypedetails-catalog-membership-still-diverges-from-aws.md owns the es ListInstanceTypeDetails row-membership and DescribeInstanceTypeLimits enum-message clusters. Neither names the engine-version catalog, the OpenSearch_3.9 entry, the compatible-versions graph or the ModifyingProperties misalignment reported here.

## Evidence
Cause 1 - fixture es-engine-version-and-instance-catalog step task#2, GetCompatibleVersions, expected 200 / actual 200:
  $.CompatibleVersions[5]: missing - expected {'SourceVersion': 'OpenSearch_3.3', 'TargetVersions': ['OpenSearch_3.5', 'OpenSearch_3.7']}, got {'SourceVersion': 'Elasticsearch_6.2', ...}
  $.CompatibleVersions[7]: missing - expected {'SourceVersion': 'OpenSearch_3.5', 'TargetVersions': ['OpenSearch_3.7']}, got {'SourceVersion': 'Elasticsearch_6.4', ...}
  $.CompatibleVersions[11]: missing - expected {'SourceVersion': 'OpenSearch_3.1', 'TargetVersions': ['OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7']}, got {'SourceVersion': 'Elasticsearch_7.1', ...}
  $.CompatibleVersions[17]: missing - expected {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1','OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7']}, got {'SourceVersion': 'OpenSearch_1.0', ...}

Cause 2 - fixture es-engine-version-and-instance-catalog step task#6, ListInstanceTypeDetails, expected 400 / actual 400, $.message value_mismatch:
  expected 'Unsupported Version: OpenSearch_99.99, allowed Versions are: [OpenSearch_3.7, OpenSearch_3.5, OpenSearch_3.3, OpenSearch_3.1, OpenSearch_2.19, ... Elasticsearch_1.5]'
  actual   'Unsupported Version: OpenSearch_99.99, allowed Versions are: [OpenSearch_3.9, OpenSearch_3.7, OpenSearch_3.5, OpenSearch_3.3, OpenSearch_3.1, OpenSearch_2.19, ... Elasticsearch_1.5]'
  The sole difference is the leading, non-existent OpenSearch_3.9.

Cause 3 - fixture opensearch-tag-domain-lifecycle step setup#1, CreateDomain, expected 200 / actual 200:
  $.DomainStatus.EngineVersion: expected 'OpenSearch_3.7', got 'OpenSearch_3.9'
  $.DomainStatus.ModifyingProperties[23].PendingValue: expected 'OpenSearch_3.7', got '{"CustomEndpointEnabled":false,"EnforceHTTPS":false,"TLSSecurityPolicy":"Policy-Min-TLS-1-2-2019-07"}'

Cause 4 - fixture opensearch-tag-domain-lifecycle step teardown#11, DeleteDomain, expected 200 / actual 200:
  $.DomainStatus.EngineVersion: expected 'OpenSearch_3.7', got 'OpenSearch_3.9'

All four clusters reported verdict=mismatch with stub_path empty and owned_by empty, i.e. no open issue carries their replay key.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture es-engine-version-and-instance-catalog step task#2 - GET /2021-01-01/opensearch/compatibleVersions - and look for a CompatibleVersions row with SourceVersion 'OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.1' or 'OpenSearch_2.19'. None is present.
3. Cause 2: replay the same fixture's step task#6 - GET /2021-01-01/opensearch/instanceTypeDetails/OpenSearch_99.99 - and read the 400 body's message; the bracketed allowed-version list starts with OpenSearch_3.9.
4. Cause 3: replay fixture opensearch-tag-domain-lifecycle step setup#1 - CreateDomain with no EngineVersion - and read DomainStatus.EngineVersion (OpenSearch_3.9, expected OpenSearch_3.7) and the ModifyingProperties entry at index 23 (an endpoint-options JSON blob, expected the engine-version string).
5. Cause 4: replay the same fixture's step teardown#11 - DeleteDomain - and read DomainStatus.EngineVersion (OpenSearch_3.9, expected OpenSearch_3.7).
