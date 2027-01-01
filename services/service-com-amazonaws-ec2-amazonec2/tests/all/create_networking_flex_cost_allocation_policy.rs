// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `CreateNetworkingFlexCostAllocationPolicy` and the reader that proves
//! what it stored, `GetNetworkingFlexCostAllocationPolicyVersions`, driven over the wire the
//! service actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body
//! carries `Action=<Operation>`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! Three rules are under test:
//!
//! 1. The create STORES ONE POLICY over the network resource type and the matching policy
//!    document the request names, mints its id and ARN, and
//!    `GetNetworkingFlexCostAllocationPolicyVersions` reads back exactly that document as the
//!    policy's first version — with the documented showback default filled in. The rows differ
//!    along what that generalises over: which resource type, which reporting granularity, how
//!    many cost dimensions, whether CIDR range mappings are carried and how many, of which
//!    address family, and how many tags.
//! 2. A `ClientToken` makes the create IDEMPOTENT: the same token answers the policy it first
//!    created and stores nothing more, the same token with a different request is refused, and
//!    a different token creates a second policy.
//! 3. A member a request may get wrong is REFUSED with EC2's own code and NOTHING is stored: a
//!    policy document for a resource type other than the one named, no document for the type
//!    that was named, a reporting granularity or a cost dimension outside the words that
//!    resource type's own document publishes, CIDR range mappings on a granularity that takes
//!    none and none on the granularity that requires them, a prefix kind outside the two
//!    published words, a range that is no CIDR range, a description past its published length,
//!    and `DryRun` — which is answered only once every one of those has passed.

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, FLEX_COST_ALLOCATION_POLICY_ID_PREFIX,
    FLEX_COST_ALLOCATION_POLICY_RESOURCE, IDEMPOTENT_PARAMETER_MISMATCH,
    MAX_FLEX_COST_ALLOCATION_POLICY_DESCRIPTION_CHARS,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{as_timestamp, error_code, error_message};
use super::wire::{Param, child, child_text, document, is_hex_id, param, set_items};

/// The Region every call here is signed for: the policy's own ARN carries the Region it was
/// created in, so the Region is part of what the create answers.
const REGION: &str = "us-west-2";

/// The number of hexadecimal digits a policy id carries, from
/// `FlexCostAllocationPolicyId`'s own pattern `^fcap-[a-f0-9]{17}$`
/// (`smithy_query(query="shape",shape="FlexCostAllocationPolicyId")`).
const POLICY_ID_DIGITS: usize = 17;

/// One `CreateNetworkingFlexCostAllocationPolicy` call, as its HTTP status and XML body.
async fn create(router: &MultiServiceRouter, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(
        router,
        REGION,
        "CreateNetworkingFlexCostAllocationPolicy",
        params,
    )
    .await
}

/// One `GetNetworkingFlexCostAllocationPolicyVersions` call, as its HTTP status and XML body.
async fn versions(router: &MultiServiceRouter, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(
        router,
        REGION,
        "GetNetworkingFlexCostAllocationPolicyVersions",
        params,
    )
    .await
}

/// How many flex cost allocation policies the store holds — what a refusal must leave
/// untouched.
fn stored_policies(engine: &engine::InMemoryEngine) -> usize {
    engine
        .state::<Ec2State>()
        .lock()
        .flex_cost_allocation_policies
        .len()
}

/// The `TagSpecifications.N.*` form fields one tag specification arrives as.
///
/// This operation's own member is `TagSpecifications` and carries no `@xmlName`
/// (`smithy_query(query="operation",operation="CreateNetworkingFlexCostAllocationPolicy")`), so
/// ec2Query addresses it by that name rather than by the singular `TagSpecification` the
/// creates whose member does carry that `@xmlName` use. The nested tag list keeps its own
/// `@xmlName`, `Tag`.
fn tag_specifications(resource_type: &str, tags: &[(&str, &str)]) -> Vec<Param> {
    let mut params = vec![param("TagSpecifications.1.ResourceType", resource_type)];
    for (position, (key, value)) in tags.iter().enumerate() {
        params.push(param(
            &format!("TagSpecifications.1.Tag.{}.Key", position + 1),
            key,
        ));
        params.push(param(
            &format!("TagSpecifications.1.Tag.{}.Value", position + 1),
            value,
        ));
    }
    params
}

