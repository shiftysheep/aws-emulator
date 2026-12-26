// SPDX-License-Identifier: CC0-1.0

//! The access point, S3 Batch Operations job and S3 Storage Lens surfaces, created and read back
//! at the ADDRESS a client builds from the modelled endpoint host prefix, DIALLED over a real
//! socket.
//!
//! # The rule under test
//!
//! **Every account-scoped S3 Control operation carries the modelled endpoint host prefix
//! `{AccountId}.` and binds `AccountId` as both `@httpHeader("x-amz-account-id")` and
//! `@hostLabel` (`@pattern ^\d{12}$`), so a client addresses `<12-digit account id>.<whatever
//! endpoint authority it resolved>` — and this emulator ANSWERS at that address, with the same
//! handlers and the same answers as at the bare authority: every member a create set reads back
//! through that resource's own reads there, a resource's tag set follows its create and the
//! tagging calls made on its ARN there, and a refusal the surface words is worded there and
//! writes nothing.**
//!
//! Sources: `smithy_query(query="operation", operation="CreateAccessPoint,GetAccessPoint,
//! ListAccessPoints,CreateJob,DescribeJob,PutStorageLensConfiguration,GetStorageLensConfiguration,
//! PutStorageLensConfigurationTagging,GetStorageLensConfigurationTagging,TagResource,
//! UntagResource,ListTagsForResource")` — every one of them is bound under
//! `endpoint.hostPrefix` `{AccountId}.` with `AccountId` `@required`, `hostLabel` and
//! `httpHeader: x-amz-account-id`. The routes are `PUT|GET /v20180820/accesspoint/{Name}`, `GET
//! /v20180820/accesspoint`, `POST /v20180820/jobs`, `GET /v20180820/jobs/{JobId}`, `PUT|GET
//! /v20180820/storagelens/{ConfigId}`, `PUT|GET /v20180820/storagelens/{ConfigId}/tagging` and
//! `POST|DELETE|GET /v20180820/tags/{ResourceArn+}`. An AWS SDK applies that prefix
//! UNCONDITIONALLY — to the public `s3-control.<region>.amazonaws.com` endpoint and to an
//! endpoint URL it was configured with alike — so the authority a client of this emulator dials
//! carries the account ahead of whatever it resolved.
//!
//! # What this suite adds to its siblings
//!
//! [`crate::account_prefixed_address_tag_text`] dials this same kind of address for the generic
//! tagging surface and [`crate::account_prefixed_address_access_grants_lifecycle`] for the S3
//! Access Grants chain; the access point, job and Storage Lens surfaces are driven by
//! [`crate::access_point_lifecycle`], [`crate::batch_job_lifecycle`] and
//! [`crate::storage_lens_configuration`] — but those dispatch a buffered request through the
//! router in process, where the host is a header value the test target wrote. Neither half shows
//! the thing a client of THESE surfaces is stopped by: that the account-prefixed address is one
//! this emulator answers an access point create, a Batch Operations job create and a Storage Lens
//! put on. So here the assembled emulator (Amazon S3 beside S3 Control on one engine, the
//! assembly `core/router` performs) is SERVED on a real ephemeral loopback socket — through the
//! same connection path the tagging sibling opens, rather than a second copy of it — and every
//! call is written onto a TCP connection to it as HTTP/1.1.
//!
//! The rows differ along what the rule generalises over: the authority the modelled prefix sits
//! ahead of (the loopback address and the loopback name with the port, the public endpoint, a
//! named host of an operator's own), whether the authority carries the prefix at all (the bare
//! authority is the control every prefixed answer is compared against), and, per surface, the
//! members the create sets — whether the access point is VPC-restricted, which public-access
//! flags it carries and how many tags it is created with; the job's description, priority and
//! idempotency token; and the Storage Lens export format, export prefix, prefix-selection
//! delimiter and selection bounds at both published ends.
//!
//! Nothing here waits for a span: the only waits are one connect's and one exchange's own
//! generous deadlines, and nothing asserts how long anything took.

use crate::access_point_lifecycle::{xml_escape, ACCOUNT, NO_CONTENT, REGION, XMLNS};
use crate::account_prefixed_address_tag_text::{
    create_bucket, over_the_socket, served_emulator, Answer,
};
use crate::batch_job_lifecycle::{ACTION_PUT_OBJECT_COPY, MANIFEST_CSV};

