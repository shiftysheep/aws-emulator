// SPDX-License-Identifier: CC0-1.0

//! The ONE name-uniqueness LOOKUP — "does this kind's name index hold the name for a
//! resource whose ARN is not the one the request is about" — driven through an operation
//! at each of the four places this crate used to decide it separately.
//!
//! RULE: a name claimed for a resource of one of this service's named kinds is taken when
//! that kind's name index holds it for a resource OTHER than the one addressed, and free
//! otherwise; a resource that does not exist yet is addressed by no ARN, so every holder
//! of the name stands in its way. One predicate decides it for every kind and for every
//! claimant — the three creates a caller makes (`CreatePricingRule`, `CreatePricingPlan`,
//! `CreateBillingGroup`, each over its own kind's index) and the billing group an enabled
//! auto billing group creation preference brings into being without a caller asking
//! (`smithy_query(query="doc",shape="AutoTransferBillingGroupCreationPreference")`), which
//! is held back by a name a caller's own group already holds exactly as a create is
//! refused by it.
//!
//! The rows differ along what the rule generalises over: the resource kind (and so the
//! index consulted), the spelling of the name claimed, and which claimant carried the
//! claim — a caller's create or the automatic creation path.

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_billingconductor_awsbillingconductor::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// The Region every request is signed for; none of this service's resources are regional,
/// so no assertion depends on it — the credential scope is only what routes a request.
const REGION: &str = "us-east-1";

/// The `X-Amz-Target` prefix the Organizations emulator routes on (that crate's
/// `OPERATIONS.md`, "Wire protocol").
const ORGANIZATIONS_TARGET_PREFIX: &str = "AWSOrganizationsV20161128";

/// The `HandshakeResourceType` that carries the transfer a handshake arranges.
const RESPONSIBILITY_TRANSFER_RESOURCE: &str = "RESPONSIBILITY_TRANSFER";

/// The one value `ResponsibilityTransferType` admits
/// (`smithy_query(query="shape",shape="ResponsibilityTransferType")`).
const TRANSFER_TYPE: &str = "BILLING";

/// Account ids: twelve digits, as `AccountId`'s modelled `^[0-9]{12}$` requires.
const MEMBER_A: &str = "111122223333";
const MEMBER_B: &str = "222233334444";

/// The management account of the OTHER organization each transfer is arranged with — the
/// two sides of a transfer are two organizations.
const INVITED_PARTY: &str = "999988887777";

