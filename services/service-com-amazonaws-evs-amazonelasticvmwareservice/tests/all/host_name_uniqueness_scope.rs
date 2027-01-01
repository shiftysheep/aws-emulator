// SPDX-License-Identifier: CC0-1.0

//! WHICH host records a `host.hostName` has to be unique against, over awsJson1_0.
//!
//! The rule under test: "The DNS hostname of the host. DNS hostnames for hosts must be
//! unique across Amazon EVS environments and within VCF"
//! (`smithy_query(query="shape", shape="HostInfoForCreate")`), so the population a new
//! host's name is judged against is every host that still OCCUPIES an environment this
//! service holds — the environment the create addresses included, and whatever Region
//! that environment was created in — and nothing else: a record of an environment that has
//! reached the terminal `DELETED` state, or a host record that has, is gone from VCF and
//! holds no name.
//!
//! The scope is what this suite spans, which is what the rule generalises over: WHERE the
//! name is held relative to the environment the create addresses — nowhere, that very
//! environment, another environment at the same endpoint, an environment at ANOTHER
//! Region's endpoint, an environment whose hosts came with its own create — and whether the
//! record holding it is still live at all. The sibling suites own the other dimensions of
//! the same rule: `tests/all/host_name_case.rs` and
//! `tests/all/host_name_dns_comparison.rs` own the comparison that decides two spellings
//! are one DNS hostname, and `tests/all/vcf_hostname_uniqueness.rs` the appliance
//! hostnames.
//!
//! A `DELETED` environment that still holds a live host is reachable through no client
//! action — "Amazon EVS environments will only be enabled for deletion once the hosts are
//! deleted" (`DeleteEnvironment` doc) — so that one row is set up by moving the stored
//! record through this service's own store, the way the sibling
//! `tests/all/environment_deletion_hosts.rs` moves host records; everything else is driven
//! as a client drives it.

use serde_json::{json, Value};
use service_com_amazonaws_evs_amazonelasticvmwareservice as evs;

use crate::create_environment_validation::assert_aggregated_refusal;
use crate::environment_lifecycle::{
    call_in_region, emulator, error_type, register_key_pair_in_region, settle, Emulator,
    HOST_KEY_PAIR_NAME, REGION,
};

/// Another Region's endpoint, so a row can hold the name outside the Region the create
/// under test is signed for: the uniqueness the doc states is "within VCF" rather than
/// within one endpoint.
const OTHER_REGION: &str = "eu-west-1";

/// The DNS hostname every row puts to the rule.
const NAME: &str = "esx-scope";

/// The instance type the host fixtures of this target are built on, one the VCF version
/// those fixtures name provides (`tests/all/provided_instance_types.rs` owns that
/// catalogue).
const INSTANCE_TYPE: &str = "i4i.metal";

/// Where the DNS hostname under test is already held when the create under test is made.
#[derive(Clone, Copy, Debug)]
enum Holder {
    /// Nowhere: no environment this service holds carries the name.
    Nowhere,
    /// The very environment the create addresses.
    AddressedEnvironment,
    /// Another environment at the same Region's endpoint.
    SiblingEnvironment,
    /// An environment created at another Region's endpoint.
    EnvironmentInAnotherRegion,
    /// Another environment whose hosts came with its own `CreateEnvironment`, reached
    /// moments after that create.
    EnvironmentCreatedWithHosts,
    /// The addressed environment, whose host carrying the name has reached `DELETED`.
    FinishedHostRecord,
    /// Another environment that has itself reached `DELETED`, its host record still live.
    DeletedEnvironment,
}

/// One row: the case, where the name is held, and whether the create under test must be
/// refused for it.
struct Row {
    case: &'static str,
    holder: Holder,
    taken: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no environment holds the name",
            holder: Holder::Nowhere,
            taken: false,
        },
        Row {
            case: "a host of the environment the create addresses holds the name",
            holder: Holder::AddressedEnvironment,
            taken: true,
        },
        Row {
            case: "a host of another environment at the same endpoint holds the name",
            holder: Holder::SiblingEnvironment,
            taken: true,
        },
        Row {
            case: "a host of an environment at another Region's endpoint holds the name",
            holder: Holder::EnvironmentInAnotherRegion,
            taken: true,
        },
        Row {
            case: "an environment whose own create added the host holds the name",
            holder: Holder::EnvironmentCreatedWithHosts,
            taken: true,
        },
        Row {
            case: "the only host that carried the name has reached DELETED",
            holder: Holder::FinishedHostRecord,
            taken: false,
        },
        Row {
            case: "the environment that holds the name has reached DELETED",
            holder: Holder::DeletedEnvironment,
            taken: false,
        },
    ]
}