/// The status every read below answers with: the `http.code` the model declares for
/// `GetAccessPoint`, `ListAccessPoints`, `DescribeJob`, `GetStorageLensConfiguration`,
/// `GetStorageLensConfigurationTagging` and `ListTagsForResource`, and the one `CreateAccessPoint`
/// and `CreateJob` report their minted identities with.
const OK: u16 = 200;

/// The IAM role a Batch Operations job is created with, shaped as the modelled `IAMRoleArn`
/// pattern `^arn:[^:]+:iam::\d{12}:role/` requires.
const JOB_ROLE_ARN: &str = "arn:aws:iam::123456789012:role/S3BatchOperations";

/// How many characters a `JobId` carries (`@length` 5..36, `@pattern ^[a-zA-Z0-9\-\_]+$`), read
/// with `smithy_query(query="operation", operation="CreateJob")`.
const JOB_ID_LEN: ::std::ops::RangeInclusive<usize> = 5..=36;

/// The maximum size of a Storage Lens configuration's tag set, as
/// `PutStorageLensConfigurationTagging$Tags` documents it: "The tag set of the S3 Storage Lens
/// configuration. You can set up to a maximum of 50 tags." Spelled out here rather than imported
/// from the service, so a change to it has to fail.
const MAX_STORAGE_LENS_TAGS: usize = 50;

/// What a tag set past that maximum is refused with: the code a tag-management client prunes tags
/// and retries on, its status, and the fixed sentence around the limit that was exceeded.
const TOO_MANY_TAGS_CODE: &str = "TooManyTags";
const TOO_MANY_TAGS_STATUS: u16 = 400;

/// The sentence of that refusal, naming the limit and nothing of the request.
fn too_many_tags_message(limit: usize) -> String {
    format!("The number of tags exceeds the limit of {limit} tags. Remove some tags and try again.")
}

/// One call of an S3 Control surface, written onto a connection to the served socket and stating
/// `authority` as the address it was sent to, with the account in the header every operation binds
/// its `AccountId` to.
async fn call(
    case: &str,
    port: u16,
    authority: &str,
    method: &str,
    path: &str,
    body: &str,
) -> Answer {
    over_the_socket(case, port, authority, Some(ACCOUNT), method, path, body).await
}

/// The `(Key, Value)` pairs an answer reports, sorted: a tag set is a set, so no member order is
/// part of the contract. Every `Tag`/`StorageLensTag` carries both members `@required`, so a
/// `<Key>` opens a pair and the `<Value>` beside it closes it.
fn tag_pairs(answer: &Answer) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = answer
        .texts("Key")
        .into_iter()
        .zip(answer.texts("Value"))
        .collect();
    pairs.sort();
    pairs
}

/// `tags` as the sorted pairs a read of them must report.
fn expected_pairs(tags: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = tags
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect();
    pairs.sort();
    pairs
}

/// The `<Tags>` element carrying `tags`, which is how a `TagList` and a `StorageLensTags` travel:
/// both declare their member `xmlName` `Tag` (`smithy_query(query="shape",
/// shape="TagList,StorageLensTags")`).
fn tags_xml(tags: &[(&str, &str)]) -> String {
    let mut xml = String::from("<Tags>");
    for (key, value) in tags {
        xml.push_str(&format!(
            "<Tag><Key>{}</Key><Value>{}</Value></Tag>",
            xml_escape(key),
            xml_escape(value)
        ));
    }
    xml.push_str("</Tags>");
    xml
}

/// The text of the first `element` an answer reports, or the empty string.
fn text(answer: &Answer, element: &str) -> String {
    answer.texts(element).into_iter().next().unwrap_or_default()
}

// ---------------------------------------------------------------------------
// The access point surface
// ---------------------------------------------------------------------------

