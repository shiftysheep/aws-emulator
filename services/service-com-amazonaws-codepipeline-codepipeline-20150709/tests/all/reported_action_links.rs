// SPDX-License-Identifier: CC0-1.0

//! WHICH page the deep link an action's state carries names, and on WHOSE host.
//!
//! The rule under test: `ActionState$entityUrl` is the action type's published
//! `entityUrlTemplate` RESOLVED for the action and the read — the console substitution point
//! (`{Console}`) to the AWS management console of the partition the Region read for belongs to,
//! `{Region}` to that Region, and every `{Config:<property>}` reference to the action's
//! configuration value for that property — so the reported link carries the published page's
//! own fixed path, query and fragment on a console endpoint, and never on the address the
//! reading request was served at. A template that names its OWN host — a partner's page, or one
//! a caller registered — keeps that host, because that text is reported rather than composed,
//! and an action type publishing no template reports no link at all. The TEMPLATE a listing
//! publishes is the other end and carries both points as they stand, because that text is a
//! template its reader resolves rather than a link this service hands the caller.
//!
//! The rows span what the rule generalises over: the action type (a source, an invoke, a
//! deploy, an approval gate that publishes no template, a partner integration whose template
//! names the partner's own host, and ones the CALLER registered, whose template names its
//! system in each of the three forms a URL reference can take plus one that names the
//! console), the configuration values its references resolve to, the Region the state is read
//! in — across three partitions — and the endpoint the reading request addressed (an address
//! with a port, a loopback name, a bracketed IPv6 literal, one of AWS's own hostnames on an
//! emulator served at a port, an in-process caller on a served emulator, and an emulator
//! served on no port at all), which the link's authority does NOT follow.
//!
//! Every assertion goes through the router, and every published template is read back out of
//! `ListActionTypes` rather than written out here: what is asserted is that the state resolves
//! the PUBLISHED template for the action, with the rows the issue cited pinned to the literal
//! URL they must report.

use serde_json::{json, Value};

use crate::pipeline_lifecycle::{build_stage, source_stage, Emulator, ROLE_ARN};

/// The scheme a console deep link is dialled over: the AWS management console is served over
/// HTTPS and nothing else, so both ends of a published template carry this scheme.
const CONSOLE_SCHEME: &str = "https://";

/// The two substitution points a published settings template writes for the console a link
/// opens in and the Region that console is read in, which the link an action's state reports
/// is the resolution of.
///
/// Source: the templates `ListActionTypes` publishes and `CreateCustomActionType` accepts,
/// written out here rather than read off the implementation.
const CONSOLE_POINT: &str = "{Console}";
const REGION_POINT: &str = "{Region}";

/// The AWS management console base of a Region's partition, written out here rather than
/// read off the implementation.
///
/// A published template does NOT carry it — a listing publishes the console as the `{Console}`
/// point its reader resolves — and the link an action's state reports is that point resolved
/// onto it, which is the rule this suite is about.
///
/// Source: the console host of each partition whose Regions carry a label prefix of their own
/// — `console.amazonaws.cn` for the China Regions (`cn-`) and `console.amazonaws-us-gov.com`
/// for the GovCloud Regions (`us-gov-`) — and `console.aws.amazon.com` for every Region of
/// the commercial partition.
pub(crate) fn console_base(region: &str) -> String {
    let host = if region.starts_with("cn-") {
        "console.amazonaws.cn"
    } else if region.starts_with("us-gov-") {
        "console.amazonaws-us-gov.com"
    } else {
        "console.aws.amazon.com"
    };
    format!("{CONSOLE_SCHEME}{host}")
}

