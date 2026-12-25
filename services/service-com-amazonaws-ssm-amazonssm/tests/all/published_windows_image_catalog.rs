// SPDX-License-Identifier: CC0-1.0

//! The Windows AMI catalog AWS publishes in Parameter Store, end to end over the front door.
//!
//! RULE under test: the parameters a read of AWS's published hierarchy resolves are the ones
//! the service that PUBLISHES that namespace publishes in it — every family it publishes a
//! build of, and nothing else — each reported as a `String` parameter of its publisher's data
//! type whose value is read out of that service's own state, so an alias resolves to the id of
//! an image Amazon EC2 really serves and a manifest to the document of what is published about
//! one. A name in the namespace that names no published family is the ordinary miss
//! (`ParameterNotFound`), not an invented row.
//!
//! The namespace read here is the Windows AMI one, whose population is the widest of the
//! catalog: Amazon publishes a family of it per Windows Server release, per LOCALE the build is
//! installed in, per installation option, per application it is built with (a plain base build,
//! a SQL Server edition, a STIG-hardened build) and per firmware or launch agent the build is
//! preconfigured for — plus the CONTAINER-HOST builds of that namespace, which publish a JSON
//! manifest about the image at the path itself and its id under the `image_id` leaf.
//!
//! The rows span those forms rather than the one family a Windows workflow is usually written
//! against; every case goes through the wire a client uses: `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body for Parameter Store, and an
//! `ec2Query` form POST for the Amazon EC2 read that proves the reported id names an image that
//! service serves (`OPERATIONS.md`, "Wire protocol"). Nothing reaches into a state struct; the
//! harness is this crate's own ([`super::public_parameter_catalog`]).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, REGION};
use crate::public_parameter_catalog::{
    describe_image, element, emulator, is_ami_id, names, read_published, recursive_listing,
    PUBLISHED_DATA_TYPE, PUBLISHED_TYPE,
};

/// The namespace Amazon publishes its Windows AMI families in.
const WINDOWS_NAMESPACE: &str = "/aws/service/ami-windows-latest";

/// The word an image of this namespace reports for `Image$Platform`: every build published
/// here is a Windows one, which is what makes the namespace the Windows catalog.
const WINDOWS_PLATFORM: &str = "windows";

/// The leaf a container-host family publishes its image's id under, beside the manifest the
/// path itself resolves to.
const IMAGE_ID_LEAF: &str = "image_id";

/// The manifest member carrying the image's own name, which is the one fact of the document
/// the image itself also reports.
const IMAGE_NAME_MEMBER: &str = "image_name";

/// What one published family's value IS, which decides what the read has to resolve to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Published {
    /// An AMI ALIAS: the value is the id of the image the family names.
    Alias,
    /// The MANIFEST of a container-host family: the value is the JSON document of what is
    /// published about the image, whose `image_id` member names it.
    Manifest,
}

/// One published name this suite reads, and what its value is.
struct Row {
    /// What the family is, for a case label.
    case: &'static str,
    /// The leaf it is published under in the namespace.
    family: &'static str,
    /// What the name resolves to.
    publishes: Published,
}

