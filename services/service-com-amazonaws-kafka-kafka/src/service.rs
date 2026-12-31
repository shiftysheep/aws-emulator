// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-kafka-kafka` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. The default returns `None`, so every request resolves through the
//!   generated routing table. Return `Some(op)` to route one yourself.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.

/// This front door's AUDIT leg, in `service/management_events.rs`: every call this
/// service serves — served and refused alike — is a management event of
/// `kafka.amazonaws.com`, recorded in the account's event history where CloudTrail's
/// `LookupEvents` reads it. It is wired in where the entry is built below, so every
/// request that resolves a modelled operation is served through it.
pub mod management_events;

/// This front door's PAGE-SIZE leg, in `service/page_size_order.rs`: every listing of
/// this service reads the page size it was asked for itself, naming the page-size
/// member in the refusal of a value it will not serve and serving the values the
/// service bounds rather than refuses — neither of which the modelled walk's range
/// check and deserializer can answer. It is wired in where the entry is built below.
pub mod page_size_order;

use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Operation, Refusal, Refused, Service,
    Violation,
};
use std::sync::Arc;

use crate::state::PageSizeAdmission;

/// The error code this service answers an input-constraint violation with.
///
/// MSK models NO `ValidationException` — the framework's default code for a
/// refusal — at all: `BadRequestException` (`@httpError 400`) is the client-input
/// error every operation of this service declares
/// (`smithy_query(query="operation",operation="ListConfigurations")` -> errors),
/// and the real service answers it for a value outside a modelled bound or an
/// absent required member. A client branches on the code, so the emulator must
/// name the one this service declares rather than a shape its model never
/// mentions.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";

/// The members a refusal of this service can only be about a value the request
/// carried OUTSIDE its body: the query-string parameters its operations declare,
/// spelled as a refusal's member path spells it (lowerCamel), MINUS every name an
/// operation of this service also binds in a BODY.
///
/// From `smithy_query(query="operation",operation="<op>")` on this crate's
/// `smithy-model/com-amazonaws-kafka-kafka.json`: `maxResults` and `nextToken`
/// (every paginated list), the list filters (`category`, `clusterNameFilter`,
/// `clusterTypeFilter`, `replicatorNameFilter`, `severity`, `statusFilter`,
/// `topicNameFilter`), `tagKeys` (`UntagResource`) and `clusterArn`
/// (`GetCompatibleKafkaVersions`, the one operation that carries a cluster
/// reference in the query string rather than in a path segment).
///
/// A name is listed only where EVERY refusal this service can make about it is
/// about a value carried outside a body, because a refusal names the member alone
/// and not the operation it was refused for: `assessmentType` is therefore NOT
/// listed, since `CreateAssessment` binds it in its JSON body as a required enum
/// member — the only binding of that name a value can be refused at, as
/// `ListAssessments` binds it to a query parameter targeting an unconstrained,
/// optional string, which declares nothing for a value to break.
///
/// The path segments this service binds (`ClusterArn`, `Arn`, `ReplicatorArn`,
/// `ChannelArn`, `AssessmentArn`, `ClusterOperationArn`,
/// `TopicReassignmentOperationArn`, `ResourceArn`, `TopicName`, `Revision`) are
/// not listed because none of them declares a constraint to break, and a label
/// the URI did not carry routes to no operation at all — so no refusal is ever
/// about one. Everything else a refusal can be about travels in the JSON body.
const QUERY_STRING_MEMBERS: &[&str] = &[
    "category",
    "clusterArn",
    "clusterNameFilter",
    "clusterTypeFilter",
    "maxResults",
    "nextToken",
    "replicatorNameFilter",
    "severity",
    "statusFilter",
    "tagKeys",
    "topicNameFilter",
];

