// SPDX-License-Identifier: CC0-1.0

//! What an access log subscription is UNIQUE by, and which log type every read of one reports.
//!
//! Two rules, each asserted over a table rather than one row:
//!
//! 1. A resource delivers its access logs to at most ONE destination of each type. A create
//!    naming a resource that already delivers to a destination of the requested type is the
//!    modelled `ConflictException` (HTTP 409) over the subscription that already delivers —
//!    whichever resource of that destination service the request names — so the listing for
//!    that resource keeps exactly the subscriptions it accepted, and the type is free again
//!    once the subscription holding it is deleted. A destination of ANOTHER type is accepted
//!    beside it.
//! 2. Every read of a subscription reports the `serviceNetworkLogType` it delivers: the one
//!    the create stated, or the one the monitored resource's kind indicates where the create
//!    stated none — `SERVICE` for a service network and for a service, `RESOURCE` for a
//!    resource configuration, which is what each value's own documentation names
//!    (`smithy_query(query="shape",shape="ServiceNetworkLogType")`).
//!
//! The rows differ along what the rules generalise over: the destination TYPE the records go
//! to (a CloudWatch Logs log group, an Amazon S3 bucket, a Firehose delivery stream), which
//! KIND of resource is monitored (a service network, a service, a resource configuration), the
//! FORM its identifier is submitted in (the bare id, the ARN), and whether the create states a
//! log type at all.

use serde_json::{json, Value};

use crate::access_log_subscriptions::get_subscription;
use crate::vpclattice_service_slice::{as_label, message_of, Answer, Lattice};

/// The wire token the modelled `resourceType` of a refusal about a subscription carries, and
/// the message a duplicate subscription is refused with — fixed text that names neither the
/// resource nor the destination.
const SUBSCRIPTION_TYPE: &str = "ACCESS_LOG_SUBSCRIPTION";
const DUPLICATE_MESSAGE: &str =
    "An AccessLogSubscription with the same resourceId and destination type already exists.";

/// A VPC, a subnet and a security group in the forms the resource-gateway members are
/// modelled with, for the row that monitors a resource configuration.
const VPC_ID: &str = "vpc-0a1b2c3d";
const SUBNET_ID: &str = "subnet-0a1b2c3d4e5f6a7b8";
const SECURITY_GROUP_ID: &str = "sg-0a1b2c3d4e5f6a7b8";

/// One destination of each supported type, by the name the ARN of one carries.
fn log_group_arn(name: &str) -> String {
    format!("arn:aws:logs:us-west-2:000000000000:log-group:{name}")
}
fn bucket_arn(name: &str) -> String {
    format!("arn:aws:s3:::{name}")
}
fn delivery_stream_arn(name: &str) -> String {
    format!("arn:aws:firehose:us-west-2:000000000000:deliverystream/{name}")
}

/// Which kind of resource a row monitors.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Monitored {
    Network,
    Service,
    Configuration,
}

impl Monitored {
    /// The log type a subscription on this kind delivers when the create states none.
    fn default_log_type(self) -> &'static str {
        match self {
            Self::Network | Self::Service => "SERVICE",
            Self::Configuration => "RESOURCE",
        }
    }
}

/// A monitored resource of `kind`, answered as its (id, ARN).
async fn a_monitored_resource(lattice: &Lattice, kind: Monitored, name: &str) -> (String, String) {
    let created = match kind {
        Monitored::Network => lattice.create_service_network(json!({ "name": name })).await,
        Monitored::Service => lattice.create_service(json!({ "name": name })).await,
        Monitored::Configuration => {
            let gateway = lattice
                .call(
                    "POST",
                    "/resourcegateways",
                    Some(json!({
                        "name": format!("{name}-gw"),
                        "vpcIdentifier": VPC_ID,
                        "subnetIds": [SUBNET_ID],
                        "securityGroupIds": [SECURITY_GROUP_ID],
                    })),
                )
                .await;
            assert_eq!(
                gateway.status, 201,
                "case {kind:?}: the fixture resource gateway must be created, got {} / {}",
                gateway.status, gateway.body
            );
            lattice
                .call(
                    "POST",
                    "/resourceconfigurations",
                    Some(json!({
                        "name": name,
                        "type": "SINGLE",
                        "resourceGatewayIdentifier": gateway.str_field("id"),
                        "resourceConfigurationDefinition": {
                            "ipResource": { "ipAddress": "10.0.0.11" },
                        },
                        "portRanges": ["443"],
                    })),
                )
                .await
        }
    };
    assert_eq!(
        created.status, 201,
        "case {kind:?}: the fixture monitored resource must be created, got {} / {}",
        created.status, created.body
    );
    (created.str_field("id"), created.str_field("arn"))
}