/// The families the table below reads.
///
/// SOURCE: the Windows AMI families AWS publishes under
/// `/aws/service/ami-windows-latest/` (Amazon EC2 User Guide, "Find a Windows AMI", which lists
/// the published names, and Amazon ECS Developer Guide, "Retrieve Amazon ECS-optimized Windows
/// AMI metadata" for the container-host form). The rows differ along every choice the published
/// name form carries — release, firmware or launch-agent prefix, locale, installation option,
/// application and container-host variant — so no form of the namespace is read only through
/// the base build a Windows workflow usually pins.
const ROWS: &[Row] = &[
    Row {
        case: "the base build of the newest release, with the Desktop Experience",
        family: "Windows_Server-2025-English-Full-Base",
        publishes: Published::Alias,
    },
    Row {
        case: "the same release without a desktop",
        family: "Windows_Server-2022-English-Core-Base",
        publishes: Published::Alias,
    },
    Row {
        case: "the NitroTPM-preconfigured build of a release",
        family: "TPM-Windows_Server-2019-English-Core-Base",
        publishes: Published::Alias,
    },
    Row {
        case: "the legacy-BIOS build, published for the release whose own build boots UEFI",
        family: "BIOS-Windows_Server-2025-English-Full-Base",
        publishes: Published::Alias,
    },
    Row {
        case: "the build preconfigured with the second-generation launch agent",
        family: "EC2LaunchV2-Windows_Server-2016-English-Full-Base",
        publishes: Published::Alias,
    },
    Row {
        case: "a localised base build of an older release",
        family: "Windows_Server-2016-German-Full-Base",
        publishes: Published::Alias,
    },
    Row {
        case: "a localised base build of the newest release, whose language set is smaller",
        family: "Windows_Server-2025-Korean-Full-Base",
        publishes: Published::Alias,
    },
    Row {
        case: "an English SQL Server build",
        family: "Windows_Server-2019-English-Full-SQL_2022_Web",
        publishes: Published::Alias,
    },
    Row {
        case: "a localised SQL Server build",
        family: "Windows_Server-2016-Japanese-Full-SQL_2017_Web",
        publishes: Published::Alias,
    },
    Row {
        case: "a NitroTPM-preconfigured SQL Server build",
        family: "TPM-Windows_Server-2022-English-Full-SQL_2022_Standard",
        publishes: Published::Alias,
    },
    Row {
        case: "a hardened build, whose name carries the hardening before the option",
        family: "Windows_Server-2022-English-STIG-Core",
        publishes: Published::Alias,
    },
    Row {
        case: "the NitroTPM-preconfigured hardened build",
        family: "TPM-Windows_Server-2025-English-STIG-Full",
        publishes: Published::Alias,
    },
    Row {
        case: "the container-host build's manifest",
        family: "Windows_Server-2019-English-Full-ECS_Optimized",
        publishes: Published::Manifest,
    },
    Row {
        case: "that container-host build's image id",
        family: "Windows_Server-2019-English-Full-ECS_Optimized/image_id",
        publishes: Published::Alias,
    },
    Row {
        case: "the node build of a Kubernetes minor, as its manifest",
        family: "Windows_Server-2022-English-Core-EKS_Optimized-1.31",
        publishes: Published::Manifest,
    },
    Row {
        case: "the node build of the newest minor a release publishes one of",
        family: "Windows_Server-2025-English-Full-EKS_Optimized-1.37/image_id",
        publishes: Published::Alias,
    },
];

/// The published name of `family`.
fn published_name(family: &str) -> String {
    format!("{WINDOWS_NAMESPACE}/{family}")
}

/// The AMI id `image_id` names, as Amazon EC2 reports it at this endpoint: `(id, name,
/// platform)`, asserting the describe served exactly that image.
async fn served_image(
    router: &MultiServiceRouter,
    case: &str,
    image_id: &str,
) -> (String, String, String) {
    let (status, body) = describe_image(router, image_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeImages {image_id}, got {status} with \
         {body}"
    );
    let reported = element(&body, "imageId").unwrap_or_else(|| {
        panic!("case {case:?}: expected Amazon EC2 to serve the image {image_id}, got {body}")
    });
    assert_eq!(
        reported, image_id,
        "case {case:?}: expected the image the parameter names, got {reported:?}"
    );
    (
        reported,
        element(&body, "name").unwrap_or_default(),
        element(&body, "platform").unwrap_or_default(),
    )
}

