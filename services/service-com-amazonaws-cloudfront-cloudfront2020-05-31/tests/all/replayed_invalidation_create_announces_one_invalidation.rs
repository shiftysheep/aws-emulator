// SPDX-License-Identifier: CC0-1.0

//! What the SECOND of two identical invalidation creates announces, end to end over HTTP.
//!
//! RULE: every value a create publishes for the resource it answers about — the identifier in
//! the payload and the identifier segment of the announced `Location` URI — is read from the
//! record this service HOLDS for that resource, so the two agree and following the URI reaches
//! exactly that record. A create that is the same request again is answered about the record it
//! already made: "if you make a second invalidation request with the same value for
//! `CallerReference`, and if the rest of the request is the same, CloudFront doesn't create a
//! new invalidation request. Instead, CloudFront returns information about the invalidation
//! request that you previously created with the same `CallerReference`"
//! (`smithy_query(query="doc",shape="InvalidationBatch",member="CallerReference")`), so the
//! repeat announces the FIRST invalidation's id and mints nothing — neither a second
//! identifier for the header nor a second invalidation for the collection.
//!
//! Scope: the REPLAYED create, on both surfaces that create an invalidation (under a
//! distribution and under a distribution TENANT). The first create's own header is
//! [`crate::create_location_header`]'s and [`crate::announced_location_identifier`]'s table,
//! the id's form is [`crate::minted_invalidation_identifier`]'s, and the authority the path
//! hangs under is [`crate::announced_location_uri`]'s; none of them drives the repeat, whose
//! answer is built from a record the call being served did not create. Which value of the
//! resource the announced segment is — the identifier the service published and not the
//! `CallerReference` the request carried — is asserted here on both answers.
//!
//! The rows differ along what the rule generalises over: which parent the invalidation is
//! created under, and the batch the repeat carries (one object, several objects, and one
//! naming the same object twice — the batch is the SET of objects it describes, so that repeat
//! asks for exactly what the first create stored).
//!
//! The wire harness, the batch writer and the tenant staging are the suites' that own them.

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{
    batch_xml, call, config, create_distribution, create_invalidation, emulator, get_invalidation,
    is_invalidation_id, Answer, API_VERSION, HOST,
};
use crate::tenant_invalidations::{
    create_invalidation_for_tenant, distribution_with_tenant, get_invalidation_for_tenant,
    list_invalidations_for_tenant, summaries,
};

/// The collection an invalidation under test is created in, named by the resource it hangs
/// under.
///
/// `pub(crate)` so a sibling suite drives the two invalidation surfaces through this one
/// harness rather than through a second copy of it.
#[derive(Debug, Clone)]
pub(crate) enum Surface {
    /// `POST /2020-05-31/distribution/{DistributionId}/invalidation`.
    Distribution(String),
    /// `POST /2020-05-31/distribution-tenant/{Id}/invalidation`.
    Tenant(String),
}

impl Surface {
    /// How a row naming this surface reads in an assertion.
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Surface::Distribution(_) => "under a distribution",
            Surface::Tenant(_) => "under a distribution tenant",
        }
    }

    /// The path between the API version and the invalidation's own id.
    pub(crate) fn collection(&self) -> String {
        match self {
            Surface::Distribution(id) => format!("distribution/{id}/invalidation"),
            Surface::Tenant(id) => format!("distribution-tenant/{id}/invalidation"),
        }
    }

    /// Submit `batch` to this surface's create.
    pub(crate) async fn create(&self, router: &MultiServiceRouter, batch: &str) -> Answer {
        match self {
            Surface::Distribution(id) => create_invalidation(router, id, batch).await,
            Surface::Tenant(id) => create_invalidation_for_tenant(router, id, batch).await,
        }
    }

    /// Read one invalidation of this surface back by its id.
    pub(crate) async fn read(&self, router: &MultiServiceRouter, invalidation_id: &str) -> Answer {
        match self {
            Surface::Distribution(id) => get_invalidation(router, id, invalidation_id).await,
            Surface::Tenant(id) => get_invalidation_for_tenant(router, id, invalidation_id).await,
        }
    }

    /// List every invalidation this surface holds.
    pub(crate) async fn list(&self, router: &MultiServiceRouter) -> Answer {
        match self {
            Surface::Distribution(id) => {
                call(
                    router,
                    "GET",
                    &format!("/{API_VERSION}/distribution/{id}/invalidation"),
                    None,
                    None,
                )
                .await
            }
            Surface::Tenant(id) => list_invalidations_for_tenant(router, id, "").await,
        }
    }
}

/// Which parent a row creates its invalidation under, before that parent exists.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Parent {
    Distribution,
    Tenant,
}

impl Parent {
    /// The stem each row's caller references and names are written from, distinct per parent so
    /// no two rows ask for the same resource.
    fn slug(self) -> &'static str {
        match self {
            Parent::Distribution => "replayed-under-a-distribution",
            Parent::Tenant => "replayed-under-a-tenant",
        }
    }
}

/// One distribution, created through the API, reported by its id.
async fn distribution(router: &MultiServiceRouter, reference: &str) -> String {
    let created = create_distribution(router, &config("replayed create", reference).xml()).await;
    assert_eq!(
        created.status, 201,
        "case {reference}: expected HTTP 201 from CreateDistribution, got {} with {}",
        created.status, created.raw
    );
    created
        .root()
        .find_text("Id")
        .unwrap_or_else(|| panic!("case {reference}: the create carries no Id: {}", created.raw))
        .to_string()
}