/// Whether the member at `path` is one the request carried outside its body.
///
/// `path` is the dotted member path the refusal names, so a member reached
/// THROUGH another (`provisioned.brokerNodeGroupInfo.instanceType`) is a body
/// member whatever its last segment is: only a top-level member can be bound to
/// the query string ([`QUERY_STRING_MEMBERS`]).
fn carried_outside_the_body(path: &str) -> bool {
    !path.contains('.') && QUERY_STRING_MEMBERS.contains(&path)
}

/// The message this service answers an input-constraint refusal with.
///
/// Amazon MSK has two fixed sentences for a value it will not accept, and WHICH
/// one it answers is decided by where the request carried that value:
///
/// * a value in the request BODY is read against the shape the operation
///   declares, so a body breaking one of the model's own rules — a value outside
///   an enum's value set, a string past a `length` bound or outside a `pattern`,
///   a number outside a `range`, an absent required member — is a body the
///   service could not read as that shape, and it reports the BODY
///   (`crate::state::INVALID_REQUEST_BODY_MESSAGE`) rather than describing the
///   value;
/// * a value carried outside the body ([`carried_outside_the_body`]) is read by
///   the service itself, and it answers its generic parameter sentence
///   (`crate::state::BAD_REQUEST_MESSAGE`) — which is what the behavioural corpus
///   records for a page size above the modelled maximum.
///
/// Neither names the member at fault, the bound it broke or the value submitted:
/// a client therefore sees the same text whatever it got wrong in one of those
/// two places, and no part of its request comes back in the message. NOT the AWS
/// constraint-validation envelope (`N validation error(s) detected: Value '<v>'
/// at '<member>' failed to satisfy constraint: …`): that envelope is the wording
/// of the input-validation layer in front of the service families that use it,
/// and MSK is not one of them. The member at fault is reported in
/// `BadRequestException$InvalidParameter` by the paths that know it, which the
/// framework's refusal channel cannot carry.
///
/// A refusal with no violations at all declines the override (`None`) and leaves
/// the framework's own wording, exactly as before.
fn refusal_message(violations: &[Violation]) -> Option<String> {
    if violations.is_empty() {
        return None;
    }
    // One body violation decides it: the body is then a body this service could
    // not read, whatever else the request also got wrong.
    let all_outside_the_body = violations
        .iter()
        .all(|violation| carried_outside_the_body(&violation.path));
    Some(if all_outside_the_body {
        crate::state::BAD_REQUEST_MESSAGE.to_string()
    } else {
        crate::state::INVALID_REQUEST_BODY_MESSAGE.to_string()
    })
}

