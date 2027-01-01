// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for SageMaker's ML PROJECTS: `CreateProject` and the
//! `DescribeProject` that reads one back.
//!
//! THE RULES UNDER TEST:
//!
//! * a project reads back exactly what its create stored — the description, the Service
//!   Catalog provisioning details, the project configuration and every template provider —
//!   under the ARN and the server-minted `ProjectId` that address it, with `ProjectType`
//!   `CLASSIC` when the create provisions from a product or a template provider and
//!   `STANDARD` when it names neither;
//! * a `ProjectName` the account already holds a project under is REFUSED, never
//!   overwritten, and the stored project stands;
//! * the infrastructure of a template provider is a CloudFormation STACK, and the product a
//!   create names is a Service Catalog PROVISIONED PRODUCT: the project reports what the
//!   service that owns each of them answers for it, it reaches `CreateCompleted` only once
//!   each has itself come up, and one this emulator could not stand up leaves the project
//!   `CreateFailed` with no detail claimed for it;
//! * a `ProjectName` the account holds no project under is refused by the reader.
//!
//! Every SageMaker call goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, with
//! Amazon S3 (where a template object is staged), CloudFormation (which owns the stack) and
//! Service Catalog (which owns the provisioned product) mounted beside SageMaker on ONE
//! shared engine — so what a project reports is resolved THERE, through `DescribeStacks` and
//! `DescribeProvisionedProduct`, rather than taken on this service's word.

use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::{
    product_does_not_resolve, project_already_exists, project_not_found,
    PROJECT_STATUS_CREATE_COMPLETED, PROJECT_STATUS_CREATE_FAILED,
    PROJECT_STATUS_CREATE_IN_PROGRESS, PROJECT_STATUS_DELETE_COMPLETED,
    PROJECT_STATUS_DELETE_FAILED, PROJECT_STATUS_DELETE_IN_PROGRESS, PROJECT_TYPE_CLASSIC,
    PROJECT_TYPE_STANDARD,
};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::inference_deployment_lifecycle::{error_code, f64_field, message, str_field, ACCOUNT};
use crate::studio_user_profiles::{POLL_INTERVAL, SETTLE_DEADLINE};

/// The Region every case signs for; a project's stack is created where the project lives, so
/// that is where this suite resolves it too.
const REGION: &str = "us-east-1";

/// The bucket a template object is staged in, the way a client stages a CloudFormation
/// template before it asks for the infrastructure that template declares.
const STAGING_BUCKET: &str = "sagemaker-project-templates";

/// The role a template provider names for CloudFormation to assume, inside `RoleArn`'s
/// modelled pattern (`^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`).
fn template_role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/service-role/AmazonSageMakerServiceCatalogProductsUseRole")
}

/// The ARN a project of this account carries in [`REGION`].
fn project_arn(project_name: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:project/{project_name}")
}

/// A `TemplateURL` naming the staged object `key`, in Amazon S3's path-style addressing.
fn staged_url(key: &str) -> String {
    format!("https://s3.{REGION}.amazonaws.com/{STAGING_BUCKET}/{key}")
}

/// One CloudFormation template declaring a single bucket: the smallest template whose
/// resource this emulator's CloudFormation really stands up, so a stack that reports
/// `CREATE_COMPLETE` has created something.
fn template_declaring(bucket_name: &str) -> String {
    json!({
        "Resources": {
            "Data": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": bucket_name}
            }
        }
    })
    .to_string()
}

/// The same template with the bucket's name taken from a stack PARAMETER, so the value a
/// template provider submits for that parameter is what the created resource is named by:
/// a parameter that never reached CloudFormation would leave the bucket named something
/// else.
fn template_declaring_the_parameter(parameter: &str) -> String {
    json!({
        "Parameters": {parameter: {"Type": "String", "Default": "unsubmitted"}},
        "Resources": {
            "Data": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": {"Ref": parameter}}
            }
        }
    })
    .to_string()
}

/// SageMaker, Amazon S3, CloudFormation, Service Catalog and CodeCommit on ONE shared
/// engine, plus the clients over the router's own in-process callback — the seams a project's
/// infrastructure is set up through, and the ones this suite reads it back over.
struct Projects {
    router: MultiServiceRouter,
    cloudformation: ::aws_sdk_cloudformation::Client,
    servicecatalog: ::aws_sdk_servicecatalog::Client,
    codecommit: ::aws_sdk_codecommit::Client,
}