/// One access point, created and read at one endpoint spelling.
struct AccessPointRow {
    case: &'static str,
    /// Builds the authority the request STATES it was sent to, from the port the emulator was
    /// served on — the prefixed form a client builds from the modelled host prefix, or the bare
    /// one that carries no prefix at all.
    authority: fn(u16) -> String,
    name: &'static str,
    bucket: &'static str,
    /// `Some` makes the access point VPC-restricted, which is what decides `NetworkOrigin`
    /// ("`VPC` if the access point is restricted to a VPC", `AccessPoint$NetworkOrigin`).
    vpc_id: Option<&'static str>,
    /// `BlockPublicAcls`, `IgnorePublicAcls`, `BlockPublicPolicy`, `RestrictPublicBuckets` — in
    /// the order `PublicAccessBlockConfiguration` declares them.
    public_access_block: Option<[bool; 4]>,
    /// The tags the create carries, which become the access point's own tag set.
    tags: &'static [(&'static str, &'static str)],
}

/// Every address an access point is created at, each with an access point of its own shape.
const ACCESS_POINTS: [AccessPointRow; 5] = [
    AccessPointRow {
        case: "the loopback address with the port, prefixed",
        authority: |port| format!("{ACCOUNT}.127.0.0.1:{port}"),
        name: "members-loopback-ap",
        bucket: "members-loopback-bucket",
        vpc_id: None,
        public_access_block: None,
        tags: &[("Owner", "platform"), ("Stage", "prod")],
    },
    AccessPointRow {
        case: "the loopback name with the port, prefixed",
        authority: |port| format!("{ACCOUNT}.localhost:{port}"),
        name: "members-named-ap",
        bucket: "members-named-bucket",
        vpc_id: Some("vpc-0a1b2c3d4e5f67890"),
        public_access_block: Some([true, true, true, true]),
        tags: &[("Team", "storage")],
    },
    AccessPointRow {
        case: "the public endpoint, prefixed",
        authority: |_port| format!("{ACCOUNT}.s3-control.{REGION}.amazonaws.com"),
        name: "members-public-ap",
        bucket: "members-public-bucket",
        vpc_id: None,
        public_access_block: Some([true, false, true, false]),
        tags: &[("cost center", "unit 7"), ("Owner", "platform")],
    },
    AccessPointRow {
        case: "a named host of an operator's own, prefixed",
        authority: |port| format!("{ACCOUNT}.emulator.test:{port}"),
        name: "members-operator-ap",
        bucket: "members-operator-bucket",
        vpc_id: Some("vpc-1122334455667788a"),
        public_access_block: None,
        tags: &[],
    },
    AccessPointRow {
        case: "the bare authority, the control",
        authority: |port| format!("127.0.0.1:{port}"),
        name: "members-bare-ap",
        bucket: "members-bare-bucket",
        vpc_id: None,
        public_access_block: Some([false, false, false, false]),
        tags: &[("Retention", "30-days")],
    },
];

impl AccessPointRow {
    /// The `<CreateAccessPointRequest>` body this row submits.
    fn request_body(&self) -> String {
        let mut xml = format!("<CreateAccessPointRequest xmlns=\"{XMLNS}\">");
        xml.push_str(&format!("<Bucket>{}</Bucket>", xml_escape(self.bucket)));
        if let Some(vpc_id) = self.vpc_id {
            xml.push_str(&format!(
                "<VpcConfiguration><VpcId>{}</VpcId></VpcConfiguration>",
                xml_escape(vpc_id)
            ));
        }
        if let Some([acls, ignore, policy, restrict]) = self.public_access_block {
            xml.push_str(&format!(
                "<PublicAccessBlockConfiguration>\
                 <BlockPublicAcls>{acls}</BlockPublicAcls>\
                 <IgnorePublicAcls>{ignore}</IgnorePublicAcls>\
                 <BlockPublicPolicy>{policy}</BlockPublicPolicy>\
                 <RestrictPublicBuckets>{restrict}</RestrictPublicBuckets>\
                 </PublicAccessBlockConfiguration>"
            ));
        }
        if !self.tags.is_empty() {
            xml.push_str(&tags_xml(self.tags));
        }
        xml.push_str("</CreateAccessPointRequest>");
        xml
    }

