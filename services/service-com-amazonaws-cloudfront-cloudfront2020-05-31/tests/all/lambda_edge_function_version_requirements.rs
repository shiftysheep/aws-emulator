// SPDX-License-Identifier: CC0-1.0

//! The rules that bind a cache behaviour's LAMBDA@EDGE ASSOCIATION to a function version the
//! EDGE can actually run, end to end over HTTP.
//!
//! CloudFront replicates the function version an association names to its edge locations and
//! invokes it there, which is a narrower place than Lambda: the function lives in US East (N.
//! Virginia), it is built for the `x86_64` instruction set, and it carries no environment
//! variables. A configuration whose association names a version outside any of those is
//! refused with `InvalidLambdaFunctionAssociation` (HTTP 400), the refusal states the
//! requirement and names that entry's own `LambdaFunctionARN`, and NOTHING is created or
//! changed.
//!
//! Every fact the rules need is staged through the SERVICES that own it, on one router over
//! one engine: the execution role through IAM's `CreateRole`, and the function and its
//! published version through Lambda's `CreateFunction` / `PublishVersion` — with the
//! architecture and the environment the row is about. So the version CloudFront resolves is
//! the one a client really published.
//!
//! What the rows span: the architecture left to Lambda's own default, stated as `x86_64` and
//! stated as `arm64`; no environment at all, an environment carrying one variable and one
//! carrying several; a version that is both `arm64` and carrying variables; the Region of the
//! association's ARN, inside and outside the edge's own; a version Lambda holds nothing under,
//! which is evidence about this emulator's stores rather than about the association; the
//! association carried by the DEFAULT cache behaviour and by an ORDERED one; both create paths
//! and the update path.

use std::sync::Arc;

use aws_sdk_lambda::types::{Architecture, Environment, FunctionCode, Runtime};
use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::MAX_ITEMS;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::distribution_lifecycle::{
    create_distribution, get_distribution, list_distributions, update_distribution, Answer,
    ACCOUNT_ID,
};
use crate::lambda_edge_association::{
    config_xml, create_distribution_with_tags, reported_arns, Association, Behavior,
};

/// The Region a Lambda@Edge function has to live in, which is where every function this suite
/// stages is created.
const EDGE_REGION: &str = "us-east-1";

/// The fixed parts of the three refusals, spelled out here rather than imported from the
/// implementation: they are CloudFront's own text for this error class, so a constant edited to
/// some other wording fails these rows. Two of them name the refused association's
/// `LambdaFunctionARN`; the architecture one names the architecture the version is built for.
const REGION_PREFIX: &str = "The function must be in region 'us-east-1'. ARN: ";
const ARCHITECTURE_PREFIX: &str =
    "Lambda@Edge does not support functions with an architecture of ";
const ENVIRONMENT_PREFIX: &str = "The function cannot have environment variables. Function: ";

/// Which requirement a row's association breaks, and so which sentence its refusal carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    /// The edge can run the version: the create stores it and reports the association back.
    Runnable,
    /// The function lives outside the edge's Region.
    Region,
    /// The version is built for this instruction set, which the edge does not run.
    Architecture(&'static str),
    /// The version carries environment variables.
    Environment,
}

impl Verdict {
    /// The whole message a refused row's answer has to carry for the association naming `arn`.
    fn message(self, arn: &str) -> Option<String> {
        match self {
            Verdict::Runnable => None,
            Verdict::Region => Some(format!("{REGION_PREFIX}{arn}")),
            Verdict::Architecture(architecture) => {
                Some(format!("{ARCHITECTURE_PREFIX}{architecture}"))
            }
            Verdict::Environment => Some(format!("{ENVIRONMENT_PREFIX}{arn}")),
        }
    }
}

/// What this suite stages in Lambda for one row, before CloudFront is asked about the
/// association.
struct Staged {
    /// The `Architectures` the function is created with; `None` leaves Lambda to supply its
    /// own default.
    architectures: Option<&'static str>,
    /// The `Environment` variables the function is created with, as `(key, value)` pairs; an
    /// empty slice states no environment at all.
    variables: &'static [(&'static str, &'static str)],
}

