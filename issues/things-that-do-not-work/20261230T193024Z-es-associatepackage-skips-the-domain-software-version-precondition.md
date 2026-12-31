Issue-Source: trace-sweep-divergence
Issue-Trace: es-associate-package-domain-name-length-bounds
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-associate-package-domain-name-length-bounds
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es|AssociatePackage|4xx->4xx|$.message
Issue-Related: 20261230T025437Z-es-domain-precondition-refusals-serve-generic-lookup-and.md
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: 669d4c5bd84e19e3ab9f93624a01c89a48068c9d

# es AssociatePackage skips the domain software-version precondition and answers an unmodeled 404 not-found

> _Note: this issue was identified against the code base at commit `669d4c5bd84e19e3ab9f93624a01c89a48068c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociatePackage

## Description
One cause (Cause 1 of 1): AssociatePackage refuses an association request for a syntactically legal, existing-but-ineligible domain with the emulator's own domain-lookup miss instead of the service's domain-level precondition refusal (fixture `es-associate-package-domain-name-length-bounds`, step `task#7`; the cluster also covers `task#8`).

AWS: Smithy (services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json): AssociatePackage POST /2015-01-01/packages/associate/{PackageID}/{DomainName}, success code 200; input DomainName is an @httpLabel with @length min 3 max 28 and @pattern ^[a-z][a-z0-9\-]+$; modeled errors are AccessDeniedException(403), BaseException(httpError 400, defaulted), ConflictException(409), InternalException(500), ResourceNotFoundException(409) and ValidationException(400) — NO modeled error of this operation binds to HTTP 404. For a domain name that satisfies those constraints but is not an associable domain, the recording answers HTTP 400 with the message "The domain is not on the latest software version. Upgrade the domain to start using this feature. " — that sentence is entirely FIXED text (including its trailing space); it interpolates no variable part at all: no domain name, no package id, no version. Recorded behavior only for which precondition AWS evaluates first; the model supplies the status and error-class bindings.

Emulator: HTTP 404 with header x-amzn-errortype 'ResourceNotFoundException' and body message 'Domain not found: ze3' — fixed text 'Domain not found: ' plus one variable part, the requested domain name taken from the URI label (the recorded run used 'ze3'; the value is per-run and is not part of the requirement). Two things diverge at once: the refusal REASON (a bare domain-lookup miss rather than the service's software-version/feature-eligibility precondition) and the STATUS CLASS (404, which matches no modeled binding for this operation — ResourceNotFoundException is bound to @httpError 409 in this model).

Why: a client branches on status and error code. Against AWS it gets a 400 whose message tells it the domain must be upgraded before packages can be associated, and it upgrades the domain and retries. Against the emulator it gets a 404 asserting the domain does not exist, so it creates or re-creates a domain that is already present, or treats the association as permanently impossible. A client that only handles the modeled 409 ResourceNotFoundException does not recognise a 404 for this operation at all and reports it as a transport/routing failure.

Fix: the AssociatePackage handler's precondition chain — run the domain software-version/eligibility check and have it produce AWS's fixed 400 sentence, and reserve the modeled ResourceNotFoundException (served at its modeled status, not a hand-rolled 404) for a domain id that genuinely does not resolve.

Traces: es-associate-package-domain-name-length-bounds#task#7 (cluster also covers task#8).

Related but NOT covering (named for the fixer, not a duplicate): the open issue `20261230T025437Z-es-domain-precondition-refusals-serve-generic-lookup-and.md` describes a bundle whose first cause reads on the same operation, but this replay reports this cluster with owned_by [] — its replay key no longer covers the current divergence key `service=es|AssociatePackage|status=400->404|keys=$.message,$headers.x-amzn-errortype,status` (that issue's keys omit $.message), so the failure is unowned and is filed here. Also open on this service: `20261230T025437Z-es-createpackage-mints-a-packageid-of-the-wrong.md` and `20261230T103358Z-es-package-catalog-plane-regressed-truncated-describepackages-list.md`, which own the CreatePackage, DescribePackages and GetPackageVersionHistory clusters of this same replay and cover neither this status nor this message.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout (trace_set_id simparity-wire-aws-v1, emulator_up true, bootstrap_signal false, /__admin/health answered 200 and the :45679 data listener accepts; 45 fixtures replayed, 381 steps, score 58.5%).

Cluster: divergence_key `service=es|AssociatePackage|status=400->404|keys=$.message,$headers.x-amzn-errortype,status`, verdict mismatch, expected_status 400, actual_status 404, fixture_id `es-associate-package-domain-name-length-bounds`, step_key `task#7`, affected_count 2 (affected: es-associate-package-domain-name-length-bounds#task#7, es-associate-package-domain-name-length-bounds#task#8), stub_path "", owned_by [].

detail, verbatim:
  status: expected 400, got 404
  $.message: value_mismatch (expected 'The domain is not on the latest software version. Upgrade the domain to start using this feature. ', got 'Domain not found: ze3')
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')

Expected (AWS): HTTP 400; message = the fixed sentence "The domain is not on the latest software version. Upgrade the domain to start using this feature. " (trailing space included, no interpolated values).
Actual (emulator): HTTP 404; x-amzn-errortype 'ResourceNotFoundException'; message = 'Domain not found: ' + the request's DomainName label.

Model consulted: AssociatePackage (input DomainName @length 3..28, @pattern ^[a-z][a-z0-9\-]+$; errors AccessDeniedException 403, BaseException 400 defaulted, ConflictException 409, InternalException 500, ResourceNotFoundException 409, ValidationException 400 — none bound to 404) and DescribeElasticsearchDomain (ResourceNotFoundException likewise 409) in services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json.

Note on values: the recorded domain name is a per-run generated value and is not a requirement. The requirement is the 400 status with the fixed software-version sentence for an ineligible domain, and the modeled error class at its modeled status for a domain that does not resolve.

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus `simparity-wire-aws-v1`.
3. Fixture `es-associate-package-domain-name-length-bounds`, step `task#7` (cluster also covers `task#8`): POST /2015-01-01/packages/associate/{PackageID}/{DomainName} with a DomainName that satisfies @length 3..28 and @pattern ^[a-z][a-z0-9\-]+$ for a domain that is not eligible for package association.
4. Observe the emulator answers HTTP 404 with x-amzn-errortype 'ResourceNotFoundException' and message 'Domain not found: <domainName>', where the recording answers HTTP 400 with 'The domain is not on the latest software version. Upgrade the domain to start using this feature. ' (trailing space included).
5. Also exercise the unrecorded direction: AssociatePackage with a PackageID/DomainName that genuinely does not resolve must refuse with the modeled ResourceNotFoundException at its modeled @httpError 409, never 404.
6. The step re-replays green only when AssociatePackage evaluates the domain software-version/eligibility precondition and serves AWS's fixed 400 sentence for it.
