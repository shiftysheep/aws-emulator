// SPDX-License-Identifier: CC0-1.0

//! What a stack's teardown owes the service that OWNS the resources it deleted, for the AWS
//! Cloud Map estate: the namespace has to be GONE in Cloud Map by the time the stack reports
//! itself deleted.
//!
//! RULE: CloudFormation reports a resource — and the stack that holds it — `DELETE_COMPLETE`
//! only once the service that owns the resource no longer holds it; a delete that service
//! carries out ASYNCHRONOUSLY (one that answers an operation id and goes on reporting the
//! resource while it runs) is therefore not finished when the call is accepted, and the stack's
//! deletion stays in progress until that service's own read no longer reports the resource.
//!
//! The rows differ along what the rule generalises over: which of the three Cloud Map namespace
//! kinds the template declares — so, whether a Route 53 private or public hosted zone backs the
//! namespace at all — and with it which discovery configuration the service inside it declares.
//! Each row deploys the same composition the rule is about (a namespace, a service in it and an
//! instance registered in that service), and every assertion after the deletion is made at the
//! instant the stack reports `DELETE_COMPLETE`, with nothing waited for and nothing polled: a
//! read that needs a second try is exactly the stale record this rule forbids.
//!
//! No expected value is read out of the answer being checked: the namespace id is the one the
//! stack's own `Ref` published and the hosted zone id the one Cloud Map reported for the
//! namespace, each read BEFORE the deletion.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router_with_engine, settled_stack, xml_text, xml_texts, REGION,
};

/// The service shape an awsJson `X-Amz-Target` names a Cloud Map operation under (that model's
/// own service shape, `smithy_query(query="service_info")`).
const CLOUD_MAP_TARGET_PREFIX: &str = "Route53AutoNaming_v20170314";

/// The error code Cloud Map answers for a namespace it no longer holds (`GetNamespace`'s
/// `NamespaceNotFound`, "No namespace exists with the specified ID").
const NAMESPACE_NOT_FOUND: &str = "NamespaceNotFound";

/// The modelled 404 Route 53 answers for a hosted zone it no longer holds (`GetHostedZone`'s
/// `NoSuchHostedZone`).
const NO_SUCH_HOSTED_ZONE: &str = "NoSuchHostedZone";

/// What a row's template writes where the VPC a private DNS namespace is created for goes: a
/// private namespace IS an association between a Route 53 private hosted zone and a VPC of the
/// account, so the id is read from the Amazon EC2 store Cloud Map resolves it against rather
/// than invented.
const VPC_ID_PLACEHOLDER: &str = "VPC_ID_OF_THIS_ACCOUNT";

/// One AWS Cloud Map call over the `awsJson1_1` wire its model declares, signed for
/// `servicediscovery` — that model's own `sigv4Name` — in the Region the stack's resources live
/// in.
async fn cloud_map(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    let body = serde_json::to_vec(request).expect("a serialisable Cloud Map request");
    let http_request = http::Request::builder()
        .method("POST")
        .uri(format!("https://servicediscovery.{REGION}.amazonaws.com/"))
        .header("host", format!("servicediscovery.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{CLOUD_MAP_TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/servicediscovery/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed AWS Cloud Map request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Amazon Route 53 read over its restXml wire, signed for the Region the stack deploys in.
async fn route53(router: &MultiServiceRouter, uri: &str) -> (u16, String) {
    let request = http::Request::builder()
        .method("GET")
        .uri(uri)
        .header("host", format!("route53.{REGION}.amazonaws.com"))
        .header("content-type", "application/xml")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/route53/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed Amazon Route 53 request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = String::from_utf8_lossy(response.body()).to_string();
    (status, payload)
}

/// The error code one Cloud Map refusal carries, as the `__type` an awsJson service renders it
/// under: the class a caller branches on, which is what says a resource is no longer held.
fn error_code(answered: &Value) -> String {
    answered
        .get("__type")
        .and_then(Value::as_str)
        .map(|code| code.rsplit('#').next().unwrap_or(code).to_string())
        .unwrap_or_default()
}

/// One stack output's value, read off the `DescribeStacks` body by key.
fn output(case: &str, described: &str, key: &str) -> String {
    let keys = xml_texts(described, "OutputKey");
    let values = xml_texts(described, "OutputValue");
    keys.iter()
        .zip(&values)
        .find(|(name, _)| name.as_str() == key)
        .map(|(_, value)| value.clone())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the output {key:?}, got {keys:?} = {values:?}")
        })
}

/// One row of the table: a namespace kind, and what backs it.
struct Row {
    case: &'static str,
    /// The stack name the row deploys under.
    stack: &'static str,
    /// The `AWS::ServiceDiscovery::*` type the row's namespace is declared as.
    resource_type: &'static str,
    /// The namespace name the template declares, which `ListNamespaces` must no longer report
    /// once the stack is deleted.
    namespace_name: &'static str,
    /// Whether the namespace is created for a VPC of the account (a private DNS namespace).
    in_a_vpc: bool,
    /// Whether a Route 53 hosted zone backs the namespace, which an HTTP namespace has none of
    /// — so only a DNS namespace publishes a `HostedZoneId` to read the zone back by, and only
    /// a service inside one may declare `DnsConfig`.
    hosted_zone: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a private DNS namespace, whose Cloud Map-created zone is private to a VPC",
        stack: "cloudmap-teardown-private-dns",
        resource_type: "AWS::ServiceDiscovery::PrivateDnsNamespace",
        namespace_name: "teardown-private.internal",
        in_a_vpc: true,
        hosted_zone: true,
    },
    Row {
        case: "a public DNS namespace, whose Cloud Map-created zone is public",
        stack: "cloudmap-teardown-public-dns",
        resource_type: "AWS::ServiceDiscovery::PublicDnsNamespace",
        namespace_name: "teardown-public.example.com",
        in_a_vpc: false,
        hosted_zone: true,
    },
    Row {
        case: "an HTTP namespace, which has no hosted zone at all",
        stack: "cloudmap-teardown-http",
        resource_type: "AWS::ServiceDiscovery::HttpNamespace",
        namespace_name: "teardown-http",
        in_a_vpc: false,
        hosted_zone: false,
    },
];

