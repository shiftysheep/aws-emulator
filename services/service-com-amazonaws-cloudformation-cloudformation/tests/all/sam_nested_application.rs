// SPDX-License-Identifier: CC0-1.0

//! An `AWS::Serverless::Application` deployed end to end over the awsQuery wire: the NESTED
//! STACK the SAM transform expands it into.
//!
//! RULE: a template declaring `AWS::Serverless-2016-10-31` is PROCESSED by that macro before
//! anything reads its resources, and what the macro makes of an application whose `Location`
//! addresses a template is the `AWS::CloudFormation::Stack` that deploys it — `TemplateURL` is
//! that location, and the `Parameters`, `NotificationArns`, `Tags` and `TimeoutInMinutes` the
//! declaration states travel onto it. So a stack deployed from such a template reports exactly
//! one resource per application declaration, of that type and never of the Serverless one, with
//! the child's own stack id as its `PhysicalResourceId` — and the child really is a stack, with
//! the resources its own template declares existing in the services that own them.
//!
//! A declaration left unexpanded reports a leaf resource of a type nothing provisions: the
//! parent reaches `CREATE_COMPLETE` with none of the child's resources created, and every read
//! of the child's resources or outputs answers for nothing.
//!
//! The rows differ along what the rule generalises over: the ADDRESSING STYLE the `Location`
//! spells (path-style regional, virtual-hosted global), the SPELLING of the parent template
//! (JSON and YAML), how many applications one parent declares, whether the declaration passes
//! PARAMETERS down, whether it states `Tags`, `NotificationArns` and `TimeoutInMinutes`, and
//! whether the parent declares a resource of its own beside the application.
//!
//! Everything goes through the router the harness builds, with the child templates staged in
//! Amazon S3 by a client's own `PutObject`, so what is asserted is what a client sees.

use serde_json::{json, Value};

use crate::change_set_lifecycle::settle_the_store;
use crate::harness::{call, create_stack, member, router_with_engine, xml_blocks, xml_text};
use crate::nested_stacks::{staged_url, STACK_RESOURCE_TYPE};
use crate::stack_lifecycle::describe_stack;
use crate::stack_resource_provisioning::s3;
use crate::template_by_reference::{create_staging_bucket, stage, STAGING_BUCKET};
use service_com_amazonaws_cloudformation_cloudformation::state::status;
use smithy_server_runtime::MultiServiceRouter;

/// The macro the AWS Serverless Application Model is published under.
const TRANSFORM: &str = "AWS::Serverless-2016-10-31";

/// The type an application is declared as — the macro's INPUT type, which no deployed stack
/// may report.
const APPLICATION_TYPE: &str = "AWS::Serverless::Application";

/// The capability a template declaring a macro is deployed with.
const CAPABILITY_AUTO_EXPAND: &str = "CAPABILITY_AUTO_EXPAND";

/// One application declaration of a parent: the logical id it is declared under, the child
/// template it addresses and what it states about the child.
struct Application {
    logical_id: &'static str,
    /// The key the child template is staged under.
    key: &'static str,
    /// Whether the `Location` is spelled virtual-hosted rather than path-style: the same object,
    /// addressed in the other documented Amazon S3 style.
    virtual_hosted: bool,
    /// The bucket the child's own template creates, which is what says the child really
    /// deployed — passed as a `Parameters` value when `parameterised`, baked into the staged
    /// template otherwise.
    bucket: &'static str,
    /// Whether the child template takes its bucket name as a PARAMETER the declaration passes
    /// down.
    parameterised: bool,
    /// The `Tags` the declaration states for the child stack.
    tags: &'static [(&'static str, &'static str)],
    /// The `NotificationArns` it asks the child stack to notify.
    topics: &'static [&'static str],
    /// The `TimeoutInMinutes` it holds the child's creation to.
    timeout: Option<u32>,
}