/// One policy document as a table row carries it: the request member it arrives under, its
/// reporting granularity, its cost dimensions, and the CIDR range mappings it carries, if any.
#[derive(Debug, Clone, Copy)]
struct Document {
    /// `NatFcaPolicyDocument`, `InstanceFcaPolicyDocument` or `PcxFcaPolicyDocument`.
    member: &'static str,
    granularity: &'static str,
    dimensions: &'static [&'static str],
    /// The prefix kind and the `(range, label)` mappings, for a document that carries them.
    prefixes: Option<(&'static str, &'static [(&'static str, &'static str)])>,
}

impl Document {
    /// The form fields this document arrives as: a nested structure is addressed by the member
    /// path, and each of its lists by `.N`, as ec2Query flattens one.
    fn params(self) -> Vec<Param> {
        let member = self.member;
        let mut params = vec![param(
            &format!("{member}.ReportingGranularity.1"),
            self.granularity,
        )];
        for (index, dimension) in self.dimensions.iter().enumerate() {
            params.push(param(
                &format!("{member}.Dimensions.{}", index + 1),
                dimension,
            ));
        }
        let Some((prefixes_type, prefixes)) = self.prefixes else {
            return params;
        };
        params.push(param(
            &format!("{member}.CidrRangeSpecifications.PrefixesType"),
            prefixes_type,
        ));
        for (index, (range, label)) in prefixes.iter().enumerate() {
            let position = index + 1;
            params.push(param(
                &format!("{member}.CidrRangeSpecifications.Prefixes.{position}.CidrRange"),
                range,
            ));
            params.push(param(
                &format!("{member}.CidrRangeSpecifications.Prefixes.{position}.CidrLabel"),
                label,
            ));
        }
        params
    }

    /// The element the response writes this document under: the member name with its first
    /// letter lowercased, as `FlexCostAllocationPolicyVersion`'s own `@xmlName` members are
    /// spelled.
    fn reported_member(self) -> String {
        let mut characters = self.member.chars();
        let first = characters.next().unwrap_or_default();
        format!("{}{}", first.to_ascii_lowercase(), characters.as_str())
    }
}

/// The document one reported policy version carries, flattened to the text on the wire: the
/// granularity, the dimensions, and the prefix kind with its `(range, label)` mappings.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReportedDocument {
    granularity: Vec<String>,
    dimensions: Vec<String>,
    prefixes: Option<(String, Vec<(String, String)>)>,
}

/// The one version a response carries, as the members a create decides and the document it
/// stored.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReportedVersion {
    fca_policy_id: Option<String>,
    version: Option<String>,
    network_resource_type: Option<String>,
    show_back_enabled: Option<String>,
    description: Option<String>,
    document: Option<ReportedDocument>,
}

/// Every policy version a `GetNetworkingFlexCostAllocationPolicyVersions` response reports, in
/// the order it reported them.
fn reported_versions(case: &str, body: &str, document_member: &str) -> Vec<ReportedVersion> {
    let parsed = document(case, body);
    let root = parsed.root_element();
    let set = child(root, "fcaPolicyVersions")
        .unwrap_or_else(|| panic!("case {case:?}: no <fcaPolicyVersions> in {body}"));
    set.children()
        .filter(roxmltree::Node::is_element)
        .map(|item| ReportedVersion {
            fca_policy_id: child_text(item, "fcaPolicyId"),
            version: child_text(item, "version"),
            network_resource_type: child_text(item, "networkResourceType"),
            show_back_enabled: child_text(item, "showBackEnabled"),
            description: child_text(item, "description"),
            document: child(item, document_member).map(|document| ReportedDocument {
                granularity: set_items(document, "ReportingGranularity")
                    .iter()
                    .map(|entry| entry.text().unwrap_or_default().to_string())
                    .collect(),
                dimensions: set_items(document, "Dimensions")
                    .iter()
                    .map(|entry| entry.text().unwrap_or_default().to_string())
                    .collect(),
                prefixes: child(document, "CidrRangeSpecifications").map(|specifications| {
                    (
                        child_text(specifications, "PrefixesType").unwrap_or_default(),
                        set_items(specifications, "Prefixes")
                            .iter()
                            .map(|prefix| {
                                (
                                    child_text(*prefix, "CidrRange").unwrap_or_default(),
                                    child_text(*prefix, "CidrLabel").unwrap_or_default(),
                                )
                            })
                            .collect(),
                    )
                }),
            }),
        })
        .collect()
}