/// The `com-amazonaws-kafka-kafka` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, behind the AUDIT wrapper: identity, protocol and every
    /// framework-level error renderer are the generated ones untouched, and the routing
    /// table is the audited one, whose keys are the same modelled operation names
    /// ([`management_events`]) — so every layer that resolves an operation for a request
    /// reaches the audited operation, [`BodyMemberEndpoint`] included, since it dispatches
    /// through this definition's own table.
    entry: management_events::AuditedDefinition<crate::ServiceDefinition<Eng>>,
    /// The operations served through [`BodyMemberEndpoint`], one per
    /// [`BODY_MEMBER_ENDPOINTS`] entry, each holding the shared engine: the
    /// endpoint's enum gate reads the CALLING identity, which is resolved from the
    /// engine's own IAM and STS stores.
    body_member_endpoints: Vec<BodyMemberEndpoint<Eng>>,
    /// Every LISTING of this service, served so that the page size it was asked for
    /// is read by this service ([`page_size_order`]) rather than range-checked by the
    /// modelled walk, which names no member and cannot serve a page size the service
    /// itself does not bound. Keyed by the operation's own modelled name, which is
    /// the key the protocol resolves for a request addressed to it.
    page_size_orders: Vec<(&'static str, Box<dyn ErasedOperation>)>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    ///
    /// Mounting this service also records it as what answers its clusters' BROKER NAMES inside
    /// the client VPCs of this engine
    /// ([`crate::state::vpc_broker_names::register_as_the_vpc_broker_names`]): the names a
    /// cluster publishes for its broker nodes, and the addresses those nodes hold on the
    /// interfaces this service created for them, are this service's records, so whatever
    /// RESOLVES a query asked inside such a VPC reads them out of that register rather than
    /// holding a copy of them.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        crate::state::vpc_broker_names::register_as_the_vpc_broker_names(&*engine);
        Self {
            body_member_endpoints: BODY_MEMBER_ENDPOINTS
                .iter()
                .map(|served| BodyMemberEndpoint {
                    served,
                    engine: Arc::clone(&engine),
                })
                .collect(),
            page_size_orders: page_size_orders::<::engine::InMemoryEngine>(),
            // Every modelled operation is served through this service's own
            // management-event recorder (see [`management_events`]), so each call it
            // serves is recorded in the account's event history.
            entry: management_events::AuditedDefinition::new(
                crate::ServiceDefinition::new(Arc::clone(&engine)),
                management_events::audited_table(&engine),
            ),
        }
    }
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // The operations carrying a value the modelled request walk would report as
        // an unreadable body — a cluster's network type, a topic's counts — are
        // served through the endpoint that reads that member first
        // ([`BodyMemberEndpoint`]), and every LISTING through the seam that lets this
        // service read its own page size ([`page_size_order`]); every other
        // operation, and everything else about those, resolves through the generated
        // routing table exactly as before. A request is matched by the routing key
        // the protocol resolves for it, so the claim comes from the model's own HTTP
        // bindings rather than from a method and path spelled here.
        let key = self
            .entry
            .wire_protocol(req)
            .protocol()
            .routing_key(req)
            .ok()?;
        if let Some((_, listing)) = self
            .page_size_orders
            .iter()
            .find(|(served, _)| *served == key)
        {
            return Some(listing.as_ref());
        }
        self.body_member_endpoints
            .iter()
            .find(|endpoint| endpoint.served.routing_key == key)
            .map(|endpoint| endpoint as &dyn ErasedOperation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // This service answers such a refusal with the error code it models for a
        // bad request, [`BAD_REQUEST_EXCEPTION`], instead of the framework's
        // default `ValidationException`, which this model does not declare
        // anywhere, and with the fixed sentence MSK words a refused value in for
        // the place the request carried it ([`refusal_message`]). The HTTP status
        // stays with the protocol (400), which is the status this error models.
        //
        // An authentication refusal keeps the framework's wording: it is not an
        // input-constraint failure, and this service's 401/403 errors are raised
        // by the request-authentication path.
        match refusal {
            Refusal::Invalid(violations) => Some(Refused {
                code: BAD_REQUEST_EXCEPTION.to_string(),
                message: refusal_message(violations)?,
            }),
            _ => None,
        }
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501). Return `Some(resp)` to
        // word that routing failure in your own envelope instead.
        let _ = req;
        None
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}

/// One operation carrying a value the MODEL's own reading would report as an
/// unreadable body, as the ROUTER reaches it: the modelled operation, with that
/// value read first.
///
/// A value outside a rule the model DECLARES — a `NetworkType` outside its enum's
/// value set, a topic count below the `range` its target carries — is refused by the
/// modelled request walk before any handler runs, as a body the service could not
/// read: naming no member and stating nothing about the value. That is not what
/// Amazon MSK answers such a value with. It answers the member's OWN rule, naming
/// the member in `invalidParameter`, so the value has to be judged BEFORE that walk
/// — which is what this endpoint does, reading exactly the members
/// [`ServedBodyMembers::members`] names off the submitted body and answering their
/// rules itself. Everything else about the request, and every other rule the model
/// declares, is the walk's exactly as before.
///
/// It also answers the enum tokens [`ServedBodyMembers::enums`] names, for which
/// MSK answers not a value refusal at all but its AUTHORIZATION refusal
/// ([`Self::denied_enum_token`]) — which is why the endpoint holds the engine: that
/// refusal names the calling principal, and the identity a request speaks for is
/// resolved from the engine's own IAM and STS stores.
///
/// Engine-bearing but operation-free: the request is served by the operation the
/// service's own routing table holds, so there is exactly one of each operation and
/// each keeps the one shared engine.
pub struct BodyMemberEndpoint<Eng> {
    /// Which operation this endpoint serves, and what it reads of its body.
    served: &'static ServedBodyMembers,
    /// The shared engine, for the one decision that needs it.
    engine: Arc<Eng>,
}

