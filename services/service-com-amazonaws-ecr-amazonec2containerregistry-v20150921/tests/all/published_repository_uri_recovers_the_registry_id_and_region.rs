// SPDX-License-Identifier: CC0-1.0

//! What a CONSUMER recovers about a published `Repository$repositoryUri` — which repository it
//! names, and which registry holds it.
//!
//! The rule under test: **everything after the first `/` of a published `repositoryUri` is exactly
//! the repository's own name, and the authority ahead of it is an address this emulator ANSWERS
//! that registry's registry API at; WHICH registry holds the repository is recovered BESIDE the
//! value, from `Repository$registryId` and `Repository$repositoryArn` on the very same response,
//! and from the registry that address serves.** So a consumer that splits the value on the first
//! `/` has the repository to ask for and an authority to open a connection to, and the
//! cross-account or cross-Region check, the task-definition image or the resource-policy condition
//! built from the record reads the account and the Region off the members modelled for them.
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations", so the authority it carries is DIALLED. On AWS that
//! authority is the registry's own DNS name (`AuthorizationData$proxyEndpoint`: "The Amazon ECR
//! registry URL format is `https://aws_account_id.dkr.ecr.region.amazonaws.com`"), which AWS's own
//! resolvers answer with the hosts serving the registry API. Nothing a client of this emulator
//! resolves answers a host of that layout: AWS's own zone is answered with genuine Amazon ECR — a
//! push aimed there would leave the emulated environment carrying the credential its `docker login`
//! was issued with — and the same labels under any other zone are answered with nothing at all. The
//! authority published is therefore an address of this process, and the last row of each case
//! opens a connection to the authority it recovered and is served the registry API there.
//!
//! What this suite adds to its siblings — which hold the value against the engine's own record
//! (`crate::repository_uri_is_reported_from_the_registrys_published_record`), the Region as the
//! dimension (`crate::published_registry_dns_authority`) and the connection opened to it
//! (`crate::published_repository_address_is_dialable`) — is the CONSUMER's own reading: the
//! repository recovered from the path and the registry recovered from the members reported beside
//! the value, crossed with the Regions a registry lives in, the repository-name forms
//! `RepositoryName` admits, the addresses this emulator is served at and every operation that
//! reports a `Repository`.
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::{json, Value};

use crate::wire::{
    assert_published_registry_authority, at, dialled_repository_uri, emulator_served_at_with_engine,
    ok_in_region, REGISTRY_ID,
};

/// The addresses the rows serve this emulator's own API at: two ports of the loopback interface
/// and the name RFC 6761 reserves for it — the published value is the registry's own serving
/// address, so none of them may move the repository out of the path.
const SERVED_BASES: [&str; 3] = [
    "https://127.0.0.1:9297",
    "https://127.0.0.1:34567",
    "https://localhost:39355",
];

/// The Regions the rows hold repositories in: two commercial Regions, one Region whose partition
/// publishes a DNS suffix of its own, and a GovCloud Region — the `region` label of the registry
/// URL format above, which a consumer reads back off the repository's ARN.
const HOLDING_REGIONS: [&str; 4] = ["us-west-2", "eu-west-1", "cn-north-1", "us-gov-west-1"];

/// The repository names the rows span — forms `RepositoryName`'s pattern admits: the shortest the
/// length bound allows, a plain name, a namespaced one whose own `/` follows the authority's, and
/// the `<cachePrefix>/<upstream path>` shape a pull through cache repository carries.
const REPOSITORY_NAMES: [&str; 4] = ["ab", "worker", "team/worker", "mirror/docker/library/busybox"];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// What a consumer recovers from the `Repository` at `pointer`: the repository's own name as the
/// whole of the path, an authority it can dial ahead of it, and — beside the value, on the same
/// response — the account owning the registry and the Region holding it. Answers the authority it
/// recovered.
fn recovered_registry(
    case: &str,
    body: &Value,
    pointer: &str,
    name: &str,
    region: &str,
) -> String {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));
    let (authority, path) = dialled_repository_uri(case, &uri);
    assert_eq!(
        path, name,
        "case {case:?}: expected the repository's own name as the whole path of {uri:?}, got \
         {path:?}"
    );
    assert_published_registry_authority(case, &authority);

    // WHICH registry: the account and the Region are reported beside the address on the very
    // response that carries it, by the members modelled for that identity.
    let reported = text(case, body, &format!("{pointer}/registryId"));
    assert_eq!(
        reported, REGISTRY_ID,
        "case {case:?}: expected the owning account beside {uri:?}, got {reported:?}"
    );
    let arn = text(case, body, &format!("{pointer}/repositoryArn"));
    let names_the_registry = format!(":{region}:{REGISTRY_ID}:repository/{name}");
    assert!(
        arn.starts_with("arn:") && arn.ends_with(&names_the_registry),
        "case {case:?}: expected the Region and the account beside {uri:?} in an ARN ending \
         {names_the_registry:?}, got {arn:?}"
    );
    authority
}