/// One row of the create table: a request, and what the policy it stores must report.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    network_resource_type: &'static str,
    document: Document,
    /// The `ShowBackEnabled` the request carries, or `None` to leave the documented default.
    show_back_enabled: Option<&'static str>,
    description: Option<&'static str>,
    tags: &'static [(&'static str, &'static str)],
}

impl Row {
    /// The form fields this row's create carries.
    fn params(self) -> Vec<Param> {
        let mut params = vec![param("NetworkResourceType", self.network_resource_type)];
        params.extend(self.document.params());
        if let Some(show_back_enabled) = self.show_back_enabled {
            params.push(param("ShowBackEnabled", show_back_enabled));
        }
        if let Some(description) = self.description {
            params.push(param("Description", description));
        }
        if !self.tags.is_empty() {
            params.extend(tag_specifications(
                FLEX_COST_ALLOCATION_POLICY_RESOURCE,
                self.tags,
            ));
        }
        params
    }
}

/// A NAT gateway document whose costs are reported per VPC, over both dimensions a NAT gateway
/// policy may report ("valid values are `data-transfer` and `data-processing`",
/// `NatFlexCostAllocationPolicyDocument$Dimensions`).
const NAT_PER_VPC: Document = Document {
    member: "NatFcaPolicyDocument",
    granularity: "vpc",
    dimensions: &["data-transfer", "data-processing"],
    prefixes: None,
};

/// The create table: every row stores one policy and reads it back through its versions.
const ROWS: &[Row] = &[
    Row {
        case: "a NAT gateway policy per VPC over both dimensions",
        network_resource_type: "natgw",
        document: NAT_PER_VPC,
        show_back_enabled: None,
        description: None,
        tags: &[],
    },
    Row {
        case: "an EC2 instance policy per network interface, showback off, described and tagged",
        network_resource_type: "ec2",
        document: Document {
            member: "InstanceFcaPolicyDocument",
            granularity: "eni",
            dimensions: &["data-transfer"],
            prefixes: None,
        },
        show_back_enabled: Some("false"),
        description: Some("interface level allocation"),
        tags: &[("Name", "interfaces"), ("Team", "network")],
    },
    Row {
        case: "a peering connection policy per peering id, which only that document publishes",
        network_resource_type: "pcx",
        document: Document {
            member: "PcxFcaPolicyDocument",
            granularity: "peering-id",
            dimensions: &["data-transfer"],
            prefixes: None,
        },
        show_back_enabled: Some("true"),
        description: None,
        tags: &[("Name", "peerings")],
    },
    Row {
        case: "a NAT gateway policy per CIDR with one source prefix mapping",
        network_resource_type: "natgw",
        document: Document {
            member: "NatFcaPolicyDocument",
            granularity: "cidr",
            dimensions: &["data-processing"],
            prefixes: Some(("source-prefixes", &[("10.0.0.0/24", "office")])),
        },
        show_back_enabled: None,
        description: Some("per range allocation"),
        tags: &[],
    },
    Row {
        case: "a peering connection policy per CIDR with destination prefixes of both families",
        network_resource_type: "pcx",
        document: Document {
            member: "PcxFcaPolicyDocument",
            granularity: "cidr",
            dimensions: &["data-transfer"],
            prefixes: Some((
                "destination-prefixes",
                &[
                    ("192.0.2.0/24", "branch-1"),
                    ("2001:db8::/32", "branch_2"),
                    ("0.0.0.0/0", "everything-else"),
                ],
            )),
        },
        show_back_enabled: Some("false"),
        description: None,
        tags: &[],
    },
];

