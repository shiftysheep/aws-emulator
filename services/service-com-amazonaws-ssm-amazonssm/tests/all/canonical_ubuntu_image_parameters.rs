// SPDX-License-Identifier: CC0-1.0

//! The CANONICAL UBUNTU namespace of AWS's published `/aws/service` hierarchy, end to end
//! over both front doors.
//!
//! RULE under test: the id of every image AWS publishes a public Systems Manager parameter
//! for resolves through Parameter Store under the path that publisher publishes it at, and
//! the id it resolves to names an image Amazon EC2 itself serves. For a Canonical Ubuntu
//! server build that path is
//! `/aws/service/canonical/ubuntu/server/<release>/stable/current/<architecture>/hvm/<root
//! device>/ami-id`, under either token the release is published by — its version number or
//! its codename — so a read of it answers HTTP 200 with the path echoed verbatim, `Type`
//! `String` and an `ami-`-prefixed `Value`, and `DescribeImages` of that value serves exactly
//! one available, public image of that architecture whose own name and description name the
//! release. A path whose release, architecture or root-device form that publisher never
//! published resolves nothing: the batch read REPORTS it among `InvalidParameters` (its only
//! modelled errors being `InternalServerError` and `InvalidKeyId`) and the single read refuses
//! it `ParameterNotFound`.
//!
//! Every case goes through the wire a client uses: `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body for Parameter Store, and an
//! `ec2Query` form POST for the Amazon EC2 read (`OPERATIONS.md`, "Wire protocol"). Nothing
//! reaches into a state struct, and the harness is this crate's own
//! ([`super::public_parameter_catalog`]).
//!
//! The rows span what the rule generalises over — the release, which of its two tokens the
//! path names it by, the architecture, and the root-device form — rather than the one path a
//! template happened to pin; the namespace's own population is read off the hierarchy read, so
//! the table and the catalog cannot disagree about what is published.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::parameter_store::{call, error_code, error_message};
use super::public_parameter_catalog::{
    describe_image, element, emulator, is_ami_id, names, read_published, recursive_listing,
    PUBLISHED_TYPE, UBUNTU_NAMESPACE,
};

/// The level of AWS's published hierarchy Canonical publishes its Ubuntu images under — the one
/// the published-catalog harness holds for every suite of this binary.
const CANONICAL_UBUNTU_NAMESPACE: &str = UBUNTU_NAMESPACE;

/// The levels a published Ubuntu `ami-id` path carries, counting from the root separator:
/// `aws/service/canonical/ubuntu/server/<release>/stable/current/<architecture>/hvm/<root
/// device>/ami-id`.
const PUBLISHED_PATH_LEVELS: usize = 12;

/// The `Image$Name` prefix Canonical publishes its images under, which is what a client
/// filtering a describe by name anchors on.
const UBUNTU_IMAGE_NAME_PREFIX: &str = "ubuntu/images/";

/// One published path to read.
struct Published {
    /// What it is, for a case label.
    case: &'static str,
    /// The token the path names the release by: its version number or its codename.
    release_token: &'static str,
    /// The release the build is of, as its own name and description spell it — the version
    /// number, whichever token the path named it by.
    release: &'static str,
    /// The architecture token the path carries (`amd64`, `arm64`).
    architecture_token: &'static str,
    /// The `Image$Architecture` that token names, which is a different word for the same
    /// machine.
    architecture: &'static str,
    /// The root-device form token the path carries.
    root_device: &'static str,
}