/// One row of the table.
struct Row {
    case: &'static str,
    /// The base URL the emulator publishes, when it is served on a port.
    base: Option<&'static str>,
    /// The endpoint the reading request addressed.
    host: Option<&'static str>,
    /// The Region every call of the row is signed for.
    region: &'static str,
    /// The `ActionTypeId` of the action under test, and the owner filter the listing
    /// reports it under.
    category: &'static str,
    owner: &'static str,
    provider: &'static str,
    /// The action's own configuration — what the template's references resolve to.
    configuration: Value,
    /// Whether the action takes the source stage's artifact (its action type's
    /// `inputArtifactDetails` minimum).
    input_artifact: bool,
    /// The `entityUrlTemplate` to REGISTER the action type with, for a row whose owner is
    /// `Custom` — the template text is the caller's, so the forms a `UrlTemplate` may take
    /// are a row's to vary. `None` for an action type the service publishes itself.
    registered_template: Option<&'static str>,
    /// The link the row's read must report, written out in full. `None` for a row that is
    /// asserted against the published template alone.
    expected_url: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        // The two action types the issue cited, each pinned to the link it must report.
        Row {
            case: "a CodeCommit source read on the loopback data port",
            base: None,
            host: Some("127.0.0.1:37915"),
            region: "us-west-2",
            category: "Source",
            owner: "AWS",
            provider: "CodeCommit",
            configuration: json!({"RepositoryName": "etl-repo", "BranchName": "main"}),
            input_artifact: false,
            registered_template: None,
            expected_url: Some(
                "https://console.aws.amazon.com/codesuite/codecommit/repositories/\
                 etl-repo/browse/main?region=us-west-2",
            ),
        },
        Row {
            case: "a Lambda invoke read through a loopback name",
            base: None,
            host: Some("localhost:9297"),
            region: "us-east-1",
            category: "Invoke",
            owner: "AWS",
            provider: "Lambda",
            configuration: json!({"FunctionName": "transform", "UserParameters": "{}"}),
            input_artifact: false,
            registered_template: None,
            expected_url: Some(
                "https://console.aws.amazon.com/lambda/home?region=us-east-1\
                 #/functions/transform",
            ),
        },
        // An action type the issue did not cite, whose template carries its reference in a
        // path segment and the Region in the query.
        Row {
            case: "an S3 deploy read over an IPv6 loopback",
            base: None,
            host: Some("[::1]:9297"),
            region: "eu-west-2",
            category: "Deploy",
            owner: "AWS",
            provider: "S3",
            configuration: json!({
                "BucketName": "deploy-target",
                "Extract": "true",
                "ObjectKey": "app/release.zip",
            }),
            input_artifact: true,
            registered_template: None,
            expected_url: Some(
                "https://console.aws.amazon.com/s3/buckets/deploy-target?region=eu-west-2",
            ),
        },
        // The same deploy action in a CHINA Region: the Region is the template's own
        // substitution point, and the console the link opens on is that Region's partition's.
        Row {
            case: "an S3 deploy read in a China Region",
            base: None,
            host: Some("127.0.0.1:37915"),
            region: "cn-north-1",
            category: "Deploy",
            owner: "AWS",
            provider: "S3",
            configuration: json!({"BucketName": "deploy-target", "Extract": "true"}),
            input_artifact: true,
            registered_template: None,
            expected_url: Some(
                "https://console.amazonaws.cn/s3/buckets/deploy-target?region=cn-north-1",
            ),
        },
        // And in a GOVCLOUD Region, read by an in-process caller on an emulator served on
        // no port at all: the console a link opens on is a fact about the Region, not about
        // the endpoint the read arrived at.
        Row {
            case: "a Lambda invoke read in a GovCloud Region on an unserved emulator",
            base: None,
            host: None,
            region: "us-gov-west-1",
            category: "Invoke",
            owner: "AWS",
            provider: "Lambda",
            configuration: json!({"FunctionName": "transform"}),
            input_artifact: false,
            registered_template: None,
            expected_url: Some(
                "https://console.amazonaws-us-gov.com/lambda/home\
                 ?region=us-gov-west-1#/functions/transform",
            ),
        },
        // A read that addressed one of AWS's OWN hostnames on an emulator served at a port:
        // neither address reaches the link, which names the console of the Region read for.
        Row {
            case: "a Lambda invoke read at an AWS hostname on a served emulator",
            base: Some("https://127.0.0.1:9443"),
            host: Some("codepipeline.us-west-2.amazonaws.com"),
            region: "us-west-2",
            category: "Invoke",
            owner: "AWS",
            provider: "Lambda",
            configuration: json!({"FunctionName": "transform"}),
            input_artifact: false,
            registered_template: None,
            expected_url: Some(
                "https://console.aws.amazon.com/lambda/home?region=us-west-2\
                 #/functions/transform",
            ),
        },
        Row {
            case: "a Step Functions invoke on an emulator served at its data port",
            base: Some("https://127.0.0.1:9443"),
            host: None,
            region: "ap-southeast-1",
            category: "Invoke",
            owner: "AWS",
            provider: "StepFunctions",
            configuration: json!({
                "StateMachineArn": "arn:aws:states:ap-southeast-1:000000000000:stateMachine:etl",
            }),
            input_artifact: false,
            registered_template: None,
            expected_url: None,
        },
        // A partner integration, whose published template names the PARTNER's own host: that
        // text is the partner's own, so the link reports it as published — the console point
        // is the only one a reported link resolves an authority for.
        Row {
            case: "a GitHub source action, whose template names the partner's host",
            base: None,
            host: Some("127.0.0.1:37915"),
            region: "us-east-2",
            category: "Source",
            owner: "ThirdParty",
            provider: "GitHub",
            configuration: json!({
                "Owner": "an-org",
                "Repo": "etl",
                "Branch": "release",
                "OAuthToken": "token",
            }),
            input_artifact: false,
            registered_template: None,
            expected_url: Some("https://github.com/an-org/etl/tree/release"),
        },
        Row {
            case: "an approval gate, whose action type publishes no template",
            base: None,
            host: Some("127.0.0.1:41001"),
            region: "us-east-1",
            category: "Approval",
            owner: "AWS",
            provider: "Manual",
            configuration: json!({"CustomData": "ship it"}),
            input_artifact: false,
            registered_template: None,
            expected_url: None,
        },
        // The three forms a registered `UrlTemplate` can name its system in — a scheme and
        // an authority, an authority alone, and a reference with neither — plus one naming
        // the console, whose console point a reported link resolves the way a published
        // template's own does.
        Row {
            case: "a registered template naming a scheme and a host, served on no port",
            base: None,
            host: None,
            region: "us-east-2",
            category: "Test",
            owner: "Custom",
            provider: "Nightly-Suite_1",
            configuration: json!({"JobName": "nightly"}),
            input_artifact: false,
            registered_template: Some("https://ci.example.test/jobs/{Config:JobName}/runs"),
            expected_url: Some("https://ci.example.test/jobs/nightly/runs"),
        },
        Row {
            case: "a registered template naming a host and no scheme",
            base: None,
            host: Some("127.0.0.1:37915"),
            region: "us-east-2",
            category: "Test",
            owner: "Custom",
            provider: "Nightly-Suite_2",
            configuration: json!({"JobName": "weekly"}),
            input_artifact: false,
            registered_template: Some("//ci.example.test/jobs/{Config:JobName}/runs"),
            expected_url: Some("//ci.example.test/jobs/weekly/runs"),
        },
        Row {
            case: "a registered template naming a path and no host at all",
            base: None,
            host: Some("localhost:9297"),
            region: "us-east-2",
            category: "Test",
            owner: "Custom",
            provider: "Nightly-Suite_3",
            configuration: json!({"JobName": "hourly"}),
            input_artifact: false,
            registered_template: Some("jobs/{Config:JobName}/runs"),
            expected_url: Some("jobs/hourly/runs"),
        },
        Row {
            case: "a registered template naming the console and the Region",
            base: None,
            host: Some("127.0.0.1:41001"),
            region: "ap-northeast-1",
            category: "Test",
            owner: "Custom",
            provider: "Nightly-Suite_4",
            configuration: json!({"JobName": "nightly-2"}),
            input_artifact: false,
            registered_template: Some(
                "{Console}/codesuite/settings/{Config:JobName}?region={Region}",
            ),
            expected_url: Some(
                "https://console.aws.amazon.com/codesuite/settings/nightly-2\
                 ?region=ap-northeast-1",
            ),
        },
    ]
}

