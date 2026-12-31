Issue-Source: trace-sweep-divergence
Issue-Trace: es-engine-version-and-instance-catalog
Issue-Step: task#2
Issue-Severity: MEDIUM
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
Issue-Commit: 86d35bb014453086964e81f33af62cc7fcfda2be

# es engine-version catalog offers a non-existent OpenSearch_3.9 and a stale OpenSearch 3.x upgrade graph (4 causes)

> _Note: this issue was identified against the code base at commit `86d35bb014453086964e81f33af62cc7fcfda2be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCompatibleVersions

## Description
Four net-new wire divergences on the `es` surface share ONE root cause: the engine-version catalog the es endpoint serves carries an engine release the recorded service does not offer - OpenSearch_3.9 - and the OpenSearch 3.x rows of its upgrade graph are therefore wrong. Every read derived from that catalog diverges: the compatible-version matrix, the unsupported-version refusal message that enumerates the allowed set, and the EngineVersion a domain is created with and reports for the rest of its life. There are 4 causes to close.

Cause 1 of 4: GetCompatibleVersions serves an upgrade matrix whose OpenSearch 3.x rows do not match the published one (fixture es-engine-version-and-instance-catalog, step task#2).
AWS: Smithy (com.amazonaws.opensearch#AmazonOpenSearchService) GetCompatibleVersions -> GET /2021-01-01/opensearch/compatibleVersions, 200; input DomainName (httpQuery domainName, @length 3..28, @pattern ^[a-z][a-z0-9\-]+$); output CompatibleVersions -> CompatibleVersionsList of {SourceVersion, TargetVersions}; errors BaseException(400)/DisabledOperationException(409)/InternalException(500)/ResourceNotFoundException(409)/ValidationException(400). The model constrains neither the version strings nor the matrix contents, so the rows are recorded behavior only: on this endpoint the recording's newest offered release is OpenSearch_3.7, and the matrix rows for the OpenSearch 3.x and late 2.x sources end there - OpenSearch_3.3 -> [OpenSearch_3.5, OpenSearch_3.7], OpenSearch_3.5 -> [OpenSearch_3.7], OpenSearch_3.1 -> [OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7] and OpenSearch_2.19 -> [OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7]. AWS's requirement is that the matrix's source set and each row's target set be exactly the releases the same endpoint's version list publishes, in the service's own order.
Emulator: status is 200 and the shape is right, but four recorded rows are absent from the matrix entirely - the replay flags $.CompatibleVersions[5], [7], [11] and [17] as missing, with Elasticsearch_6.2 / Elasticsearch_6.4 / Elasticsearch_7.1 / OpenSearch_1.0 rows standing at those positions instead. The emulator's own rows for those same four sources are not served as matches because it appends OpenSearch_3.9 to each of their TargetVersions (see Cause 2, where OpenSearch_3.9 is enumerated in the allowed set this endpoint publishes), so no served row equals a recorded one for the OpenSearch 3.x / 2.19 sources, and the row ordering around them differs as well.
Why: a client that asks which versions a domain may be upgraded to is handed upgrade targets this endpoint does not accept. An UpgradeDomain planned against the matrix targets OpenSearch_3.9 and is refused, and upgrade-planning or version-pinning logic that trusts the matrix computes a path AWS will not run.
Fix: the es/opensearch service crate's engine-version catalog data and the GetCompatibleVersions handler that derives the matrix from it - the catalog must publish the same release set the endpoint's version list publishes (newest OpenSearch_3.7), with each source row listing every newer reachable release and nothing beyond.
Traces: es-engine-version-and-instance-catalog#task#2.

Cause 2 of 4: the ListInstanceTypeDetails unsupported-version refusal enumerates OpenSearch_3.9 in its allowed-version set (fixture es-engine-version-and-instance-catalog, step task#6).
AWS: Smithy ListInstanceTypeDetails -> GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion}; EngineVersion is a required @httpLabel on VersionString (@length 14..18, @pattern ^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$); modeled error ValidationException, httpError 400. The recorded refusal is HTTP 400 with message "Unsupported Version: <version>, allowed Versions are: [<version set>]". Its fixed text is "Unsupported Version: ", ", allowed Versions are: [" and the closing "]"; its variable parts are the rejected version taken verbatim from the request path and the service's current offered-version set, rendered newest-first - in the recording that set begins OpenSearch_3.7, OpenSearch_3.5, OpenSearch_3.3, OpenSearch_3.1, OpenSearch_2.19, ... and runs down to Elasticsearch_1.5.
Emulator: answers HTTP 400 with the right fixed text and the right rejected value, but $.message's bracketed set has one extra leading member - it begins 'OpenSearch_3.9, OpenSearch_3.7, ...' where the recording begins 'OpenSearch_3.7, ...'. The rest of the set matches, so the single divergence is the phantom release.
Why: the bracketed set is the only machine-readable statement of which engine versions this endpoint accepts. A client (or operator) that parses the refusal to retry with a supported version retries with OpenSearch_3.9 and is refused again, and a client that validates a user-supplied EngineVersion against this set admits a value CreateDomain will not honour.
Fix: the same engine-version catalog as Cause 1 - the message builder in the ListInstanceTypeDetails handler's EngineVersion validation must render that catalog, which must not contain OpenSearch_3.9.
Traces: es-engine-version-and-instance-catalog#task#6.

Cause 3 of 4: CreateDomain defaults a domain to the phantom release, so DomainStatus.EngineVersion and the ModifyingProperties list are both wrong (fixture opensearch-tag-domain-lifecycle, step setup#1).
AWS: Smithy CreateDomain -> POST /2021-01-01/opensearch/domain, 200; input EngineVersion is optional (VersionString, @length 14..18, same pattern), output DomainStatus; errors BaseException(400)/DisabledOperationException(409)/InternalException(500)/InvalidTypeException(409)/LimitExceededException(409)/ResourceAlreadyExistsException(409)/ValidationException(400). The model does not state the default, so it is recorded behavior only: when EngineVersion is omitted AWS stamps the newest release the endpoint offers, which in the recording is OpenSearch_3.7, into DomainStatus.EngineVersion, and the corresponding DomainStatus.ModifyingProperties entry carries that same version string as its PendingValue.
Emulator: answers 200 but $.DomainStatus.EngineVersion is 'OpenSearch_3.9' where the recording has 'OpenSearch_3.7', and $.DomainStatus.ModifyingProperties[23].PendingValue is a DomainEndpointOptions document ('{"CustomEndpointEnabled":false,"EnforceHTTPS":false,"TLSSecurityPolicy":"Policy-Min-TLS-1-2-2019-07"}') where the recording has the version string 'OpenSearch_3.7' - i.e. the EngineVersion entry the recording places in ModifyingProperties is not at that position, so the list's membership/ordering diverges along with the version itself.
Why: the domain is created on a release the endpoint does not actually offer, so every subsequent version-dependent decision a client makes is made against a phantom version - plugin/package compatibility checks, upgrade eligibility, and any assertion that a freshly created domain runs the newest offered release all read a value AWS never returns. A client reading ModifyingProperties to learn which properties are still settling reads the wrong property at that position.
Fix: the CreateDomain handler's EngineVersion defaulting and the DomainStatus it stores - the default must be the newest release in the Cause 1 catalog, and the ModifyingProperties entry for EngineVersion must carry that version string.
Traces: opensearch-tag-domain-lifecycle#setup#1.

Cause 4 of 4: DeleteDomain's terminal DomainStatus reports the same phantom release (fixture opensearch-tag-domain-lifecycle, step teardown#11).
AWS: Smithy DeleteDomain -> DELETE /2021-01-01/opensearch/domain/{DomainName}, 200; output DomainStatus; errors BaseException(400)/InternalException(500)/ResourceNotFoundException(409)/ValidationException(400). Recorded behavior: the DomainStatus returned on delete echoes the domain's stored EngineVersion unchanged - 'OpenSearch_3.7' for a domain created with the endpoint's default.
Emulator: answers 200 with $.DomainStatus.EngineVersion 'OpenSearch_3.9'.
Why: this is the stored value from Cause 3 surfacing on the read path, which confirms the wrong version is persisted in domain state and not merely synthesised in the CreateDomain response - any read of the domain over its whole lifetime reports a release AWS does not offer.
Fix: follows from Cause 3 once the catalog and the CreateDomain default are corrected; the DeleteDomain handler itself only echoes stored state, so no serializer change is needed, but this step must be re-replayed to confirm the stored value changed.
Traces: opensearch-tag-domain-lifecycle#teardown#11.

Prior art, named for the fixer. Four issues describe this same OpenSearch_3.9 defect on the `es` surface and are ALL in the resolved folder, so none of them covers these clusters and the replay reports owned_by EMPTY for all four: 20261220T110909Z-es-engine-version-catalog-diverges-phantom-opensearch-3.md, 20261224T144315Z-es-engine-version-catalog-regression-opensearch-3-9.md, 20261227T085101Z-es-engine-version-catalog-diverges-an-unsupported-opensearch.md and 20261228T172127Z-es-engine-version-catalog-diverges-from-aws-a.md - this is the fourth recurrence, so the fix must land in the catalog data itself rather than in a per-operation patch. Open issues that do NOT cover these: 20261230T045630Z-opensearch-engine-version-catalog-stops-at-opensearch-3.md concerns the `opensearch` service token, where the recorded newest release is OpenSearch_3.9 and the emulator stops at 3.7 - the opposite direction on a different token, and the two catalogs must be allowed to differ; 20261229T174431Z-es-instance-type-catalog-and-its-instancetype-enum.md owns the es INSTANCE-TYPE rows and the instanceType enum value set, not the version set; 20261229T174431Z-es-domain-lifecycle-responses-carry-emulator-chosen-values.md owns the es domain-lifecycle clusters for OffPeakWindow/UpgradeId values and does not reach EngineVersion.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 135 fixtures, 811 steps, 685 passed, 125 mismatched, score 84.5%, 19 divergence clusters. These four clusters are the only ones reported with BOTH stub_path empty and owned_by empty; all four carry service=es and verdict=mismatch.

Cause 1 - fixture es-engine-version-and-instance-catalog step task#2, GetCompatibleVersions, expected 200 / actual 200.
  divergence_key: service=es|GetCompatibleVersions|status=200->200|keys=$.CompatibleVersions[11],$.CompatibleVersions[17],$.CompatibleVersions[5],$.CompatibleVersions[7]
  $.CompatibleVersions[5]: missing (expected {'SourceVersion': 'OpenSearch_3.3', 'TargetVersions': ['OpenSearch_3.5', 'OpenSearch_3.7']}, got {'SourceVersion': 'Elasticsearch_6.2', 'TargetVersions': ['Elasticsearch_6.3','Elasticsearch_6.4','Elasticsearch_6.5','Elasticsearch_6.7','Elasticsearch_6.8']})
  $.CompatibleVersions[7]: missing (expected {'SourceVersion': 'OpenSearch_3.5', 'TargetVersions': ['OpenSearch_3.7']}, got {'SourceVersion': 'Elasticsearch_6.4', 'TargetVersions': ['Elasticsearch_6.5','Elasticsearch_6.7','Elasticsearch_6.8']})
  $.CompatibleVersions[11]: missing (expected {'SourceVersion': 'OpenSearch_3.1', 'TargetVersions': ['OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7']}, got {'SourceVersion': 'Elasticsearch_7.1', 'TargetVersions': ['Elasticsearch_7.4',...,'OpenSearch_1.3']})
  $.CompatibleVersions[17]: missing (expected {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1','OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7']}, got {'SourceVersion': 'OpenSearch_1.0', 'TargetVersions': ['OpenSearch_1.1','OpenSearch_1.2','OpenSearch_1.3']})
  Net effect: not one of the four recorded OpenSearch 3.x / 2.19 source rows is served as recorded.

Cause 2 - fixture es-engine-version-and-instance-catalog step task#6, ListInstanceTypeDetails, expected 400 / actual 400.
  divergence_key: service=es|ListInstanceTypeDetails|status=400->400|keys=$.message
  expected $.message: 'Unsupported Version: OpenSearch_99.99, allowed Versions are: [OpenSearch_3.7, OpenSearch_3.5, OpenSearch_3.3, OpenSearch_3.1, OpenSearch_2.19, OpenSearch_2.17, OpenSearch_2.15, OpenSearch_2.13, OpenSearch_2.11, OpenSearch_2.9, OpenSearch_2.7, OpenSearch_2.5, OpenSearch_2.3, OpenSearch_1.3, OpenSearch_1.2, OpenSearch_1.1, OpenSearch_1.0, Elasticsearch_7.10, Elasticsearch_7.9, Elasticsearch_7.8, Elasticsearch_7.7, Elasticsearch_7.4, Elasticsearch_7.1, Elasticsearch_6.8, Elasticsearch_6.7, Elasticsearch_6.5, Elasticsearch_6.4, Elasticsearch_6.3, Elasticsearch_6.2, Elasticsearch_6.0, Elasticsearch_5.6, Elasticsearch_5.5, Elasticsearch_5.3, Elasticsearch_5.1, Elasticsearch_2.3, Elasticsearch_1.5]'
  actual   $.message: 'Unsupported Version: OpenSearch_99.99, allowed Versions are: [OpenSearch_3.9, OpenSearch_3.7, OpenSearch_3.5, ... Elasticsearch_1.5]'
  The only textual difference is the extra leading 'OpenSearch_3.9, '. The rejected version 'OpenSearch_99.99' is the value from the request path and is correctly echoed; the bracketed list is the service's offered-version set and is the part that diverges.

Cause 3 - fixture opensearch-tag-domain-lifecycle step setup#1, CreateDomain, expected 200 / actual 200.
  divergence_key: service=es|CreateDomain|status=200->200|keys=$.DomainStatus.EngineVersion,$.DomainStatus.ModifyingProperties[23].PendingValue
  $.DomainStatus.EngineVersion: value_mismatch (expected 'OpenSearch_3.7', got 'OpenSearch_3.9')
  $.DomainStatus.ModifyingProperties[23].PendingValue: value_mismatch (expected 'OpenSearch_3.7', got '{"CustomEndpointEnabled":false,"EnforceHTTPS":false,"TLSSecurityPolicy":"Policy-Min-TLS-1-2-2019-07"}')

Cause 4 - fixture opensearch-tag-domain-lifecycle step teardown#11, DeleteDomain, expected 200 / actual 200.
  divergence_key: service=es|DeleteDomain|status=200->200|keys=$.DomainStatus.EngineVersion
  $.DomainStatus.EngineVersion: value_mismatch (expected 'OpenSearch_3.7', got 'OpenSearch_3.9')

The version strings above are the recorded catalog's contents, cited to show which release is phantom and where each row's targets stop; the requirement is that the catalog BE the set this endpoint publishes, not these literals. No per-run value (request id, timestamp, generated domain id) is asserted by any of the four clusters.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture es-engine-version-and-instance-catalog step task#2 - GET /2021-01-01/opensearch/compatibleVersions - and compare CompatibleVersions position by position with the recording. The rows for sources OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.1 and OpenSearch_2.19 are absent as recorded (positions [5], [7], [11], [17] hold Elasticsearch_6.2 / Elasticsearch_6.4 / Elasticsearch_7.1 / OpenSearch_1.0 rows instead), and no served row's TargetVersions stop at OpenSearch_3.7.
3. Cause 2: replay fixture es-engine-version-and-instance-catalog step task#6 - GET /2021-01-01/opensearch/instanceTypeDetails/OpenSearch_99.99. The emulator answers 400 with the right fixed text, but the bracketed allowed-version set begins 'OpenSearch_3.9, OpenSearch_3.7, ...' instead of 'OpenSearch_3.7, ...'.
4. Cause 3: replay fixture opensearch-tag-domain-lifecycle step setup#1 - POST /2021-01-01/opensearch/domain with the fixture's body (no EngineVersion). The response is 200 with DomainStatus.EngineVersion 'OpenSearch_3.9' instead of 'OpenSearch_3.7', and ModifyingProperties[23].PendingValue is a DomainEndpointOptions document instead of the version string.
5. Cause 4: replay the same fixture through to teardown#11 - DELETE /2021-01-01/opensearch/domain/{DomainName}. The terminal DomainStatus.EngineVersion is still 'OpenSearch_3.9', confirming the phantom release is persisted in domain state.
6. After the fix, re-replay all four steps: es-engine-version-and-instance-catalog#task#2, es-engine-version-and-instance-catalog#task#6, opensearch-tag-domain-lifecycle#setup#1 and opensearch-tag-domain-lifecycle#teardown#11.