/// One row: a parent stack and the applications it declares.
struct Row {
    case: &'static str,
    stack: &'static str,
    applications: Vec<Application>,
    /// Whether the parent template is spelled as YAML rather than JSON.
    yaml: bool,
    /// The bucket the parent declares itself, beside the applications.
    own_bucket: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one application addressed path-style",
            stack: "sam-app-one",
            applications: vec![Application {
                logical_id: "App",
                key: "sam-app-one-child.json",
                virtual_hosted: false,
                bucket: "sam-app-one-child-data",
                parameterised: false,
                tags: &[],
                topics: &[],
                timeout: None,
            }],
            yaml: false,
            own_bucket: None,
        },
        Row {
            case: "an application addressed virtual-hosted, taking a parameter and stating \
                   everything the child carries",
            stack: "sam-app-passed",
            applications: vec![Application {
                logical_id: "Payments",
                key: "nested/sam-app-passed-child.json",
                virtual_hosted: true,
                bucket: "sam-app-passed-child-data",
                parameterised: true,
                tags: &[("team", "payments"), ("tier", "silver")],
                topics: &["arn:aws:sns:us-east-1:000000000000:sam-app-events"],
                timeout: Some(25),
            }],
            yaml: false,
            own_bucket: None,
        },
        Row {
            case: "two applications beside a bucket the parent declares itself",
            stack: "sam-app-two",
            applications: vec![
                Application {
                    logical_id: "First",
                    key: "sam-app-two-first.json",
                    virtual_hosted: false,
                    bucket: "sam-app-two-first-data",
                    parameterised: false,
                    tags: &[],
                    topics: &[],
                    timeout: None,
                },
                Application {
                    logical_id: "Second",
                    key: "sam-app-two-second.json",
                    virtual_hosted: true,
                    bucket: "sam-app-two-second-data",
                    parameterised: true,
                    tags: &[("team", "data")],
                    topics: &[],
                    timeout: None,
                },
            ],
            yaml: false,
            own_bucket: Some("sam-app-two-own"),
        },
        Row {
            case: "an application declared in YAML",
            stack: "sam-app-yaml",
            applications: vec![Application {
                logical_id: "App",
                key: "sam-app-yaml-child.json",
                virtual_hosted: false,
                bucket: "sam-app-yaml-child-data",
                parameterised: false,
                tags: &[],
                topics: &[],
                timeout: None,
            }],
            yaml: true,
            own_bucket: None,
        },
    ]
}

impl Application {
    /// The `Location` this declaration states, in the addressing style the row is about.
    fn location(&self) -> String {
        if self.virtual_hosted {
            format!("https://{STAGING_BUCKET}.s3.amazonaws.com/{}", self.key)
        } else {
            staged_url(self.key)
        }
    }

    /// The child template staged under this declaration's key.
    fn child_template(&self) -> String {
        if self.parameterised {
            json!({
                "Parameters": {"BucketName": {"Type": "String"}},
                "Resources": {
                    "Data": {
                        "Type": "AWS::S3::Bucket",
                        "Properties": {"BucketName": {"Ref": "BucketName"}}
                    }
                }
            })
            .to_string()
        } else {
            json!({
                "Resources": {
                    "Data": {
                        "Type": "AWS::S3::Bucket",
                        "Properties": {"BucketName": self.bucket}
                    }
                }
            })
            .to_string()
        }
    }

    /// The declaration's `Properties`, as the parent template writes them.
    fn properties(&self) -> Value {
        let mut properties = serde_json::Map::new();
        properties.insert("Location".to_string(), json!(self.location()));
        if self.parameterised {
            properties.insert("Parameters".to_string(), json!({"BucketName": self.bucket}));
        }
        if !self.tags.is_empty() {
            let stated: serde_json::Map<String, Value> = self
                .tags
                .iter()
                .map(|(key, value)| ((*key).to_string(), json!(value)))
                .collect();
            properties.insert("Tags".to_string(), Value::Object(stated));
        }
        if !self.topics.is_empty() {
            properties.insert("NotificationArns".to_string(), json!(self.topics));
        }
        if let Some(timeout) = self.timeout {
            properties.insert("TimeoutInMinutes".to_string(), json!(timeout));
        }
        Value::Object(properties)
    }
}

/// The parent template one row deploys, in the spelling the row is about.
fn parent_template(row: &Row) -> String {
    let mut resources = serde_json::Map::new();
    for application in &row.applications {
        resources.insert(
            application.logical_id.to_string(),
            json!({"Type": APPLICATION_TYPE, "Properties": application.properties()}),
        );
    }
    if let Some(bucket) = row.own_bucket {
        resources.insert(
            "Own".to_string(),
            json!({"Type": "AWS::S3::Bucket", "Properties": {"BucketName": bucket}}),
        );
    }
    if row.yaml {
        // The same document, spelled as the YAML a template may equally be submitted as
        // ("you can write CloudFormation templates in JSON or YAML"), so a row asserts the rule
        // rather than one spelling of it.
        return yaml_parent(row);
    }
    json!({"Transform": TRANSFORM, "Resources": resources}).to_string()
}