impl Projects {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests exercise handler behaviour, not SigV4; the request below carries a
        // credential scope only so the Region resolved is the one the caller signed for.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_sagemaker_sagemaker::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_servicecatalog_aws242servicecatalogservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_codecommit_codecommit_20150413::EmulatedService::new(engine),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        let cloudformation = ::aws_sdk_cloudformation::Client::from_conf(
            ::aws_sdk_cloudformation::Config::builder()
                .behavior_version(::aws_sdk_cloudformation::config::BehaviorVersion::latest())
                .region(::aws_sdk_cloudformation::config::Region::new(
                    REGION.to_string(),
                ))
                .endpoint_url(format!("https://cloudformation.{REGION}.amazonaws.com"))
                .credentials_provider(callback.aws_credentials_provider())
                .http_client(callback.http_client())
                .retry_config(::aws_sdk_cloudformation::config::retry::RetryConfig::disabled())
                .timeout_config(
                    ::aws_sdk_cloudformation::config::timeout::TimeoutConfig::disabled(),
                )
                .identity_cache(::aws_sdk_cloudformation::config::IdentityCache::no_cache())
                .stalled_stream_protection(
                    ::aws_sdk_cloudformation::config::StalledStreamProtectionConfig::disabled(),
                )
                .build(),
        );
        let servicecatalog = ::aws_sdk_servicecatalog::Client::from_conf(
            ::aws_sdk_servicecatalog::Config::builder()
                .behavior_version(::aws_sdk_servicecatalog::config::BehaviorVersion::latest())
                .region(::aws_sdk_servicecatalog::config::Region::new(
                    REGION.to_string(),
                ))
                .endpoint_url(format!("https://servicecatalog.{REGION}.amazonaws.com"))
                .credentials_provider(callback.aws_credentials_provider())
                .http_client(callback.http_client())
                .retry_config(::aws_sdk_servicecatalog::config::retry::RetryConfig::disabled())
                .timeout_config(
                    ::aws_sdk_servicecatalog::config::timeout::TimeoutConfig::disabled(),
                )
                .identity_cache(::aws_sdk_servicecatalog::config::IdentityCache::no_cache())
                .stalled_stream_protection(
                    ::aws_sdk_servicecatalog::config::StalledStreamProtectionConfig::disabled(),
                )
                .build(),
        );
        let codecommit = ::aws_sdk_codecommit::Client::from_conf(
            ::aws_sdk_codecommit::Config::builder()
                .behavior_version(::aws_sdk_codecommit::config::BehaviorVersion::latest())
                .region(::aws_sdk_codecommit::config::Region::new(REGION.to_string()))
                .endpoint_url(format!("https://codecommit.{REGION}.amazonaws.com"))
                .credentials_provider(callback.aws_credentials_provider())
                .http_client(callback.http_client())
                .retry_config(::aws_sdk_codecommit::config::retry::RetryConfig::disabled())
                .timeout_config(::aws_sdk_codecommit::config::timeout::TimeoutConfig::disabled())
                .identity_cache(::aws_sdk_codecommit::config::IdentityCache::no_cache())
                .stalled_stream_protection(
                    ::aws_sdk_codecommit::config::StalledStreamProtectionConfig::disabled(),
                )
                .build(),
        );
        Self {
            router,
            cloudformation,
            servicecatalog,
            codecommit,
        }
    }

    /// One SageMaker call over its awsJson1_1 wire, signed for [`REGION`].
    async fn call(&self, target: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("SageMaker.{target}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sagemaker/\
                     aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One SageMaker call that must be served.
    async fn ok(&self, case: &str, target: &str, body: &Value) -> Value {
        let (status, answered) = self.call(target, body).await;
        assert!(
            status == 200,
            "case {case:?}: expected HTTP 200 from {target}, got {status} with {answered}"
        );
        answered
    }

    /// One raw path-style request to the emulator's own Amazon S3 front door.
    async fn s3(&self, method: &str, path: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            )
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        (response.status().as_u16(), response.body().to_vec())
    }

    /// Stage the template `body` at `key`, creating the staging bucket if this is the first
    /// object: what a client does before it asks for the infrastructure the template
    /// declares.
    async fn stage_template(&self, key: &str, body: &str) -> String {
        let (status, answered) = self.s3("PUT", &format!("/{STAGING_BUCKET}"), &[]).await;
        assert!(
            (200..300).contains(&status) || status == 409,
            "the staging bucket must exist, got {status} {}",
            String::from_utf8_lossy(&answered)
        );
        let (status, answered) = self
            .s3(
                "PUT",
                &format!("/{STAGING_BUCKET}/{key}"),
                body.as_bytes(),
            )
            .await;
        assert!(
            (200..300).contains(&status),
            "the template {key} must be staged, got {status} {}",
            String::from_utf8_lossy(&answered)
        );
        staged_url(key)
    }

    /// `DescribeProject` for `project_name`, which must be served.
    async fn describe(&self, case: &str, project_name: &str) -> Value {
        self.ok(case, "DescribeProject", &json!({"ProjectName": project_name}))
            .await
    }

    /// `DescribeProject` once the project has reached a terminal `ProjectStatus`, polled for
    /// the CONDITION rather than for a fixed time.
    async fn settled(&self, case: &str, project_name: &str) -> Value {
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let described = self.describe(case, project_name).await;
            let status = str_field(&described, "ProjectStatus");
            if status == PROJECT_STATUS_CREATE_COMPLETED || status == PROJECT_STATUS_CREATE_FAILED {
                return described;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the project must reach a terminal status on the clock, still \
                 {status} in {described}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// `DescribeProject` once the project's DELETION has reached a terminal `ProjectStatus`,
    /// polled for the CONDITION rather than for a fixed time.
    async fn deleted(&self, case: &str, project_name: &str) -> Value {
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let described = self.describe(case, project_name).await;
            let status = str_field(&described, "ProjectStatus");
            if status == PROJECT_STATUS_DELETE_COMPLETED || status == PROJECT_STATUS_DELETE_FAILED {
                return described;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the deleted project must reach a terminal status on the clock, \
                 still {status} in {described}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// The stack CloudFormation holds under `stack_id`, read through its OWN API: the
    /// `(StackName, StackId, StackStatus)` it answers with, or `None` when it holds none.
    async fn stack(&self, stack_id: &str) -> Option<(String, String, String)> {
        let described = self
            .cloudformation
            .describe_stacks()
            .stack_name(stack_id)
            .send()
            .await
            .ok()?;
        let held = described.stacks?.into_iter().next()?;
        Some((
            held.stack_name?,
            held.stack_id?,
            held.stack_status?.as_str().to_string(),
        ))
    }

    /// Stock the catalogue with one launchable product whose single version names the
    /// template staged at `key`, and answer `(ProductId, ProvisioningArtifactId, PathId)`.
    ///
    /// A launch needs all three halves Service Catalog documents: a product with a version,
    /// that product in a portfolio, and the calling principal granted access to that
    /// portfolio ("when provisioning a product that's been added to a portfolio, you must
    /// grant your user, group, or role access to the portfolio"). The principal granted is
    /// the one this emulator's own credential speaks for, because that is who SageMaker's
    /// in-process launch is signed as.
    async fn given_launchable_product(
        &self,
        case: &str,
        name: &str,
        key: &str,
        template: &str,
    ) -> (String, String, String) {
        let url = self.stage_template(key, template).await;
        let portfolio = self
            .servicecatalog
            .create_portfolio()
            .display_name(format!("{name}-portfolio"))
            .provider_name("sagemaker-projects")
            .idempotency_token(format!("{name}-portfolio"))
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the portfolio must be created: {error}"));
        let portfolio_id = portfolio
            .portfolio_detail
            .and_then(|detail| detail.id)
            .unwrap_or_else(|| panic!("case {case:?}: the portfolio must carry an id"));
        let product = self
            .servicecatalog
            .create_product()
            .name(name)
            .owner("sagemaker-projects")
            .product_type(::aws_sdk_servicecatalog::types::ProductType::CloudFormationTemplate)
            .provisioning_artifact_parameters(
                ::aws_sdk_servicecatalog::types::ProvisioningArtifactProperties::builder()
                    .name("v1")
                    .r#type(
                        ::aws_sdk_servicecatalog::types::ProvisioningArtifactType::CloudFormationTemplate,
                    )
                    // The `Info` keys the model documents: "Keys accepted:
                    // [ LoadTemplateFromURL, ImportFromPhysicalId ]".
                    .info("LoadTemplateFromURL", url)
                    .build(),
            )
            .idempotency_token(format!("{name}-product"))
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the product must be created: {error}"));
        let product_id = product
            .product_view_detail
            .and_then(|detail| detail.product_view_summary)
            .and_then(|summary| summary.product_id)
            .unwrap_or_else(|| panic!("case {case:?}: the product must carry an id"));
        self.servicecatalog
            .associate_product_with_portfolio()
            .product_id(&product_id)
            .portfolio_id(&portfolio_id)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the product must be in the portfolio: {error}")
            });
        self.servicecatalog
            .associate_principal_with_portfolio()
            .portfolio_id(&portfolio_id)
            .principal_arn(::service_common::caller_principal::ambient_user_arn())
            .principal_type(::aws_sdk_servicecatalog::types::PrincipalType::Iam)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the principal must be granted the portfolio: {error}")
            });
        let versions = self
            .servicecatalog
            .list_provisioning_artifacts()
            .product_id(&product_id)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the product's versions must be listed: {error}")
            });
        let artifact_id = versions
            .provisioning_artifact_details
            .unwrap_or_default()
            .into_iter()
            .next()
            .and_then(|version| version.id)
            .unwrap_or_else(|| panic!("case {case:?}: the product must carry a version"));
        let paths = self
            .servicecatalog
            .list_launch_paths()
            .product_id(&product_id)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the product's launch paths must be listed: {error}")
            });
        let path_id = paths
            .launch_path_summaries
            .unwrap_or_default()
            .into_iter()
            .next()
            .and_then(|summary| summary.id)
            .unwrap_or_else(|| panic!("case {case:?}: the product must have a launch path"));
        (product_id, artifact_id, path_id)
    }

    /// Stock the catalogue with a product NO portfolio carries, and answer its `ProductId`.
    ///
    /// A product is reachable by an end user only through a launch path — "a portfolio that
    /// carries the product AND grants this caller access to it" — so a product in no
    /// portfolio is one the catalogue holds and this caller cannot launch, which is the
    /// access half of what a create's product reference can fail on.
    async fn given_unreachable_product(&self, case: &str, name: &str) -> String {
        // The product's VERSION still names a template this account holds: a create resolves
        // the template its version names, so the product in no portfolio is one the catalogue
        // really holds. What this product is unreachable BY is a launch path, not a template.
        let url = self
            .stage_template(
                "unreachable/template.json",
                &template_declaring(&format!("{name}-data")),
            )
            .await;
        self.servicecatalog
            .create_product()
            .name(name)
            .owner("sagemaker-projects")
            .product_type(::aws_sdk_servicecatalog::types::ProductType::CloudFormationTemplate)
            .provisioning_artifact_parameters(
                ::aws_sdk_servicecatalog::types::ProvisioningArtifactProperties::builder()
                    .name("v1")
                    .r#type(
                        ::aws_sdk_servicecatalog::types::ProvisioningArtifactType::CloudFormationTemplate,
                    )
                    .info("LoadTemplateFromURL", url)
                    .build(),
            )
            .idempotency_token(format!("{name}-product"))
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the product must be created: {error}"))
            .product_view_detail
            .and_then(|detail| detail.product_view_summary)
            .and_then(|summary| summary.product_id)
            .unwrap_or_else(|| panic!("case {case:?}: the product must carry an id"))
    }

    /// The provisioned product Service Catalog holds under `id`, read through its OWN API:
    /// the `(Id, Name, Status)` it answers with, or `None` when it holds none.
    async fn provisioned_product(&self, id: &str) -> Option<(String, String, String)> {
        let described = self
            .servicecatalog
            .describe_provisioned_product()
            .id(id)
            .send()
            .await
            .ok()?;
        let detail = described.provisioned_product_detail?;
        Some((
            detail.id?,
            detail.name?,
            detail.status?.as_str().to_string(),
        ))
    }

    /// Hold the repository `name` in CodeCommit through its OWN `CreateRepository`, and
    /// answer the HTTPS clone URL that service announced for it.
    async fn given_repository(&self, case: &str, name: &str) -> String {
        self.codecommit
            .create_repository()
            .repository_name(name)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the repository must be created: {error}")
            })
            .repository_metadata
            .and_then(|metadata| metadata.clone_url_http)
            .unwrap_or_else(|| panic!("case {case:?}: the repository must carry a clone URL"))
    }

    /// The repository CodeCommit holds under `name`, read through its OWN API: the HTTPS
    /// clone URL it announces for it, or `None` when it holds none.
    async fn repository(&self, name: &str) -> Option<String> {
        self.codecommit
            .get_repository()
            .repository_name(name)
            .send()
            .await
            .ok()?
            .repository_metadata?
            .clone_url_http
    }

    /// The `ProjectSummary` `ListProjects` reports for `project_name`.
    async fn summary(&self, case: &str, project_name: &str) -> Value {
        let answered = self.ok(case, "ListProjects", &json!({})).await;
        let summaries = field(&answered, "ProjectSummaryList");
        let summaries = summaries
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a ProjectSummaryList in {answered}"));
        summaries
            .iter()
            .find(|summary| str_field(summary, "ProjectName") == project_name)
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected {project_name} among the listed {summaries:?}")
            })
    }

    /// The summary `ListProjects` reports for `project_name` once the LISTING itself
    /// carries one of the `terminal` statuses for it, polled for the CONDITION rather than
    /// for a fixed time — so what it answers is what a list-driven wait observes, not what
    /// some other reader settled.
    async fn listed_until(&self, case: &str, project_name: &str, terminal: &[&str]) -> Value {
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let summary = self.summary(case, project_name).await;
            let status = str_field(&summary, "ProjectStatus");
            if terminal.contains(&status.as_str()) {
                return summary;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: a list-driven wait must reach one of {terminal:?} on the clock, \
                 still {status} in {summary}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// A member of a response body, with JSON `null` read as the absence it stands for.
fn field(body: &Value, member: &str) -> Value {
    match body.get(member) {
        None | Some(Value::Null) => Value::Null,
        Some(value) => value.clone(),
    }
}

/// The `CfnTemplateProviderDetail` of the project's single template provider.
fn cfn_detail(described: &Value) -> Value {
    field(described, "TemplateProviderDetails")
        .get(0)
        .map(|detail| field(detail, "CfnTemplateProviderDetail"))
        .unwrap_or(Value::Null)
}

/// The `StackName` SageMaker stands the stack of one template provider of one project up
/// under: the `SP-` prefix — the name's only fixed text — then the account, the project's
/// own id and the template's name.
fn stack_named_for(project_id: &str, template_name: &str) -> String {
    format!("SP-{ACCOUNT}-{project_id}-{template_name}")
}

/// One row of the round-trip table: a create request, and what the reader must report for
/// it.
struct RoundTrip {
    case: &'static str,
    /// The project's name, which is also what its ARN carries.
    name: &'static str,
    /// The members added to the smallest well-formed create.
    create: Value,
    /// The `ProjectType` the create asks for.
    project_type: &'static str,
    /// Members the describe must report, member name -> value.
    reported: Vec<(&'static str, Value)>,
    /// Members the describe must NOT report, because nothing was created for them.
    absent: Vec<&'static str>,
}

/// RULE: a project reads back exactly what its create stored, under the ARN and the minted
/// id that address it, and its `ProjectType` follows what the create provisions from.
///
/// The rows differ along what the rule generalises over: which optional members the create
/// carries (a description, tags, neither) and the shape of the project's name (the shortest
/// `ProjectEntityName` admits, a hyphenated one and one at its 32-character ceiling) — each
/// row a project of its own, so one row cannot be satisfied by another's record. What a
/// create PROVISIONS has its own tests below, where the service that owns each piece is
/// mounted and stocked.
#[tokio::test]
async fn a_project_reads_back_what_its_create_stored() {
    let emulator = Projects::new();
    let rows = vec![
        RoundTrip {
            case: "the name alone",
            name: "round-trip-plain",
            create: json!({}),
            project_type: PROJECT_TYPE_STANDARD,
            reported: Vec::new(),
            absent: vec![
                "ProjectDescription",
                "ServiceCatalogProvisioningDetails",
                "ServiceCatalogProvisionedProductDetails",
                "TemplateProviderDetails",
            ],
        },
        RoundTrip {
            case: "a description",
            name: "round-trip-described",
            create: json!({"ProjectDescription": "The pipeline from training to deployment"}),
            project_type: PROJECT_TYPE_STANDARD,
            reported: vec![(
                "ProjectDescription",
                json!("The pipeline from training to deployment"),
            )],
            absent: vec!["ServiceCatalogProvisioningDetails", "TemplateProviderDetails"],
        },
        RoundTrip {
            case: "tags",
            name: "round-trip-tagged",
            create: json!({"Tags": [{"Key": "team", "Value": "research"}]}),
            project_type: PROJECT_TYPE_STANDARD,
            reported: Vec::new(),
            absent: vec!["TemplateProviderDetails"],
        },
        RoundTrip {
            case: "the shortest name",
            name: "a",
            create: json!({}),
            project_type: PROJECT_TYPE_STANDARD,
            reported: Vec::new(),
            absent: vec!["TemplateProviderDetails"],
        },
        RoundTrip {
            case: "a name at the modelled ceiling",
            name: "a23456789012345678901234567890ab",
            create: json!({}),
            project_type: PROJECT_TYPE_STANDARD,
            reported: Vec::new(),
            absent: vec!["TemplateProviderDetails"],
        },
    ];

    let mut minted: Vec<String> = Vec::new();
    for row in &rows {
        let project_name = row.name.to_string();
        let mut request = json!({"ProjectName": project_name});
        for (member, value) in row.create.as_object().expect("an object of members") {
            request[member.as_str()] = value.clone();
        }
        let created = emulator.ok(row.case, "CreateProject", &request).await;

        let arn = str_field(&created, "ProjectArn");
        assert!(
            arn == project_arn(&project_name),
            "case {:?}: expected the ARN {}, got {arn}",
            row.case,
            project_arn(&project_name)
        );
        let id = str_field(&created, "ProjectId");
        assert!(
            !id.is_empty()
                && id.len() <= 20
                && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                && id.starts_with(|c: char| c.is_ascii_alphanumeric()),
            "case {:?}: expected an id `ProjectId` admits, got {id:?}",
            row.case
        );
        assert!(
            !minted.contains(&id),
            "case {:?}: expected an id no other project holds, got {id:?} among {minted:?}",
            row.case
        );
        minted.push(id.clone());

        // A `STANDARD` project's repository is set up the moment the create answers, so the
        // project is in the transient status its provisioning is in until the clock makes
        // the terminal one due: a caller reading straight after the create observes it.
        let fresh = emulator.describe(row.case, &project_name).await;
        let fresh_status = str_field(&fresh, "ProjectStatus");
        assert!(
            fresh_status == PROJECT_STATUS_CREATE_IN_PROGRESS,
            "case {:?}: expected {PROJECT_STATUS_CREATE_IN_PROGRESS} straight after the create, \
             got {fresh_status}",
            row.case
        );

        let described = emulator.settled(row.case, &project_name).await;
        let status = str_field(&described, "ProjectStatus");
        assert!(
            status == PROJECT_STATUS_CREATE_COMPLETED,
            "case {:?}: expected {PROJECT_STATUS_CREATE_COMPLETED}, got {status} in {described}",
            row.case
        );
        for (member, expected) in &[
            ("ProjectArn", json!(arn)),
            ("ProjectName", json!(project_name)),
            ("ProjectId", json!(id)),
            ("ProjectType", json!(row.project_type)),
        ] {
            let answered = field(&described, member);
            assert!(
                &answered == expected,
                "case {:?}: expected {member} {expected}, got {answered}",
                row.case
            );
        }
        for (member, expected) in &row.reported {
            let answered = field(&described, member);
            assert!(
                &answered == expected,
                "case {:?}: expected {member} {expected}, got {answered}",
                row.case
            );
        }
        for member in &row.absent {
            let answered = field(&described, member);
            assert!(
                answered == Value::Null,
                "case {:?}: expected no {member}, got {answered}",
                row.case
            );
        }
        let created_at = f64_field(&described, "CreationTime");
        let modified_at = f64_field(&described, "LastModifiedTime");
        assert!(
            modified_at >= created_at,
            "case {:?}: expected LastModifiedTime at or after CreationTime, got {modified_at} \
             and {created_at}",
            row.case
        );
        // The identity that signed the create is recorded as the creator, and is the last
        // modifier until something modifies the project.
        assert!(
            field(&described, "CreatedBy") == field(&described, "LastModifiedBy")
                && field(&described, "CreatedBy") != Value::Null,
            "case {:?}: expected one recorded identity for the create, got {described}",
            row.case
        );
    }

    // The tags of the row that carried them are reachable through the tag reader, under that
    // project's own ARN — the row is found by the member it carries rather than by its
    // position in the table.
    let tagged = rows
        .iter()
        .find(|row| row.create.get("Tags").is_some())
        .map(|row| project_arn(row.name))
        .expect("one row carries tags");
    let listed = emulator
        .ok("tags", "ListTags", &json!({"ResourceArn": tagged}))
        .await;
    assert!(
        field(&listed, "Tags") == json!([{"Key": "team", "Value": "research"}]),
        "case \"tags\": expected the create's tag list, got {listed}"
    );
}

/// RULE: a `ProjectName` the account already holds a project under is refused — 400
/// `ValidationException` naming the STORED project's ARN — and the project that holds the
/// name stands untouched.
///
/// The rows differ along what the second create asks for, so the refusal is shown to be
/// about the NAME rather than about any member: a repeat of the first request, one carrying
/// a different description, and one provisioning from a product instead.
#[tokio::test]
async fn a_name_already_taken_is_refused_and_the_stored_project_stands() {
    let emulator = Projects::new();
    let project_name = "already-taken";
    let first = json!({
        "ProjectName": project_name,
        "ProjectDescription": "the project that holds the name"
    });
    let created = emulator.ok("the first create", "CreateProject", &first).await;
    let id = str_field(&created, "ProjectId");

    let seconds = [
        ("the same request again", first.clone()),
        (
            "another description",
            json!({"ProjectName": project_name, "ProjectDescription": "a second project"}),
        ),
        (
            "a product instead",
            json!({
                "ProjectName": project_name,
                "ServiceCatalogProvisioningDetails": {"ProductId": "prod-0a1b2c3d4e5f6"}
            }),
        ),
    ];
    for (case, request) in seconds {
        let (status, refused) = emulator.call("CreateProject", &request).await;
        assert!(
            status == 400,
            "case {case:?}: expected HTTP 400 for a name in use, got {status} with {refused}"
        );
        let code = error_code(&refused);
        assert!(
            code == "ValidationException",
            "case {case:?}: expected a ValidationException, got {code} with {refused}"
        );
        let answered = message(&refused);
        let expected = project_already_exists(&project_arn(project_name));
        assert!(
            answered == expected,
            "case {case:?}: expected the message {expected:?}, got {answered:?}"
        );
    }

    let described = emulator.describe("the stored project", project_name).await;
    assert!(
        str_field(&described, "ProjectId") == id
            && field(&described, "ProjectDescription") == json!("the project that holds the name"),
        "expected the first project to stand, got {described}"
    );
}

/// One row of the template-provider table.
struct Provisioned {
    case: &'static str,
    template_name: &'static str,
    /// The template staged for this row.
    template: String,
    /// The bucket the staged template declares, which is what the stack creates.
    declares: &'static str,
    /// Whether the provider names the role CloudFormation assumes.
    with_role: bool,
    /// The stack parameters the provider submits.
    parameters: Value,
}

/// RULE: the infrastructure a template provider declares IS a CloudFormation stack — the
/// project reports the name, the id and the status message CloudFormation answers for that
/// stack, and reaches `CreateCompleted` only once the stack has itself come up.
///
/// The rows differ along what the rule generalises over: the provider's template name, the
/// template it addresses, whether it names a role for CloudFormation to assume, and whether
/// it submits stack parameters.
#[tokio::test]
async fn a_project_reports_the_stack_its_template_provider_stands_up() {
    let emulator = Projects::new();
    let rows = [
        Provisioned {
            case: "a template alone",
            template_name: "infra",
            template: template_declaring("project-infra-data"),
            declares: "project-infra-data",
            with_role: false,
            parameters: json!([]),
        },
        Provisioned {
            case: "a role and parameters",
            template_name: "pipeline-infra",
            template: template_declaring_the_parameter("Stage"),
            // The parameter's submitted value, which the template names its bucket by.
            declares: "prod-pipeline-data",
            with_role: true,
            parameters: json!([{"Key": "Stage", "Value": "prod-pipeline-data"}]),
        },
    ];
    for (ordinal, row) in rows.iter().enumerate() {
        let project_name = format!("templated-{ordinal}");
        let url = emulator
            .stage_template(
                &format!("{}/template.json", row.template_name),
                &row.template,
            )
            .await;
        let mut provider = json!({"TemplateName": row.template_name, "TemplateURL": url});
        if row.with_role {
            provider["RoleARN"] = json!(template_role_arn());
        }
        if !row.parameters.as_array().expect("a parameter list").is_empty() {
            provider["Parameters"] = row.parameters.clone();
        }
        let created = emulator
            .ok(
                row.case,
                "CreateProject",
                &json!({
                    "ProjectName": project_name,
                    "TemplateProviders": [{"CfnTemplateProvider": provider}]
                }),
            )
            .await;
        let project_id = str_field(&created, "ProjectId");

        // The provisioning is in flight the moment the create answers: a stack has been
        // submitted and is coming up.
        let fresh = emulator.describe(row.case, &project_name).await;
        let fresh_status = str_field(&fresh, "ProjectStatus");
        assert!(
            fresh_status == PROJECT_STATUS_CREATE_IN_PROGRESS,
            "case {:?}: expected {PROJECT_STATUS_CREATE_IN_PROGRESS} straight after the create, \
             got {fresh_status} in {fresh}",
            row.case
        );

        let described = emulator.settled(row.case, &project_name).await;
        let status = str_field(&described, "ProjectStatus");
        assert!(
            status == PROJECT_STATUS_CREATE_COMPLETED,
            "case {:?}: expected {PROJECT_STATUS_CREATE_COMPLETED}, got {status} in {described}",
            row.case
        );

        let detail = cfn_detail(&described);
        assert!(
            field(&detail, "TemplateName") == json!(row.template_name)
                && field(&detail, "TemplateURL") == json!(staged_url(&format!(
                    "{}/template.json",
                    row.template_name
                )))
                && field(&detail, "Parameters") == row.parameters
                && field(&detail, "RoleARN")
                    == if row.with_role {
                        json!(template_role_arn())
                    } else {
                        Value::Null
                    },
            "case {:?}: expected the provider the create carried, got {detail}",
            row.case
        );

        let stack_detail = field(&detail, "StackDetail");
        let stack_name = str_field(&stack_detail, "Name");
        let stack_id = str_field(&stack_detail, "Id");
        // SageMaker names the stack of one template provider of one project
        // `SP-<accountId>-<ProjectId>-<TemplateName>`, which is the name a client looking the
        // project's infrastructure up by convention resolves.
        let expected_name = stack_named_for(&project_id, row.template_name);
        assert!(
            stack_name == expected_name,
            "case {:?}: expected the stack named {expected_name}, got {stack_name}",
            row.case
        );
        // The id is the ARN of that same stack, so its stack-name segment is the name above.
        assert!(
            stack_id.contains(&format!("stack/{expected_name}/")),
            "case {:?}: expected the ARN of the stack {expected_name}, got {stack_id}",
            row.case
        );
        // The stack is CloudFormation's resource: what the project reports for it has to be
        // what the service that owns it answers from its own read.
        let held = emulator.stack(&stack_id).await;
        let Some((held_name, held_id, held_status)) = held else {
            panic!(
                "case {:?}: CloudFormation holds no stack under the reported id {stack_id}",
                row.case
            );
        };
        assert!(
            held_name == stack_name && held_id == stack_id,
            "case {:?}: expected the stack CloudFormation holds ({held_name}, {held_id}), got \
             ({stack_name}, {stack_id})",
            row.case
        );
        assert!(
            held_status == "CREATE_COMPLETE",
            "case {:?}: expected the completed project's stack to be up, got {held_status}",
            row.case
        );
        // The stack's status is reported in the project lifecycle vocabulary rather than as
        // CloudFormation's own status token: a stack that has come up reads as the
        // `ProjectStatus` member of a completed creation.
        assert!(
            field(&stack_detail, "StatusMessage") == json!(PROJECT_STATUS_CREATE_COMPLETED),
            "case {:?}: expected the stack's status as {PROJECT_STATUS_CREATE_COMPLETED}, got \
             {stack_detail}",
            row.case
        );
        // The bucket the template declares is a resource of the service that owns it, so
        // the stack that reports itself up created something: Amazon S3 answers for it.
        let (status, answered) = emulator.s3("HEAD", &format!("/{}", row.declares), &[]).await;
        assert!(
            (200..300).contains(&status),
            "case {:?}: expected the bucket {} the stack created, got {status} {}",
            row.case,
            row.declares,
            String::from_utf8_lossy(&answered)
        );
    }
}

/// RULE: a template whose stack CloudFormation will not create leaves the project in the
/// terminal `CreateFailed` — the infrastructure it was created to provision is not there —
/// and the provider reports no stack detail at all, there being no stack to report.
///
/// The rows differ along what about the reference cannot be resolved: a key the staging
/// bucket does not hold, and a bucket that does not exist.
#[tokio::test]
async fn a_template_that_cannot_be_provisioned_fails_the_project() {
    let emulator = Projects::new();
    // One staged object, so the staging bucket itself exists for the row whose KEY is the
    // one thing missing.
    emulator
        .stage_template("present/template.json", &template_declaring("failing-row-data"))
        .await;
    let rows = [
        ("a key nothing holds", staged_url("absent/template.json")),
        (
            "a bucket nothing holds",
            format!("https://s3.{REGION}.amazonaws.com/no-such-staging-bucket/template.json"),
        ),
    ];
    for (ordinal, (case, url)) in rows.iter().enumerate() {
        let project_name = format!("unprovisioned-{ordinal}");
        emulator
            .ok(
                case,
                "CreateProject",
                &json!({
                    "ProjectName": project_name,
                    "TemplateProviders": [{
                        "CfnTemplateProvider": {"TemplateName": "infra", "TemplateURL": url}
                    }]
                }),
            )
            .await;
        let described = emulator.settled(case, &project_name).await;
        let status = str_field(&described, "ProjectStatus");
        assert!(
            status == PROJECT_STATUS_CREATE_FAILED,
            "case {case:?}: expected {PROJECT_STATUS_CREATE_FAILED} for a stack that was not \
             created, got {status} in {described}"
        );
        let detail = cfn_detail(&described);
        assert!(
            field(&detail, "TemplateURL") == json!(url) && field(&detail, "StackDetail") == Value::Null,
            "case {case:?}: expected the provider reported with no stack detail, got {detail}"
        );
    }
}

/// One row of the readiness table: what a project provisions, and what every reader of it
/// must report once the clock and that infrastructure have settled it.
struct Listed {
    case: &'static str,
    /// The project's name, which is what the listing reports it under.
    name: &'static str,
    /// The template provider the create names as `(TemplateName, TemplateURL)`, or `None`
    /// for a project that provisions nothing at all.
    provider: Option<(&'static str, String)>,
    /// The terminal `ProjectStatus` the project settles into.
    status: &'static str,
    /// Whether CloudFormation stood a stack up for the provider, so the project publishes a
    /// `StackDetail` for it.
    stack: bool,
}

/// RULE: a project's `ProjectStatus` and the `StackDetail` of its template provider are both
/// computed from the CloudFormation stack that provider stands up, so every reader reports
/// the same phase off the same record: `ListProjects` summarises the status the stack drove
/// the project to — in the create phase and in the delete phase alike, which is what makes a
/// list-driven wait terminate — and `DescribeProject` publishes that stack's name, its ARN
/// and its status message for as long as the project is held, the completed deletion
/// included.
///
/// The rows differ along what the project provisions: a template whose stack comes up, a
/// template reference CloudFormation cannot resolve, and a project that provisions nothing.
#[tokio::test]
async fn a_list_driven_wait_follows_the_stack_a_template_provider_stands_up() {
    let emulator = Projects::new();
    let staged = emulator
        .stage_template(
            "listed/template.json",
            &template_declaring("listed-project-data"),
        )
        .await;
    let rows = [
        Listed {
            case: "a stack that comes up",
            name: "listed-provisioned",
            provider: Some(("infra", staged)),
            status: PROJECT_STATUS_CREATE_COMPLETED,
            stack: true,
        },
        Listed {
            case: "a template nothing holds",
            name: "listed-unprovisioned",
            provider: Some(("infra", staged_url("listed/absent.json"))),
            status: PROJECT_STATUS_CREATE_FAILED,
            stack: false,
        },
        Listed {
            case: "nothing to provision",
            name: "listed-plain",
            provider: None,
            status: PROJECT_STATUS_CREATE_COMPLETED,
            stack: false,
        },
    ];

    // Every project is created first, so each row's wait is driven by the LISTING alone.
    let mut minted: Vec<String> = Vec::new();
    for row in &rows {
        let mut request = json!({ "ProjectName": row.name });
        if let Some((template_name, url)) = &row.provider {
            request["TemplateProviders"] = json!([{
                "CfnTemplateProvider": {"TemplateName": template_name, "TemplateURL": url}
            }]);
        }
        let created = emulator.ok(row.case, "CreateProject", &request).await;
        minted.push(str_field(&created, "ProjectId"));
    }

    for (row, project_id) in rows.iter().zip(&minted) {
        let summary = emulator
            .listed_until(
                row.case,
                row.name,
                &[
                    PROJECT_STATUS_CREATE_COMPLETED,
                    PROJECT_STATUS_CREATE_FAILED,
                ],
            )
            .await;
        let listed = str_field(&summary, "ProjectStatus");
        assert!(
            listed == row.status,
            "case {:?}: expected the listing to report {}, got {listed} in {summary}",
            row.case,
            row.status
        );
        // The summary and the description are two readers of ONE record, so they agree.
        let described = emulator.describe(row.case, row.name).await;
        let reported = str_field(&described, "ProjectStatus");
        assert!(
            reported == listed,
            "case {:?}: expected the readers to agree on {listed}, got {reported} in {described}",
            row.case
        );

        let Some((template_name, _)) = &row.provider else {
            assert!(
                field(&described, "TemplateProviderDetails") == Value::Null,
                "case {:?}: expected no template provider detail at all, got {described}",
                row.case
            );
            continue;
        };
        let stack_detail = field(&cfn_detail(&described), "StackDetail");
        if !row.stack {
            assert!(
                stack_detail == Value::Null,
                "case {:?}: expected no stack detail for a stack nothing stood up, got \
                 {stack_detail}",
                row.case
            );
            continue;
        }
        let expected_name = stack_named_for(project_id, template_name);
        let stack_id = str_field(&stack_detail, "Id");
        assert!(
            str_field(&stack_detail, "Name") == expected_name
                && stack_id.contains(&format!("stack/{expected_name}/"))
                && field(&stack_detail, "StatusMessage") == json!(row.status),
            "case {:?}: expected the stack {expected_name} published with its ARN and its \
             status {}, got {stack_detail}",
            row.case,
            row.status
        );
        // The stack is CloudFormation's resource: what the project publishes for it is what
        // the service that owns it answers from its own read.
        let held = emulator.stack(&stack_id).await;
        assert!(
            held.as_ref().is_some_and(|(held_name, held_id, held_status)| {
                *held_name == expected_name && *held_id == stack_id && held_status == "CREATE_COMPLETE"
            }),
            "case {:?}: expected CloudFormation to hold the stack {expected_name} up under \
             {stack_id}, got {held:?}",
            row.case
        );

        // The delete phase is published through the same two readers, off the same stack
        // record: the listing carries the deletion's terminal status, and the stack detail
        // is still the one the project stood up, now reporting the removal.
        emulator
            .ok(row.case, "DeleteProject", &json!({ "ProjectName": row.name }))
            .await;
        let summary = emulator
            .listed_until(
                row.case,
                row.name,
                &[
                    PROJECT_STATUS_DELETE_COMPLETED,
                    PROJECT_STATUS_DELETE_FAILED,
                ],
            )
            .await;
        let listed = str_field(&summary, "ProjectStatus");
        assert!(
            listed == PROJECT_STATUS_DELETE_COMPLETED,
            "case {:?}: expected the listing to report {PROJECT_STATUS_DELETE_COMPLETED} once \
             the stack is gone, got {listed} in {summary}",
            row.case
        );
        let stack_detail = field(&cfn_detail(&emulator.describe(row.case, row.name).await), "StackDetail");
        assert!(
            str_field(&stack_detail, "Name") == expected_name
                && str_field(&stack_detail, "Id") == stack_id
                && field(&stack_detail, "StatusMessage") == json!(PROJECT_STATUS_DELETE_COMPLETED),
            "case {:?}: expected the deleted project to still publish the stack \
             {expected_name} as {PROJECT_STATUS_DELETE_COMPLETED}, got {stack_detail}",
            row.case
        );
    }
}

/// One row of the Service Catalog table: what the create names of the product it launches.
struct Launched {
    case: &'static str,
    /// The bucket the product's own template declares, which is what the launch creates.
    declares: &'static str,
    /// Whether the create names the product version, rather than leaving SageMaker to
    /// default it to the product's latest.
    names_version: bool,
    /// Whether the create names the launch path.
    names_path: bool,
}

/// RULE: the product a create names IS a Service Catalog provisioned product — the project
/// reports the id and the status Service Catalog answers for it, and reaches
/// `CreateCompleted` only once that product is `AVAILABLE` — and the version launched is the
/// one the request named, or "the latest provisioning artifact ID of the product" when it
/// named none.
///
/// The rows differ along what the rule generalises over: whether the create names the
/// product version and the launch path, each against its own product in the catalogue.
///
/// It runs on a thread of its own carrying [`DEEP_CALL_STACK_BYTES`]: a project's launch is
/// the deepest chain this service makes in process (SageMaker -> Service Catalog ->
/// CloudFormation -> Amazon S3), the way CloudFormation's own deepest-chain suite does.
#[test]
fn a_project_reports_the_product_service_catalog_provisions_for_it() {
    std::thread::Builder::new()
        .name("sagemaker-project-product-launch".to_string())
        .stack_size(DEEP_CALL_STACK_BYTES)
        .spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime")
                .block_on(the_launched_products())
        })
        .expect("the suite's own thread")
        .join()
        .expect("the suite ran to completion");
}

/// How much stack the deepest in-process chain of a project's creation needs: the same
/// allowance CloudFormation's own deep-chain suite runs under.
const DEEP_CALL_STACK_BYTES: usize = 16 * 1024 * 1024;

async fn the_launched_products() {
    let emulator = Projects::new();
    let rows = [
        Launched {
            case: "the latest version by default",
            declares: "project-product-default-data",
            names_version: false,
            names_path: false,
        },
        Launched {
            case: "the version and the path the request names",
            declares: "project-product-named-data",
            names_version: true,
            names_path: true,
        },
    ];
    for (ordinal, row) in rows.iter().enumerate() {
        let project_name = format!("productized-{ordinal}");
        let (product_id, artifact_id, path_id) = emulator
            .given_launchable_product(
                row.case,
                &format!("ml-pipeline-product-{ordinal}"),
                &format!("product-{ordinal}/template.json"),
                &template_declaring(row.declares),
            )
            .await;
        let mut details = json!({"ProductId": product_id});
        if row.names_version {
            details["ProvisioningArtifactId"] = json!(artifact_id);
        }
        if row.names_path {
            details["PathId"] = json!(path_id);
        }
        let created = emulator
            .ok(
                row.case,
                "CreateProject",
                &json!({
                    "ProjectName": project_name,
                    "ServiceCatalogProvisioningDetails": details
                }),
            )
            .await;
        let project_id = str_field(&created, "ProjectId");

        // The launch IS in flight the moment the create answers.
        let fresh = emulator.describe(row.case, &project_name).await;
        let fresh_status = str_field(&fresh, "ProjectStatus");
        assert!(
            fresh_status == PROJECT_STATUS_CREATE_IN_PROGRESS,
            "case {:?}: expected {PROJECT_STATUS_CREATE_IN_PROGRESS} straight after the create, \
             got {fresh_status} in {fresh}",
            row.case
        );

        let described = emulator.settled(row.case, &project_name).await;
        let status = str_field(&described, "ProjectStatus");
        assert!(
            status == PROJECT_STATUS_CREATE_COMPLETED,
            "case {:?}: expected {PROJECT_STATUS_CREATE_COMPLETED}, got {status} in {described}",
            row.case
        );
        assert!(
            field(&described, "ProjectType") == json!(PROJECT_TYPE_CLASSIC),
            "case {:?}: expected a CLASSIC project, got {described}",
            row.case
        );
        // The version launched is the one named, or the product's latest resolved for a
        // request that named none: either way the project reports the version it used.
        let provisioning = field(&described, "ServiceCatalogProvisioningDetails");
        assert!(
            field(&provisioning, "ProductId") == json!(product_id)
                && field(&provisioning, "ProvisioningArtifactId") == json!(artifact_id)
                && field(&provisioning, "PathId")
                    == if row.names_path {
                        json!(path_id)
                    } else {
                        Value::Null
                    },
            "case {:?}: expected the product and the version {artifact_id} launched, got \
             {provisioning}",
            row.case
        );

        // The provisioned product is Service Catalog's resource: what the project reports
        // for it has to be what the service that owns it answers from its own read.
        let reported = field(&described, "ServiceCatalogProvisionedProductDetails");
        let provisioned_id = str_field(&reported, "ProvisionedProductId");
        let held = emulator.provisioned_product(&provisioned_id).await;
        let Some((held_id, held_name, held_status)) = held else {
            panic!(
                "case {:?}: Service Catalog holds no provisioned product under the reported id \
                 {provisioned_id}",
                row.case
            );
        };
        assert!(
            held_id == provisioned_id && held_name == format!("{project_name}-{project_id}"),
            "case {:?}: expected the provisioned product of this project, got ({held_id}, \
             {held_name})",
            row.case
        );
        assert!(
            held_status == "AVAILABLE"
                && field(&reported, "ProvisionedProductStatusMessage") == json!(held_status),
            "case {:?}: expected the status Service Catalog reports, got {held_status} against \
             {reported}",
            row.case
        );
        // The bucket the product's template declares belongs to the service that owns it, so
        // the launch that reports itself available stood something up.
        let (status, answered) = emulator.s3("HEAD", &format!("/{}", row.declares), &[]).await;
        assert!(
            (200..300).contains(&status),
            "case {:?}: expected the bucket {} the launch created, got {status} {}",
            row.case,
            row.declares,
            String::from_utf8_lossy(&answered)
        );
    }
}

/// RULE: a product Service Catalog will not provision leaves the project in the terminal
/// `CreateFailed` — the infrastructure it was created to provision is not there — and the
/// project reports no provisioned product at all, there being none to report.
///
/// The row is a version the product it names does not have: a `ProductId` that resolves to
/// no product this caller can launch is refused at create time instead
/// ([`a_product_that_does_not_resolve_is_refused`]), so the project is never minted for it.
#[tokio::test]
async fn a_product_the_catalogue_will_not_provision_fails_the_project() {
    let emulator = Projects::new();
    let (product_id, _, _) = emulator
        .given_launchable_product(
            "a version the product does not have",
            "ml-pipeline-product",
            "unlaunchable/template.json",
            &template_declaring("unlaunchable-row-data"),
        )
        .await;
    let rows = [(
        "a version the product does not have",
        json!({"ProductId": product_id, "ProvisioningArtifactId": "pa-nosuchversion"}),
    )];
    for (ordinal, (case, details)) in rows.iter().enumerate() {
        let project_name = format!("unlaunched-{ordinal}");
        emulator
            .ok(
                case,
                "CreateProject",
                &json!({
                    "ProjectName": project_name,
                    "ServiceCatalogProvisioningDetails": details
                }),
            )
            .await;
        let described = emulator.settled(case, &project_name).await;
        let status = str_field(&described, "ProjectStatus");
        assert!(
            status == PROJECT_STATUS_CREATE_FAILED,
            "case {case:?}: expected {PROJECT_STATUS_CREATE_FAILED} for a product that was not \
             provisioned, got {status} in {described}"
        );
        assert!(
            field(&described, "ServiceCatalogProvisionedProductDetails") == Value::Null,
            "case {case:?}: expected no provisioned product reported, got {described}"
        );
        assert!(
            field(&field(&described, "ServiceCatalogProvisioningDetails"), "ProductId")
                == field(details, "ProductId"),
            "case {case:?}: expected the product the create named, got {described}"
        );
    }
}

/// One row of the repository table: what a `STANDARD` project's create says about the
/// repository its code lives in.
struct Repository {
    case: &'static str,
    project: &'static str,
    /// The repository the create names, which must already exist, or `None` to leave
    /// SageMaker to create one for the project.
    names: Option<&'static str>,
    /// Whether the named repository is held in CodeCommit before the project is created.
    held: bool,
}

/// RULE: a `STANDARD` project's source code repository is a CodeCommit repository — the one
/// its configuration names, which must already exist, or one SageMaker creates for it named
/// `sagemaker-` followed by the project id — and the project reports the HTTPS clone URL
/// CodeCommit announces for that repository. A repository that is not there leaves the
/// project `CreateFailed` with the reason in `ProjectConfigDetails$StatusMessage`, and no
/// clone URL.
///
/// The rows differ along what the rule generalises over: whether the create names a
/// repository, and whether the repository it names is one CodeCommit holds.
#[tokio::test]
async fn a_standard_project_reports_the_repository_code_commit_holds() {
    let emulator = Projects::new();
    let rows = [
        Repository {
            case: "a repository SageMaker creates",
            project: "repo-created",
            names: None,
            held: false,
        },
        Repository {
            case: "an existing repository the create names",
            project: "repo-named",
            names: Some("ml-pipeline"),
            held: true,
        },
        Repository {
            case: "a repository nothing holds",
            project: "repo-absent",
            names: Some("no-such-repository"),
            held: false,
        },
    ];
    for row in &rows {
        let named_url = match (row.names, row.held) {
            (Some(name), true) => Some(emulator.given_repository(row.case, name).await),
            _ => None,
        };
        let mut request = json!({"ProjectName": row.project});
        request["ProjectConfig"] = match row.names {
            Some(name) => json!({
                "RepositoryConfig": {"CodeCommitConfig": {"RepositoryName": name}}
            }),
            None => json!({}),
        };
        let created = emulator.ok(row.case, "CreateProject", &request).await;
        let project_id = str_field(&created, "ProjectId");

        let described = emulator.settled(row.case, row.project).await;
        let status = str_field(&described, "ProjectStatus");
        let details = field(&described, "ProjectConfigDetails");
        let Some(expected_url) = named_url.or(match row.names {
            // The repository SageMaker creates for a project that named none, read back
            // through CodeCommit's own API under the name the model documents.
            None => emulator
                .repository(&format!("sagemaker-{project_id}"))
                .await,
            Some(_) => None,
        }) else {
            // The row whose repository is not there: nothing was set up, so the creation
            // failed and the reason travels in the member that carries it.
            assert!(
                status == PROJECT_STATUS_CREATE_FAILED,
                "case {:?}: expected {PROJECT_STATUS_CREATE_FAILED} for a repository nothing \
                 holds, got {status} in {described}",
                row.case
            );
            assert!(
                field(&details, "RepositoryUrl") == Value::Null
                    && field(&details, "StatusMessage") != Value::Null,
                "case {:?}: expected no clone URL and a status message, got {details}",
                row.case
            );
            continue;
        };
        assert!(
            status == PROJECT_STATUS_CREATE_COMPLETED,
            "case {:?}: expected {PROJECT_STATUS_CREATE_COMPLETED}, got {status} in {described}",
            row.case
        );
        assert!(
            field(&described, "ProjectType") == json!(PROJECT_TYPE_STANDARD),
            "case {:?}: expected a STANDARD project, got {described}",
            row.case
        );
        assert!(
            field(&details, "RepositoryUrl") == json!(expected_url),
            "case {:?}: expected the clone URL CodeCommit announces ({expected_url}), got \
             {details}",
            row.case
        );
        assert!(
            field(&details, "StatusMessage") == Value::Null,
            "case {:?}: expected no status message for a creation that did not fail, got \
             {details}",
            row.case
        );
        if let Some(name) = row.names {
            assert!(
                field(&field(&details, "RepositoryConfig"), "CodeCommitConfig")
                    == json!({"RepositoryName": name}),
                "case {:?}: expected the repository the create named, got {details}",
                row.case
            );
        }
    }
}

/// RULE: a `ProjectName` the account holds no project under is refused by the reader — 400
/// `ValidationException` naming the ARN that name resolves to — whatever the name looks
/// like, and a name whose project was never created is not resolved by another project's
/// record.
#[tokio::test]
async fn a_project_the_account_does_not_hold_is_refused() {
    let emulator = Projects::new();
    emulator
        .ok("a stored project", "CreateProject", &json!({"ProjectName": "stored"}))
        .await;
    let names = ["absent", "stored-too", "a", "0", "Stored"];
    for name in names {
        let (status, refused) = emulator
            .call("DescribeProject", &json!({"ProjectName": name}))
            .await;
        assert!(
            status == 400,
            "case {name:?}: expected HTTP 400 for a project nothing holds, got {status} with \
             {refused}"
        );
        let code = error_code(&refused);
        assert!(
            code == "ValidationException",
            "case {name:?}: expected a ValidationException, got {code} with {refused}"
        );
        let answered = message(&refused);
        let expected = project_not_found(REGION, name);
        assert!(
            answered == expected,
            "case {name:?}: expected the message {expected:?}, got {answered:?}"
        );
    }
}

/// RULE: a `ServiceCatalogProvisioningDetails.ProductId` that does not resolve to a product
/// this caller can launch is REFUSED at create time — 400 `ValidationException` naming the
/// product the request carried — and no project is minted for it.
///
/// The rows differ along why the product does not resolve: ids of several shapes that the
/// catalogue holds nothing under (including one at `ServiceCatalogEntityId`'s 100-character
/// ceiling and one carrying the underscore its pattern admits), and a product the catalogue
/// DOES hold that no portfolio makes reachable — the access half of the one sentence the
/// refusal words both halves as.
#[tokio::test]
async fn a_product_that_does_not_resolve_is_refused() {
    let emulator = Projects::new();
    let unreachable = emulator
        .given_unreachable_product("a product in no portfolio", "unportfolioed-product")
        .await;
    let rows = [
        ("a product the catalogue does not hold", "prod-nosuchproduct".to_string()),
        ("a short id", "p".to_string()),
        ("an id with an underscore", "prod_0a1b2c3d4e5f6".to_string()),
        ("an id at the modelled ceiling", "p".repeat(100)),
        ("a product in no portfolio", unreachable),
    ];
    for (ordinal, (case, product_id)) in rows.iter().enumerate() {
        let project_name = format!("unresolved-{ordinal}");
        let (status, refused) = emulator
            .call(
                "CreateProject",
                &json!({
                    "ProjectName": project_name,
                    "ServiceCatalogProvisioningDetails": {"ProductId": product_id}
                }),
            )
            .await;
        assert!(
            status == 400,
            "case {case:?}: expected HTTP 400 for a product that does not resolve, got {status} \
             with {refused}"
        );
        let code = error_code(&refused);
        assert!(
            code == "ValidationException",
            "case {case:?}: expected a ValidationException, got {code} with {refused}"
        );
        let answered = message(&refused);
        let expected = product_does_not_resolve(product_id);
        assert!(
            answered == expected,
            "case {case:?}: expected the message {expected:?}, got {answered:?}"
        );
        // Nothing was minted: the project the refused request named is not there to read.
        let (status, described) = emulator
            .call("DescribeProject", &json!({"ProjectName": project_name}))
            .await;
        assert!(
            status == 400 && message(&described) == project_not_found(REGION, &project_name),
            "case {case:?}: expected no project minted for a refused create, got {status} with \
             {described}"
        );
    }
}

/// RULE: a deleted project moves to `DeleteInProgress` and then to the terminal
/// `DeleteCompleted` once the infrastructure it provisioned is itself gone — the stack's own
/// status follows into the same vocabulary — a second delete of a project already on its way
/// out is the modelled `ConflictException`, a name the account holds no project under is
/// refused, and the name of a completed deletion is free for a new project.
#[tokio::test]
async fn a_deleted_project_reports_its_removal_and_frees_its_name() {
    let emulator = Projects::new();
    let project_name = "deleted-project";
    let template_name = "handle-stack";
    let url = emulator
        .stage_template(
            "deleted/template.json",
            &template_declaring("deleted-project-data"),
        )
        .await;
    let created = emulator
        .ok(
            "the created project",
            "CreateProject",
            &json!({
                "ProjectName": project_name,
                "TemplateProviders": [{
                    "CfnTemplateProvider": {"TemplateName": template_name, "TemplateURL": url}
                }]
            }),
        )
        .await;
    let project_id = str_field(&created, "ProjectId");
    let described = emulator.settled("the created project", project_name).await;
    assert!(
        str_field(&described, "ProjectStatus") == PROJECT_STATUS_CREATE_COMPLETED,
        "expected the project to come up before it is deleted, got {described}"
    );
    let stack_id = str_field(&field(&cfn_detail(&described), "StackDetail"), "Id");

    // A name the account holds no project under is refused by this writer too.
    let (status, refused) = emulator
        .call("DeleteProject", &json!({"ProjectName": "no-such-project"}))
        .await;
    assert!(
        status == 400
            && error_code(&refused) == "ValidationException"
            && message(&refused) == project_not_found(REGION, "no-such-project"),
        "expected the reader's refusal for a project nothing holds, got {status} with {refused}"
    );

    emulator
        .ok("the delete", "DeleteProject", &json!({"ProjectName": project_name}))
        .await;

    // The removal IS in flight the moment the delete answers: a caller acting straight after
    // it observes the transient status.
    let fresh = emulator.describe("the delete", project_name).await;
    assert!(
        str_field(&fresh, "ProjectStatus") == PROJECT_STATUS_DELETE_IN_PROGRESS,
        "expected {PROJECT_STATUS_DELETE_IN_PROGRESS} straight after the delete, got {fresh}"
    );
    // A project already on its way out cannot take a second deletion.
    let (status, refused) = emulator
        .call("DeleteProject", &json!({"ProjectName": project_name}))
        .await;
    assert!(
        status == 400 && error_code(&refused) == "ConflictException",
        "expected a ConflictException for a deletion already in flight, got {status} with \
         {refused}"
    );

    let deleted = emulator.deleted("the delete", project_name).await;
    let status = str_field(&deleted, "ProjectStatus");
    assert!(
        status == PROJECT_STATUS_DELETE_COMPLETED,
        "expected {PROJECT_STATUS_DELETE_COMPLETED} once the removal is done, got {status} in \
         {deleted}"
    );
    // The stack of the project's template provider is CloudFormation's resource: the project
    // reports its status in the project vocabulary, and that service answers that the stack
    // really was taken away.
    assert!(
        field(&field(&cfn_detail(&deleted), "StackDetail"), "StatusMessage")
            == json!(PROJECT_STATUS_DELETE_COMPLETED),
        "expected the stack's status as {PROJECT_STATUS_DELETE_COMPLETED}, got {deleted}"
    );
    let held = emulator.stack(&stack_id).await;
    let Some((_, _, held_status)) = held else {
        panic!("CloudFormation holds no record of the stack {stack_id} it was asked to delete");
    };
    assert!(
        held_status == "DELETE_COMPLETE",
        "expected CloudFormation to have taken the stack away, got {held_status}"
    );

    // The name is free again, and the project created under it is a NEW project rather than
    // the record the deletion left behind.
    let recreated = emulator
        .ok("the re-create", "CreateProject", &json!({"ProjectName": project_name}))
        .await;
    let recreated_id = str_field(&recreated, "ProjectId");
    assert!(
        recreated_id != project_id,
        "expected a new project id for the re-created project, got {recreated_id}"
    );
    let described = emulator.describe("the re-create", project_name).await;
    assert!(
        str_field(&described, "ProjectId") == recreated_id
            && str_field(&described, "ProjectStatus") == PROJECT_STATUS_CREATE_IN_PROGRESS
            && field(&described, "TemplateProviderDetails") == Value::Null,
        "expected the re-created project rather than the deleted one, got {described}"
    );
}
