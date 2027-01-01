Issue-Source: trace-sweep-divergence
Issue-Trace: pricing-get-price-list-file-url-file-format-length-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pricing-get-price-list-file-url-file-format-length-bounds
Issue-Shape-Id: com.amazonaws.pricing#AWSPriceListService
Issue-Key: pricing|GetPriceListFileUrl|2xx->2xx|$.Url
Issue-Finder-Service: com.amazonaws.pricing#AWSPriceListService
Issue-Trace-Services: com.amazonaws.pricing#AWSPriceListService
Issue-Commit: 502bacdc934af7f5370a146e983e65d041ef9f0d

# GetPriceListFileUrl announces a Url rooted at an address the call was not served on

> _Note: this issue was identified against the code base at commit `502bacdc934af7f5370a146e983e65d041ef9f0d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPriceListFileUrl

## Description
GetPriceListFileUrl answers HTTP 200, but the one value its response carries — the download URL — is rooted at an authority this emulator did not serve the call on, so the URL does not lead back to the endpoint the caller is already talking to. 1 cause is filed here; it is on service `pricing` and must be closed before this issue is submitted.

Cause 1 of 1: the announced Url names a port other than the one the request reached (fixture pricing-get-price-list-file-url-file-format-length-bounds, step task#2).
  AWS: GetPriceListFileUrl takes `PriceListArn` (required, @length 18..2048, @pattern ^arn:[A-Za-z0-9][-.A-Za-z0-9]{0,62}:pricing:::price-list/[A-Za-z0-9+_/.-]{1,1023}$) and `FileFormat` (required, @length 1..255) and returns `GetPriceListFileUrlResponse$Url` (String), documented as "The URL to download your Price List file from. This URL is based on the PriceListArn and FileFormat that you retrieve from the ListPriceLists response" (Smithy: services/service-com-amazonaws-pricing-awspricelistservice/smithy-model/com-amazonaws-pricing-awspricelistservice.json, GetPriceListFileUrl; errors AccessDeniedException 401, InvalidParameterException 400, NotFoundException 400, ResourceNotFoundException 404, ThrottlingException 429, InternalErrorException 500). The model constrains no part of the URL, so for the URL's authority this is recorded behavior only: the recording answers status 200, no error code, no message, with a Url whose PATH is the published offer-file path for the resolved (ARN, format) pair — /offers/<fileFormatVersion>/<partition>/<serviceCode>/<publishedVersionStamp>/<regionCode>/index.<fileFormat> — under an authority the caller that received it can actually fetch the file at. The requirement is that pairing: the caller that asked for the URL is the caller that fetches it, so the announced scheme+host+port must be the endpoint the call arrived on. The recorded host is environment-specific and the fixture does not assert it literally (expected is reported as '<shaped-not-asserted>'); a particular host, port or version stamp from one run is not part of the requirement.
  Emulator: returns 200 with `Url` = "https://127.0.0.1:45373/offers/v1.0/aws/AmazonEC2/20240523210716/af-south-1/index.json". The PATH is the published offer-file path, but the AUTHORITY (127.0.0.1:45373) is not the address this step was served on: the replay reached the emulator on its data listener, which the run reports as ":45831 data listener accepts" (emulator_detail "/__admin/health answered 200 and the :45831 data listener accepts"). Replay verdict `mismatch`, divergence key `service=pricing|GetPriceListFileUrl|status=200->200|keys=$.Url`, detail `$.Url: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:45373/offers/v1.0/aws/AmazonEC2/20240523210716/af-south-1/index.json')`. Status, error code and message do not diverge — only the announced authority does.
  Why: a client that does what this operation exists for — take the returned Url and GET the price-list file — dials a port the request was not served on and never reaches the offer-file tree this service claims (crate::service::price_list_file), so the bulk download fails after a successful 200 control-plane call. The failure is silent at the API layer: the response shape is right and the path is right, so the client only discovers it at fetch time, against an address the service itself handed it.
  Fix: the GetPriceListFileUrl handler's announcement of the file base URL — crate::state::announced_file_base_url as called from the handler, and the shared addressing chain it delegates to (service_common::data_plane_addressing::announced_emulator_base: forwarded endpoint, else forwarded port on a served base, else the endpoint the request stated about itself, else the dialled port, else the base this process reports for itself). The announced authority must be the endpoint the request was actually served on rather than an address of the serving process's own choosing; Hypothesis: the base this process reports for itself (the served_base behind ctx.endpoint()) names a listener other than the data listener the request arrived on, so the last leg of that chain publishes an unreachable port. The stored path side is correct and needs no change.
  Traces: pricing-get-price-list-file-url-file-format-length-bounds#task#2.