/// ONE operation served that way: the members read ahead of the modelled walk and
/// how the refusals of them are worded.
struct ServedBodyMembers {
    /// The key the generated routing table holds this operation under — its own
    /// modelled name, which is also the key the protocol resolves for a request
    /// addressed to it, and the API name its IAM action is published under.
    routing_key: &'static str,
    /// The members of the submitted body this endpoint reads, each with the rule
    /// the operation admits its value by.
    members: &'static [BodyMemberRule],
    /// The members of the submitted body that target a modelled ENUM and whose own
    /// rule this service states none of, each with that enum's value set.
    enums: &'static [EnumMemberRule],
    /// This operation's own `BadRequestException`, built by the operation that
    /// answers it, so the refusal this endpoint renders is the operation's rather
    /// than a second spelling of it.
    refusal: fn(&str, String) -> Box<dyn smithy_server_runtime::OperationError>,
    /// The same for the authorization refusal an unmodelled enum token earns, which
    /// leaves through that operation's error channel too.
    denial: fn(String) -> Box<dyn smithy_server_runtime::OperationError>,
}

/// ONE member of a submitted body and the rule its value is admitted by.
struct BodyMemberRule {
    /// The members leading from the body to the value, as the WIRE spells them.
    path: &'static [&'static str],
    /// Why the value carried there cannot be acted on — the member at fault and
    /// the sentence stating the rule — or `None` when it can. The rules are the
    /// service's own ([`crate::state`]); what this file adds is where in the body
    /// the value is read from.
    rule: fn(&serde_json::Value) -> Option<(&'static str, String)>,
}

/// ONE member of a submitted body that targets a modelled enum, and the set of
/// values that enum names.
struct EnumMemberRule {
    /// The members leading from the body to the value, as the WIRE spells them.
    path: &'static [&'static str],
    /// The enum's value set, read from the GENERATED catalog of this service's
    /// types (`crate::ops::types`), so a value set this gate judges by can never
    /// drift from the model.
    values: &'static [&'static str],
}