/// One row: the function it stages, the version ARN the cache behaviour associates, and the
/// verdict the edge's own requirements give that version.
struct Case {
    case: &'static str,
    /// `None` stages nothing: the ARN names a version Lambda holds nothing under, or a
    /// function of another Region, neither of which this emulator's Lambda is asked about.
    staged: Option<Staged>,
    arn: &'static str,
    verdict: Verdict,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            // The control: a function staged the ordinary way, with the architecture left to
            // Lambda's own default and no environment at all.
            case: "default-architecture-no-environment",
            staged: Some(Staged {
                architectures: None,
                variables: &[],
            }),
            arn: "arn:aws:lambda:us-east-1:000000000000:function:edge-default-build:1",
            verdict: Verdict::Runnable,
        },
        Case {
            case: "x86-64-stated-no-environment",
            staged: Some(Staged {
                architectures: Some("x86_64"),
                variables: &[],
            }),
            arn: "arn:aws:lambda:us-east-1:000000000000:function:edge-x86-build:1",
            verdict: Verdict::Runnable,
        },
        Case {
            case: "arm64-version",
            staged: Some(Staged {
                architectures: Some("arm64"),
                variables: &[],
            }),
            arn: "arn:aws:lambda:us-east-1:000000000000:function:edge-arm-build:1",
            verdict: Verdict::Architecture("arm64"),
        },
        Case {
            case: "one-environment-variable",
            staged: Some(Staged {
                architectures: Some("x86_64"),
                variables: &[("STAGE", "prod")],
            }),
            arn: "arn:aws:lambda:us-east-1:000000000000:function:edge-one-variable:1",
            verdict: Verdict::Environment,
        },
        Case {
            case: "several-environment-variables",
            staged: Some(Staged {
                architectures: None,
                variables: &[("STAGE", "prod"), ("TABLE", "orders"), ("LEVEL", "debug")],
            }),
            arn: "arn:aws:lambda:us-east-1:000000000000:function:edge-many-variables:1",
            verdict: Verdict::Environment,
        },
        Case {
            // Both requirements broken at once: the architecture is read off the version first,
            // so that is the sentence the caller is answered with.
            case: "arm64-version-with-environment-variables",
            staged: Some(Staged {
                architectures: Some("arm64"),
                variables: &[("STAGE", "prod")],
            }),
            arn: "arn:aws:lambda:us-east-1:000000000000:function:edge-arm-variables:1",
            verdict: Verdict::Architecture("arm64"),
        },
        Case {
            // The Region is the ARN's own contract, so nothing has to be staged for it — and
            // nothing could be, since the edge's Lambda is not the one that would hold it.
            case: "version-in-another-region-of-the-same-continent",
            staged: None,
            arn: "arn:aws:lambda:us-west-2:000000000000:function:edge-west:1",
            verdict: Verdict::Region,
        },
        Case {
            case: "version-in-another-continents-region",
            staged: None,
            arn: "arn:aws:lambda:eu-central-1:000000000000:function:edge-frankfurt:1",
            verdict: Verdict::Region,
        },
        Case {
            // Nothing is known about a version Lambda holds nothing under, so nothing about
            // what the edge could run with it is refused.
            case: "version-not-held-by-lambda",
            staged: None,
            arn: "arn:aws:lambda:us-east-1:000000000000:function:edge-absent-build:1",
            verdict: Verdict::Runnable,
        },
    ]
}

// ---------------------------------------------------------------------------
// The emulator: CloudFront plus the two services an association resolves against
// ---------------------------------------------------------------------------

/// CloudFront, Lambda and IAM over ONE shared engine, with a callback into the same router so
/// this suite stages the function and its role through their own APIs — the very records the
/// handler reads them from.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_cloudfront_cloudfront2020_05_31::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    /// The role every function this suite stages runs as: one role, created admitting both
    /// principals a Lambda@Edge invocation assumes it under, so no row is refused for its
    /// execution role instead of for the requirement it is about.
    async fn edge_role(&self, name: &str) -> String {
        let trust = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
                     \"Principal\":{\"Service\":[\"lambda.amazonaws.com\",\
                     \"edgelambda.amazonaws.com\"]},\"Action\":\"sts:AssumeRole\"}]}";
        let created = service_common::iam_client::iam_client_through(&self.callback, EDGE_REGION)
            .create_role()
            .role_name(name)
            .assume_role_policy_document(trust)
            .send()
            .await
            .unwrap_or_else(|error| panic!("creating the role {name}: {error}"));
        created
            .role()
            .map(|role| role.arn().to_string())
            .unwrap_or_else(|| panic!("the created role {name} has an ARN"))
    }

    /// `CreateFunction` with the row's architecture and environment, then `PublishVersion`, and
    /// the version ARN Lambda answered with.
    async fn publish_function(&self, case: &str, name: &str, staged: &Staged) -> String {
        let role_arn = self.edge_role(&format!("{name}-role")).await;
        let lambda = crate::distribution_lifecycle::lambda_client(&self.callback, EDGE_REGION);
        let mut create = lambda
            .create_function()
            .function_name(name)
            .role(role_arn)
            .runtime(Runtime::Python312)
            .handler("index.handler")
            .code(
                FunctionCode::builder()
                    .zip_file(aws_smithy_types::Blob::new(b"edge-handler".to_vec()))
                    .build(),
            );
        if let Some(architecture) = staged.architectures {
            create = create.architectures(Architecture::from(architecture));
        }
        if !staged.variables.is_empty() {
            let mut environment = Environment::builder();
            for (key, value) in staged.variables {
                environment = environment.variables(*key, *value);
            }
            create = create.environment(environment.build());
        }
        create
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case}: creating the function {name}: {error}"));
        lambda
            .publish_version()
            .function_name(name)
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case}: publishing {name}: {error}"))
            .function_arn()
            .map(ToString::to_string)
            .unwrap_or_else(|| panic!("case {case}: the published version has an ARN"))
    }
}