/// The action under test, as a declared action of its own stage.
fn action_of(row: &Row) -> Value {
    let mut action = json!({
        "name": "Subject",
        "actionTypeId": {
            "category": row.category,
            "owner": row.owner,
            "provider": row.provider,
            "version": "1",
        },
        "configuration": row.configuration,
    });
    if row.input_artifact {
        action["inputArtifacts"] = json!([{"name": "SourceOut"}]);
    }
    if row.category == "Source" {
        action["outputArtifacts"] = json!([{"name": "SourceOut"}]);
    }
    action
}

/// The declaration the row's action is read out of, and the stage the state reports it
/// under: a source action is the pipeline's own source stage, and any other action acts on
/// what a source stage before it fetched (`state::validate_declaration` holds a
/// declaration to both).
fn declaration_of(row: &Row, name: &str) -> (Value, usize) {
    let (stages, stage_index) = if row.category == "Source" {
        (
            vec![
                json!({"name": "Source", "actions": [action_of(row)]}),
                build_stage("Build", 1),
            ],
            0,
        )
    } else {
        (
            vec![
                source_stage("Source"),
                json!({"name": "Subject", "actions": [action_of(row)]}),
            ],
            1,
        )
    };
    (
        json!({
            "name": name,
            "roleArn": ROLE_ARN,
            "artifactStore": {"type": "S3", "location": "my-bucket"},
            "stages": stages,
        }),
        stage_index,
    )
}