/// Every LISTING of this service, served so that it reads the page size it was asked
/// for ([`page_size_order`]), each with the admission that listing reads one by.
///
/// EVERY operation that binds `MaxResults` to the `maxResults` query parameter is
/// here — the paginated readers `smithy_query(query="operation",operation="<op>")`
/// reports a `MaxResults` member for — because naming the member at fault is what
/// Amazon MSK answers such a value with on all of them, and a listing missing from
/// this table would answer the framework's own wording instead.
///
/// The admission per row is the service's own behaviour, which the model does not
/// state: the two CLUSTER listings apply no interval at all, so a page size outside
/// the modelled `@range` is served rather than refused, and the findings listing
/// states the interval its member declares. Every other listing refuses a value
/// outside that interval in the service's generic parameter sentence.
fn page_size_orders<Eng: Send + Sync + 'static>() -> Vec<(&'static str, Box<dyn ErasedOperation>)> {
    /// One row: the listing, and the admission it reads a page size by.
    macro_rules! listings {
        ( $( $module:ident :: $operation:ident => $admission:ident ),* $(,)? ) => {
            vec![$((
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                Box::new(page_size_order::PageSizeOrder::<
                    crate::ops::$module::$operation<Eng>,
                >::new(PageSizeAdmission::$admission)) as Box<dyn ErasedOperation>,
            )),*]
        };
    }
    listings!(
        describe_topic_partitions::DescribeTopicPartitions => TheGenericSentence,
        list_assessment_findings::ListAssessmentFindings => TheStatedInterval,
        list_assessments::ListAssessments => TheGenericSentence,
        list_channels::ListChannels => TheGenericSentence,
        list_client_vpc_connections::ListClientVpcConnections => TheGenericSentence,
        list_cluster_operations::ListClusterOperations => TheGenericSentence,
        list_cluster_operations_v2::ListClusterOperationsV2 => TheGenericSentence,
        list_clusters::ListClusters => BoundedIntoTheInterval,
        list_clusters_v2::ListClustersV2 => BoundedIntoTheInterval,
        list_configuration_revisions::ListConfigurationRevisions => TheGenericSentence,
        list_configurations::ListConfigurations => TheGenericSentence,
        list_kafka_versions::ListKafkaVersions => TheGenericSentence,
        list_nodes::ListNodes => TheGenericSentence,
        list_replicators::ListReplicators => TheGenericSentence,
        list_scram_secrets::ListScramSecrets => TheGenericSentence,
        list_topic_reassignments::ListTopicReassignments => TheGenericSentence,
        list_topics::ListTopics => TheGenericSentence,
        list_vpc_connections::ListVpcConnections => TheGenericSentence,
    )
}

/// Every operation served this way, as the one place that says which they are and
/// which of their members are read ahead of the modelled walk.
static BODY_MEMBER_ENDPOINTS: &[ServedBodyMembers] = &[
    ServedBodyMembers {
        routing_key: "CreateCluster",
        members: &[BodyMemberRule {
            path: &["brokerNodeGroupInfo", "connectivityInfo", "networkType"],
            rule: created_network_type,
        }],
        enums: CREATE_CLUSTER_ENUM_MEMBERS,
        refusal: crate::ops::create_cluster::erased_bad_request,
        denial: crate::ops::create_cluster::erased_access_denied,
    },
    ServedBodyMembers {
        routing_key: "CreateClusterV2",
        members: &[BodyMemberRule {
            path: &[
                "provisioned",
                "brokerNodeGroupInfo",
                "connectivityInfo",
                "networkType",
            ],
            rule: created_network_type,
        }],
        enums: CREATE_CLUSTER_V2_ENUM_MEMBERS,
        refusal: crate::ops::create_cluster_v2::erased_bad_request,
        denial: crate::ops::create_cluster_v2::erased_access_denied,
    },
    ServedBodyMembers {
        routing_key: "UpdateConnectivity",
        members: &[BodyMemberRule {
            path: &["connectivityInfo", "networkType"],
            rule: updated_network_type,
        }],
        enums: &[],
        refusal: crate::ops::update_connectivity::erased_bad_request,
        denial: crate::ops::update_connectivity::erased_access_denied,
    },
    ServedBodyMembers {
        routing_key: "CreateTopic",
        members: &[
            BodyMemberRule {
                path: &["partitionCount"],
                rule: created_partition_count,
            },
            BodyMemberRule {
                path: &["replicationFactor"],
                rule: created_replication_factor,
            },
        ],
        enums: &[],
        refusal: crate::ops::create_topic::erased_bad_request,
        denial: crate::ops::create_topic::erased_access_denied,
    },
];