/// The template one row deploys: the namespace, a service in it and an instance registered in
/// that service, publishing the namespace's id — and, where the kind has one, the hosted zone
/// Cloud Map created for it.
fn template_of(row: &Row) -> String {
    let vpc = if row.in_a_vpc {
        format!("      Vpc: {VPC_ID_PLACEHOLDER}\n")
    } else {
        String::new()
    };
    // A service in an HTTP namespace may declare no `DnsConfig` ("when you create a service
    // using a namespace that has a type of HTTP, you can't include a DnsConfig element"), so
    // the discovery configuration each row declares is the one its namespace kind admits.
    let discovery = if row.hosted_zone {
        concat!(
            "      DnsConfig:\n",
            "        DnsRecords:\n",
            "          - Type: A\n",
            "            TTL: 60\n",
        )
    } else {
        "      Type: HTTP\n"
    };
    let zone_output = if row.hosted_zone {
        concat!(
            "  HostedZoneIdOut:\n",
            "    Value: !GetAtt Namespace.HostedZoneId\n",
        )
    } else {
        ""
    };
    format!(
        concat!(
            "Resources:\n",
            "  Namespace:\n",
            "    Type: {resource_type}\n",
            "    Properties:\n",
            "      Name: {namespace_name}\n",
            "{vpc}",
            "  Service:\n",
            "    Type: AWS::ServiceDiscovery::Service\n",
            "    Properties:\n",
            "      Name: teardown-service\n",
            "      NamespaceId: !GetAtt Namespace.Id\n",
            "{discovery}",
            "  Instance:\n",
            "    Type: AWS::ServiceDiscovery::Instance\n",
            "    Properties:\n",
            "      InstanceId: teardown-1\n",
            "      ServiceId: !Ref Service\n",
            "      InstanceAttributes:\n",
            "        AWS_INSTANCE_IPV4: 192.0.2.77\n",
            "Outputs:\n",
            "  NamespaceRef:\n",
            "    Value: !Ref Namespace\n",
            "{zone_output}",
        ),
        resource_type = row.resource_type,
        namespace_name = row.namespace_name,
        vpc = vpc,
        discovery = discovery,
        zone_output = zone_output,
    )
}