/// A live emulator holding Billing Conductor and AWS Organizations on ONE engine, with the
/// organization created — which makes the emulated account its management account, and so
/// the payer account this control plane is reserved to.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    async fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_organizations_awsorganizationsv20161128::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        // Mounting the Organizations control plane establishes a membership for the
        // emulated account, so that store is cleared and the organization these rows
        // answer for is created through its own `CreateOrganization`.
        *engine
            .state::<service_com_amazonaws_organizations_awsorganizationsv20161128::state::ComAmazonawsOrganizationsAwsorganizationsv20161128State>()
            .lock() = Default::default();
        let emulator = Self { router, engine };
        let (status, created) = emulator.organizations("CreateOrganization", &json!({})).await;
        assert_eq!(
            status, 200,
            "setup CreateOrganization: expected 200, got {status} with {created}"
        );
        emulator
    }

    /// Drive one Billing Conductor request over its modelled `restJson1` binding.
    async fn call(&self, method: &str, path: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method(method)
            .uri(format!(
                "https://billingconductor.{REGION}.amazonaws.com{path}"
            ))
            .header("host", format!("billingconductor.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260101/{REGION}/billingconductor/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(Bytes::from(
                serde_json::to_vec(body).expect("serialize the request body"),
            ))
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    async fn post(&self, path: &str, body: &Value) -> (u16, Value) {
        self.call("POST", path, body).await
    }

    /// Call one operation of the Organizations control plane mounted beside this service,
    /// over THAT service's wire protocol (`awsJson1_1`, routed by `X-Amz-Target`).
    async fn organizations(&self, operation: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("organizations.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header(
                "x-amz-target",
                format!("{ORGANIZATIONS_TARGET_PREFIX}.{operation}"),
            )
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260101/{REGION}/organizations/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=00"
                ),
            )
            .body(Bytes::from(
                serde_json::to_vec(body).expect("serialize the request body"),
            ))
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Mint a BILLING responsibility transfer through Organizations' own invitation and
    /// answer its full `ResponsibilityTransferArn`.
    async fn mint_transfer(&self, case: &str) -> String {
        let (status, invited) = self
            .organizations(
                "InviteOrganizationToTransferResponsibility",
                &json!({
                    "Type": TRANSFER_TYPE,
                    "Target": {"Id": INVITED_PARTY, "Type": "ACCOUNT"},
                    "SourceName": case,
                    "StartTimestamp": 1_800_000_000,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: setup InviteOrganizationToTransferResponsibility expected 200, \
             got {status} with {invited}"
        );
        let transfer_id = invited["Handshake"]["Resources"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|resource| resource["Type"].as_str() == Some(RESPONSIBILITY_TRANSFER_RESOURCE))
            .and_then(|resource| resource["Value"].as_str().map(str::to_string))
            .unwrap_or_else(|| {
                panic!("case {case:?}: the handshake names the transfer it arranges: {invited}")
            });
        let (status, described) = self
            .organizations("DescribeResponsibilityTransfer", &json!({"Id": transfer_id}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: setup DescribeResponsibilityTransfer expected 200, got {status} \
             with {described}"
        );
        described["ResponsibilityTransfer"]["Arn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the described transfer carries an Arn: {described}")
            })
            .to_string()
    }

    /// Put `accounts` IN the consolidated billing family — an account joins a family in
    /// AWS Organizations, so no request of this API can do it.
    fn join(&self, accounts: &[&str]) {
        for account in accounts {
            crate::auto_associate_new_family_accounts::record_member_account(&self.engine, account);
        }
    }

    /// `CreatePricingPlan`: the created plan's full ARN.
    async fn create_plan(&self, case: &str, name: &str) -> String {
        let (status, body) = self.post("/create-pricing-plan", &json!({"Name": name})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: setup CreatePricingPlan expected 200, got {status} with {body}"
        );
        body["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the created plan carries an Arn: {body}"))
            .to_string()
    }

    /// `CreateBillingGroup` holding no accounts and computing with `plan`.
    async fn create_group(&self, name: &str, plan: &str) -> (u16, Value) {
        self.post(
            "/create-billing-group",
            &json!({
                "Name": name,
                "AccountGrouping": {"LinkedAccountIds": []},
                "ComputationPreference": {"PricingPlanArn": plan},
            }),
        )
        .await
    }

    /// The billing group `ListAccountAssociations` reports for `account`, or `None` when
    /// it reports the account in no group.
    async fn group_of(&self, case: &str, account: &str) -> Option<String> {
        let (status, listed) = self
            .post(
                "/list-account-associations",
                &json!({"Filters": {"AccountId": account}}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the account listing to be served, got {status} with \
             {listed}"
        );
        listed["LinkedAccounts"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|entry| entry["AccountId"].as_str() == Some(account))
            .and_then(|entry| entry["BillingGroupArn"].as_str().map(str::to_string))
    }

    /// The ARNs of the billing groups billing through `transfer`.
    async fn groups_of_transfer(&self, case: &str, transfer: &str) -> Vec<String> {
        let (status, listed) = self
            .post(
                "/list-billing-groups",
                &json!({"Filters": {"ResponsibilityTransferArns": [transfer]}}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the billing group listing to be served, got {status} \
             with {listed}"
        );
        let mut arns: Vec<String> = listed["BillingGroups"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|group| group["Arn"].as_str().map(str::to_string))
            .collect();
        arns.sort();
        arns
    }
}

/// The wire error code of a failure response (`__type`), without any namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// One named resource kind the uniqueness rule governs: the create that claims a name for
/// it, the `ResourceType` segment its conflict is reported under, and the noun its refusal
/// sentence names.
///
/// The segments are the ones the modelled tagging `Arn` spells for each kind
/// (`smithy_query(query="shape",shape="Arn")`: `billinggroup/?[0-9]{12}`,
/// `pricingplan/[a-zA-Z0-9]{10}`, `pricingrule/[a-zA-Z0-9]{10}`); the fourth kind that
/// `Arn` admits, a custom line item, is documented under no uniqueness rule and so carries
/// no row here.
struct Kind {
    label: &'static str,
    create_path: &'static str,
    segment: &'static str,
    noun: &'static str,
}

impl Kind {
    /// A create body whose only member outside the defaults is the name, so the only thing
    /// deciding the answer is the name.
    fn create_body(&self, name: &str, plan_arn: &str) -> Value {
        match self.segment {
            "billinggroup" => json!({
                "Name": name,
                "AccountGrouping": {"LinkedAccountIds": []},
                "ComputationPreference": {"PricingPlanArn": plan_arn},
            }),
            "pricingplan" => json!({"Name": name}),
            _ => json!({
                "Name": name,
                "Scope": "GLOBAL",
                "Type": "MARKUP",
                "ModifierPercentage": 1.0,
            }),
        }
    }
}

/// The three kinds the uniqueness rule governs — one per index the lookup used to be
/// written out for.
const KINDS: [Kind; 3] = [
    Kind {
        label: "billing group",
        create_path: "/create-billing-group",
        segment: "billinggroup",
        noun: "billing group",
    },
    Kind {
        label: "pricing plan",
        create_path: "/create-pricing-plan",
        segment: "pricingplan",
        noun: "pricing plan",
    },
    Kind {
        label: "pricing rule",
        create_path: "/create-pricing-rule",
        segment: "pricingrule",
        noun: "pricing rule",
    },
];

/// The names the rows claim: one character of the shortest the `@pattern` admits, an
/// underscored name, every other character class it admits at once, and the longest the
/// modelled length allows (`BillingGroupName`, `PricingPlanName` and `PricingRuleName` are
/// all `[a-zA-Z0-9_\+=\.\-@]+`, 1..128 —
/// `smithy_query(query="shape",shape="BillingGroupName,PricingPlanName,PricingRuleName")`).
fn claimed_names() -> Vec<String> {
    vec![
        "Q".to_string(),
        "Shared_Lookup_2".to_string(),
        "A+B=C.D-E@F".to_string(),
        "M".repeat(128),
    ]
}

/// RULE, through the create of EACH named kind: the name index the lookup reads is the one
/// of the claimant's own kind, so a create whose name that index already holds for another
/// resource is refused naming that resource, while the same name is free in every other
/// kind's index.
#[tokio::test]
async fn every_create_s_name_claim_is_decided_by_the_one_lookup() {
    let emulator = Emulator::new().await;
    // The plan a billing group's `@required` ComputationPreference names; its own name is
    // outside the claimed set, so it never holds a name a row is about.
    let plan_arn = emulator.create_plan("setup", "SharedLookupPlan").await;

    for (row, name) in claimed_names().iter().enumerate() {
        // Every kind claims the SAME name in turn: a name only the other kinds hold is
        // free, which is what makes the lookup per-index rather than global.
        let mut holders: Vec<(&Kind, String)> = Vec::new();
        for kind in &KINDS {
            let case = format!(
                "{} claiming a {}-character name free in its own index at row {row}",
                kind.label,
                name.len()
            );
            let (status, body) = emulator
                .post(kind.create_path, &kind.create_body(name, &plan_arn))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: a name no resource of this kind holds is free, got {status} \
                 with {body}"
            );
            let arn = body["Arn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected the created Arn, got {body}"))
                .to_string();
            holders.push((kind, arn));
        }

        // Now each kind's own index holds the name, so the very same create is refused —
        // naming the resource of THAT kind which holds it.
        for (kind, owner) in &holders {
            let case = format!(
                "{} claiming a {}-character name its own index holds at row {row}",
                kind.label,
                name.len()
            );
            let (status, body) = emulator
                .post(kind.create_path, &kind.create_body(name, &plan_arn))
                .await;
            assert_eq!(
                status, 409,
                "case {case:?}: expected HTTP 409 for a name another resource of the kind \
                 holds, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                "ConflictException",
                "case {case:?}: expected the modelled ConflictException, got {body}"
            );
            assert_eq!(
                body["ResourceId"].as_str(),
                Some(owner.as_str()),
                "case {case:?}: expected ResourceId to name the resource of this kind that \
                 holds the name, got {body}"
            );
            assert_eq!(
                body["ResourceType"].as_str(),
                Some(kind.segment),
                "case {case:?}: expected ResourceType {:?}, got {body}",
                kind.segment
            );
            assert_eq!(
                body["Message"].as_str(),
                Some(format!("a {} with this name already exists", kind.noun).as_str()),
                "case {case:?}: expected the shared refusal sentence, got {body}"
            );
        }
    }
}

