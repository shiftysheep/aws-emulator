Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: osis.ingest-endpoint-unsigned-post-rejected
Issue-Shape-Id: com.amazonaws.osis#AmazonOpenSearchIngestionService
Issue-Key: osis.ingest-endpoint-unsigned-post-rejected|run#11|AssertionError|assert re.fullmatch(host_shape, urls[0]), (
Issue-Finder-Service: com.amazonaws.osis#AmazonOpenSearchIngestionService
Issue-Trace-Services: com.amazonaws.osis#AmazonOpenSearchIngestionService
Issue-Commit: fef8c29a0beb6c121bf807305632a7eddc3929d2

# osis GetPipeline/CreatePipeline publish a bare loopback host:port in IngestEndpointUrls instead of a <pipeline-name>-<id>.<region>.osis.<zone> ingest host

> _Note: this issue was identified against the code base at commit `fef8c29a0beb6c121bf807305632a7eddc3929d2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPipeline

## Description
Cause 1 of 1: Pipeline$IngestEndpointUrls carries the raw authority of the per-pipeline ingest socket (a bare IP literal with a port) instead of a host named after the pipeline. Failing check: osis.ingest-endpoint-unsigned-post-rejected.

AWS: Smithy (com.amazonaws.osis) — Pipeline$IngestEndpointUrls -> IngestEndpointUrlsList, documented as "The ingestion endpoints for the pipeline, which you can send data to"; the model puts no pattern on the member, so the FORM is recorded/documented behavior only: OpenSearch Ingestion publishes one ingestion endpoint per public pipeline as a host of the form <pipeline-name>-<unique-id>.<region>.osis.<domain> (e.g. the AWS zone suffix in a real account), i.e. three labels — the pipeline's own name plus a minted id, the Region, and the literal service label `osis` — followed by the zone, with an optional port. The fixed text is the `osis` label and the separating dots; the variable parts are the pipeline name from the request, the id minted for the pipeline, the Region the pipeline lives in, and the zone the endpoint is served in. Per-run values (the concrete id, the zone, the port) are not part of the requirement — the LABEL STRUCTURE is.

Emulator: GetPipeline(PipelineName=<name>) on a pipeline the emulator itself reported ACTIVE returns IngestEndpointUrls = ['127.0.0.1:43379'] — a bare interface literal and port carrying no pipeline label, no Region label and no `osis` label at all. The emulator ALREADY mints the correct form and keeps it beside the published value (state/ingest_endpoint.rs: `ingest_endpoint_host` formats "{dns_label(pipeline_name)}-{endpoint_id(arn)}.{region}.{ARN_SERVICE}.{zone}" and `IngestEndpoint::host` stores it, and `addresses_endpoint` already answers requests carrying that host), but `ingest_endpoint` publishes the socket authority verbatim whenever a socket was opened and only falls back to the pipeline-named host (via `dialable_endpoint`, which appends the served port) when no socket could be opened. So the correct, dialable value is computed and then discarded in the normal path.

Why: a client that relies on AWS's behavior reads this member and (a) derives the pipeline/Region from the host, (b) writes it as the `Host` header and SigV4 `host` signed header when POSTing records to the pipeline's Data Prepper http source, and (c) distinguishes one pipeline's endpoint from another's by name. Against the emulator every pipeline's published endpoint is the same loopback host differing only by port, so name-based routing, host-based signing and any assertion on the published endpoint's shape break. Concretely, the data-plane check cannot even reach its subject: it stops at the published URL and never exercises the pipeline's ingest authentication (signed POST accepted 200 / unsigned POST refused 401 with body "401 Unauthorized" / refused event never delivered to the S3 sink), so that whole behavior is currently ungraded behind this one member.

Fix: the ingestion-endpoint derivation in the osis service state — publish the pipeline-named host with the ingest socket's port (host_port_authority(IngestEndpoint::host, socket port)) rather than the socket's bare authority, keeping the value dialable (the announced-endpoint record and the loopback zone already make that host resolvable inside the emulator, and `addresses_published_socket` / `addresses_endpoint` already accept a request that arrives with it). CreatePipeline resolves the value once and stores it, so the same change fixes CreatePipeline, GetPipeline and ListPipelines together.

Traces: osis.ingest-endpoint-unsigned-post-rejected — assertion "published ingest URL is not a bare <pipeline-name>-<id>.us-west-2.osis host: '127.0.0.1:43379'".

No open issue covers this: the open osis issues are the ValidatePipeline stub (20261021T234042Z-osis-validatepipeline-stub.md) and the ListPipelineBlueprints catalog (20261123T050102Z-osis-listpipelineblueprints-serves-a-10-entry-blueprint-catalog.md); neither touches IngestEndpointUrls.

## Evidence
Check osis.ingest-endpoint-unsigned-post-rejected, [mismatch]:

  File "check_osis_ingest_endpoint_unsigned_post_rejected.py", line 265, in run
    assert re.fullmatch(host_shape, urls[0]), (
  AssertionError: published ingest URL is not a bare <pipeline-name>-<id>.us-west-2.osis host: '127.0.0.1:43379'

Expected (AWS): GetPipeline(...)['Pipeline']['IngestEndpointUrls'] == [one entry matching <pipeline-name>-<id>.<region>.osis.<zone>[:port]], i.e. the pipeline's name as the leading DNS label, then the Region label, then the literal `osis` label, then the zone.
Actual (emulator): ['127.0.0.1:43379'] — a bare interface literal plus port; no pipeline label, no Region label, no `osis` label.

The emulator holds the correct value already: services/service-com-amazonaws-osis-amazonopensearchingestionservice/src/state/ingest_endpoint.rs lines 208-219 (`ingest_endpoint_host` -> "{name}-{id}.{region}.osis.{zone}") and lines 128-135, where `ingest_endpoint` sets `published` to the socket authority (`socket.map_or_else(|| dialable_endpoint(&host, authority), ToString::to_string)`) and keeps the correct host only in `IngestEndpoint::host`. CreatePipeline stores that published list at services/service-com-amazonaws-osis-amazonopensearchingestionservice/src/ops/create_pipeline.rs lines 326-336, so GetPipeline/ListPipelines report it unchanged.

Because the check stops here, these downstream assertions of the same check were never exercised: signed POST -> 200; unsigned POST -> 401 with body exactly "401 Unauthorized"; the refused event must never appear in the S3 sink while both signed events do.

## Steps to Reproduce
1. Boot the emulator and point an osis client at it.
2. CreatePipeline(PipelineName="sim2real-ing-<suffix>", MinUnits=1, MaxUnits=1, PipelineConfigurationBody=<Data Prepper config with an http source at /events and an s3 sink>) — no VpcOptions, so the pipeline is public.
3. Poll GetPipeline(PipelineName=<name>) until Pipeline.Status == "ACTIVE".
4. Read Pipeline.IngestEndpointUrls. Observed: a single entry '127.0.0.1:<port>'. Expected: a single entry whose host is <pipeline-name>-<id>.<region>.osis.<zone> (optionally with a port).
5. Equivalently, inspect the CreatePipeline response's Pipeline.IngestEndpointUrls and a ListPipelines entry: all three report the same bare loopback authority.