/// A parent of its own for one row, so the collection each row reads holds that row's
/// invalidation alone.
pub(crate) async fn surface(router: &MultiServiceRouter, parent: Parent, slug: &str) -> Surface {
    match parent {
        Parent::Distribution => {
            Surface::Distribution(distribution(router, &format!("ref-{slug}")).await)
        }
        Parent::Tenant => Surface::Tenant(distribution_with_tenant(router, slug).await),
    }
}

/// The batches the rows submit, each named by what it generalises over.
fn batches() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        ("one object", vec!["/index.html"]),
        ("several objects", vec!["/a/*", "/b.css", "/deep/c.json"]),
        // The batch IS the set of objects it describes, so a request naming one object twice
        // asks for what a request naming it once does.
        (
            "the same object named twice",
            vec!["/index.html", "/index.html"],
        ),
    ]
}

/// The identifier a create's answer publishes in its payload, asserted to be an invalidation
/// id this service minted.
pub(crate) fn published_id(answer: &Answer, case: &str) -> String {
    let id = answer
        .root()
        .find_text("Id")
        .unwrap_or_else(|| panic!("case {case}: the answer carries no Id: {}", answer.raw))
        .to_string();
    assert!(
        is_invalidation_id(&id),
        "case {case}: expected a minted invalidation id, got {id:?}"
    );
    id
}

/// A repeated create is answered about the invalidation it already made: the same id in the
/// payload, the same announced URI, a read of that URI reaching that invalidation, and one
/// invalidation in the collection rather than two.
#[tokio::test]
async fn a_repeated_create_announces_the_invalidation_it_already_created() {
    let router = emulator();

    for parent in [Parent::Distribution, Parent::Tenant] {
        for (index, (shape, paths)) in batches().into_iter().enumerate() {
            let slug = format!("{}-{index}", parent.slug());
            let surface = surface(&router, parent, &slug).await;
            let case = format!("{} / {shape}", surface.label());
            let batch = batch_xml(&slug, &paths);

            // The create the repeat is a repeat OF: its payload's id and its announced URI
            // name one invalidation.
            let created = surface.create(&router, &batch).await;
            assert_eq!(
                created.status, 201,
                "case {case}: expected HTTP 201 from the create, got {} with {}",
                created.status, created.raw
            );
            let id = published_id(&created, &case);
            let path = format!("/{API_VERSION}/{}/{id}", surface.collection());
            let announced = format!("https://{HOST}{path}");
            assert_eq!(
                created.header("location"),
                announced,
                "case {case}: expected the create to announce the invalidation it published \
                 ({id:?}), got {:?}",
                created.header("location")
            );
            // The same invalidation answers to more than one value the client holds — the id
            // this answer published and the `CallerReference` the request carried — and the
            // announced URI ends at the identifier the SERVICE published, never at the
            // caller's own value.
            assert_ne!(
                created.header("location"),
                format!("https://{HOST}/{API_VERSION}/{}/{slug}", surface.collection()),
                "case {case}: the announced URI must not address the invalidation by the \
                 request's own value {slug:?}"
            );

            // The same request again: the same invalidation, announced at the same URI.
            let repeated = surface.create(&router, &batch).await;
            assert_eq!(
                repeated.status, 201,
                "case {case}: expected HTTP 201 from the repeat, got {} with {}",
                repeated.status, repeated.raw
            );
            let repeated_id = published_id(&repeated, &case);
            assert_eq!(
                repeated_id, id,
                "case {case}: expected the repeat to report the invalidation already created \
                 ({id:?}), got {repeated_id:?}"
            );
            assert_eq!(
                repeated.header("location"),
                announced,
                "case {case}: expected the repeat to announce {announced:?}, got {:?}",
                repeated.header("location")
            );

            // Following what the repeat announced reaches that one invalidation.
            let followed = call(&router, "GET", &path, None, None).await;
            assert_eq!(
                followed.status, 200,
                "case {case}: following {announced:?} must reach the invalidation, got {} with {}",
                followed.status, followed.raw
            );
            assert_eq!(
                followed.root().text_at("Id"),
                Some(id.as_str()),
                "case {case}: expected the announced URI to reach {id:?}, got {:?}",
                followed.root().text_at("Id")
            );
            // And the surface's own read answers to that id, which is what makes the announced
            // segment the invalidation's own identifier rather than a value only this answer
            // carries.
            let read = surface.read(&router, &id).await;
            assert_eq!(
                read.status, 200,
                "case {case}: expected HTTP 200 reading {id:?} back, got {} with {}",
                read.status, read.raw
            );
            assert_eq!(
                read.root().text_at("Id"),
                Some(id.as_str()),
                "case {case}: expected the read of {id:?} to report it, got {:?}",
                read.root().text_at("Id")
            );

            // Nothing was minted for the repeat: the collection holds the one invalidation
            // both answers named.
            let listed = surface.list(&router).await;
            assert_eq!(
                listed.status, 200,
                "case {case}: expected HTTP 200 from the listing, got {} with {}",
                listed.status, listed.raw
            );
            let ids: Vec<String> = summaries(listed.root())
                .iter()
                .map(|summary| summary.text_at("Id").unwrap_or_default().to_string())
                .collect();
            assert_eq!(
                ids,
                vec![id.clone()],
                "case {case}: expected the repeat to have created no second invalidation, got \
                 {ids:?}"
            );
        }
    }
}
