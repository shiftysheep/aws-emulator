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
Issue-Commit: 6757e5524e447e98e963fd575c31073e1b7e3fa7

# es engine-version catalog diverges: an unsupported OpenSearch_3.9 is offered and defaulted, and the upgrade graph is stale (4 causes)

> _Note: this issue was identified against the code base at commit `6757e5524e447e98e963fd575c31073e1b7e3fa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCompatibleVersions

## Description
Four net-new wire clusters on the `es` surface (the OpenSearch service reached through the `es` endpoint prefix; its operations are modelled in com.amazonaws.opensearch#AmazonOpenSearchService) all come from the one engine-version catalog this surface reads: the catalog advertises a release this surface does not support (OpenSearch_3.9), defaults new domains to it, and its source->target upgrade graph is still pinned to the Elasticsearch era. All four are bundled as one root-cause family because the same version table feeds GetCompatibleVersions, the ListInstanceTypeDetails version validation, and the CreateDomain/DeleteDomain DomainStatus reads. 4 causes follow; a fixer must close all four.

Related but NOT covering issues (named for the fixer, not duplicates): `20261226T115124Z-es-listinstancetypedetails-catalog-membership-still-diverges-from-aws.md` owns the es INSTANCE-TYPE catalog membership (the replay marks those clusters owned by it and these four unowned); `20261226T222752Z-opensearch-read-only-catalog-reads-serve-emulator-authored.md` owns the same defect family on the `opensearch` surface, where the recorded newest release is a DIFFERENT value than on this surface. Neither carries the replay keys below.

Cause 1 of 4 - GetCompatibleVersions serves an Elasticsearch-era upgrade graph (fixture `es-engine-version-and-instance-catalog`, step `task#2`).
AWS: Smithy: GetCompatibleVersions GET /2021-01-01/opensearch/compatibleVersions, optional DomainName query (@length 3-28, @pattern ^[a-z][a-z0-9\-]+$), output CompatibleVersions: CompatibleVersionsList of {SourceVersion, TargetVersions}; errors BaseException(400), DisabledOperationException(409), ResourceNotFoundException(409), ValidationException(400). AWS returns one row per upgradable source release carrying every release it may be upgraded to, with the current OpenSearch majors present; the recording asserts rows such as SourceVersion OpenSearch_3.3 -> [OpenSearch_3.5, OpenSearch_3.7], OpenSearch_3.5 -> [OpenSearch_3.7], OpenSearch_3.1 -> [OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7] and OpenSearch_2.19 -> [OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7] at the asserted list positions. Recorded behavior only for the exact membership and ordering of the graph.
Emulator: 200 with a graph whose asserted positions hold legacy Elasticsearch rows instead - position 5 is Elasticsearch_6.2 -> [6.3, 6.4, 6.5, 6.7, 6.8] where the OpenSearch_3.3 row belongs, position 7 Elasticsearch_6.4, position 11 Elasticsearch_7.1, position 17 OpenSearch_1.0 -> [1.1, 1.2, 1.3]. The current OpenSearch source rows the recording asserts are not at the positions AWS serves them.
Why: a client that reads GetCompatibleVersions to choose an upgrade target is told the current releases are not legal targets of its domain's version and is offered Elasticsearch upgrade paths that do not apply, so a correct UpgradeDomain is never attempted.
Fix: the engine-version/upgrade-graph catalog data the GetCompatibleVersions handler reads (membership and ordering of the source->target rows), not the serializer - the wire shape is already right.
Traces: es-engine-version-and-instance-catalog#task#2.

Cause 2 of 4 - the unsupported-version refusal advertises a release this surface does not support (fixture `es-engine-version-and-instance-catalog`, step `task#6`).
AWS: Smithy: ListInstanceTypeDetails GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion}, EngineVersion @required @length 14-18 @pattern ^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$; errors ValidationException(400) and the defaulted BaseException(400). For a syntactically valid but unsupported version AWS answers 400 with the message whose FIXED text is `Unsupported Version: <version>, allowed Versions are: [<supported versions, newest first>]`; the variable parts are the version taken from the request path and the service's supported-version set, newest first. The recording's set begins OpenSearch_3.7, OpenSearch_3.5, OpenSearch_3.3, ... and ends Elasticsearch_1.5 - OpenSearch_3.9 is NOT a member.
Emulator: 400 with the same fixed wording but an allowed-version list that starts with OpenSearch_3.9 before OpenSearch_3.7 - it names a release this surface does not support.
Why: the refusal is the authoritative list of versions a client may retry with; a client that picks the head of that list creates or inspects a domain on a version the service does not actually support and gets a second, unexplained failure.
Fix: the supported-version set behind the ListInstanceTypeDetails EngineVersion validation (the same catalog table as cause 1) - the extra release must not be in it; the message template itself is already correct.
Traces: es-engine-version-and-instance-catalog#task#6.

Cause 3 of 4 - CreateDomain defaults a domain to the unsupported release, and ModifyingProperties positions shift (fixture `opensearch-tag-domain-lifecycle`, step `setup#1`).
AWS: Smithy: CreateDomain POST /2021-01-01/opensearch/domain, EngineVersion optional (@pattern as above), output DomainStatus. When the request names no EngineVersion AWS creates the domain on the latest release the service supports and echoes it in DomainStatus.EngineVersion; the recording shows OpenSearch_3.7, consistent with cause 2's supported set. DomainStatus.ModifyingProperties carries one entry per property being applied, and the recording's entry at the asserted position is the EngineVersion property with PendingValue 'OpenSearch_3.7'.
Emulator: 200 with DomainStatus.EngineVersion 'OpenSearch_3.9', and the ModifyingProperties entry at the asserted position is a DomainEndpointOptions entry ('{"CustomEndpointEnabled":false,"EnforceHTTPS":false,"TLSSecurityPolicy":"Policy-Min-TLS-1-2-2019-07"}') rather than the engine-version property - the list's membership/order differs from the recorded one.
Why: every later read of that domain reports an engine version the service does not support, so a client that branches on EngineVersion (plugin compatibility, upgrade eligibility, index API shape) branches on a release that does not exist, and a client scanning ModifyingProperties for the pending engine-version change never finds it.
Fix: the CreateDomain handler's default-EngineVersion selection (it must take the latest release from the corrected supported set) and the ModifyingProperties builder in the domain state that decides which properties are listed and in what order.
Traces: opensearch-tag-domain-lifecycle#setup#1.