/// One `CreateEnvironmentHost` request.
fn host_request(environment_id: &str, host_name: &str) -> Value {
    json!({
        "environmentId": environment_id,
        "host": {
            "hostName": host_name,
            "keyName": HOST_KEY_PAIR_NAME,
            "instanceType": INSTANCE_TYPE,
        },
    })
}

/// Create an environment at `region`'s endpoint and settle the deployment the clock owes
/// it, so a host can be added to it, and answer its id.
async fn create_settled_in_region(router: &Emulator, case: &str, region: &str, name: &str) -> String {
    let request = router.create_request(Some(name));
    let (status, body) = call_in_region(router, region, "CreateEnvironment", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: creating {name:?} in {region} expected HTTP 200, got {status} ({}) {body}",
        error_type(&body)
    );
    let id = body["environment"]["environmentId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no environmentId in {body}"))
        .to_string();
    settle(router);
    id
}

/// Add one host to a deployed environment at `region`'s endpoint, failing the case if it
/// is refused.
async fn add_host(router: &Emulator, case: &str, region: &str, environment: &str, host_name: &str) {
    let (status, body) = call_in_region(
        router,
        region,
        "CreateEnvironmentHost",
        &host_request(environment, host_name),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: adding host {host_name:?} expected HTTP 200, got {status} ({}) {body}",
        error_type(&body)
    );
}