/// The enum members a V1 cluster create carries, with the value set each one's
/// enum names — the members of `CreateClusterRequest` and of the structures it
/// nests whose target is an enum shape
/// (`smithy_query(query="closure",operation="CreateCluster")`), MINUS
/// `ConnectivityInfo$NetworkType`, whose own rule this service states and answers
/// ([`created_network_type`]).
static CREATE_CLUSTER_ENUM_MEMBERS: &[EnumMemberRule] = &[
    EnumMemberRule {
        path: &["enhancedMonitoring"],
        values: crate::ops::types::ENHANCED_MONITORING_VALUES,
    },
    EnumMemberRule {
        path: &["storageMode"],
        values: crate::ops::types::STORAGE_MODE_VALUES,
    },
    EnumMemberRule {
        path: &["brokerNodeGroupInfo", "brokerAZDistribution"],
        values: crate::ops::types::BROKER_A_Z_DISTRIBUTION_VALUES,
    },
    EnumMemberRule {
        path: &["encryptionInfo", "encryptionInTransit", "clientBroker"],
        values: crate::ops::types::CLIENT_BROKER_VALUES,
    },
    EnumMemberRule {
        path: &["rebalancing", "status"],
        values: crate::ops::types::REBALANCING_STATUS_VALUES,
    },
];

/// The same members of a V2 cluster create, which carries them inside its
/// `provisioned` block (`ProvisionedRequest`); its `serverless` block targets no
/// enum but the network type, whose own rule this service states.
static CREATE_CLUSTER_V2_ENUM_MEMBERS: &[EnumMemberRule] = &[
    EnumMemberRule {
        path: &["provisioned", "enhancedMonitoring"],
        values: crate::ops::types::ENHANCED_MONITORING_VALUES,
    },
    EnumMemberRule {
        path: &["provisioned", "storageMode"],
        values: crate::ops::types::STORAGE_MODE_VALUES,
    },
    EnumMemberRule {
        path: &["provisioned", "brokerNodeGroupInfo", "brokerAZDistribution"],
        values: crate::ops::types::BROKER_A_Z_DISTRIBUTION_VALUES,
    },
    EnumMemberRule {
        path: &[
            "provisioned",
            "encryptionInfo",
            "encryptionInTransit",
            "clientBroker",
        ],
        values: crate::ops::types::CLIENT_BROKER_VALUES,
    },
    EnumMemberRule {
        path: &["provisioned", "rebalancing", "status"],
        values: crate::ops::types::REBALANCING_STATUS_VALUES,
    },
];

/// The network type a CREATE asks for, read as the wire carries it (a string) and
/// judged by the rule a create admits one by — which leaves a member carrying no
/// value, and one carrying no string at all, to the modelled walk, that being a body
/// the create could not read as its shape (`crate::state::create_connectivity`).
fn created_network_type(submitted: &serde_json::Value) -> Option<(&'static str, String)> {
    crate::state::network_type_violation(submitted.as_str()?)
}

/// The same member on the UPDATE, judged by the rule that operation admits one by.
fn updated_network_type(submitted: &serde_json::Value) -> Option<(&'static str, String)> {
    crate::state::update_network_type_violation(submitted.as_str()?)
}

/// The partition count a topic create asks for, read as the wire carries it (a
/// number) and judged by the floor the model states for it.
fn created_partition_count(submitted: &serde_json::Value) -> Option<(&'static str, String)> {
    crate::state::topic_count_violation(crate::state::PARTITION_COUNT_MEMBER, submitted.as_i64()?)
}

/// The same for the replication factor, which carries the same floor.
fn created_replication_factor(submitted: &serde_json::Value) -> Option<(&'static str, String)> {
    crate::state::topic_count_violation(
        crate::state::REPLICATION_FACTOR_MEMBER,
        submitted.as_i64()?,
    )
}