/// The YAML spelling of one row's parent template, with every member a row states.
fn yaml_parent(row: &Row) -> String {
    let mut text = format!("Transform: {TRANSFORM}\nResources:\n");
    for application in &row.applications {
        text.push_str(&format!(
            "  {}:\n    Type: {APPLICATION_TYPE}\n    Properties:\n      Location: {}\n",
            application.logical_id,
            application.location()
        ));
        if application.parameterised {
            text.push_str(&format!(
                "      Parameters:\n        BucketName: {}\n",
                application.bucket
            ));
        }
        if !application.tags.is_empty() {
            text.push_str("      Tags:\n");
            for (key, value) in application.tags {
                text.push_str(&format!("        {key}: {value}\n"));
            }
        }
        if !application.topics.is_empty() {
            text.push_str("      NotificationArns:\n");
            for topic in application.topics {
                text.push_str(&format!("        - {topic}\n"));
            }
        }
        if let Some(timeout) = application.timeout {
            text.push_str(&format!("      TimeoutInMinutes: {timeout}\n"));
        }
    }
    if let Some(bucket) = row.own_bucket {
        text.push_str(&format!(
            "  Own:\n    Type: AWS::S3::Bucket\n    Properties:\n      BucketName: {bucket}\n"
        ));
    }
    text
}

/// RULE (above): an application whose `Location` addresses a template is deployed as the nested
/// stack that template describes.
#[tokio::test]
async fn an_application_is_deployed_as_the_nested_stack_its_location_describes() {
    let (router, engine) = router_with_engine();
    create_staging_bucket(&router).await;
    for row in rows() {
        for application in &row.applications {
            stage(&router, application.key, &application.child_template()).await;
        }
    }

    for row in rows() {
        let case = row.case;
        let template = parent_template(&row);
        let (code, body) = create_stack(
            &router,
            row.stack,
            &template,
            &[member("Capabilities.member.1", CAPABILITY_AUTO_EXPAND)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the parent to be created, got {code} {body}"
        );
        // Each level of nesting is one span of the clock: the parent's resource is held open
        // until the child reports itself settled, so the store is settled until it is.
        for _ in 0..3 {
            settle_the_store(&router, &engine).await;
        }

        let (code, described) = describe_stack(&router, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: expected the parent complete, got {code} {described}"
        );
        let parent_id = xml_text(&described, "StackId").unwrap_or_default();

        let deployed = listed_resources(case, &router, row.stack).await;
        let expected_count = row.applications.len() + usize::from(row.own_bucket.is_some());
        assert_eq!(
            deployed.len(),
            expected_count,
            "case {case:?}: expected {expected_count} resources, got {deployed:?}"
        );
        assert!(
            deployed
                .iter()
                .all(|(_, resource_type, _)| resource_type != APPLICATION_TYPE),
            "case {case:?}: no deployed resource may carry the macro's own input type, got \
             {deployed:?}"
        );

        for application in &row.applications {
            let (_, resource_type, physical_id) = deployed
                .iter()
                .find(|(logical_id, ..)| logical_id == application.logical_id)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected a resource for {}, got {deployed:?}",
                        application.logical_id
                    )
                });
            assert_eq!(
                resource_type, STACK_RESOURCE_TYPE,
                "case {case:?}: expected {} to be the nested stack, got {resource_type:?}",
                application.logical_id
            );

            // The identity is the stack CloudFormation answered with, which is what lets a
            // caller follow the parent's resource to the child stack.
            let (code, child) = describe_stack(&router, physical_id).await;
            assert_eq!(
                code, 200,
                "case {case:?}: the child stack {physical_id:?} must be describable, got {code} \
                 {child}"
            );
            assert_eq!(
                xml_text(&child, "StackStatus").as_deref(),
                Some(status::CREATE_COMPLETE),
                "case {case:?}: expected the child {physical_id:?} complete, got {child}"
            );
            assert_eq!(
                xml_text(&child, "ParentId").as_deref(),
                Some(parent_id.as_str()),
                "case {case:?}: expected the child {physical_id:?} to report the parent as its \
                 parent, got {child}"
            );
            // The child's name is the one CloudFormation composes for a nested stack.
            let child_name = xml_text(&child, "StackName").unwrap_or_default();
            let prefix = format!("{}-{}-", row.stack, application.logical_id);
            assert!(
                child_name.starts_with(&prefix),
                "case {case:?}: expected the child to be named {prefix}…, got {child_name:?}"
            );

            // The whole of the rule: the child's own template really deployed, so the bucket it
            // declares is a bucket Amazon S3 HOLDS.
            let head = s3(&router, "HEAD", &format!("/{}", application.bucket), b"").await;
            assert_eq!(
                head.status,
                200,
                "case {case:?}: Amazon S3 must hold {:?}, the bucket the child template \
                 declares, got {}",
                application.bucket,
                head.status
            );

            // Only the child's own resource is the child's: the parent counts one resource for
            // the declaration, whatever the child deployed.
            let child_resources = listed_resources(case, &router, physical_id).await;
            assert_eq!(
                child_resources
                    .iter()
                    .map(|(logical_id, resource_type, _)| (
                        logical_id.as_str(),
                        resource_type.as_str()
                    ))
                    .collect::<Vec<(&str, &str)>>(),
                vec![("Data", "AWS::S3::Bucket")],
                "case {case:?}: expected the child to report its own template's resources, got \
                 {child_resources:?}"
            );
        }
    }
}