No open issue covers this operation: the only open Price List API issue, 20261228T233248Z-pricing-getproducts-serves-a-page-whose-first-offer.md, is about GetProducts page composition and token minting, and the other open `pricing`-matching issues belong to bcm-pricing-calculator, pricing-plan-manager, billingconductor, geo-places and geo-routes. This cluster was reported with an EMPTY stub_path and an EMPTY owned_by, so nothing has it filed already.

## Evidence
Replay of trace set simparity-wire-aws-v1: 22 fixtures replayed, 84 steps, 77 passed, 6 mismatched, 1 blocked, score 91.7%, emulator_up=true ("/__admin/health answered 200 and the :45831 data listener accepts"), bootstrap_signal=false, divergence_count=3.

This divergence: service=pricing, operation=GetPriceListFileUrl, verdict=mismatch, expected_status=200, actual_status=200, fixture_id=pricing-get-price-list-file-url-file-format-length-bounds, step_key=task#2, affected_count=1, stub_path="", owned_by=[].
divergence_key: service=pricing|GetPriceListFileUrl|status=200->200|keys=$.Url
detail: $.Url: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:45373/offers/v1.0/aws/AmazonEC2/20240523210716/af-south-1/index.json')

Expected: a 200 whose Url is the published offer-file path for the resolved (PriceListArn, FileFormat) pair under an authority the caller can fetch the file at — i.e. the endpoint the call arrived on. The recorded authority itself is not asserted (the fixture reports it as a shaped, non-asserted value), so the host/port literals are not the requirement.
Actual: a 200 whose Url carries the correct path (/offers/v1.0/aws/AmazonEC2/20240523210716/af-south-1/index.json) under authority 127.0.0.1:45373, while the step itself was served on the :45831 data listener reported by the run.

Corroborating checkout reading (component pointers, not requirements): the URL is composed in services/service-com-amazonaws-pricing-awspricelistservice/src/ops/get_price_list_file_url.rs lines 216-220 as `format!("{base_url}{file_path}")` over `crate::state::announced_file_base_url(ctx.parts(), ctx.endpoint().as_str())`; that function (services/service-com-amazonaws-pricing-awspricelistservice/src/state.rs lines ~713-734) delegates wholly to services/common/src/data_plane_addressing.rs `announced_emulator_base` (lines ~1593-1602) over `announced_authority_over` (lines ~1552-1564), whose final legs fall back to `served_endpoint_authority(served_base)` (lines ~734-740) — the address this process reports for ITSELF. The path half comes from the stored `PriceListRecord::file_paths` via `path_for_format` (state.rs lines ~575-580) and matches.

## Steps to Reproduce
1. git_clone the project and boot the emulator built from that checkout.
2. Replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
3. Fixture pricing-get-price-list-file-url-file-format-length-bounds, step task#2 — a GetPriceListFileUrl call for a price-list ARN the catalog publishes, in a format it is published in (the AmazonEC2 af-south-1 list, json).
4. Compare the response's Url with the address the call was served on: the response is 200 and the path is the published offer-file path, but the scheme+host+port it is rooted at (https://127.0.0.1:45373) is not the endpoint the replay reached the emulator at (the :45831 data listener the run reports as accepting).
5. Follow the returned Url: it addresses a socket the request was not served on, so the price-list file the operation exists to hand out cannot be downloaded. The step reports verdict=mismatch with expected_status=200 and actual_status=200.