/// The published paths the suites below read.
///
/// SOURCE: the path form Canonical publishes an Ubuntu AMI id under
/// (`/aws/service/canonical/ubuntu/<product>/<release>/<stream>/<version>/<architecture>/<virtualization>/<root
/// device>/ami-id`), over the releases, architectures and root-device forms this emulator's
/// published image catalog holds. The rows differ along every level of that path the rule
/// generalises over: three releases, both tokens a release is named by, both architectures and
/// both root-device forms — the `22.04`/`amd64`/`ebs-gp2` row being the one a template that
/// pins a machine image by release number writes, and every other row the contrast that the
/// rule is about the namespace rather than about one path.
const PUBLISHED: &[Published] = &[
    Published {
        case: "the release named by its version number, 64-bit x86, the earlier SSD form",
        release_token: "22.04",
        release: "22.04",
        architecture_token: "amd64",
        architecture: "x86_64",
        root_device: "ebs-gp2",
    },
    Published {
        case: "the same release named by its codename",
        release_token: "jammy",
        release: "22.04",
        architecture_token: "amd64",
        architecture: "x86_64",
        root_device: "ebs-gp2",
    },
    Published {
        case: "the same release on 64-bit Arm, the form that release is published in",
        release_token: "22.04",
        release: "22.04",
        architecture_token: "arm64",
        architecture: "arm64",
        root_device: "ebs-gp2",
    },
    Published {
        case: "an older release, which is published for the earlier SSD form alone",
        release_token: "focal",
        release: "20.04",
        architecture_token: "amd64",
        architecture: "x86_64",
        root_device: "ebs-gp2",
    },
    Published {
        case: "the newest release, 64-bit x86",
        release_token: "24.04",
        release: "24.04",
        architecture_token: "amd64",
        architecture: "x86_64",
        root_device: "ebs-gp3",
    },
    Published {
        case: "the newest release named by its codename, 64-bit Arm",
        release_token: "noble",
        release: "24.04",
        architecture_token: "arm64",
        architecture: "arm64",
        root_device: "ebs-gp3",
    },
];

/// The variants the pairing suite reads under BOTH tokens their release is published by:
/// `(the version number, the codename, the architecture token, the root-device form)`.
///
/// One variant of every published release, across both architectures and the root-device
/// form its release is published in, so the pairing is read over the whole namespace rather
/// than over one release.
const PAIRED_VARIANTS: &[(&str, &str, &str, &str)] = &[
    ("20.04", "focal", "amd64", "ebs-gp2"),
    ("22.04", "jammy", "amd64", "ebs-gp2"),
    ("22.04", "jammy", "arm64", "ebs-gp2"),
    ("24.04", "noble", "arm64", "ebs-gp3"),
];

/// The published path `/aws/service/canonical/ubuntu/server/<release>/stable/current/<architecture>/hvm/<root
/// device>/ami-id`.
fn path(release_token: &str, architecture_token: &str, root_device: &str) -> String {
    format!(
        "{CANONICAL_UBUNTU_NAMESPACE}/server/{release_token}/stable/current/\
         {architecture_token}/hvm/{root_device}/ami-id"
    )
}

/// The path of one row.
fn published_path(row: &Published) -> String {
    path(row.release_token, row.architecture_token, row.root_device)
}

/// One batch read, asserted to have been served: `(Parameters, InvalidParameters)`.
async fn batch(
    router: &MultiServiceRouter,
    case: &str,
    asked: &[String],
) -> (Vec<Value>, Vec<String>) {
    let (status, body) = call(router, "GetParameters", &json!({ "Names": asked })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetParameters for {asked:?}, got {status} with \
         {body}"
    );
    let parameters = body["Parameters"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: GetParameters reports Parameters: {body}"))
        .clone();
    let invalid: Vec<String> = body["InvalidParameters"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: GetParameters reports InvalidParameters: {body}")
        })
        .iter()
        .map(|name| name.as_str().unwrap_or_default().to_string())
        .collect();
    (parameters, invalid)
}