/// The function name a version ARN names: the segment between `function:` and the version
/// qualifier.
fn function_name_of(arn: &str) -> &str {
    let (function, _version) = arn
        .rsplit_once(':')
        .unwrap_or_else(|| panic!("{arn} is a version ARN"));
    function
        .rsplit_once(':')
        .unwrap_or_else(|| panic!("{arn} names a function"))
        .1
}

/// Stage a row's function and its published version, where the row stages one.
async fn stage(emulator: &Emulator, case: &Case) {
    let Some(staged) = &case.staged else {
        return;
    };
    // The literals above carry this emulator's own account, so a changed account id fails the
    // suite rather than silently staging a function under another one.
    let prefix = format!("arn:aws:lambda:{EDGE_REGION}:{ACCOUNT_ID}:function:");
    assert!(
        case.arn.starts_with(&prefix),
        "case {}: a staged row's ARN must name this account's Region and account ({prefix}), \
         got {}",
        case.case,
        case.arn
    );
    let published = emulator
        .publish_function(case.case, function_name_of(case.arn), staged)
        .await;
    assert_eq!(
        published, case.arn,
        "case {}: the published version must be the one the row associates",
        case.case
    );
}

/// Assert `answer` is the verdict `case` expects of the association naming its ARN.
fn assert_verdict(case: &Case, path: &str, behavior: Behavior, answer: &Answer) {
    let Some(expected) = case.verdict.message(case.arn) else {
        assert_eq!(
            answer.status, 201,
            "case {} ({path}, {behavior:?}): expected HTTP 201, got {} with {}",
            case.case, answer.status, answer.raw
        );
        let arns = reported_arns(answer);
        assert_eq!(
            arns,
            vec![case.arn.to_string()],
            "case {} ({path}, {behavior:?}): expected the created distribution to carry the \
             submitted association, got {arns:?}",
            case.case
        );
        return;
    };
    assert_eq!(
        answer.status, 400,
        "case {} ({path}, {behavior:?}): expected HTTP 400, got {} with {}",
        case.case, answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        "InvalidLambdaFunctionAssociation",
        "case {} ({path}, {behavior:?}): expected InvalidLambdaFunctionAssociation, got {:?} \
         with {}",
        case.case,
        answer.error_code(),
        answer.raw
    );
    let message = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message, expected,
        "case {} ({path}, {behavior:?}): expected the refusal to state the requirement and \
         name the refused association, got {message:?}",
        case.case
    );
}

#[tokio::test]
async fn an_edge_association_is_stored_only_for_a_version_the_edge_can_run() {
    let emulator = Emulator::new();
    let router = &emulator.router;

    for (index, case) in cases().into_iter().enumerate() {
        stage(&emulator, &case).await;
        for behavior in [Behavior::Default, Behavior::Ordered] {
            let association = Association {
                arn: case.arn,
                event_type: "viewer-request",
            };
            for (path, answer) in [
                (
                    "CreateDistribution",
                    create_distribution(
                        router,
                        &config_xml(
                            &format!("ref-{index}-{behavior:?}-plain"),
                            behavior,
                            &[association],
                        ),
                    )
                    .await,
                ),
                (
                    "CreateDistributionWithTags",
                    create_distribution_with_tags(
                        router,
                        &config_xml(
                            &format!("ref-{index}-{behavior:?}-tagged"),
                            behavior,
                            &[association],
                        ),
                    )
                    .await,
                ),
            ] {
                assert_verdict(&case, path, behavior, &answer);
            }
        }
    }

    // Nothing a refused create named exists: no stored distribution carries an association a
    // refused row submitted. One page carries every accepted row (`MaxItems` admits far more).
    let listed = list_distributions(router, &format!("?MaxItems={MAX_ITEMS}")).await;
    assert_eq!(
        listed.status, 200,
        "case listing: expected HTTP 200, got {} with {}",
        listed.status, listed.raw
    );
    let stored = reported_arns(&listed);
    for case in cases()
        .iter()
        .filter(|case| case.verdict != Verdict::Runnable)
    {
        assert!(
            !stored.iter().any(|arn| arn == case.arn),
            "case listing: no distribution may carry the refused association {:?} of case {}, \
             got {stored:?}",
            case.arn,
            case.case
        );
    }
}