/// RULE: every operation that reports a `Repository` publishes a `repositoryUri` whose path is
/// exactly the repository's own name over an address this emulator answers at, with the owning
/// account and the holding Region reported beside it — whatever Region holds the repository,
/// whatever the repository is named and wherever this emulator's own API is served.
#[tokio::test]
async fn a_consumer_reads_the_repository_and_the_registry_off_every_published_record() {
    for served_base in SERVED_BASES {
        let (router, _engine) = emulator_served_at_with_engine(served_base);
        for region in HOLDING_REGIONS {
            for name in REPOSITORY_NAMES {
                let case = format!("served at {served_base}, {region}, repository {name}");

                let created = ok_in_region(
                    &router,
                    &case,
                    region,
                    "CreateRepository",
                    &json!({"repositoryName": name}),
                )
                .await;
                let published = recovered_registry(&case, &created, "/repository", name, region);

                // The read a client discovers the push target through, by name and by
                // enumerating the registry, and the echo the delete answers with: one value.
                let described = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DescribeRepositories",
                    &json!({"repositoryNames": [name]}),
                )
                .await;
                let read =
                    recovered_registry(&case, &described, "/repositories/0", name, region);

                let listed =
                    ok_in_region(&router, &case, region, "DescribeRepositories", &json!({})).await;
                let entries = at(&listed, "/repositories")
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                let index = entries
                    .iter()
                    .position(|entry| entry["repositoryName"].as_str() == Some(name))
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected {name:?} in the listing, got {listed}")
                    });
                let enumerated = recovered_registry(
                    &case,
                    &listed,
                    &format!("/repositories/{index}"),
                    name,
                    region,
                );

                let deleted = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DeleteRepository",
                    &json!({"repositoryName": name}),
                )
                .await;
                let echoed = recovered_registry(&case, &deleted, "/repository", name, region);

                for (reported, source) in [
                    (&read, "the read by name"),
                    (&enumerated, "the registry's own listing"),
                    (&echoed, "the delete"),
                ] {
                    assert_eq!(
                        reported, &published,
                        "case {case:?}: expected {source} to publish the authority the create \
                         did, got {reported:?} after {published:?}"
                    );
                }
            }
        }
    }
}

/// RULE: the authority a consumer splits out of the value is one this emulator ANSWERS the registry
/// API at — a client holding nothing but the published authority opens a connection to it and is
/// served the version check every registry client makes first.
#[tokio::test]
async fn the_published_authority_answers_the_registry_api() {
    let name = "answers/where-it-names";
    for region in HOLDING_REGIONS {
        let (router, engine) = emulator_served_at_with_engine("https://127.0.0.1:9297");
        let case = format!("{region}, dialled at the authority it published");

        let created = ok_in_region(
            &router,
            &case,
            region,
            "CreateRepository",
            &json!({"repositoryName": name}),
        )
        .await;
        let published = recovered_registry(&case, &created, "/repository", name, region);

        let token = text(
            &case,
            &ok_in_region(&router, &case, region, "GetAuthorizationToken", &json!({})).await,
            "/authorizationData/0/authorizationToken",
        );
        let (status, body) = crate::wire::registry_connect_and_get(
            &engine,
            &case,
            &published,
            "/v2/",
            &token,
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the registry API to answer a connection opened to the \
             published {published:?}, got HTTP {status} with {body:?}"
        );
    }
}