/// RULE 1 — a create stores ONE policy, computed from the request and the clock, and the
/// policy's versions read exactly that document back.
#[tokio::test]
async fn a_created_policy_is_read_back_as_its_first_version() {
    let (router, engine) = super::ec2_query::emulator();
    let account = engine::emulator_account_id();

    for (position, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (status, body) = create(&router, &row.params()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body}"
        );

        let parsed = document(case, &body);
        let root = parsed.root_element();
        let fca_policy_id = child_text(root, "fcaPolicyId")
            .unwrap_or_else(|| panic!("case {case:?}: no <fcaPolicyId> in {body}"));
        assert!(
            is_hex_id(
                FLEX_COST_ALLOCATION_POLICY_ID_PREFIX,
                &fca_policy_id,
                POLICY_ID_DIGITS
            ),
            "case {case:?}: expected an id of the form \
             {FLEX_COST_ALLOCATION_POLICY_ID_PREFIX}- and {POLICY_ID_DIGITS} hexadecimal \
             digits, got {fca_policy_id:?}"
        );
        let expected_arn =
            format!("arn:aws:ec2:{REGION}:{account}:{FLEX_COST_ALLOCATION_POLICY_RESOURCE}/{fca_policy_id}");
        let fca_policy_arn = child_text(root, "fcaPolicyArn")
            .unwrap_or_else(|| panic!("case {case:?}: no <fcaPolicyArn> in {body}"));
        assert_eq!(
            fca_policy_arn, expected_arn,
            "case {case:?}: expected the ARN {expected_arn:?}, got {fca_policy_arn:?}"
        );

        let created_at = child_text(root, "createdAt")
            .and_then(|at| as_timestamp(&at))
            .unwrap_or_else(|| panic!("case {case:?}: no readable <createdAt> in {body}"));
        let effective_at = child_text(root, "expectedEffectiveAt")
            .and_then(|at| as_timestamp(&at))
            .unwrap_or_else(|| {
                panic!("case {case:?}: no readable <expectedEffectiveAt> in {body}")
            });
        assert!(
            effective_at >= created_at,
            "case {case:?}: the policy cannot be expected to apply before it was created, \
             got created {created_at} and effective {effective_at}"
        );

        assert_eq!(
            stored_policies(&engine),
            position + 1,
            "case {case:?}: the create must store exactly one more policy"
        );

        // The round trip: the policy's own reader reports the document that was stored, as its
        // first version.
        let (status, body) = versions(&router, &[param("FcaPolicyId", &fca_policy_id)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the versions read, got {status} with body \
             {body}"
        );
        let reported = reported_versions(case, &body, &row.document.reported_member());
        let expected = vec![ReportedVersion {
            fca_policy_id: Some(fca_policy_id.clone()),
            version: Some("1".to_string()),
            network_resource_type: Some(row.network_resource_type.to_string()),
            show_back_enabled: Some(row.show_back_enabled.unwrap_or("true").to_string()),
            description: row.description.map(str::to_string),
            document: Some(ReportedDocument {
                granularity: vec![row.document.granularity.to_string()],
                dimensions: row
                    .document
                    .dimensions
                    .iter()
                    .map(|dimension| (*dimension).to_string())
                    .collect(),
                prefixes: row.document.prefixes.map(|(prefixes_type, prefixes)| {
                    (
                        prefixes_type.to_string(),
                        prefixes
                            .iter()
                            .map(|(range, label)| ((*range).to_string(), (*label).to_string()))
                            .collect(),
                    )
                }),
            }),
        }];
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the versions {expected:?}, got {reported:?} from {body}"
        );
    }
}

/// RULE 1, continued — a version the policy does not have is reported as nothing, and the
/// versions a request names are the ones it gets.
#[tokio::test]
async fn the_versions_read_reports_only_the_versions_asked_for() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "the created policy";
    let (status, body) = create(
        &router,
        &[param("NetworkResourceType", "natgw")]
            .into_iter()
            .chain(NAT_PER_VPC.params())
            .collect::<Vec<_>>(),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    let fca_policy_id = child_text(document(case, &body).root_element(), "fcaPolicyId")
        .unwrap_or_else(|| panic!("case {case:?}: no <fcaPolicyId> in {body}"));

    for (case, asked, expected) in [
        ("the only version the policy has", "1", 1_usize),
        ("a version the policy does not have", "2", 0),
    ] {
        let (status, body) = versions(
            &router,
            &[
                param("FcaPolicyId", &fca_policy_id),
                param("VersionsToInclude.1", asked),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body}"
        );
        let reported = reported_versions(case, &body, "natFcaPolicyDocument");
        assert_eq!(
            reported.len(),
            expected,
            "case {case:?}: expected {expected} version(s), got {reported:?} from {body}"
        );
    }
}

