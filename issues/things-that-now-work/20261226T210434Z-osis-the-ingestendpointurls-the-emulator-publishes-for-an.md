Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: osis.ingest-endpoint-unsigned-post-rejected osis.native-protocol-http-ingest-round-trip
Issue-Shape-Id: com.amazonaws.osis#AmazonOpenSearchIngestionService
Issue-Key: osis.ingest-endpoint-unsigned-post-rejected|run#12|PublishedUrlRejected|url = ctx.endpoint_url(urls[0]) + _SOURCE_PATH
Issue-Key: osis.native-protocol-http-ingest-round-trip|run#12|PublishedUrlRejected|ingest_url = f"{ctx.endpoint_url(ingest_urls[0])}/ingest"
Issue-Finder-Service: com.amazonaws.osis#AmazonOpenSearchIngestionService
Issue-Trace-Services: com.amazonaws.osis#AmazonOpenSearchIngestionService
Issue-Commit: e75f91bfb230d525039873823556a32d99199d87

# osis: the IngestEndpointUrls the emulator publishes for an ACTIVE pipeline name a host the emulator does not serve, so no client can reach the ingest endpoint

> _Note: this issue was identified against the code base at commit `e75f91bfb230d525039873823556a32d99199d87`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPipeline

## Description
Cause 1 of 1: GetPipeline publishes an ingest endpoint host that the emulator itself never answers on, so the data-plane half of OpenSearch Ingestion is unreachable for every client that does what AWS tells it to do (read Pipeline.IngestEndpointUrls and POST to it). Failing check ids: osis.ingest-endpoint-unsigned-post-rejected, osis.native-protocol-http-ingest-round-trip.

AWS: Smithy model com.amazonaws.osis#Pipeline member IngestEndpointUrls -> IngestEndpointUrlsList, documented as "The ingestion endpoints for the pipeline, which you can send data to." Each entry is a bare host of the form <pipeline-name>-<id>.<region>.osis.<domain> (no scheme, no path), and in real AWS that host resolves and terminates TLS for the pipeline's HTTP source: a SigV4-signed POST to https://<that host><source path> is accepted (2xx) and an unsigned POST is refused with HTTP 401 and body "401 Unauthorized". Recorded behavior only for the status/body of the refusal (the model declares no data-plane operation); the control-plane shape of the value is the model's.

Emulator: GetPipeline on an ACTIVE pipeline returns an IngestEndpointUrls entry whose *shape* is right but whose *host* is not one of the emulator's own hosts, e.g. "sim2real-ing-<id>.us-west-2.osis.localhost" / "sim2real-osis-<id>.us-west-2.osis.localhost". The emulator serves only its own listener host/port; it registers no listener, alias or per-resource route for the per-pipeline host it just published. Any client that resolves and connects to the published value therefore never reaches the emulator at all, and the replay harness refuses the value with: "endpoint_url was given https://<pipeline-name>-<id>.<region>.osis.localhost:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". The names, ids and port in that text are per-run values; the fixed part is that the announced host is not an address the emulator is reached on.

Why: a client relying on AWS's behavior reads IngestEndpointUrls and sends its events there. Against this emulator that connection goes nowhere (name resolution/connect failure), so every ingest round trip is lost: no signed POST can succeed, no unsigned POST can be refused with the modelled 401, and nothing ever lands in the pipeline's configured sink. The entire ingestion data path of the service is untestable even though the control plane reports the pipeline ACTIVE.

Fix: belongs in the osis pipeline state/handler that computes Pipeline.IngestEndpointUrls (CreatePipeline/GetPipeline/ListPipelines projection) together with the emulator's host/route registration for per-resource listeners: when a pipeline becomes ACTIVE the published ingest host must be an address the emulator actually answers on (a per-resource route on the emulator's own host/port, or the per-pipeline host registered as one of the emulator's own hosts), and that route must serve the pipeline's HTTP source paths with SigV4 enforcement (2xx for a correctly signed POST, 401 with body "401 Unauthorized" for an unsigned one).

Traces: osis.ingest-endpoint-unsigned-post-rejected (asserts signed POST 200, unsigned POST 401 "401 Unauthorized", and exactly the two signed events in the S3 sink); osis.native-protocol-http-ingest-round-trip (asserts a SigV4 POST to the published URL + "/ingest" answers 2xx and the marker reaches the S3 sink). Both fail at ctx.endpoint_url(IngestEndpointUrls[0]) before any request is sent, so the refusal is the published value's, not the request's.

## Evidence
Expected (AWS): GetPipeline(PipelineName=<name>)["Pipeline"]["IngestEndpointUrls"] == ["<pipeline-name>-<id>.<region>.osis.<domain>"], a host that resolves to the service and serves the pipeline's HTTP source; POST https://<host>/events signed with SigV4 -> 200; the same POST unsigned -> HTTP 401 with body "401 Unauthorized"; the signed payloads appear in the pipeline's S3 sink.

Actual (emulator): IngestEndpointUrls[0] is "sim2real-ing-3a8ff8ada3f9-0361c68d99.us-west-2.osis.localhost:41349" / "sim2real-osis-3ef11adf09ad-acfdfd3237.us-west-2.osis.localhost:35255" (per-run names/ports) — a host the emulator does not serve. Resolving it reaches nothing, and the harness rejects it:
  simparity.published.PublishedUrlRejected: endpoint_url was given https://sim2real-ing-3a8ff8ada3f9-0361c68d99.us-west-2.osis.localhost:41349 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:41349/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
No signed POST, no unsigned-POST 401 and no sink delivery are ever observed, because the data plane is not reachable.

## Steps to Reproduce
1. CreatePipeline with MinUnits=1, MaxUnits=1 and a Data Prepper config whose source is http and whose sink is an S3 bucket written with a pipeline role; wait until GetPipeline reports Status=ACTIVE.
2. Read Pipeline.IngestEndpointUrls from GetPipeline — one bare host of the form <pipeline-name>-<id>.<region>.osis.<domain> is returned.
3. Resolve/connect to https://<that host>/events (or /ingest): the host is not an address the emulator serves, so the connection never reaches the emulator (the replay harness raises PublishedUrlRejected for the same reason).
4. Consequently neither of the two modelled data-plane behaviors can be observed: a SigV4-signed POST answering 2xx with the event landing in the S3 sink, and an unsigned POST answering 401 with body "401 Unauthorized".