Cause 4 of 4 - DeleteDomain's DomainStatus echoes the same wrong engine version (fixture `opensearch-tag-domain-lifecycle`, step `teardown#11`).
AWS: Smithy: DeleteDomain DELETE /2021-01-01/opensearch/domain/{DomainName}, output DomainStatus. The deleted domain's DomainStatus reports the version the domain actually ran - OpenSearch_3.7 in the recording.
Emulator: 200 with DomainStatus.EngineVersion 'OpenSearch_3.9'.
Why: the delete response is the last observation a client records for the resource; it disagrees with what AWS would report, and any audit or teardown assertion keyed on the domain's engine version fails.
Fix: same catalog/default as cause 3 - the stored domain version must come from the corrected supported set and be echoed unchanged on the delete read.
Traces: opensearch-tag-domain-lifecycle#teardown#11.

## Evidence
All four clusters are verdict=mismatch; three are 200 -> 200 content divergences and one is a 400 -> 400 message divergence, so none is masked by a transport or status failure.

Cause 1 - divergence_key service=es|GetCompatibleVersions|status=200->200, keys $.CompatibleVersions[5],[7],[11],[17]. e.g. $.CompatibleVersions[5]: missing (expected {'SourceVersion': 'OpenSearch_3.3', 'TargetVersions': ['OpenSearch_3.5','OpenSearch_3.7']}, got {'SourceVersion': 'Elasticsearch_6.2', 'TargetVersions': ['Elasticsearch_6.3','Elasticsearch_6.4','Elasticsearch_6.5','Elasticsearch_6.7','Elasticsearch_6.8']}); $.CompatibleVersions[17]: missing (expected {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1','OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7']}, got {'SourceVersion': 'OpenSearch_1.0', 'TargetVersions': ['OpenSearch_1.1','OpenSearch_1.2','OpenSearch_1.3']}).

Cause 2 - divergence_key service=es|ListInstanceTypeDetails|status=400->400, key $.message. Expected: 'Unsupported Version: OpenSearch_99.99, allowed Versions are: [OpenSearch_3.7, OpenSearch_3.5, OpenSearch_3.3, OpenSearch_3.1, OpenSearch_2.19, ... Elasticsearch_1.5]'. Got: 'Unsupported Version: OpenSearch_99.99, allowed Versions are: [OpenSearch_3.9, OpenSearch_3.7, OpenSearch_3.5, ... Elasticsearch_1.5]'. Fixed text and the echoed request version agree; the only divergence is the extra OpenSearch_3.9 at the head of the allowed set.

Cause 3 - divergence_key service=es|CreateDomain|status=200->200, keys $.DomainStatus.EngineVersion and $.DomainStatus.ModifyingProperties[23].PendingValue. $.DomainStatus.EngineVersion: value_mismatch (expected 'OpenSearch_3.7', got 'OpenSearch_3.9'); $.DomainStatus.ModifyingProperties[23].PendingValue: value_mismatch (expected 'OpenSearch_3.7', got '{"CustomEndpointEnabled":false,"EnforceHTTPS":false,"TLSSecurityPolicy":"Policy-Min-TLS-1-2-2019-07"}').

Cause 4 - divergence_key service=es|DeleteDomain|status=200->200, key $.DomainStatus.EngineVersion: value_mismatch (expected 'OpenSearch_3.7', got 'OpenSearch_3.9').

Note on values: the concrete version strings above are the recorded corpus' values and are quoted to show WHICH entries diverge. The requirement is that this surface's supported-version set, its newest-first ordering, its upgrade graph and the default applied to a version-less CreateDomain agree with the service's published catalog - not that these literal strings be hard-coded.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire corpus `simparity-wire-aws-v1`.
3. Cause 1: replay fixture `es-engine-version-and-instance-catalog` step `task#2` - GET /2021-01-01/opensearch/compatibleVersions answers 200 with Elasticsearch-era rows at the positions holding the recorded OpenSearch 3.x source rows.
4. Cause 2: replay fixture `es-engine-version-and-instance-catalog` step `task#6` - GET /2021-01-01/opensearch/instanceTypeDetails/OpenSearch_99.99 answers 400 whose allowed-version list names OpenSearch_3.9 ahead of OpenSearch_3.7.
5. Cause 3: replay fixture `opensearch-tag-domain-lifecycle` step `setup#1` - CreateDomain with no EngineVersion answers 200 with DomainStatus.EngineVersion 'OpenSearch_3.9' and a ModifyingProperties entry at the asserted position that is not the engine-version property.
6. Cause 4: replay fixture `opensearch-tag-domain-lifecycle` step `teardown#11` - DeleteDomain answers 200 with the same wrong DomainStatus.EngineVersion.
7. All four re-replay green only when the supported-version set drops the release this surface does not support, the upgrade graph matches the recorded rows and ordering, and the version-less CreateDomain default plus the DeleteDomain echo follow from that set.