async fn create_subscription(lattice: &Lattice, body: Value) -> Answer {
    lattice
        .call("POST", "/accesslogsubscriptions", Some(body))
        .await
}

async fn delete_subscription(lattice: &Lattice, identifier: &str) -> Answer {
    lattice
        .call(
            "DELETE",
            &format!("/accesslogsubscriptions/{}", as_label(identifier)),
            None,
        )
        .await
}

/// The subscriptions the service lists for one monitored resource.
async fn listed_subscriptions(lattice: &Lattice, resource_identifier: &str) -> Vec<Value> {
    let listed = lattice
        .call(
            "GET",
            &format!(
                "/accesslogsubscriptions?resourceIdentifier={}",
                as_label(resource_identifier)
            ),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "the listing for {resource_identifier} must answer 200, got {} / {}",
        listed.status, listed.body
    );
    listed.body["items"].as_array().cloned().unwrap_or_default()
}

/// One uniqueness row: the destination the first subscription delivers to, the destination a
/// second create asks for, and whether that second create is the same TYPE as the first.
struct Uniqueness {
    case: &'static str,
    monitored: Monitored,
    /// Whether the create submits the monitored resource's bare id or its ARN.
    by_arn: bool,
    first: String,
    second: String,
    same_type: bool,
}

fn uniqueness_rows() -> Vec<Uniqueness> {
    vec![
        Uniqueness {
            case: "a second Amazon S3 bucket for one service network",
            monitored: Monitored::Network,
            by_arn: true,
            first: bucket_arn("sim2real-als-a"),
            second: bucket_arn("sim2real-als-b"),
            same_type: true,
        },
        Uniqueness {
            case: "a second log group for one service network, addressed by id",
            monitored: Monitored::Network,
            by_arn: false,
            first: log_group_arn("/sim2real/als-a"),
            second: format!("{}:*", log_group_arn("/sim2real/als-b")),
            same_type: true,
        },
        Uniqueness {
            case: "a second delivery stream for one service",
            monitored: Monitored::Service,
            by_arn: true,
            first: delivery_stream_arn("sim2real-als-a"),
            second: delivery_stream_arn("sim2real-als-b"),
            same_type: true,
        },
        Uniqueness {
            case: "a second log group for one resource configuration",
            monitored: Monitored::Configuration,
            by_arn: false,
            first: log_group_arn("/sim2real/als-cfg-a"),
            second: log_group_arn("/sim2real/als-cfg-b"),
            same_type: true,
        },
        Uniqueness {
            case: "a bucket beside a log group, which is another destination type",
            monitored: Monitored::Network,
            by_arn: true,
            first: log_group_arn("/sim2real/als-mixed"),
            second: bucket_arn("sim2real-als-mixed"),
            same_type: false,
        },
        Uniqueness {
            case: "a delivery stream beside a bucket, the other way round",
            monitored: Monitored::Service,
            by_arn: false,
            first: bucket_arn("sim2real-als-mixed-two"),
            second: delivery_stream_arn("sim2real-als-mixed-two"),
            same_type: false,
        },
    ]
}