/// RULE 1, continued — the reader reports an id it can read but holds no policy for as absent.
///
/// A value OUTSIDE the id's own `@pattern` never reaches this handler: the boundary validator
/// refuses every modelled constraint before a handler runs, which is why only the resolvable
/// form is driven here.
#[tokio::test]
async fn the_versions_read_refuses_an_id_it_cannot_resolve() {
    let (router, _engine) = super::ec2_query::emulator();

    let case = "an id the account holds no policy for";
    let (status, body) = versions(
        &router,
        &[param("FcaPolicyId", "fcap-0123456789abcdef0")],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidFlexCostAllocationPolicyID.NotFound",
        "case {case:?}: expected the absent-policy code, got {body}"
    );
    assert!(
        error_message(&body)
            .contains("The flex-cost-allocation-policy ID 'fcap-0123456789abcdef0' does not exist"),
        "case {case:?}: expected the sentence EC2 words an absent policy with, got {body}"
    );
}

/// RULE 2 — a `ClientToken` makes the create idempotent: the same token answers the policy it
/// first created, the same token with a different request is refused, and a different token
/// creates a second policy.
#[tokio::test]
async fn a_client_token_makes_the_create_idempotent() {
    let (router, engine) = super::ec2_query::emulator();
    let token = param("ClientToken", "the-first-request");
    let first_request: Vec<Param> = [param("NetworkResourceType", "natgw"), token.clone()]
        .into_iter()
        .chain(NAT_PER_VPC.params())
        .collect();

    let case = "the first create";
    let (status, body) = create(&router, &first_request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    let first_id = child_text(document(case, &body).root_element(), "fcaPolicyId")
        .unwrap_or_else(|| panic!("case {case:?}: no <fcaPolicyId> in {body}"));

    let case = "the same token with the same request";
    let (status, body) = create(&router, &first_request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    let replayed = child_text(document(case, &body).root_element(), "fcaPolicyId")
        .unwrap_or_else(|| panic!("case {case:?}: no <fcaPolicyId> in {body}"));
    assert_eq!(
        replayed, first_id,
        "case {case:?}: a replay must answer the policy the token created, got {replayed:?} \
         against {first_id:?}"
    );
    assert_eq!(
        stored_policies(&engine),
        1,
        "case {case:?}: a replay must store nothing more"
    );

    let case = "the same token with a different request";
    let different: Vec<Param> = [
        param("NetworkResourceType", "natgw"),
        token.clone(),
        param("Description", "a different policy"),
    ]
    .into_iter()
    .chain(NAT_PER_VPC.params())
    .collect();
    let (status, body) = create(&router, &different).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        IDEMPOTENT_PARAMETER_MISMATCH,
        "case {case:?}: expected the code {IDEMPOTENT_PARAMETER_MISMATCH:?}, got {body}"
    );
    assert_eq!(
        stored_policies(&engine),
        1,
        "case {case:?}: a refused replay must store nothing"
    );

    let case = "another token with the same request";
    let another: Vec<Param> = [
        param("NetworkResourceType", "natgw"),
        param("ClientToken", "the-second-request"),
    ]
    .into_iter()
    .chain(NAT_PER_VPC.params())
    .collect();
    let (status, body) = create(&router, &another).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    let second_id = child_text(document(case, &body).root_element(), "fcaPolicyId")
        .unwrap_or_else(|| panic!("case {case:?}: no <fcaPolicyId> in {body}"));
    assert_ne!(
        second_id, first_id,
        "case {case:?}: another token must create another policy"
    );
    assert_eq!(
        stored_policies(&engine),
        2,
        "case {case:?}: the second token must store a second policy"
    );
}

/// One refusal row: a request, the code EC2 answers it with, and a fragment of the sentence it
/// carries.
struct Refusal {
    case: &'static str,
    params: Vec<Param>,
    code: &'static str,
    says: String,
}

/// Every request of the refusal table, built here so each row names only what it varies.
fn refusals() -> Vec<Refusal> {
    let document_rule = |member: &str, reason: &str| {
        format!("Value for parameter '{member}' is not valid. Reason: {reason}")
    };
    let mut rows = vec![
        Refusal {
            case: "a policy document for a resource type other than the one named",
            params: [param("NetworkResourceType", "natgw")]
                .into_iter()
                .chain(
                    Document {
                        member: "InstanceFcaPolicyDocument",
                        granularity: "vpc",
                        dimensions: &["data-transfer"],
                        prefixes: None,
                    }
                    .params(),
                )
                .collect(),
            code: "InvalidParameterCombination",
            says: "InstanceFcaPolicyDocument cannot be specified when NetworkResourceType is \
                   natgw"
                .to_string(),
        },
        Refusal {
            case: "no policy document at all for the resource type that was named",
            params: vec![param("NetworkResourceType", "pcx")],
            code: "MissingParameter",
            says: "The request must contain the parameter PcxFcaPolicyDocument".to_string(),
        },
        Refusal {
            case: "a reporting granularity only the peering document publishes",
            params: [param("NetworkResourceType", "natgw")]
                .into_iter()
                .chain(
                    Document {
                        member: "NatFcaPolicyDocument",
                        granularity: "peering-id",
                        dimensions: &["data-transfer"],
                        prefixes: None,
                    }
                    .params(),
                )
                .collect(),
            code: "InvalidParameterValue",
            says: document_rule(
                "NatFcaPolicyDocument",
                "reportingGranularity peering-id is not valid",
            ),
        },
        Refusal {
            case: "data processing on an EC2 instance policy, which only NAT gateways report",
            params: [param("NetworkResourceType", "ec2")]
                .into_iter()
                .chain(
                    Document {
                        member: "InstanceFcaPolicyDocument",
                        granularity: "vpc",
                        dimensions: &["data-transfer", "data-processing"],
                        prefixes: None,
                    }
                    .params(),
                )
                .collect(),
            code: "InvalidParameterValue",
            says: document_rule(
                "InstanceFcaPolicyDocument",
                "Invalid dimension for EC2: 'data-processing'. Allowed: [data-transfer]",
            ),
        },
        Refusal {
            case: "CIDR range mappings on a granularity that takes none",
            params: [param("NetworkResourceType", "natgw")]
                .into_iter()
                .chain(
                    Document {
                        member: "NatFcaPolicyDocument",
                        granularity: "vpc",
                        dimensions: &["data-transfer"],
                        prefixes: Some(("source-prefixes", &[("10.0.0.0/24", "office")])),
                    }
                    .params(),
                )
                .collect(),
            code: "InvalidParameterValue",
            says: document_rule(
                "NatFcaPolicyDocument",
                "cidrRangeSpecifications must be omitted when reportingGranularity is not cidr",
            ),
        },
        Refusal {
            case: "the CIDR granularity with no mappings at all",
            params: [param("NetworkResourceType", "natgw")]
                .into_iter()
                .chain(
                    Document {
                        member: "NatFcaPolicyDocument",
                        granularity: "cidr",
                        dimensions: &["data-transfer"],
                        prefixes: None,
                    }
                    .params(),
                )
                .collect(),
            code: "InvalidParameterValue",
            says: document_rule(
                "NatFcaPolicyDocument",
                "cidrRangeSpecifications is required when reportingGranularity is cidr",
            ),
        },
        Refusal {
            case: "a prefix kind outside the two published words",
            params: [param("NetworkResourceType", "natgw")]
                .into_iter()
                .chain(
                    Document {
                        member: "NatFcaPolicyDocument",
                        granularity: "cidr",
                        dimensions: &["data-transfer"],
                        prefixes: Some(("both-prefixes", &[("10.0.0.0/24", "office")])),
                    }
                    .params(),
                )
                .collect(),
            code: "InvalidParameterValue",
            says: document_rule("NatFcaPolicyDocument", "prefixesType both-prefixes is not valid"),
        },
        Refusal {
            case: "a description past its published length",
            params: [
                param("NetworkResourceType", "natgw"),
                param(
                    "Description",
                    &"d".repeat(MAX_FLEX_COST_ALLOCATION_POLICY_DESCRIPTION_CHARS + 1),
                ),
            ]
            .into_iter()
            .chain(NAT_PER_VPC.params())
            .collect(),
            code: "InvalidParameterValue",
            says: format!(
                "The description can be up to \
                 {MAX_FLEX_COST_ALLOCATION_POLICY_DESCRIPTION_CHARS} characters long"
            ),
        },
    ];

    // A mapping's range is a CIDR range of either family, written in that family's own
    // notation: these are the forms that are not one.
    for range in [
        "not-a-range",
        "10.0.0.0",
        "10.0.0.0/33",
        "2001:db8::/129",
        "::ffff:10.0.0.0/120",
    ] {
        rows.push(Refusal {
            case: "a mapping whose range is no CIDR range",
            params: [param("NetworkResourceType", "natgw")]
                .into_iter()
                .chain(
                    Document {
                        member: "NatFcaPolicyDocument",
                        granularity: "cidr",
                        dimensions: &["data-transfer"],
                        // The range varies per row; the label does not.
                        prefixes: Some(("source-prefixes", &[("", "office")])),
                    }
                    .params()
                    .into_iter()
                    .map(|(name, value)| {
                        if name.ends_with("CidrRange") {
                            return param(&name, range);
                        }
                        (name, value)
                    }),
                )
                .collect(),
            code: "InvalidParameterValue",
            says: document_rule(
                "NatFcaPolicyDocument",
                &format!("cidrRange {range} is not a valid CIDR range"),
            ),
        });
    }
    rows
}

/// RULE 3 — every member a request may get wrong is refused with EC2's own code and the sentence
/// AWS words that cause with, and nothing is stored.
#[tokio::test]
async fn a_request_a_rule_refuses_stores_nothing() {
    let (router, engine) = super::ec2_query::emulator();

    for row in refusals() {
        let case = row.case;
        let (status, body) = create(&router, &row.params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, row.code,
            "case {case:?}: expected the code {:?}, got {code:?} from {body}",
            row.code
        );
        let message = error_message(&body);
        assert!(
            message.contains(&row.says),
            "case {case:?}: expected a message carrying {:?}, got {message:?}",
            row.says
        );
        assert_eq!(
            stored_policies(&engine),
            0,
            "case {case:?}: a refused create must store nothing"
        );
    }
}

/// RULE 3, continued — `DryRun` is answered only after every parameter has been validated: a dry
/// run of a request that would have worked is `DryRunOperation`, and a dry run of one a rule
/// refuses carries that rule's own refusal instead. Either way nothing is stored.
#[tokio::test]
async fn dry_run_is_answered_after_the_parameters_are_validated() {
    let (router, engine) = super::ec2_query::emulator();

    let case = "a dry run of a request that would have worked";
    let would_work: Vec<Param> = [
        param("NetworkResourceType", "natgw"),
        param("DryRun", "true"),
    ]
    .into_iter()
    .chain(NAT_PER_VPC.params())
    .collect();
    let (status, body) = create(&router, &would_work).await;
    assert_eq!(
        status, 412,
        "case {case:?}: expected HTTP 412, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "DryRunOperation",
        "case {case:?}: expected the dry-run verdict, got {body}"
    );

    let case = "a dry run of a request a document rule refuses";
    let refused: Vec<Param> = [
        param("NetworkResourceType", "natgw"),
        param("DryRun", "true"),
    ]
    .into_iter()
    .chain(
        Document {
            member: "NatFcaPolicyDocument",
            granularity: "peering-id",
            dimensions: &["data-transfer"],
            prefixes: None,
        }
        .params(),
    )
    .collect();
    let (status, body) = create(&router, &refused).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidParameterValue",
        "case {case:?}: expected the document's own refusal rather than the dry-run verdict, \
         got {body}"
    );

    assert_eq!(
        stored_policies(&engine),
        0,
        "a dry run must store nothing whichever answer it draws"
    );
}