/// The host names `ListEnvironmentHosts` reports for one environment at `region`'s
/// endpoint, in the stable order it pages them in.
async fn listed_names(router: &Emulator, case: &str, region: &str, environment: &str) -> Vec<String> {
    let (status, body) = call_in_region(
        router,
        region,
        "ListEnvironmentHosts",
        &json!({ "environmentId": environment }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListEnvironmentHosts expected HTTP 200, got {status} ({}) {body}",
        error_type(&body)
    );
    body["environmentHosts"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no environmentHosts in {body}"))
        .iter()
        .map(|host| {
            host["hostName"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a listed host carries a name: {host}"))
                .to_string()
        })
        .collect()
}

/// Put the stored environment record into `state` and cancel the change the clock owed it,
/// so the state under test is the one the handler sees. The store is this service's own —
/// the same one every handler reads.
fn set_environment_state(router: &Emulator, environment: &str, state: &str) {
    let store = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let mut store = store.lock();
    let stored = store
        .environments
        .get_mut(environment)
        .unwrap_or_else(|| panic!("the store holds environment {environment}"));
    stored.state = state.to_string();
    stored.pending = None;
}

/// Hold `NAME` wherever the row says, and answer the id of the environment the create
/// under test addresses.
async fn set_up(router: &Emulator, row: &Row) -> String {
    let case = row.case;
    let target = create_settled_in_region(router, case, REGION, "scope-target").await;
    match row.holder {
        Holder::Nowhere => {}
        Holder::AddressedEnvironment => {
            add_host(router, case, REGION, &target, NAME).await;
        }
        Holder::SiblingEnvironment => {
            let sibling = create_settled_in_region(router, case, REGION, "scope-sibling").await;
            add_host(router, case, REGION, &sibling, NAME).await;
        }
        Holder::EnvironmentInAnotherRegion => {
            // A key pair is an Amazon EC2 resource of ONE Region, so the host added at the
            // other endpoint needs its own pair there.
            register_key_pair_in_region(&router.engine, OTHER_REGION, HOST_KEY_PAIR_NAME);
            let foreign =
                create_settled_in_region(router, case, OTHER_REGION, "scope-foreign").await;
            add_host(router, case, OTHER_REGION, &foreign, NAME).await;
        }
        Holder::EnvironmentCreatedWithHosts => {
            // "The ESX hosts to add to the environment" (`CreateEnvironment$hosts`): the
            // entries become hosts of that environment straight away, so the name is held
            // by a host nobody added through `CreateEnvironmentHost` — and held whether or
            // not the deployment the clock owes that environment has come due, since an
            // environment is addressable from the moment it is created.
            let mut request = router.create_request(Some("scope-with-hosts"));
            request["hosts"] = json!([
                {
                    "hostName": NAME,
                    "keyName": HOST_KEY_PAIR_NAME,
                    "instanceType": INSTANCE_TYPE,
                },
                {
                    "hostName": "esx-scope-fill-1",
                    "keyName": HOST_KEY_PAIR_NAME,
                    "instanceType": INSTANCE_TYPE,
                },
                {
                    "hostName": "esx-scope-fill-2",
                    "keyName": HOST_KEY_PAIR_NAME,
                    "instanceType": INSTANCE_TYPE,
                },
                {
                    "hostName": "esx-scope-fill-3",
                    "keyName": HOST_KEY_PAIR_NAME,
                    "instanceType": INSTANCE_TYPE,
                },
            ]);
            let (status, body) = call_in_region(router, REGION, "CreateEnvironment", &request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: a create naming four hosts expected HTTP 200, got {status} ({}) \
                 {body}",
                error_type(&body)
            );
        }
        Holder::FinishedHostRecord => {
            add_host(router, case, REGION, &target, NAME).await;
            let (status, body) = call_in_region(
                router,
                REGION,
                "DeleteEnvironmentHost",
                &json!({ "environmentId": &target, "hostName": NAME }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: deleting the host expected HTTP 200, got {status} ({}) {body}",
                error_type(&body)
            );
            // The move to DELETED the clock owes the deleted host comes due.
            settle(router);
        }
        Holder::DeletedEnvironment => {
            let gone = create_settled_in_region(router, case, REGION, "scope-gone").await;
            add_host(router, case, REGION, &gone, NAME).await;
            set_environment_state(router, &gone, evs::state::STATE_DELETED);
        }
    }
    target
}

#[tokio::test]
async fn a_host_name_is_unique_against_every_environment_this_service_holds() {
    for row in rows() {
        let case = row.case;
        // A fresh emulator per row, so the records the row sets up are the only ones the
        // scope under test can cover.
        let router = emulator();
        let target = set_up(&router, &row).await;
        let before = listed_names(&router, case, REGION, &target).await;

        let (status, body) = call_in_region(
            &router,
            REGION,
            "CreateEnvironmentHost",
            &host_request(&target, NAME),
        )
        .await;

        if row.taken {
            assert_aggregated_refusal(case, status, &body, &["host.hostName"]);
            let message = body["fieldList"][0]["message"].as_str().unwrap_or_default();
            assert!(
                message.contains("already used"),
                "case {case:?}: expected the refusal to say the name is already used, got \
                 {message:?}"
            );
            assert_eq!(
                listed_names(&router, case, REGION, &target).await,
                before,
                "case {case:?}: a refused create must add no host"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: a free DNS hostname must be served, got {status} ({}) {body}",
                error_type(&body)
            );
            assert_eq!(
                body["host"]["hostName"],
                json!(NAME),
                "case {case:?}: the added host carries the name the request gave, got {}",
                body["host"]
            );
            assert_eq!(
                body["host"]["hostState"],
                json!("CREATING"),
                "case {case:?}: an added host starts CREATING, got {}",
                body["host"]
            );
            assert_eq!(
                listed_names(&router, case, REGION, &target).await,
                vec![NAME.to_string()],
                "case {case:?}: one DNS hostname must leave one host record"
            );
        }
    }
}

#[tokio::test]
async fn a_name_one_environment_takes_is_taken_for_every_other_environment() {
    // The scope is symmetric: whichever environment took the name, every other one is
    // refused it — and the environment that took it cannot take it twice either. Four
    // environments, so the row the name is held in varies over the whole set rather than
    // over one pair.
    let router = emulator();
    let mut environments = Vec::new();
    for index in 0..4 {
        let name = format!("scope-sym-{index}");
        let id = create_settled_in_region(&router, "symmetry", REGION, &name).await;
        environments.push(id);
    }
    // Each environment holds one host of its own, so none of them is empty and the name
    // under test is the only thing the rows differ in. `held` is the names each
    // environment carries, which is what a refused create must leave untouched.
    let mut held: Vec<Vec<String>> = Vec::new();
    for (index, environment) in environments.iter().enumerate() {
        let own = format!("esx-sym-own-{index}");
        add_host(&router, "symmetry", REGION, environment, &own).await;
        held.push(vec![own]);
    }

    for (holder_index, holder) in environments.iter().enumerate() {
        let shared = format!("esx-sym-shared-{holder_index}");
        add_host(&router, "symmetry", REGION, holder, &shared).await;
        held[holder_index].push(shared.clone());
        for (index, environment) in environments.iter().enumerate() {
            let case =
                format!("host of environment {holder_index} asked for by environment {index}");
            let (status, body) = call_in_region(
                &router,
                REGION,
                "CreateEnvironmentHost",
                &host_request(environment, &shared),
            )
            .await;
            assert_aggregated_refusal(&case, status, &body, &["host.hostName"]);
            let mut expected = held[index].clone();
            expected.sort();
            assert_eq!(
                listed_names(&router, &case, REGION, environment).await,
                expected,
                "case {case:?}: a refused create must add no host"
            );
        }
    }
}