#[tokio::test]
async fn one_subscription_per_monitored_resource_and_destination_type() {
    for (index, row) in uniqueness_rows().into_iter().enumerate() {
        let lattice = Lattice::new();
        let case = row.case;
        let (id, arn) =
            a_monitored_resource(&lattice, row.monitored, &format!("als-unique-{index}")).await;
        let submitted = if row.by_arn { arn.clone() } else { id.clone() };

        let first = create_subscription(
            &lattice,
            json!({ "resourceIdentifier": submitted, "destinationArn": row.first }),
        )
        .await;
        assert_eq!(
            first.status, 201,
            "case {case:?}: the first subscription must be created, got {} / {}",
            first.status, first.body
        );
        let first_id = first.str_field("id");

        let second = create_subscription(
            &lattice,
            json!({ "resourceIdentifier": submitted, "destinationArn": row.second }),
        )
        .await;
        if row.same_type {
            assert_eq!(
                (second.status, second.error_code.as_deref()),
                (409, Some("ConflictException")),
                "case {case:?}: expected the modelled 409 ConflictException, got {} / {}",
                second.status,
                second.body
            );
            assert_eq!(
                message_of(case, &second),
                DUPLICATE_MESSAGE,
                "case {case:?}: expected the refusal's fixed text, got {}",
                second.body
            );
            assert_eq!(
                (
                    second.body["resourceType"].as_str(),
                    second.body["resourceId"].as_str(),
                ),
                (Some(SUBSCRIPTION_TYPE), Some(first_id.as_str())),
                "case {case:?}: expected the refusal to name the subscription that already \
                 delivers, got {}",
                second.body
            );
        } else {
            assert_eq!(
                second.status, 201,
                "case {case:?}: a destination of another type must be accepted, got {} / {}",
                second.status, second.body
            );
        }

        // Exactly what was accepted is what the resource lists.
        let expected = if row.same_type { 1 } else { 2 };
        let listed = listed_subscriptions(&lattice, &arn).await;
        assert_eq!(
            listed.len(),
            expected,
            "case {case:?}: expected {expected} subscription(s) listed, got {listed:?}"
        );

        // Deleting the subscription that holds the type frees it: the create refused above is
        // accepted once nothing delivers to that type, and the stray duplicate a refused
        // create would have left behind is nowhere in the listing.
        assert_eq!(
            delete_subscription(&lattice, &first_id).await.status,
            204,
            "case {case:?}: the first subscription's delete must answer 204"
        );
        let after_delete = listed_subscriptions(&lattice, &id).await;
        assert_eq!(
            after_delete.len(),
            expected - 1,
            "case {case:?}: expected the delete to leave {} subscription(s), got {after_delete:?}",
            expected - 1
        );
        let again = create_subscription(
            &lattice,
            json!({ "resourceIdentifier": submitted, "destinationArn": row.first }),
        )
        .await;
        assert_eq!(
            again.status, 201,
            "case {case:?}: the freed destination type must be subscribable again, got {} / {}",
            again.status, again.body
        );
    }
}

/// One log-type row: which kind is monitored, what the create states, and what every read of
/// the subscription must then report.
struct LogType {
    case: &'static str,
    monitored: Monitored,
    stated: Option<&'static str>,
}

fn log_type_rows() -> Vec<LogType> {
    vec![
        LogType {
            case: "a service network, no log type stated",
            monitored: Monitored::Network,
            stated: None,
        },
        LogType {
            case: "a service network, the resource log type stated",
            monitored: Monitored::Network,
            stated: Some("RESOURCE"),
        },
        LogType {
            case: "a service, no log type stated",
            monitored: Monitored::Service,
            stated: None,
        },
        LogType {
            case: "a resource configuration, no log type stated",
            monitored: Monitored::Configuration,
            stated: None,
        },
        LogType {
            case: "a resource configuration, the service log type stated",
            monitored: Monitored::Configuration,
            stated: Some("SERVICE"),
        },
    ]
}

#[tokio::test]
async fn every_read_reports_the_log_type_the_subscription_delivers() {
    for (index, row) in log_type_rows().into_iter().enumerate() {
        let lattice = Lattice::new();
        let case = row.case;
        let (id, arn) =
            a_monitored_resource(&lattice, row.monitored, &format!("als-logtype-{index}")).await;
        let expected = row.stated.unwrap_or_else(|| row.monitored.default_log_type());

        let mut request = json!({
            "resourceIdentifier": id,
            "destinationArn": bucket_arn(&format!("sim2real-als-logtype-{index}")),
        });
        if let Some(stated) = row.stated {
            request["serviceNetworkLogType"] = json!(stated);
        }
        let created = create_subscription(&lattice, request).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: the subscription must be created, got {} / {}",
            created.status, created.body
        );
        let subscription_id = created.str_field("id");

        // The single read reports it, by either form of the subscription's identifier.
        for identifier in [subscription_id.clone(), created.str_field("arn")] {
            let read = get_subscription(&lattice, &identifier).await;
            assert_eq!(
                (read.status, read.body["serviceNetworkLogType"].as_str()),
                (200, Some(expected)),
                "case {case:?}: expected the read by {identifier:?} to report {expected:?}, got \
                 {} / {}",
                read.status,
                read.body
            );
        }

        // And so does every item of the listing for the monitored resource.
        let listed = listed_subscriptions(&lattice, &arn).await;
        let reported: Vec<Option<&str>> = listed
            .iter()
            .map(|item| item["serviceNetworkLogType"].as_str())
            .collect();
        assert_eq!(
            reported,
            vec![Some(expected)],
            "case {case:?}: expected the listed subscription to report {expected:?}, got {listed:?}"
        );
    }
}