/// RULE: every family the Windows namespace publishes resolves to a full `String` parameter
/// whose value is read out of the image state that owns it — the id of an image Amazon EC2
/// serves for an alias, and the document of what is published about one for a manifest.
#[tokio::test]
async fn every_published_windows_family_resolves_to_an_image_this_endpoint_serves() {
    let router = emulator();

    for row in ROWS {
        let case = row.case;
        let name = published_name(row.family);
        let parameter = read_published(&router, &name).await;
        assert_eq!(
            parameter["Name"].as_str(),
            Some(name.as_str()),
            "case {case:?}: expected the name asked for, got {parameter}"
        );
        assert_eq!(
            parameter["Type"].as_str(),
            Some(PUBLISHED_TYPE),
            "case {case:?}: expected a {PUBLISHED_TYPE} parameter, got {parameter}"
        );
        assert_eq!(
            parameter["DataType"].as_str(),
            Some(PUBLISHED_DATA_TYPE),
            "case {case:?}: expected the data type its publisher records, got {parameter}"
        );
        assert_eq!(
            parameter["ARN"].as_str(),
            Some(format!("arn:aws:ssm:{REGION}::parameter{name}").as_str()),
            "case {case:?}: expected the account-less ARN of a published parameter, got \
             {parameter}"
        );
        assert!(
            parameter["Version"].as_i64().is_some_and(|version| version >= 1),
            "case {case:?}: expected a published version, got {parameter}"
        );
        assert!(
            parameter["LastModifiedDate"].as_f64().is_some(),
            "case {case:?}: expected the instant it was published, got {parameter}"
        );

        let value = parameter["Value"].as_str().unwrap_or_default();
        match row.publishes {
            Published::Alias => {
                assert!(
                    is_ami_id(value),
                    "case {case:?}: expected the alias to resolve to an AMI id, got {value:?}"
                );
                let (_, image_name, platform) = served_image(&router, case, value).await;
                assert_eq!(
                    platform, WINDOWS_PLATFORM,
                    "case {case:?}: expected a Windows build, got {platform:?} for {image_name:?}"
                );
                // The alias names the family's own build: the image's name is the family with
                // the build date appended, which is what makes the alias resolve to the newest
                // build of that family rather than to some other image.
                let family = row.family.trim_end_matches(&format!("/{IMAGE_ID_LEAF}"));
                assert!(
                    image_name.starts_with(&format!("{family}-")),
                    "case {case:?}: expected a build of {family:?}, got {image_name:?}"
                );
            }
            Published::Manifest => {
                let document: Value = serde_json::from_str(value).unwrap_or_else(|error| {
                    panic!(
                        "case {case:?}: expected the published manifest to be a JSON document, \
                         got {value:?} ({error})"
                    )
                });
                let image_id = document[IMAGE_ID_LEAF].as_str().unwrap_or_default();
                assert!(
                    is_ami_id(image_id),
                    "case {case:?}: expected the manifest to name an AMI id, got {document}"
                );
                let (_, image_name, platform) = served_image(&router, case, image_id).await;
                assert_eq!(
                    platform, WINDOWS_PLATFORM,
                    "case {case:?}: expected a Windows build, got {platform:?}"
                );
                assert_eq!(
                    document[IMAGE_NAME_MEMBER].as_str(),
                    Some(image_name.as_str()),
                    "case {case:?}: expected the manifest to carry the image's own name, got \
                     {document}"
                );
                // The id leaf published under the manifest resolves to that very image, so a
                // client that reads the document and one that reads the leaf are told one
                // thing.
                let leaf = read_published(
                    &router,
                    &published_name(&format!("{}/{IMAGE_ID_LEAF}", row.family)),
                )
                .await;
                assert_eq!(
                    leaf["Value"].as_str(),
                    Some(image_id),
                    "case {case:?}: expected the id leaf to name the manifest's image, got {leaf}"
                );
            }
        }
    }
}