/// `template` with every `{Config:<property>}` reference replaced by `configuration`'s value
/// for that property, and nothing else filled in.
///
/// A published template carries the console and the Region as the two points its reader
/// resolves, so WHERE the link opens and which Region it names is [`reported_from`]'s
/// question.
pub(crate) fn resolved(template: &str, configuration: &Value) -> String {
    let mut link = template.to_string();
    for (property, value) in configuration.as_object().into_iter().flatten() {
        let value = value.as_str().unwrap_or_default();
        link = link.replace(&format!("{{Config:{property}}}"), value);
    }
    link
}

/// The link an action's state must report for the template a listing publishes for its action
/// type: that template with the action's own references filled in ([`resolved`]), its console
/// point opened on the management console of `region`'s partition ([`console_base`]) and its
/// Region point naming `region`, the Region the state is read for.
///
/// A published template that names its own host carries neither point, so it is reported as
/// published — which is the other half of the rule.
pub(crate) fn reported_from(template: &str, configuration: &Value, region: &str) -> String {
    resolved(template, configuration)
        .replace(CONSOLE_POINT, &console_base(region))
        .replace(REGION_POINT, region)
}

/// The `entityUrlTemplate` the listing publishes for one action type in `region`, or
/// `None` when that action type publishes none.
async fn published_template(emulator: &Emulator, row: &Row) -> Option<String> {
    let catalog = emulator
        .ok_addressed(
            row.region,
            row.host,
            "ListActionTypes",
            &json!({"actionOwnerFilter": row.owner}),
        )
        .await;
    catalog["actionTypes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|entry| {
            entry["id"]["category"] == json!(row.category)
                && entry["id"]["provider"] == json!(row.provider)
        })
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: the listing publishes the action type under test, got {catalog}",
                row.case
            )
        })["settings"]["entityUrlTemplate"]
        .as_str()
        .map(str::to_string)
}

/// Register the row's action type when the CALLER owns it, with the template the row
/// names.
async fn register_if_custom(emulator: &Emulator, row: &Row) {
    let Some(template) = row.registered_template else {
        return;
    };
    emulator
        .ok_addressed(
            row.region,
            row.host,
            "CreateCustomActionType",
            &json!({
                "category": row.category,
                "provider": row.provider,
                "version": "1",
                "settings": {
                    "entityUrlTemplate": template,
                },
                "configurationProperties": [{
                    "name": "JobName",
                    "required": true,
                    "key": true,
                    "secret": false,
                    "queryable": false,
                }],
                "inputArtifactDetails": {"minimumCount": 0, "maximumCount": 1},
                "outputArtifactDetails": {"minimumCount": 0, "maximumCount": 1},
            }),
        )
        .await;
}