impl<Eng: Send + Sync + 'static> smithy_server_runtime::ErasedOperation for BodyMemberEndpoint<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r smithy_server_runtime::OperationContext<'r>,
    ) -> smithy_server_runtime::BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        Box::pin(async move {
            if let Some(refused) = self.refused_body(svc, req, ctx) {
                return refused;
            }
            match svc.definition().routing_table().get(self.served.routing_key) {
                Some(operation) => operation.run(svc, req, ctx).await,
                // Unreachable: the generated table holds every modelled operation
                // of this service under its own name. Answered as a request
                // naming no operation rather than as a create that did nothing.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    /// No scheme of its own, so the router verifies the request against the
    /// MODELLED operation's schemes: this endpoint changes which code reads the
    /// body, not how the request is authenticated.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

impl<Eng: Send + Sync + 'static> BodyMemberEndpoint<Eng> {
    /// The refusal the submitted body earns ahead of the modelled request walk, or
    /// `None` when it carries nothing this endpoint refuses.
    ///
    /// Two readings, in this order: the members whose own RULE this service states
    /// ([`Self::refused_member`]), and then the enum tokens it states none for
    /// ([`Self::denied_enum_token`]). Where a member has a rule of its own, that
    /// rule is what MSK answers its value with whether or not the value is one the
    /// member's enum names — so it is asked first, and the enum gate judges only
    /// the members left.
    fn refused_body(
        &self,
        svc: &dyn Service,
        req: &aws_smithy_runtime_api::http::Request,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        let submitted: serde_json::Value = serde_json::from_slice(req.body().bytes()?).ok()?;
        let refusal = match self.refused_member(&submitted) {
            Some((parameter, message)) => (self.served.refusal)(parameter, message),
            None => (self.served.denial)(self.denied_enum_token(&submitted, ctx)?),
        };
        svc.definition()
            .wire_protocol(req)
            .protocol()
            .serialize_error(
                refusal.as_serializable(),
                refusal.variant_schema(),
                refusal.shape_name(),
                refusal.http_status(),
            )
            .ok()
    }

    /// The member at fault and the sentence stating its rule, for the FIRST of this
    /// endpoint's members whose value the operation does not admit — or `None` when
    /// the body carries nothing those rules refuse.
    ///
    /// Reads exactly the members [`ServedBodyMembers::members`] names, at the places
    /// the model binds them, and only where the body carries each in the form its
    /// rule reads. Everything else about the body is left to the modelled request
    /// walk, which reads it against the operation's own shape.
    fn refused_member(&self, submitted: &serde_json::Value) -> Option<(&'static str, String)> {
        self.served.members.iter().find_map(|member| {
            (member.rule)(carried_at(submitted, member.path)?)
        })
    }

    /// The sentence MSK refuses a cluster create carrying an unmodelled ENUM TOKEN
    /// with, or `None` when every enum member this endpoint reads carries a value
    /// its enum names.
    ///
    /// Such a token is not a value this service judges at all: the request is
    /// refused ahead of every other check as one nothing AUTHORIZED, naming the
    /// calling principal, the API's own IAM action and the wildcard an action with
    /// no resource to scope it is decided against — the refusal
    /// [`crate::state::authorization`] words every such decision in, so this gate
    /// cannot drift from the operations that take one. The principal is the one the
    /// REQUEST's credential speaks for, read through the engine's IAM and STS
    /// stores.
    fn denied_enum_token(
        &self,
        submitted: &serde_json::Value,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Option<String> {
        let outside_the_enum = self.served.enums.iter().any(|member| {
            carried_at(submitted, member.path)
                .and_then(serde_json::Value::as_str)
                .is_some_and(|token| !member.values.contains(&token))
        });
        outside_the_enum.then(|| {
            ::service_common::iam_authorization::not_authorized_to_perform(
                &crate::state::identity_authorization::calling_principal(&*self.engine, ctx),
                &crate::state::authorization::control_plane_action(self.served.routing_key),
                crate::state::authorization::ANY_RESOURCE,
            )
        })
    }
}

/// The value `path` leads to in `submitted`, as the wire spells those members, or
/// `None` where the body carries no value there.
fn carried_at<'body>(
    submitted: &'body serde_json::Value,
    path: &[&str],
) -> Option<&'body serde_json::Value> {
    let mut carried = submitted;
    for step in path {
        carried = carried.get(step)?;
    }
    Some(carried)
}