/// The same rules on the UPDATE path: a distribution cannot be reconfigured onto a version the
/// edge could not run, the refused update leaves the stored configuration and version alone,
/// and moving onto a version the edge can run is accepted.
#[tokio::test]
async fn an_update_cannot_move_an_association_onto_a_version_the_edge_cannot_run() {
    let emulator = Emulator::new();
    let router = &emulator.router;

    let runnable = "arn:aws:lambda:us-east-1:000000000000:function:edge-update-runnable:1";
    stage(
        &emulator,
        &Case {
            case: "setup-runnable",
            staged: Some(Staged {
                architectures: Some("x86_64"),
                variables: &[],
            }),
            arn: runnable,
            verdict: Verdict::Runnable,
        },
    )
    .await;
    let arm = "arn:aws:lambda:us-east-1:000000000000:function:edge-update-arm:1";
    stage(
        &emulator,
        &Case {
            case: "setup-arm",
            staged: Some(Staged {
                architectures: Some("arm64"),
                variables: &[],
            }),
            arn: arm,
            verdict: Verdict::Architecture("arm64"),
        },
    )
    .await;
    let configured = "arn:aws:lambda:us-east-1:000000000000:function:edge-update-configured:1";
    stage(
        &emulator,
        &Case {
            case: "setup-configured",
            staged: Some(Staged {
                architectures: None,
                variables: &[("STAGE", "prod")],
            }),
            arn: configured,
            verdict: Verdict::Environment,
        },
    )
    .await;

    let created = create_distribution(
        router,
        &config_xml(
            "ref-update",
            Behavior::Default,
            &[Association {
                arn: runnable,
                event_type: "viewer-request",
            }],
        ),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case update-setup: expected HTTP 201, got {} with {}",
        created.status, created.raw
    );
    let id = created.root().text_at("Id").unwrap_or_default().to_string();
    let etag = created.header("etag").to_string();

    // The rows differ along which requirement the update's association breaks.
    for (case, arn, expected) in [
        ("update-to-arm64", arm, Verdict::Architecture("arm64")),
        ("update-to-environment", configured, Verdict::Environment),
        (
            "update-to-another-region",
            "arn:aws:lambda:us-west-2:000000000000:function:edge-update-west:1",
            Verdict::Region,
        ),
    ] {
        let refused = update_distribution(
            router,
            &id,
            &config_xml(
                "ref-update",
                Behavior::Default,
                &[Association {
                    arn,
                    event_type: "viewer-request",
                }],
            ),
            Some(&etag),
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {case}: expected HTTP 400, got {} with {}",
            refused.status, refused.raw
        );
        assert_eq!(
            refused.error_code(),
            "InvalidLambdaFunctionAssociation",
            "case {case}: expected InvalidLambdaFunctionAssociation, got {:?} with {}",
            refused.error_code(),
            refused.raw
        );
        let message = refused.root().find_text("Message").unwrap_or_default();
        assert_eq!(
            Some(message.to_string()),
            expected.message(arn),
            "case {case}: expected the refusal to state the requirement and name {arn}, got \
             {message:?}"
        );

        let read = get_distribution(router, &id).await;
        assert_eq!(
            reported_arns(&read),
            vec![runnable.to_string()],
            "case {case}: a refused update must leave the stored association in place, got {:?}",
            reported_arns(&read)
        );
        assert_eq!(
            read.header("etag"),
            etag,
            "case {case}: a refused update mints no new version, got {:?}",
            read.header("etag")
        );
    }

    // Moving the association onto another version the edge CAN run is the reconfiguration
    // CloudFront accepts, and the answer reports it.
    let next = "arn:aws:lambda:us-east-1:000000000000:function:edge-update-next:1";
    stage(
        &emulator,
        &Case {
            case: "setup-next",
            staged: Some(Staged {
                architectures: None,
                variables: &[],
            }),
            arn: next,
            verdict: Verdict::Runnable,
        },
    )
    .await;
    let accepted = update_distribution(
        router,
        &id,
        &config_xml(
            "ref-update",
            Behavior::Default,
            &[Association {
                arn: next,
                event_type: "viewer-request",
            }],
        ),
        Some(&etag),
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "case update-to-another-runnable-version: expected HTTP 200, got {} with {}",
        accepted.status, accepted.raw
    );
    assert_eq!(
        reported_arns(&accepted),
        vec![next.to_string()],
        "case update-to-another-runnable-version: expected the association to name {next}, got \
         {:?}",
        reported_arns(&accepted)
    );
}
