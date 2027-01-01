Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: osis.native-protocol-http-ingest-round-trip osis.ingest-endpoint-unsigned-post-rejected
Issue-Shape-Id: com.amazonaws.osis#AmazonOpenSearchIngestionService
Issue-Key: osis.native-protocol-http-ingest-round-trip|run#12|PublishedUrlRejected|ingest_url = f"{ctx.endpoint_url(ingest_urls[0])}/ingest"
Issue-Key: osis.ingest-endpoint-unsigned-post-rejected|run#12|PublishedUrlRejected|url = ctx.endpoint_url(urls[0]) + _SOURCE_PATH
Issue-Finder-Service: com.amazonaws.osis#AmazonOpenSearchIngestionService
Issue-Trace-Services: com.amazonaws.osis#AmazonOpenSearchIngestionService
Issue-Commit: a4c631f1809749ceb0bf689232882f75caf78b99

# REOPENS osis IngestEndpointUrls: the published ingest host (<pipeline>-<id>.<region>.osis.localhost) is still not an address the emulator serves, so neither the native-protocol ingest round trip nor the unsigned-POST refusal can be reached

> _Note: this issue was identified against the code base at commit `a4c631f1809749ceb0bf689232882f75caf78b99`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPipeline

## Description
REOPENS 20261226T210434Z-osis-the-ingestendpointurls-the-emulator-publishes-for-an.md: its fix left the call refused. (See also the open issue 20261231T192309Z-iam-osis-s3-reopens-osis-ingestendpointurls-the-published-ingest-host-pipeline.md, which carries only the iam__osis__s3 check's replay key; the two osis-only checks below are not covered by it and are filed here.)

Cause 1 of 1: Pipeline$IngestEndpointUrls is published as a per-pipeline DNS host the emulator never answers on, so every client that does what AWS documents (read IngestEndpointUrls, POST records to it) cannot reach the pipeline's HTTP source at all. Both the authenticated ingest round trip and the unauthenticated-POST refusal are therefore ungraded. Failing check ids: osis.native-protocol-http-ingest-round-trip, osis.ingest-endpoint-unsigned-post-rejected.

AWS: Smithy (com.amazonaws.osis#AmazonOpenSearchIngestionService, restJson1) models Pipeline$IngestEndpointUrls -> IngestEndpointUrlsList, documented "The ingestion endpoints for the pipeline, which you can send data to."; CreatePipeline, GetPipeline and ListPipelines all report it. Each entry is a bare host of the form <pipeline-name>-<id>.<region>.osis.<domain> — the fixed text is the dot separators and the literal `osis` label; the variable parts are the pipeline name taken from the CreatePipeline request, the id the service mints, the Region and the service's endpoint domain. In real AWS that host RESOLVES and terminates TLS for the pipeline's Data Prepper http source: a SigV4-signed POST from a principal holding osis:Ingest to https://<host><source path> is accepted (2xx) and the records flow to the configured sink, while a POST carrying NO SigV4 signature at all is refused by the data plane (recorded behavior only for the data-plane status/code — the model declares no data-plane operation; the recordings show the unsigned POST refused rather than accepted, and nothing landing in the sink).

Emulator: GetPipeline/CreatePipeline on an ACTIVE pipeline return one IngestEndpointUrls entry whose SHAPE is right but whose HOST is not one of the emulator's own hosts — in these replays `https://sim2real-osis-<id>-<id>.us-west-2.osis.localhost:<port>` and `https://sim2real-ing-<id>-<id>.us-west-2.osis.localhost:<port>` (the pipeline name, ids and port are per-run values; the invariant defect is that the announced host is not an address the emulator is reached on). No listener, alias or per-resource route is registered for that host, so a client that resolves and connects to it never reaches the emulator. Both replays stop before any request is sent with `simparity.published.PublishedUrlRejected: endpoint_url was given https://<pipeline>-<id>.<region>.osis.localhost:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. This is the same published-value refusal already recorded and marked fixed by 20261226T210434Z-osis-the-ingestendpointurls-the-emulator-publishes-for-an.md, 20261213T160601Z-osis-pipeline-ingestendpointurls-publishes-an-unresolvable-pipeline-id.md and 20261202T111057Z-osis-pipeline-ingestendpointurls-publishes-a-synthetic-aws-style.md.

Why: a client relying on AWS's behavior reads IngestEndpointUrls and sends its events there. Against this emulator the connection goes nowhere (name resolution / connect failure) while the control plane keeps reporting the pipeline ACTIVE, so the entire ingestion data path is unreachable: no record can be ingested through the native http protocol and reach the sink, and no unsigned request can be refused. Every downstream ingest behavior (authentication, authorization, record routing to the sink) is unobservable.

Fix: the ingest-endpoint resolution in this service's state (the module that computes the published value CreatePipeline stores and GetPipeline/ListPipelines answer from) together with the emulator's host/route registration for per-resource listeners — the published host must be an address the emulator actually answers on (a per-resource route on the emulator's own host/port, or the pipeline-named host registered as one of the emulator's own hosts), and that route must serve the pipeline's configured http source path, accept a correctly SigV4-signed POST and refuse an unsigned one.

Traces: osis.native-protocol-http-ingest-round-trip (POSTs signed records to the published ingest URL and asserts they appear in the pipeline's sink) and osis.ingest-endpoint-unsigned-post-rejected (asserts an unsigned POST to the published ingest URL is refused and nothing reaches the sink); both fail inside ctx.endpoint_route(IngestEndpointUrls[0]) before any request is sent, so the refusal is the published value's, not the request's.

## Evidence
Check osis.native-protocol-http-ingest-round-trip, verdict mismatch:

  File "context.py", line 740, in endpoint_route
    return self._published_target(url, "endpoint_url"), {}
  File "context.py", line 756, in _published_target
    raise PublishedUrlRejected(f"{message}: {problem[1]}", problem[0], value_class(value))
  simparity.published.PublishedUrlRejected: endpoint_url was given https://sim2real-osis-85bf01965b85-9f754792b3.us-west-2.osis.localhost:33277 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:36703/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

Check osis.ingest-endpoint-unsigned-post-rejected, verdict mismatch — identical refusal:

  simparity.published.PublishedUrlRejected: endpoint_url was given https://sim2real-ing-c22ccd18c3c4-016b4748ae.us-west-2.osis.localhost:35043 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:46465/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

Expected (AWS): Pipeline.IngestEndpointUrls[0] is a host that resolves to the service and serves the pipeline's http source path, so https://<host>/events can be POSTed to — a correctly SigV4-signed POST is accepted and its records reach the pipeline's sink, and an unsigned POST is refused with nothing reaching the sink.
Actual (emulator): IngestEndpointUrls[0] is `<pipeline-name>-<id>.us-west-2.osis.localhost:<port>` — a host the emulator does not serve (names, ids and ports are per-run values; the invariant defect is the unserved host). No POST is ever sent on either check, so both the ingest round trip and the unsigned-POST refusal are ungraded.

Prior filings of the identical published-value refusal, all marked fixed: 20261226T210434Z-osis-the-ingestendpointurls-the-emulator-publishes-for-an.md, 20261213T160601Z-osis-pipeline-ingestendpointurls-publishes-an-unresolvable-pipeline-id.md, 20261202T111057Z-osis-pipeline-ingestendpointurls-publishes-a-synthetic-aws-style.md.

## Steps to Reproduce
1. CreatePipeline with MinUnits=1, MaxUnits=1 and a Data Prepper configuration whose source is `http` (path /events) and whose sink is an S3 bucket written with a pipeline role; poll GetPipeline until Status=ACTIVE.
2. Read Pipeline.IngestEndpointUrls from GetPipeline (or from the CreatePipeline response): a single entry shaped <pipeline-name>-<id>.<region>.osis.localhost(:<port>).
3. Resolve/connect to https://<that host>/events — the host is not an address the emulator serves, so the connection never reaches the emulator (the replay harness raises PublishedUrlRejected for exactly that reason).
4. Consequently neither graded behavior can be observed: (a) a correctly SigV4-signed POST of newline-delimited records must be accepted and the records must appear in the pipeline's S3 sink; (b) a POST with no SigV4 signature must be refused and must leave the sink empty.
5. Equivalently: replay behavioral checks osis.native-protocol-http-ingest-round-trip and osis.ingest-endpoint-unsigned-post-rejected.