/// Every row: once the stack reports `DELETE_COMPLETE`, Cloud Map holds no namespace under the
/// id the stack published — `GetNamespace` is refused 404 `NamespaceNotFound` and
/// `ListNamespaces` filtered on the name reports none — and the hosted zone Cloud Map created
/// for a DNS namespace is gone from Route 53 with it.
#[tokio::test]
async fn a_deleted_stack_leaves_no_cloud_map_namespace_behind() {
    let (router, engine) = router_with_engine();
    // The account's own VPC in the Region these stacks are deployed in, read from the Amazon
    // EC2 store Cloud Map resolves a private namespace's `Vpc` against.
    let held_vpc = {
        let ec2 = engine
            .state::<service_com_amazonaws_ec2_amazonec2::state::ComAmazonawsEc2Amazonec2State>();
        let held = ec2
            .lock()
            .ensure_default_network(REGION)
            .expect("the account holds a default VPC in this Region");
        held
    };

    for row in ROWS {
        let case = row.case;
        let template = template_of(row).replace(VPC_ID_PLACEHOLDER, &held_vpc);
        let (status, created) = create_stack(&router, row.stack, &template, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {created}"
        );
        // The stack is read back by its OWN id from here on: a deletion that completes leaves
        // the stack addressable by id, so the status this suite asserts is the one the deletion
        // settled on rather than the refusal a name-addressed read of a deleted stack answers.
        let stack_id = xml_text(&created, "StackId")
            .unwrap_or_else(|| panic!("case {case:?}: expected a StackId, got {created}"));

        let described = settled_stack(case, &router, REGION, &stack_id).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the stack to be created, got {described}"
        );
        let namespace_id = output(case, &described, "NamespaceRef");

        // The namespace really is there before the deletion, which is what makes its absence
        // afterwards evidence of anything: Cloud Map reports it under the published id, and the
        // zone it created for a DNS namespace answers in Route 53.
        let (status, read) = cloud_map(
            &router,
            "GetNamespace",
            &serde_json::json!({"Id": namespace_id}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Cloud Map to hold the namespace the stack created, got \
             {status} with body {read}"
        );
        let hosted_zone_id = row.hosted_zone.then(|| {
            let zone = output(case, &described, "HostedZoneIdOut");
            assert!(
                !zone.is_empty(),
                "case {case:?}: expected the namespace to publish the id of a hosted zone Route \
                 53 holds, got {zone:?}"
            );
            zone
        });
        if let Some(zone) = hosted_zone_id.as_deref() {
            let (status, body) = route53(&router, &format!("/2013-04-01/hostedzone/{zone}")).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected Route 53 to hold the zone Cloud Map created for the \
                 namespace, got {status} with body {body}"
            );
        }

        // Deleting the stack takes the whole estate away — and the stack is not reported
        // deleted while Cloud Map still holds the namespace, which is this suite's rule.
        let (status, body) = call(&router, "DeleteStack", &[member("StackName", &stack_id)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
        );
        let described = settled_stack(case, &router, REGION, &stack_id).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some("DELETE_COMPLETE"),
            "case {case:?}: expected the stack's deletion to complete, got {described}"
        );

        // ...so this read, made at that instant with nothing waited for, is refused.
        let (status, answered) = cloud_map(
            &router,
            "GetNamespace",
            &serde_json::json!({"Id": namespace_id}),
        )
        .await;
        // WHICH client-class status this JSON front end serves a refusal with is the owning
        // service's own rule, pinned by its `client_error_wire_shape` suite; what this suite
        // asserts is that the read is REFUSED rather than answered with a stale record.
        assert!(
            (400..500).contains(&status),
            "case {case:?}: expected GetNamespace to be refused once the stack reported itself \
             deleted, got {status} with body {answered}"
        );
        assert_eq!(
            error_code(&answered),
            NAMESPACE_NOT_FOUND,
            "case {case:?}: expected Cloud Map to hold no namespace {namespace_id} once the stack \
             reported itself deleted, got {answered}"
        );
        assert_eq!(
            answered.get("message").or_else(|| answered.get("Message")),
            None,
            "case {case:?}: expected NamespaceNotFound to carry no message, got {answered}"
        );

        // The name is free again, which is what the same state answers the namespace LISTING
        // from: a client re-deploying the template declares that name against no live record.
        let (status, listed) = cloud_map(
            &router,
            "ListNamespaces",
            &serde_json::json!({
                "Filters": [{"Name": "NAME", "Values": [row.namespace_name], "Condition": "EQ"}],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListNamespaces, got {status} with body {listed}"
        );
        let reported: Vec<String> = listed
            .get("Namespaces")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|summary| {
                summary
                    .get("Id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        assert!(
            reported.is_empty(),
            "case {case:?}: expected ListNamespaces to report no namespace named \
             {:?} once the stack had been deleted, got {reported:?}",
            row.namespace_name
        );

        // ...and the private hosted zone Cloud Map created for a DNS namespace went with it, so
        // the zone name is free in Route 53 too.
        if let Some(zone) = hosted_zone_id.as_deref() {
            let (status, gone) = route53(&router, &format!("/2013-04-01/hostedzone/{zone}")).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected HTTP 404 from GetHostedZone once the namespace's zone \
                 had been deleted with it, got {status} with body {gone}"
            );
            assert_eq!(
                xml_text(&gone, "Code").as_deref(),
                Some(NO_SUCH_HOSTED_ZONE),
                "case {case:?}: expected the namespace's zone to be gone, got {gone}"
            );
            assert_eq!(
                xml_text(&gone, "Message").as_deref(),
                Some(format!("No hosted zone found with ID: {zone}").as_str()),
                "case {case:?}: expected the refusal to name the zone the request asked about, \
                 got {gone}"
            );
        }
    }
}