/// The `entityUrl` the stored pipeline `pipeline` reports for the row's action, read at the
/// endpoint `host`.
async fn link_read_at(
    emulator: &Emulator,
    row: &Row,
    pipeline: &str,
    host: Option<&str>,
) -> Option<String> {
    let (_declaration, stage_index) = declaration_of(row, pipeline);
    let state = emulator
        .ok_addressed(
            row.region,
            host,
            "GetPipelineState",
            &json!({"name": pipeline}),
        )
        .await;
    state["stageStates"][stage_index]["actionStates"][0]
        .get("entityUrl")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The `entityUrl` the row's pipeline reports for its action under test, and the template
/// the listing publishes for that action type.
async fn reported_link(
    emulator: &Emulator,
    row: &Row,
    pipeline: &str,
) -> (Option<String>, Option<String>) {
    let (declaration, _stage_index) = declaration_of(row, pipeline);
    emulator
        .ok_addressed(
            row.region,
            row.host,
            "CreatePipeline",
            &json!({"pipeline": declaration}),
        )
        .await;
    let template = published_template(emulator, row).await;
    let reported = link_read_at(emulator, row, pipeline, row.host).await;
    (reported, template)
}

#[tokio::test]
async fn an_action_state_links_the_page_its_action_types_template_names() {
    for (index, row) in rows().into_iter().enumerate() {
        let emulator = Emulator::served_at(row.base);
        register_if_custom(&emulator, &row).await;

        let pipeline = format!("linked-{index}");
        let (reported, template) = reported_link(&emulator, &row, &pipeline).await;

        let Some(template) = template else {
            assert_eq!(
                reported, None,
                "case {:?}: the action type publishes no template, so the state reports no \
                 link, got {reported:?}",
                row.case
            );
            continue;
        };

        let expected = reported_from(&template, &row.configuration, row.region);
        assert!(
            !expected.contains("{Config:")
                && !expected.contains("{Region}")
                && !expected.contains("{Console}"),
            "case {:?}: every reference of the published template is resolved by the \
             action's configuration and the Region read for, got {expected:?}",
            row.case
        );
        assert_eq!(
            reported.as_deref(),
            Some(expected.as_str()),
            "case {:?}: expected the published template resolved for the action \
             ({expected:?}), got {reported:?}",
            row.case
        );
        // The rows the issue cited, and the ones whose template this suite registered,
        // also state the whole link they must report.
        if let Some(pinned) = row.expected_url {
            assert_eq!(
                reported.as_deref(),
                Some(pinned),
                "case {:?}: expected {pinned:?}, got {reported:?}",
                row.case
            );
        }
        // And whatever endpoint the read arrived at, the link never names it: a reported
        // deep link is the resource's console page, not this emulator's API listener.
        if let (Some(host), Some(link)) = (row.host, reported.as_deref()) {
            assert!(
                !link.contains(host),
                "case {:?}: the endpoint this read arrived at ({host}) is no part of the \
                 link, got {link:?}",
                row.case
            );
        }
    }
}

/// RULE, read as the invariant it exists for: the link an action's state reports resolves a
/// template's console point onto the management console of the partition the Region read for
/// belongs to, so ONE stored action read at every endpoint a request can arrive at reports the
/// SAME link — the published page's own path, query and fragment on a console host, never on
/// the address the read was served at — while a template naming its own host reports that host
/// just as unchanged.
///
/// The rows differ along what the rule generalises over: the page the action type's template
/// lays out (one that names no configuration property at all, one that names two in its path,
/// one that carries its reference in a fragment, and a registered one naming its own system)
/// and the endpoint the read arrives at (an address with a port, a loopback name, a bracketed
/// IPv6 literal, one of AWS's own hostnames, and an in-process caller that addressed none).
#[tokio::test]
async fn a_reported_link_opens_on_the_partition_console_at_every_endpoint() {
    // The Region every call below is signed for, which the pages carry in their own query.
    const REGION: &str = "us-west-2";
    // The endpoints one stored pipeline is read at.
    let endpoints: [Option<&str>; 5] = [
        Some("127.0.0.1:37915"),
        Some("localhost:9297"),
        Some("[::1]:9297"),
        Some("codepipeline.us-west-2.amazonaws.com"),
        None,
    ];
    // One page under test: the action type that publishes it and the link it must report.
    struct Page {
        case: &'static str,
        category: &'static str,
        provider: &'static str,
        /// The template to register, for a page whose action type the CALLER owns.
        registered_template: Option<&'static str>,
        configuration: Value,
        expected: String,
    }
    let rows: [Page; 4] = [
        Page {
            case: "an S3 source, whose page names no configuration property",
            category: "Source",
            provider: "S3",
            registered_template: None,
            configuration: json!({"S3Bucket": "source-bucket", "S3ObjectKey": "app/source.zip"}),
            expected: format!("{}/s3/home?region={REGION}#", console_base(REGION)),
        },
        Page {
            case: "a CodeCommit source, whose page names two of them in its path",
            category: "Source",
            provider: "CodeCommit",
            registered_template: None,
            configuration: json!({"RepositoryName": "etl-repo", "BranchName": "main"}),
            expected: format!(
                "{}/codesuite/codecommit/repositories/etl-repo/browse/main?region={REGION}",
                console_base(REGION)
            ),
        },
        Page {
            case: "a Lambda invoke, whose page carries its reference in a fragment",
            category: "Invoke",
            provider: "Lambda",
            registered_template: None,
            configuration: json!({"FunctionName": "transform"}),
            expected: format!(
                "{}/lambda/home?region={REGION}#/functions/transform",
                console_base(REGION)
            ),
        },
        Page {
            case: "a registered action type naming its own host",
            category: "Test",
            provider: "Nightly-Suite_5",
            registered_template: Some("https://ci.example.test/jobs/{Config:JobName}/runs"),
            configuration: json!({"JobName": "nightly"}),
            expected: "https://ci.example.test/jobs/nightly/runs".to_string(),
        },
    ];

    let emulator = Emulator::served_at(None);
    for (index, page) in rows.into_iter().enumerate() {
        let Page {
            case,
            category,
            provider,
            registered_template,
            configuration,
            expected,
        } = page;
        let row = Row {
            case,
            base: None,
            host: None,
            region: REGION,
            category,
            owner: if registered_template.is_some() {
                "Custom"
            } else {
                "AWS"
            },
            provider,
            configuration,
            input_artifact: false,
            registered_template,
            expected_url: None,
        };
        register_if_custom(&emulator, &row).await;
        let pipeline = format!("console-{index}");
        let (declaration, _stage_index) = declaration_of(&row, &pipeline);
        emulator
            .ok_addressed(
                REGION,
                None,
                "CreatePipeline",
                &json!({"pipeline": declaration}),
            )
            .await;

        for host in endpoints {
            let link = link_read_at(&emulator, &row, &pipeline, host)
                .await
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?} at {host:?}: this action type publishes a page, so \
                         the state reports a link"
                    )
                });
            assert_eq!(
                link, expected,
                "case {case:?} at {host:?}: expected the published page on the host its \
                 own text names ({expected:?}), got {link:?}"
            );
            if let Some(host) = host {
                assert!(
                    !link.contains(host),
                    "case {case:?} at {host:?}: a reported deep link names the resource's \
                     own page, never the endpoint this read was served at, got {link:?}"
                );
            }
        }
    }
}