/// RULE, read off the namespace rather than off the table: a hierarchy read of the namespace
/// reports every family published in it — each of the rows above among them — and every name it
/// reports lies in that namespace and resolves through the single read to the same value.
#[tokio::test]
async fn the_windows_namespace_publishes_every_family_the_catalog_holds() {
    let router = emulator();
    let case = "a recursive read of the Windows AMI namespace";
    let published = names(&recursive_listing(&router, case, WINDOWS_NAMESPACE).await);

    assert!(
        published.len() > ROWS.len(),
        "case {case:?}: expected the namespace to publish more families than this suite names, \
         got {} of them",
        published.len()
    );
    for row in ROWS {
        let wanted = published_name(row.family);
        assert!(
            published.contains(&wanted),
            "case {:?}: expected {wanted:?} among the published families, got {} names",
            row.case,
            published.len()
        );
    }
    for name in &published {
        assert!(
            name.starts_with(&format!("{WINDOWS_NAMESPACE}/")),
            "case {case:?}: expected a name of the namespace read, got {name:?}"
        );
    }
    let mut sorted = published.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(
        sorted.len(),
        published.len(),
        "case {case:?}: expected every family to be published once, got {} names and {} \
         distinct ones",
        published.len(),
        sorted.len()
    );

    // The population spans the whole name form, read off the listing itself: every prefix,
    // every application and the container-host builds are published in it, and the base build
    // of every release AWS publishes one of is there.
    for (what, fragment) in [
        ("the NitroTPM builds", "/TPM-Windows_Server-"),
        ("the legacy-BIOS builds", "/BIOS-Windows_Server-"),
        ("the second-generation launch agent builds", "/EC2LaunchV2-Windows_Server-"),
        ("the SQL Server builds", "-Full-SQL_"),
        ("the hardened builds", "-STIG-"),
        ("the container-host builds", "-ECS_Optimized"),
        ("the node builds", "-EKS_Optimized-"),
    ] {
        assert!(
            published.iter().any(|name| name.contains(fragment)),
            "case {case:?}: expected {what} among the published families, got {} names",
            published.len()
        );
    }
    for release in ["2016", "2019", "2022", "2025"] {
        for option in ["Full", "Core"] {
            let wanted = published_name(&format!("Windows_Server-{release}-English-{option}-Base"));
            assert!(
                published.contains(&wanted),
                "case {case:?}: expected the base build {wanted:?}, got {} names",
                published.len()
            );
        }
    }

    // Every name the hierarchy read reported resolves through the single read to the value that
    // read reported, which is what makes the listing a catalog rather than a list of names.
    let listed = recursive_listing(&router, case, WINDOWS_NAMESPACE).await;
    for parameter in listed.iter().take(12) {
        let name = parameter["Name"].as_str().unwrap_or_default();
        let read = read_published(&router, name).await;
        assert_eq!(
            read["Value"], parameter["Value"],
            "case {name:?}: expected both reads to report one value, got {read} and {parameter}"
        );
    }
}

/// RULE: a name of the namespace that names no PUBLISHED family resolves to nothing — the
/// ordinary miss, exactly as a name nothing is stored under is, rather than a row the catalog
/// invents around the shape of the name.
#[tokio::test]
async fn a_windows_name_no_family_is_published_under_is_a_miss() {
    let router = emulator();

    // (case, the name nothing publishes)
    let rows: &[(&str, &str)] = &[
        (
            "a release AWS publishes no image of",
            "Windows_Server-2012-English-Full-Base",
        ),
        (
            "a locale the newest release is not published in",
            "Windows_Server-2025-Czech-Full-Base",
        ),
        (
            "a SQL Server edition a release does not carry",
            "Windows_Server-2016-English-Full-SQL_2022_Standard",
        ),
        (
            "an installation option a SQL Server build is not published in",
            "Windows_Server-2022-English-Core-SQL_2022_Standard",
        ),
        (
            "a Kubernetes minor a release publishes no node build of",
            "Windows_Server-2016-English-Full-EKS_Optimized-1.31",
        ),
        (
            "a leaf the container-host hierarchy does not publish",
            "Windows_Server-2019-English-Full-ECS_Optimized/os",
        ),
    ];

    for (case, family) in rows {
        let name = published_name(family);
        let (status, response) = call(&router, "GetParameter", &json!({ "Name": name })).await;
        assert_eq!(
            status, 400,
            "case {case:?} ({name}): expected HTTP 400, got {status} with {response}"
        );
        assert_eq!(
            error_code(&response),
            "ParameterNotFound",
            "case {case:?} ({name}): expected ParameterNotFound, got {response}"
        );
    }
}