    /// `VPC` when the create restricted the access point to a VPC, otherwise `Internet` — the rule
    /// `AccessPoint$NetworkOrigin` states.
    fn expected_network_origin(&self) -> &'static str {
        match self.vpc_id {
            Some(_) => "VPC",
            None => "Internet",
        }
    }

    /// The ARN an access point of this name must report: the `accesspoint/<name>` resource in the
    /// `s3` ARN namespace, in the Region the request was signed for, under the account the request
    /// names.
    fn expected_arn(&self) -> String {
        format!("arn:aws:s3:{REGION}:{ACCOUNT}:accesspoint/{}", self.name)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_access_point_created_at_a_prefixed_address_reads_back_there_with_its_create_time_members(
) {
    let (port, _served) = served_emulator().await;
    let bare = format!("127.0.0.1:{port}");

    for row in &ACCESS_POINTS {
        let case = row.case;
        let authority = (row.authority)(port);
        create_bucket(case, port, &bare, row.bucket).await;

        let created = call(
            case,
            port,
            &authority,
            "PUT",
            &format!("/v20180820/accesspoint/{}", row.name),
            &row.request_body(),
        )
        .await;
        assert_eq!(
            (created.status, text(&created, "AccessPointArn")),
            (OK, row.expected_arn()),
            "case {case:?}: CreateAccessPoint must be served at {authority:?} and report the \
             access point's own ARN, got {} with {}",
            created.status,
            created.body
        );
        assert!(
            !text(&created, "Alias").is_empty(),
            "case {case:?}: the create must report the alias it assigned, got {}",
            created.body
        );

        // Every member the create set reads back through the access point's own read, at the
        // same address.
        let read = call(
            case,
            port,
            &authority,
            "GET",
            &format!("/v20180820/accesspoint/{}", row.name),
            "",
        )
        .await;
        assert_eq!(
            (
                read.status,
                text(&read, "Name"),
                text(&read, "Bucket"),
                text(&read, "NetworkOrigin"),
                text(&read, "AccessPointArn"),
            ),
            (
                OK,
                row.name.to_string(),
                row.bucket.to_string(),
                row.expected_network_origin().to_string(),
                row.expected_arn(),
            ),
            "case {case:?}: GetAccessPoint must report what the create set, got {} with {}",
            read.status,
            read.body
        );
        assert!(
            !text(&read, "CreationDate").is_empty(),
            "case {case:?}: the read must report when the access point was created, got {}",
            read.body
        );
        assert_eq!(
            text(&read, "VpcId"),
            row.vpc_id.unwrap_or_default().to_string(),
            "case {case:?}: the read must report the VPC the create restricted it to, got {}",
            read.body
        );
        if let Some(flags) = row.public_access_block {
            let elements = [
                "BlockPublicAcls",
                "IgnorePublicAcls",
                "BlockPublicPolicy",
                "RestrictPublicBuckets",
            ];
            for (element, asked_for) in elements.iter().zip(flags) {
                assert_eq!(
                    text(&read, element),
                    asked_for.to_string(),
                    "case {case:?}: the read must report the {element} the create set, got {}",
                    read.body
                );
            }
        }

        // And through the listing of the bucket it fronts, served at the same address.
        let listed = call(
            case,
            port,
            &authority,
            "GET",
            &format!("/v20180820/accesspoint?bucket={}", row.bucket),
            "",
        )
        .await;
        assert_eq!(
            (listed.status, listed.texts("Name")),
            (OK, vec![row.name.to_string()]),
            "case {case:?}: ListAccessPoints must report the access point of {:?}, got {} with {}",
            row.bucket,
            listed.status,
            listed.body
        );
        assert_eq!(
            listed.texts("NetworkOrigin"),
            vec![row.expected_network_origin().to_string()],
            "case {case:?}: the listing must report the same network origin as the read, got {}",
            listed.body
        );

        // The tags the create set are the access point's own tag set, read through the generic
        // tagging surface on its ARN — at that address too.
        let arn = row.expected_arn();
        let tags_path = format!("/v20180820/tags/{arn}");
        let reported = call(case, port, &authority, "GET", &tags_path, "").await;
        assert_eq!(
            (reported.status, tag_pairs(&reported)),
            (OK, expected_pairs(row.tags)),
            "case {case:?}: ListTagsForResource must report the tags the create set, got {} with \
             {}",
            reported.status,
            reported.body
        );

        // A tag added on that ARN joins the set the create left, and a key removed from it comes
        // off — the create's tags and the tagging calls hold ONE set.
        let added = call(
            case,
            port,
            &authority,
            "POST",
            &tags_path,
            &format!(
                "<TagResourceRequest xmlns=\"{XMLNS}\">{}</TagResourceRequest>",
                tags_xml(&[("Project", "lens")])
            ),
        )
        .await;
        assert_eq!(
            added.status, NO_CONTENT,
            "case {case:?}: TagResource must be served at {authority:?}, got {} with {}",
            added.status, added.body
        );
        let mut expected = expected_pairs(row.tags);
        expected.push(("Project".to_string(), "lens".to_string()));
        expected.sort();
        let reported = call(case, port, &authority, "GET", &tags_path, "").await;
        assert_eq!(
            (reported.status, tag_pairs(&reported)),
            (OK, expected.clone()),
            "case {case:?}: the added tag must join the create's set, got {} with {}",
            reported.status,
            reported.body
        );

        let removed = call(
            case,
            port,
            &authority,
            "DELETE",
            &format!("{tags_path}?tagKeys=Project"),
            "",
        )
        .await;
        assert_eq!(
            removed.status, NO_CONTENT,
            "case {case:?}: UntagResource must be served at {authority:?}, got {} with {}",
            removed.status, removed.body
        );
        let reported = call(case, port, &authority, "GET", &tags_path, "").await;
        assert_eq!(
            (reported.status, tag_pairs(&reported)),
            (OK, expected_pairs(row.tags)),
            "case {case:?}: the removed key must be gone and the create's tags kept, got {} with \
             {}",
            reported.status,
            reported.body
        );
    }
}

// ---------------------------------------------------------------------------
// The S3 Batch Operations job surface
// ---------------------------------------------------------------------------

/// One job, created and described at one endpoint spelling.
struct JobRow {
    case: &'static str,
    authority: fn(u16) -> String,
    /// The idempotency token the create carries (`ClientRequestToken`, `@length` 1..64).
    token: &'static str,
    description: &'static str,
    /// Rendered into the request verbatim; both ends of the published `JobPriority` range
    /// (0..2147483647) are among the rows.
    priority: &'static str,
}

const JOBS: [JobRow; 5] = [
    JobRow {
        case: "the loopback address with the port, prefixed",
        authority: |port| format!("{ACCOUNT}.127.0.0.1:{port}"),
        token: "members-loopback",
        description: "rekey the quarterly reports",
        priority: "10",
    },
    JobRow {
        case: "the loopback name with the port, prefixed",
        authority: |port| format!("{ACCOUNT}.localhost:{port}"),
        token: "members-named",
        description: "copy the audit objects",
        priority: "0",
    },
    JobRow {
        case: "the public endpoint, prefixed",
        authority: |_port| format!("{ACCOUNT}.s3-control.{REGION}.amazonaws.com"),
        token: "members-public",
        description: "copy every listed object",
        priority: "2147483647",
    },
    JobRow {
        case: "a named host of an operator's own, prefixed",
        authority: |port| format!("{ACCOUNT}.emulator.test:{port}"),
        token: "members-operator",
        description: "copy the logs of one prefix",
        priority: "25",
    },
    JobRow {
        case: "the bare authority, the control",
        authority: |port| format!("127.0.0.1:{port}"),
        token: "members-bare",
        description: "copy the objects of the control row",
        priority: "7",
    },
];

impl JobRow {
    /// The `<CreateJobRequest>` body this row submits: one action, one manifest object, a report
    /// that is off, and the members whose read-back this suite is about.
    fn request_body(&self) -> String {
        format!(
            "<CreateJobRequest xmlns=\"{XMLNS}\">\
             <ClientRequestToken>{}</ClientRequestToken>\
             <Operation>{ACTION_PUT_OBJECT_COPY}</Operation>\
             <Report><Enabled>false</Enabled></Report>\
             {MANIFEST_CSV}\
             <Description>{}</Description>\
             <Priority>{}</Priority>\
             <RoleArn>{JOB_ROLE_ARN}</RoleArn>\
             </CreateJobRequest>",
            xml_escape(self.token),
            xml_escape(self.description),
            self.priority
        )
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_batch_job_created_at_a_prefixed_address_is_described_there_with_its_create_time_members()
{
    let (port, _served) = served_emulator().await;

    for row in &JOBS {
        let case = row.case;
        let authority = (row.authority)(port);

        let created = call(
            case,
            port,
            &authority,
            "POST",
            "/v20180820/jobs",
            &row.request_body(),
        )
        .await;
        let job_id = text(&created, "JobId");
        assert_eq!(
            created.status, OK,
            "case {case:?}: CreateJob must be served at {authority:?}, got {} with {}",
            created.status, created.body
        );
        assert!(
            JOB_ID_LEN.contains(&job_id.chars().count())
                && job_id
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric()
                        || character == '-'
                        || character == '_'),
            "case {case:?}: expected a minted JobId inside the published bounds, got \
             {job_id:?} in {}",
            created.body
        );

        // Every member the create set reads back through the job's own description, at the same
        // address: the identity, the priority and role it was created with, its description, the
        // manifest it reads and the action it runs.
        let described = call(
            case,
            port,
            &authority,
            "GET",
            &format!("/v20180820/jobs/{job_id}"),
            "",
        )
        .await;
        assert_eq!(
            (
                described.status,
                text(&described, "JobId"),
                text(&described, "Priority"),
                text(&described, "RoleArn"),
                text(&described, "Description"),
            ),
            (
                OK,
                job_id.clone(),
                row.priority.to_string(),
                JOB_ROLE_ARN.to_string(),
                row.description.to_string(),
            ),
            "case {case:?}: DescribeJob must report what the create set, got {} with {}",
            described.status,
            described.body
        );
        assert_eq!(
            text(&described, "JobArn"),
            format!("arn:aws:s3:{REGION}:{ACCOUNT}:job/{job_id}"),
            "case {case:?}: the description must report the job's own ARN, got {}",
            described.body
        );
        assert_eq!(
            (
                text(&described, "ObjectArn"),
                text(&described, "TargetResource"),
            ),
            (
                "arn:aws:s3:::manifest-bucket/objects.csv".to_string(),
                "arn:aws:s3:::destination-bucket".to_string(),
            ),
            "case {case:?}: the description must report the manifest it reads and the action it \
             runs, got {}",
            described.body
        );
    }
}

// ---------------------------------------------------------------------------
// The S3 Storage Lens surface
// ---------------------------------------------------------------------------

/// One Storage Lens configuration, put and read at one endpoint spelling.
struct LensRow {
    case: &'static str,
    authority: fn(u16) -> String,
    config_id: &'static str,
    /// `S3BucketDestination$Format`, one of the modelled `Format` values (`CSV | Parquet`).
    format: &'static str,
    /// The prefix of the destination bucket the export is delivered under.
    export_prefix: &'static str,
    /// `SelectionCriteria$Delimiter`, "a container for the delimiter of the selection criteria
    /// being used" (`@length` 0..1, so one character).
    delimiter: &'static str,
    /// `SelectionCriteria$MaxDepth`, whose published range is 1..10 — both ends are rows here.
    max_depth: &'static str,
    /// `SelectionCriteria$MinStorageBytesPercentage`, whose published range is 1..100 — both ends
    /// are rows here.
    min_percentage: &'static str,
    /// The tag set the put carries, which becomes the configuration's tag set.
    tags: &'static [(&'static str, &'static str)],
    /// The tag set a later `PutStorageLensConfigurationTagging` submits, which replaces it whole.
    replacement: &'static [(&'static str, &'static str)],
}

const LENS_CONFIGURATIONS: [LensRow; 5] = [
    LensRow {
        case: "the loopback address with the port, prefixed",
        authority: |port| format!("{ACCOUNT}.127.0.0.1:{port}"),
        config_id: "members-loopback",
        format: "CSV",
        export_prefix: "reports/lens",
        delimiter: "/",
        max_depth: "1",
        min_percentage: "1",
        tags: &[("Owner", "platform"), ("Stage", "prod")],
        replacement: &[("Stage", "staging")],
    },
    LensRow {
        case: "the loopback name with the port, prefixed",
        authority: |port| format!("{ACCOUNT}.localhost:{port}"),
        config_id: "members-named",
        format: "Parquet",
        export_prefix: "exports/parquet",
        delimiter: "|",
        max_depth: "10",
        min_percentage: "100",
        tags: &[("Team", "storage")],
        replacement: &[("Owner", "platform"), ("Team", "analytics")],
    },
    LensRow {
        case: "the public endpoint, prefixed",
        authority: |_port| format!("{ACCOUNT}.s3-control.{REGION}.amazonaws.com"),
        config_id: "members-public",
        format: "CSV",
        export_prefix: "daily",
        delimiter: "-",
        max_depth: "5",
        min_percentage: "25",
        tags: &[("cost center", "unit 7")],
        replacement: &[],
    },
    LensRow {
        case: "a named host of an operator's own, prefixed",
        authority: |port| format!("{ACCOUNT}.emulator.test:{port}"),
        config_id: "members_operator",
        format: "Parquet",
        export_prefix: "lens/operator",
        delimiter: "/",
        max_depth: "3",
        min_percentage: "50",
        tags: &[],
        replacement: &[("Project", "lens")],
    },
    LensRow {
        case: "the bare authority, the control",
        authority: |port| format!("127.0.0.1:{port}"),
        config_id: "members-bare",
        format: "CSV",
        export_prefix: "control",
        delimiter: "/",
        max_depth: "2",
        min_percentage: "10",
        tags: &[("Retention", "30-days")],
        replacement: &[("Retention", "90-days")],
    },
];

impl LensRow {
    /// The `<PutStorageLensConfigurationRequest>` body this row submits: the prefix-level
    /// selection criteria and the export destination whose members read back, with the tag set
    /// the put carries beside the document.
    fn request_body(&self) -> String {
        format!(
            "<PutStorageLensConfigurationRequest xmlns=\"{XMLNS}\">\
             <StorageLensConfiguration>\
             <Id>{id}</Id>\
             <AccountLevel><BucketLevel><PrefixLevel><StorageMetrics>\
             <IsEnabled>true</IsEnabled>\
             <SelectionCriteria><Delimiter>{delimiter}</Delimiter><MaxDepth>{max_depth}</MaxDepth>\
             <MinStorageBytesPercentage>{min_percentage}</MinStorageBytesPercentage>\
             </SelectionCriteria>\
             </StorageMetrics></PrefixLevel></BucketLevel></AccountLevel>\
             <DataExport><S3BucketDestination>\
             <Format>{format}</Format><OutputSchemaVersion>V_1</OutputSchemaVersion>\
             <AccountId>{ACCOUNT}</AccountId><Arn>{export_arn}</Arn>\
             <Prefix>{export_prefix}</Prefix>\
             </S3BucketDestination><CloudWatchMetrics><IsEnabled>true</IsEnabled>\
             </CloudWatchMetrics></DataExport>\
             <IsEnabled>true</IsEnabled>\
             </StorageLensConfiguration>{tags}\
             </PutStorageLensConfigurationRequest>",
            id = xml_escape(self.config_id),
            delimiter = xml_escape(self.delimiter),
            max_depth = self.max_depth,
            min_percentage = self.min_percentage,
            format = self.format,
            export_arn = self.export_arn(),
            export_prefix = xml_escape(self.export_prefix),
            tags = tags_xml(self.tags),
        )
    }

    /// The destination bucket the export is delivered to, shaped as the modelled
    /// `S3BucketArnString` pattern `^arn:[^:]+:s3:` requires.
    fn export_arn(&self) -> String {
        format!("arn:aws:s3:::lens-export-{}", self.config_id)
    }

    /// The ARN a configuration of this id must report: the `storage-lens/<config-id>` resource in
    /// the `s3` ARN namespace, in the Region the request was signed for, under the account the
    /// request names — the format `StorageLensConfiguration$StorageLensArn` documents.
    fn expected_arn(&self) -> String {
        format!(
            "arn:aws:s3:{REGION}:{ACCOUNT}:storage-lens/{}",
            self.config_id
        )
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_storage_lens_configuration_put_at_a_prefixed_address_reads_back_there_and_its_tags_are_replaced(
) {
    let (port, _served) = served_emulator().await;

    for row in &LENS_CONFIGURATIONS {
        let case = row.case;
        let authority = (row.authority)(port);
        let document_path = format!("/v20180820/storagelens/{}", row.config_id);
        let tagging_path = format!("{document_path}/tagging");

        let put = call(
            case,
            port,
            &authority,
            "PUT",
            &document_path,
            &row.request_body(),
        )
        .await;
        assert_eq!(
            put.status, NO_CONTENT,
            "case {case:?}: PutStorageLensConfiguration must be served at {authority:?}, got {} \
             with {}",
            put.status, put.body
        );

        // Every member the put set reads back through the configuration's own read, at the same
        // address: the export destination and the prefix-level selection criteria included.
        let read = call(case, port, &authority, "GET", &document_path, "").await;
        assert_eq!(
            (
                read.status,
                text(&read, "Id"),
                text(&read, "StorageLensArn"),
                text(&read, "Format"),
                text(&read, "OutputSchemaVersion"),
                text(&read, "Arn"),
                text(&read, "Prefix"),
                text(&read, "Delimiter"),
                text(&read, "MaxDepth"),
            ),
            (
                OK,
                row.config_id.to_string(),
                row.expected_arn(),
                row.format.to_string(),
                "V_1".to_string(),
                row.export_arn(),
                row.export_prefix.to_string(),
                row.delimiter.to_string(),
                row.max_depth.to_string(),
            ),
            "case {case:?}: GetStorageLensConfiguration must report what the put set, got {} with \
             {}",
            read.status,
            read.body
        );
        // The selection's minimum is a `double`, so it is compared as the number it stands for
        // rather than as the spelling the serializer chose for it.
        let reported_percentage = text(&read, "MinStorageBytesPercentage");
        assert_eq!(
            reported_percentage.parse::<f64>().ok(),
            row.min_percentage.parse::<f64>().ok(),
            "case {case:?}: expected the selection's minimum percentage back, got \
             {reported_percentage:?} in {}",
            read.body
        );

        // The tags the put carried are the configuration's tag set, read at that address.
        let reported = call(case, port, &authority, "GET", &tagging_path, "").await;
        assert_eq!(
            (reported.status, tag_pairs(&reported)),
            (OK, expected_pairs(row.tags)),
            "case {case:?}: GetStorageLensConfigurationTagging must report the tags the put set, \
             got {} with {}",
            reported.status,
            reported.body
        );

        // "Put or replace tags": the submitted set becomes the WHOLE tag set, so a key the create
        // set and this request omits is gone rather than merged forward.
        let replaced = call(
            case,
            port,
            &authority,
            "PUT",
            &tagging_path,
            &format!(
                "<PutStorageLensConfigurationTaggingRequest xmlns=\"{XMLNS}\">{}\
                 </PutStorageLensConfigurationTaggingRequest>",
                tags_xml(row.replacement)
            ),
        )
        .await;
        assert_eq!(
            replaced.status, NO_CONTENT,
            "case {case:?}: PutStorageLensConfigurationTagging must be served at {authority:?}, \
             got {} with {}",
            replaced.status, replaced.body
        );
        let reported = call(case, port, &authority, "GET", &tagging_path, "").await;
        assert_eq!(
            (reported.status, tag_pairs(&reported)),
            (OK, expected_pairs(row.replacement)),
            "case {case:?}: the tag set must be the replacement alone, got {} with {}",
            reported.status,
            reported.body
        );

        // And a tag set past the published maximum is refused there, leaving that set as it was.
        let too_many: Vec<(String, String)> = (0..=MAX_STORAGE_LENS_TAGS)
            .map(|index| (format!("key-{index:03}"), "value".to_string()))
            .collect();
        let pairs: Vec<(&str, &str)> = too_many
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        let refused = call(
            case,
            port,
            &authority,
            "PUT",
            &tagging_path,
            &format!(
                "<PutStorageLensConfigurationTaggingRequest xmlns=\"{XMLNS}\">{}\
                 </PutStorageLensConfigurationTaggingRequest>",
                tags_xml(&pairs)
            ),
        )
        .await;
        assert_eq!(
            (
                refused.status,
                refused.code(),
                refused.message()
            ),
            (
                TOO_MANY_TAGS_STATUS,
                TOO_MANY_TAGS_CODE.to_string(),
                too_many_tags_message(MAX_STORAGE_LENS_TAGS)
            ),
            "case {case:?}: one tag past the published maximum must be refused at {authority:?}, \
             got {} with {}",
            refused.status,
            refused.body
        );
        let reported = call(case, port, &authority, "GET", &tagging_path, "").await;
        assert_eq!(
            (reported.status, tag_pairs(&reported)),
            (OK, expected_pairs(row.replacement)),
            "case {case:?}: the refused put must leave the tag set as it was, got {} with {}",
            reported.status,
            reported.body
        );
    }
}