/// RULE, through the claimant that is not a caller: the billing group an enabled auto
/// billing group creation preference owes an account is held back when the name it would
/// carry is already held by another billing group — the same lookup, with no ARN of its own
/// to be excused by — and is created when that name is free.
#[tokio::test]
async fn the_automatic_billing_group_yields_to_a_name_another_group_holds() {
    // The rows differ in whether the name the owed group would carry is already held.
    for taken in [false, true] {
        let case = if taken {
            "the name the owed group would carry is held by a caller's group"
        } else {
            "the name the owed group would carry is free"
        };
        let emulator = Emulator::new().await;
        let plan = emulator.create_plan(case, "TransferPreferencePlan").await;
        let transfer = emulator.mint_transfer(case).await;
        // `MEMBER_A` is the account whose owed group's name the row contends for;
        // `MEMBER_B` is the control account of the same family, whose name is free in both
        // rows, so a row that creates nothing at all is not mistaken for this rule.
        emulator.join(&[MEMBER_A, MEMBER_B]);

        // The name an automatically created group carries, assembled from the public
        // prefix the state module documents plus the transfer's own id and the account.
        let transfer_id = transfer.rsplit('/').next().unwrap_or_default();
        let contended = format!(
            "{}-{transfer_id}-{MEMBER_A}",
            service_com_amazonaws_billingconductor_awsbillingconductor::state::TRANSFER_BILLING_GROUP_NAME_PREFIX
        );

        // Claimed BEFORE the preference is enabled, so the caller's group is the holder and
        // the automatic path is the claimant.
        if taken {
            let (status, body) = emulator.create_group(&contended, &plan).await;
            assert_eq!(
                status, 200,
                "case {case:?}: setup CreateBillingGroup expected 200, got {status} with {body}"
            );
        }

        let (status, body) = emulator
            .call(
                "PUT",
                "/update-billing-transfer-preference",
                &json!({
                    "ResponsibilityTransferArn": transfer,
                    "AutoBillingTransferBillingGroupCreation": {
                        "Enabled": true,
                        "PricingPlanArn": plan,
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the preference to be recorded, got {status} with {body}"
        );

        let billing_groups = emulator.groups_of_transfer(case, &transfer).await;
        let contender_group = emulator.group_of(case, MEMBER_A).await;
        let control_group = emulator.group_of(case, MEMBER_B).await;

        if taken {
            assert_eq!(
                contender_group, None,
                "case {case:?}: expected no billing group for {MEMBER_A}, whose owed group's \
                 name another group holds, got {contender_group:?}"
            );
            assert_eq!(
                billing_groups.len(),
                1,
                "case {case:?}: expected the transfer to bill for the control account alone, \
                 got {billing_groups:?}"
            );
        } else {
            let created = contender_group.clone().unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a billing group for {MEMBER_A} once the name is \
                     free, got none"
                )
            });
            assert!(
                billing_groups.contains(&created),
                "case {case:?}: expected {created} to bill through the transfer, got \
                 {billing_groups:?}"
            );
            assert_eq!(
                billing_groups.len(),
                2,
                "case {case:?}: expected one group per billing account, got {billing_groups:?}"
            );
        }

        // The control account's group is created either way: only the contended name is
        // decided by the lookup.
        assert!(
            control_group
                .as_ref()
                .is_some_and(|arn| billing_groups.contains(arn)),
            "case {case:?}: expected the control account {MEMBER_B} to hold a group of the \
             transfer, got {control_group:?} against {billing_groups:?}"
        );
    }
}
