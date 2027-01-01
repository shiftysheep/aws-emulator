Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: osis.ingest-endpoint-unsigned-post-rejected
Issue-Shape-Id: com.amazonaws.osis#AmazonOpenSearchIngestionService
Issue-Key: osis.ingest-endpoint-unsigned-post-rejected|run#11|AssertionError|assert re.fullmatch(host_shape, urls[0]), (
Issue-Finder-Service: com.amazonaws.osis#AmazonOpenSearchIngestionService
Issue-Trace-Services: com.amazonaws.osis#AmazonOpenSearchIngestionService
Issue-Commit: 11c58e629d6b9aaa0694c44fadd86ae731c6d4a4

# osis GetPipeline publishes a raw loopback host:port in Pipeline$IngestEndpointUrls instead of a <pipeline-name>-<id>.<region>.osis.<domain> ingestion endpoint

> _Note: this issue was identified against the code base at commit `11c58e629d6b9aaa0694c44fadd86ae731c6d4a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPipeline

## Description
Cause 1 of 1: Pipeline$IngestEndpointUrls carries an address that is not of the form an OpenSearch Ingestion ingestion endpoint takes, so a client cannot read the pipeline's published ingestion endpoint back from the API. Failing check: osis.ingest-endpoint-unsigned-post-rejected.

AWS: Smithy (com.amazonaws.osis, restJson1, sdkId OSIS) models Pipeline$IngestEndpointUrls as "The ingestion endpoints for the pipeline, which you can send data to"; CreatePipeline/GetPipeline/ListPipelines all report it. The published value is a BARE HOST naming the pipeline, the Region and this service: `<pipeline-name>-<id>.<region>.osis.<domain>` — fixed text is the separating dots and the literal `osis` label; the variable parts are the pipeline name from the request, the id the service mints for the endpoint, the Region the pipeline lives in, and the service's endpoint domain. A client appends the Data Prepper `http` source path (here `/events`) to it and POSTs SigV4-signed records there. Recorded behavior only for the exact domain suffix; the name/region/`osis` structure is what the check and the emulator's own `ingest_endpoint_host` doc both state.

Emulator: the pipeline reaches ACTIVE, and GetPipeline returns exactly one IngestEndpointUrls entry, but its value is the raw address of the per-pipeline socket the emulator opened — `'127.0.0.1:40793'` in this replay: a bare interface host and port, with no pipeline-name label, no Region label and no `osis` label at all. The emulator DOES compute the correct form (`crate::state::ingest_endpoint_host`, `<pipeline-name>-<id>.<region>.osis.<zone>`) but deliberately keeps it beside the record and publishes the socket authority instead (`ingest_endpoint()` returns `published = socket.to_string()` when a socket was opened). Because the published value is not an ingestion-endpoint host, the check stops at that assertion and the whole downstream behavior it grades — the signed POST being accepted (200), the unsigned POST being refused 401 with body `401 Unauthorized`, and the refused event never reaching the S3 sink — is never exercised at all, so the ingest endpoint's authentication behavior is entirely ungraded.

Why: a client that reads IngestEndpointUrls to learn where to send records gets a value it cannot treat as an AWS ingestion endpoint. Anything that derives the pipeline or Region from the host, matches the documented endpoint form, pins a hostname for TLS/SNI or SigV4 (the signature is computed over the host), or stores the endpoint in configuration gets a loopback socket address instead — a value that is environment-specific and carries none of the identity AWS's endpoint carries. Note the assertion accepts an explicit port suffix (`...osis.<domain>(:<port>)`) and the harness resolves the published host back to the emulator, so reachability does NOT require publishing a bare interface address: the pipeline-named host (optionally with the socket's port) is both reachable and faithful.

Fix: the ingestion-endpoint resolution in this service's state — `ingest_endpoint()` in services/service-com-amazonaws-osis-amazonopensearchingestionservice/src/state/ingest_endpoint.rs, whose result CreatePipeline stores into `StoredPipeline.ingest_endpoint_urls` and every reporter (GetPipeline, ListPipelines, CreatePipeline) answers from. The published member must carry the pipeline-named host form the module already builds, with the port the pipeline's socket was opened on appended where one is needed to reach it, rather than the socket authority alone; the host-style addressing the ingest plane already resolves (`addresses_endpoint`) is what serves it.

Traces: osis.ingest-endpoint-unsigned-post-rejected.

## Evidence
Check osis.ingest-endpoint-unsigned-post-rejected, verdict mismatch, at check_osis_ingest_endpoint_unsigned_post_rejected.py line 265:

  urls = osis.get_pipeline(PipelineName=name)['Pipeline'].get('IngestEndpointUrls') or []
  host_shape = rf"{re.escape(name)}-[a-z0-9]+\.{re.escape(ctx.region)}\.osis\.[a-z0-9.-]+(:\d+)?"
  assert re.fullmatch(host_shape, urls[0])

  AssertionError: published ingest URL is not a bare <pipeline-name>-<id>.us-west-2.osis host: '127.0.0.1:40793'

Expected (AWS): one entry shaped `<pipeline-name>-<id>.<region>.osis.<domain>` — the pipeline name from the CreatePipeline request, a minted id label, the Region, the literal `osis` label, then the endpoint domain (a trailing `:<port>` is tolerated by the harness).
Actual (emulator): one entry `127.0.0.1:<port>` (`'127.0.0.1:40793'` in this run; the host and port are per-run values, the DEFECT is that the value is an interface address rather than a pipeline-named ingestion-endpoint host).

Source: services/service-com-amazonaws-osis-amazonopensearchingestionservice/src/state/ingest_endpoint.rs lines 121-135 — `let published = match (socket, authority.as_deref()) { (Some(socket), _) => socket.to_string(), ... }` — while lines 193-204 (`ingest_endpoint_host`) build the correct `<pipeline-name>-<id>.<region>.osis.<zone>` form and store it only as the unpublished `IngestEndpoint.host`. CreatePipeline wires it at services/service-com-amazonaws-osis-amazonopensearchingestionservice/src/ops/create_pipeline.rs lines 331-341 (`ingest_endpoint_urls: endpoint.published.clone()`).

Consequence in the same check: because the assertion fires first, the signed POST (expect 200), the unsigned POST (expect 401 with body `401 Unauthorized`) and the sink-contents assertion are never reached, so the emulator's ingest-endpoint authentication is not graded by this replay at all.

## Steps to Reproduce
1. Create an OSIS pipeline with a public (non-VPC) Data Prepper `http` source and an S3 sink:
   osis create-pipeline --pipeline-name <name> --min-units 1 --max-units 1 --pipeline-configuration-body '<config with an http source at /events and an s3 sink>'
2. Poll until GetPipeline reports Status ACTIVE.
3. osis get-pipeline --pipeline-name <name> and read Pipeline.IngestEndpointUrls.
4. Observe the single entry is a bare interface address `127.0.0.1:<port>`; expected a host matching `<name>-[a-z0-9]+\.<region>\.osis\.[a-z0-9.-]+(:\d+)?`.
5. Equivalently: replay behavioral check osis.ingest-endpoint-unsigned-post-rejected.