/// RULE: the batch read resolves every published Ubuntu path — echoing the name asked for,
/// as a `String` carrying an AMI id — and reports a path of the same namespace that nothing
/// publishes among the names it could not resolve rather than refusing the call.
#[tokio::test]
async fn every_published_ubuntu_path_resolves_through_the_batch_read() {
    let router = emulator();

    for row in PUBLISHED {
        let case = row.case;
        let asked = published_path(row);
        // The contrast carried by every batch: a path of this very namespace whose release
        // Canonical never published, which is the only one of the two AWS resolves nothing
        // for.
        let unpublished = path("37.04", row.architecture_token, row.root_device);
        let (parameters, invalid) =
            batch(&router, case, &[asked.clone(), unpublished.clone()]).await;
        assert_eq!(
            names(&parameters),
            vec![asked.clone()],
            "case {case:?}: expected {asked:?} to resolve, got {parameters:?}"
        );
        assert_eq!(
            invalid,
            vec![unpublished.clone()],
            "case {case:?}: expected only the unpublished release to be reported invalid, got \
             {invalid:?}"
        );
        let reported = &parameters[0];
        assert_eq!(
            reported["Type"].as_str(),
            Some(PUBLISHED_TYPE),
            "case {case:?}: expected Type {PUBLISHED_TYPE}, got {reported}"
        );
        let value = reported["Value"].as_str().unwrap_or_default();
        assert!(
            is_ami_id(value),
            "case {case:?}: expected an AMI id as the value, got {value:?}"
        );

        // The single read answers with the same parameter, so neither read knows a path the
        // other does not.
        let single = read_published(&router, &asked).await;
        assert_eq!(
            &single, reported,
            "case {case:?}: expected the single read to report what the batch read did, got \
             {single}"
        );
    }
}

/// RULE: the id a published path resolves to names an image Amazon EC2 serves — exactly one
/// available, public machine image of the architecture the path names, whose own name and
/// description name the release it was published for.
#[tokio::test]
async fn the_resolved_id_names_an_image_ec2_serves_for_that_release() {
    let router = emulator();

    for row in PUBLISHED {
        let case = row.case;
        let asked = published_path(row);
        let parameter = read_published(&router, &asked).await;
        let image_id = parameter["Value"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the read reports a value: {parameter}"))
            .to_string();

        let (status, body) = describe_image(&router, &image_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeImages for {image_id}, got {status} \
             with {body}"
        );
        let reported = |tag: &str| -> String {
            element(&body, tag).unwrap_or_else(|| {
                panic!("case {case:?}: the described image reports {tag}: {body}")
            })
        };
        assert_eq!(
            reported("imageId"),
            image_id,
            "case {case:?}: expected the image the parameter resolved to, got {body}"
        );
        assert_eq!(
            body.matches("<imageId>").count(),
            1,
            "case {case:?}: expected exactly one image for {image_id}, got {body}"
        );
        for (tag, expected) in [
            ("imageState", "available"),
            ("imageType", "machine"),
            ("architecture", row.architecture),
            ("virtualizationType", "hvm"),
            ("rootDeviceType", "ebs"),
            ("isPublic", "true"),
        ] {
            assert_eq!(
                reported(tag),
                expected,
                "case {case:?}: expected {tag} {expected:?} for {image_id}, got {body}"
            );
        }
        let name = reported("name");
        assert!(
            name.starts_with(UBUNTU_IMAGE_NAME_PREFIX),
            "case {case:?}: expected a name under {UBUNTU_IMAGE_NAME_PREFIX}, got {name:?}"
        );
        assert!(
            name.contains(&format!("-{}-", row.release))
                && name.contains(&format!("-{}-", row.architecture_token)),
            "case {case:?}: expected the name to carry release {:?} and architecture {:?}, got \
             {name:?}",
            row.release,
            row.architecture_token
        );
        let description = reported("description");
        assert!(
            description.contains(&format!("Canonical, Ubuntu, {}", row.release)),
            "case {case:?}: expected the description to name the publisher and release {:?}, \
             got {description:?}",
            row.release
        );
    }
}

/// RULE: both tokens one release is published under name the SAME build — a client that pins
/// a release by number and one that pins it by codename launch one image, not two — while two
/// different variants of a release resolve to different images.
#[tokio::test]
async fn both_release_tokens_resolve_to_the_same_image() {
    let router = emulator();
    let mut resolved_by_variant: Vec<(String, String)> = Vec::new();

    for (version, codename, architecture_token, root_device) in PAIRED_VARIANTS {
        let case = format!("{version} and {codename} on {architecture_token}/{root_device}");
        let by_version =
            read_published(&router, &path(version, architecture_token, root_device)).await;
        let by_codename =
            read_published(&router, &path(codename, architecture_token, root_device)).await;
        let (one, other) = (
            by_version["Value"].as_str().unwrap_or_default().to_string(),
            by_codename["Value"].as_str().unwrap_or_default().to_string(),
        );
        assert_eq!(
            one, other,
            "case {case:?}: expected both release tokens to resolve to one image, got {one:?} \
             and {other:?}"
        );
        resolved_by_variant.push((case, one));
    }

    assert!(
        resolved_by_variant.len() > 1,
        "the table must span more than one release for this to be a comparison, got \
         {resolved_by_variant:?}"
    );
    for (left, right) in resolved_by_variant
        .iter()
        .zip(resolved_by_variant.iter().skip(1))
    {
        assert_ne!(
            left.1, right.1,
            "case {:?} and {:?}: two published variants are two images",
            left.0, right.0
        );
    }
}

/// RULE: a single read of a path the namespace publishes nothing under is refused
/// `ParameterNotFound`, whose message is the empty text the service sends for a name it holds
/// no parameter for — the refusal AWS reserves for exactly the paths it never published,
/// whatever level of the path is the unpublished one.
#[tokio::test]
async fn an_unpublished_variant_is_refused_parameter_not_found() {
    let router = emulator();

    let rows: &[(&str, String)] = &[
        (
            "a release Canonical never published",
            path("37.04", "amd64", "ebs-gp2"),
        ),
        (
            "a codename Canonical never published",
            path("fictional", "amd64", "ebs-gp2"),
        ),
        (
            "an architecture no build of that release is published for",
            path("22.04", "sparc64", "ebs-gp2"),
        ),
        (
            "a root-device form that release is not published for",
            path("20.04", "amd64", "ebs-gp3"),
        ),
    ];

    for (case, name) in rows {
        let (status, body) = call(&router, "GetParameter", &json!({ "Name": name })).await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "ParameterNotFound".to_string()),
            "case {case:?}: expected ParameterNotFound for {name}, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body),
            "",
            "case {case:?}: expected no message for {name}, got {body}"
        );
        // And the batch read reports the same name rather than refusing the call.
        let (parameters, invalid) = batch(&router, case, std::slice::from_ref(name)).await;
        assert!(
            parameters.is_empty() && invalid == vec![name.clone()],
            "case {case:?}: expected {name} to be reported invalid alone, got {parameters:?} \
             and {invalid:?}"
        );
    }
}