/// RULE, read in the other direction: the Region the state is read FOR is the Region the
/// template's own `{Region}` point carries, and the console the link opens on is the one its
/// partition is administered through — so one stored action read in several Regions names each
/// Region's own page on each partition's own console.
#[tokio::test]
async fn the_region_the_state_is_read_for_is_the_one_the_link_names() {
    let emulator = Emulator::served_at(None);
    /// The row under test, read for `region`.
    fn lambda_in(region: &'static str) -> Row {
        Row {
            case: "one pipeline read for several Regions",
            base: None,
            host: None,
            region,
            category: "Invoke",
            owner: "AWS",
            provider: "Lambda",
            configuration: json!({"FunctionName": "transform"}),
            input_artifact: false,
            registered_template: None,
            expected_url: None,
        }
    }

    // One Region of each partition whose Regions carry a label prefix of their own, and two
    // of the commercial partition.
    for region in ["us-west-2", "eu-central-1", "cn-north-1", "us-gov-west-1"] {
        let in_region = lambda_in(region);
        let pipeline = format!("regional-{region}");
        let (declaration, _stage_index) = declaration_of(&in_region, &pipeline);
        emulator
            .ok_addressed(
                region,
                None,
                "CreatePipeline",
                &json!({"pipeline": declaration}),
            )
            .await;
        let template = published_template(&emulator, &in_region)
            .await
            .unwrap_or_else(|| {
                panic!("case {region:?}: the Lambda action type publishes a template")
            });
        let link_base = console_base(region);
        let published = resolved(&template, &in_region.configuration);
        assert!(
            published.starts_with(CONSOLE_POINT)
                && published.contains(REGION_POINT)
                && !published.contains(&link_base),
            "case {region:?}: the published template names the console and the Region with \
             the two points its reader resolves and no console host of its own, got \
             {published:?}"
        );
        let expected = reported_from(&template, &in_region.configuration, region);
        let reported = link_read_at(&emulator, &in_region, &pipeline, None)
            .await
            .unwrap_or_default();
        assert_eq!(
            reported, expected,
            "case {region:?}: expected the page the Region's own template lays out \
             ({expected:?}), got {reported:?}"
        );
        assert!(
            reported.starts_with(&link_base),
            "case {region:?}: expected the link on this partition's console {link_base:?}, \
             got {reported:?}"
        );
    }
}