/// RULE (above): what the declaration states about the child travels onto the nested stack, so
/// the child stack really carries the tags, the topics and the timeout the application asked
/// for — the `lambda:createdBy` tag the transform adds included.
#[tokio::test]
async fn what_the_declaration_states_about_the_child_reaches_the_child_stack() {
    let (router, engine) = router_with_engine();
    create_staging_bucket(&router).await;
    let key = "sam-app-members-child.json";
    let application = Application {
        logical_id: "App",
        key,
        virtual_hosted: false,
        bucket: "sam-app-members-child-data",
        parameterised: false,
        tags: &[("team", "platform")],
        topics: &["arn:aws:sns:us-east-1:000000000000:sam-app-members"],
        timeout: Some(40),
    };
    stage(&router, key, &application.child_template()).await;
    let row = Row {
        case: "an application stating tags, topics and a timeout",
        stack: "sam-app-members",
        applications: vec![application],
        yaml: false,
        own_bucket: None,
    };
    let case = row.case;
    let (code, body) = create_stack(
        &router,
        row.stack,
        &parent_template(&row),
        &[member("Capabilities.member.1", CAPABILITY_AUTO_EXPAND)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected the parent to be created, got {code} {body}"
    );
    for _ in 0..3 {
        settle_the_store(&router, &engine).await;
    }

    let deployed = listed_resources(case, &router, row.stack).await;
    let (_, _, physical_id) = deployed
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected the nested stack, got {deployed:?}"));
    let (code, child) = describe_stack(&router, physical_id).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the child stack must be describable, got {code} {child}"
    );

    // The tag set: the declaration's own, and the one the transform puts on what it generates.
    let mut reported: Vec<(String, String)> = xml_blocks(&child, "Tags")
        .first()
        .map(|block| xml_blocks(block, "member"))
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            (
                xml_text(entry, "Key").unwrap_or_default(),
                xml_text(entry, "Value").unwrap_or_default(),
            )
        })
        .collect();
    reported.sort();
    assert_eq!(
        reported,
        vec![
            ("lambda:createdBy".to_string(), "SAM".to_string()),
            ("team".to_string(), "platform".to_string()),
        ],
        "case {case:?}: expected the declared tags and the transform's own on the child, got \
         {child}"
    );
    let topics: Vec<String> = xml_blocks(&child, "NotificationARNs")
        .first()
        .map(|block| xml_blocks(block, "member"))
        .unwrap_or_default();
    assert_eq!(
        topics,
        vec!["arn:aws:sns:us-east-1:000000000000:sam-app-members".to_string()],
        "case {case:?}: expected the declared notification topics on the child, got {child}"
    );
    assert_eq!(
        xml_text(&child, "TimeoutInMinutes").as_deref(),
        Some("40"),
        "case {case:?}: expected the declared timeout on the child, got {child}"
    );
}

/// Every `(LogicalResourceId, ResourceType, PhysicalResourceId)` `ListStackResources` reports
/// for one stack.
async fn listed_resources(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
) -> Vec<(String, String, String)> {
    let (code, body) = call(router, "ListStackResources", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected ListStackResources({stack}) to answer, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .map(|entry| {
            (
                xml_text(entry, "LogicalResourceId").unwrap_or_default(),
                xml_text(entry, "ResourceType").unwrap_or_default(),
                xml_text(entry, "PhysicalResourceId").unwrap_or_default(),
            )
        })
        .collect()
}