/// RULE, read off the namespace itself rather than off the table above: the hierarchy read
/// enumerates the published Ubuntu paths, every one of them carries the published path form,
/// and every path the table names is among them — so the table is a sample of the catalog and
/// not a second copy of it.
#[tokio::test]
async fn the_namespace_enumerates_paths_of_the_published_form() {
    let router = emulator();
    let case = "the Canonical Ubuntu namespace";
    let enumerated = names(&recursive_listing(&router, case, CANONICAL_UBUNTU_NAMESPACE).await);
    assert!(
        !enumerated.is_empty(),
        "case {case:?}: expected the namespace to publish Ubuntu paths, got an empty page"
    );

    for name in &enumerated {
        let levels: Vec<&str> = name.trim_start_matches('/').split('/').collect();
        assert_eq!(
            levels.len(),
            PUBLISHED_PATH_LEVELS,
            "case {case:?}: expected the published path form, got {name:?}"
        );
        let (release, architecture, root_device) = (levels[5], levels[8], levels[10]);
        assert_eq!(
            *name,
            path(release, architecture, root_device),
            "case {case:?}: expected the published path form, got {name:?}"
        );
    }

    for row in PUBLISHED {
        let asked = published_path(row);
        assert!(
            enumerated.contains(&asked),
            "case {:?}: expected {asked:?} among the enumerated paths, got {enumerated:?}",
            row.case
        );
    }
}