/// RULE, asserted on the AUTHORITY component alone: the host of the deep link an action's
/// state reports is the management console of the partition the Region read for belongs to, so
/// it is never the endpoint the reading request addressed, whichever provider published the
/// template the link resolves from.
///
/// The rows differ along what the rule generalises over: the Region the state is read for —
/// one of every partition whose Regions carry a label prefix of their own plus Regions of the
/// commercial partition, including one past the prefixes the implementation lists — and the
/// action type whose template the link comes from.
#[tokio::test]
async fn a_reported_deep_links_authority_is_the_partition_console_host() {
    // (the Region a state is read for, the console host its partition is administered
    // through — the host the reported link names).
    // Source: the Region-label prefixes AWS partitions by — `cn-` for the China Regions and
    // `us-gov-` for the GovCloud Regions — with every other Region, `ap-south-2` among them,
    // in the commercial partition.
    let regions: [(&str, &str); 5] = [
        ("us-west-2", "console.aws.amazon.com"),
        ("ap-south-2", "console.aws.amazon.com"),
        ("eu-west-3", "console.aws.amazon.com"),
        ("cn-northwest-1", "console.amazonaws.cn"),
        ("us-gov-east-1", "console.amazonaws-us-gov.com"),
    ];
    // The endpoint every read below addresses: no part of the link is this.
    let reading_endpoint = "127.0.0.1:44329";
    // The action types the link comes from, with the configuration their templates name.
    let actions: [(&str, &str, Value); 2] = [
        (
            "Source",
            "CodeCommit",
            json!({"RepositoryName": "etl-repo", "BranchName": "main"}),
        ),
        ("Invoke", "Lambda", json!({"FunctionName": "transform"})),
    ];

    let emulator = Emulator::served_at(None);
    for (index, (region, console_host)) in regions.into_iter().enumerate() {
        for (category, provider, configuration) in actions.clone() {
            let row = Row {
                case: "a console deep link read for one partition",
                base: None,
                host: Some(reading_endpoint),
                region,
                category,
                owner: "AWS",
                provider,
                configuration,
                input_artifact: false,
                registered_template: None,
                expected_url: None,
            };
            let pipeline = format!("partitioned-{index}-{provider}");
            let (declaration, _stage_index) = declaration_of(&row, &pipeline);
            emulator
                .ok_addressed(
                    region,
                    row.host,
                    "CreatePipeline",
                    &json!({"pipeline": declaration}),
                )
                .await;
            let link = link_read_at(&emulator, &row, &pipeline, row.host)
                .await
                .unwrap_or_else(|| {
                    panic!(
                        "case {region:?}/{provider}: this action type publishes a deep link, \
                         so the state reports one"
                    )
                });
            // The authority of the reported link: what follows the scheme up to the first
            // path, query or fragment delimiter.
            let authority = link
                .strip_prefix(CONSOLE_SCHEME)
                .and_then(|rest| rest.split(['/', '?', '#']).next());
            assert_eq!(
                authority,
                Some(console_host),
                "case {region:?}/{provider}: expected this partition's console host \
                 {console_host:?}, got {authority:?} in {link:?}"
            );
            assert!(
                !link.contains(reading_endpoint),
                "case {region:?}/{provider}: the endpoint this read addressed \
                 ({reading_endpoint}) is no part of a reported deep link, got {link:?}"
            );
            assert!(
                link.contains(region) && !link.contains('{'),
                "case {region:?}/{provider}: the link names the Region read for and leaves \
                 no reference unresolved, got {link:?}"
            );
        }
    }
}
