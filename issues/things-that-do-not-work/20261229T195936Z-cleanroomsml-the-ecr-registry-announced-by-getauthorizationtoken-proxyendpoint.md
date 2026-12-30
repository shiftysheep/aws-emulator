Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanroomsml.model-algorithm-image-uri-over-255-rejected
Issue-Shape-Id: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Key: cleanroomsml.model-algorithm-image-uri-over-255-rejected|run#14|AssertionError|assert image_uri == f"{registry}/{repo_name}", f"repository URI {image_uri!r} is not under {registry!r}"
Issue-Finder-Service: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Trace-Services: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Commit: f21a9be4d2bb447d2e3d32d0d8d54d14e106ad85

# cleanroomsml: the ECR registry announced by GetAuthorizationToken.proxyEndpoint is not the registry a repository's repositoryUri names, so an image URI built from the token addresses the wrong registry

> _Note: this issue was identified against the code base at commit `f21a9be4d2bb447d2e3d32d0d8d54d14e106ad85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAuthorizationToken

## Description
Cause 1 of 1: the emulator derives the ECR registry host two different ways, and the two answers disagree.
AWS: Smithy ecr AuthorizationData$proxyEndpoint documents `https://aws_account_id.dkr.ecr.region.amazonaws.com` — "the registry URL to use for this authorization token in a docker login command" — and Repository$repositoryUri is "the URI for the repository. You can use this URI for container image push and pull operations", of the form `<aws_account_id>.dkr.ecr.<region>.amazonaws.com/<repositoryName>`. The two are the same registry: the authority of proxyEndpoint, with the repository name appended, IS repositoryUri. That identity is what lets a caller log in at the token's endpoint and then push/pull the URI the repository reports, and it is what makes a 255-character image URI constructible from the registry host plus a chosen repository name.
Emulator: GetAuthorizationToken returns a proxyEndpoint whose authority is a bare loopback host:port, while CreateRepository returns a repositoryUri under a wholly different dkr.ecr-style authority with a different port. In the replay the token announced `127.0.0.1:36411` and the repository came back as `000000000000.dkr.ecr.us-west-2.localhost:38727/<name>` — different host AND different port. (The specific hosts and ports are per-environment values and are not the requirement; the requirement is that the two agree, i.e. repositoryUri == <authority of proxyEndpoint>/<repositoryName>.)
Why: a client that does what AWS documents — read proxyEndpoint, `docker login` there, and build/push `<registry>/<repo>:<tag>` — addresses a registry that is not the one holding the repository, so the push goes nowhere the service will read; conversely an image URI taken from repositoryUri cannot be authenticated with the token's endpoint. Anything that reasons about the URI's length or shape (Clean Rooms ML's ContainerConfig$imageUri is bounded at 255 characters, so the registry authority determines how long a repository name may be) computes from the wrong authority and cannot construct a boundary-length URI at all.
Fix: the ECR endpoint/registry derivation shared by GetAuthorizationToken's proxyEndpoint and the repositoryUri in CreateRepository/DescribeRepositories responses — both must be rendered from one registry authority for the serving account and region.
Traces: cleanroomsml.model-algorithm-image-uri-over-255-rejected (listed under the cleanroomsml service heading; the defect is in the ECR surface the check builds its image URI from, and it blocks the remainder of that check — the 255-character accepted / 256-character refused imageUri boundary for CreateConfiguredModelAlgorithm is never reached). This is distinct from the open issue 20261229T185436Z-ecr-6-causes-batchdeleteimage-invalidimagedigest-reason-text-kms..., which names none of the registry-URI derivation.

## Evidence
Check cleanroomsml.model-algorithm-image-uri-over-255-rejected builds the repository name so that `<registry>/<repositoryName>` is exactly 255 characters, where `registry = urlparse(ecr.get_authorization_token()['authorizationData'][0]['proxyEndpoint']).netloc`, then asserts the created repository's repositoryUri is that same string:

  AssertionError: repository URI '000000000000.dkr.ecr.us-west-2.localhost:38727/sim2real-crml-img-78f83cbd5380-rrrr...r' is not under '127.0.0.1:36411'

expected: repositoryUri == '<netloc of proxyEndpoint>/<repositoryName>' (one registry authority, as AWS documents for both members), and len(repositoryUri) == 255 by construction.
actual:   proxyEndpoint authority '127.0.0.1:36411'; repositoryUri authority '000000000000.dkr.ecr.us-west-2.localhost:38727' — a different host and a different port, so the constructed length is wrong too.

## Steps to Reproduce
Against the emulator endpoint:
1. ecr.get_authorization_token() — note authorizationData[0].proxyEndpoint and its authority (host:port).
2. ecr.create_repository(repositoryName='<any valid name>') — note repository.repositoryUri.
3. Compare: repositoryUri must equal '<authority from step 1>/<repositoryName>'. It does not — the two name different registry authorities.
4. Re-run cleanroomsml.model-algorithm-image-uri-over-255-rejected, which fails at this assertion before it can exercise the 255/256-character imageUri boundary of CreateConfiguredModelAlgorithm.
