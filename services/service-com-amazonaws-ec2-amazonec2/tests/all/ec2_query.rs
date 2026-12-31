// SPDX-License-Identifier: CC0-1.0

//! The ec2Query test harness every suite in this crate drives the service through.
//!
//! EC2 speaks `ec2Query`: an `application/x-www-form-urlencoded` POST whose body carries
//! `Action=<Operation>`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//! The envelope is selected by the `ec2` signing name in the request's SigV4 credential
//! scope, and the Region in that scope is the Region the service answers for — so every
//! call here carries one.
//!
//! This module holds only the plumbing: building the form body, dispatching it through
//! the same `MultiServiceRouter` the emulator serves with, and reading elements back out
//! of the XML. What each operation asserts lives in that operation's own suite.

use std::sync::Arc;
use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

/// The EC2 API version a client sends in an ec2Query body.
pub const API_VERSION: &str = "2016-11-15";

/// The DNS zone this emulator may ANNOUNCE a name of its own in, for every call this harness
/// makes: the suites run the service in process on no port at all, and every call here is
/// addressed to one of Amazon Web Services' own regional endpoint hosts — which is no endpoint
/// of this emulator's — so the zone is the one of the base a later request would address,
/// `smithy_server_runtime::UNSERVED_URL_BASE` (a host RFC 6761 reserves so that nothing
/// resolves it).
///
/// The suffix of every name a response publishes for a client to RESOLVE AND DIAL: a Region's
/// announced endpoint, and the base endpoint DNS name the catalogue reports a consumer. The names
/// an interface VPC ENDPOINT publishes (`VpcEndpoint$DnsEntries`) name that endpoint under the
/// domain its service's endpoint names sit in, so they do not sit here.
pub fn announced_zone() -> &'static str {
    let base = smithy_server_runtime::UNSERVED_URL_BASE;
    base.split_once("://")
        .map_or(base, |(_, authority)| authority)
}

/// The emulator the tests drive: one shared engine with the EC2 service mounted on it,
/// request authentication off (these tests sign nothing — they only carry the
/// `Credential=` scope the envelope and the Region are read from). The engine is handed
/// back too, so a suite can seed the store a handler reads.
pub fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Percent-encode the characters that are significant in an
/// `application/x-www-form-urlencoded` body, leaving everything else as a client's own
/// encoder would (`:` and `/` in a CIDR block).
fn form_value(value: &str) -> String {
    value
        .chars()
        .map(|c| match c {
            '&' => "%26".to_string(),
            '=' => "%3D".to_string(),
            '+' => "%2B".to_string(),
            '%' => "%25".to_string(),
            ' ' => "%20".to_string(),
            '\\' => "%5C".to_string(),
            // Historically accepted as a field separator beside `&`, so a value carrying
            // one is encoded rather than left to the parser's reading of it.
            ';' => "%3B".to_string(),
            other => other.to_string(),
        })
        .collect()
}

/// One `action` call signed for `region`, with `params` as extra form fields. Answers the
/// HTTP status and the response body.
pub async fn call(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    let (status, _content_type, body) = call_with_content_type(router, region, action, params).await;
    (status, body)
}

/// The same call as [`call`], answering the response's `content-type` header beside the
/// status and the body — `None` when the response declares none at all.
///
/// Separate from [`call`] because the media type is part of the ec2Query envelope rather
/// than of any one operation, so only the suite that asserts on the envelope reads it.
pub async fn call_with_content_type(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[(String, String)],
) -> (u16, Option<String>, String) {
    let mut body = format!("Action={action}&Version={API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_value(value));
    }
    call_raw(router, region, &[], &body).await
}

/// One POST whose body is `body` exactly as written, with `headers` beside the content type
/// and the credential scope every call carries. Answers the status, the response's
/// `content-type` and the body.
///
/// The one request builder [`call_with_content_type`] itself goes through, so a suite that
/// has to send a body no parameter list can express — one naming no `Action` at all, or one
/// declaring a transfer framing — builds it here rather than assembling a second request of
/// its own.
pub async fn call_raw(
    router: &MultiServiceRouter,
    region: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, Option<String>, String) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{region}/ec2/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
    );
    let mut builder = http::Request::builder()
        .method("POST")
        .uri(format!("https://ec2.{region}.amazonaws.com/"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed ec2Query request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    (status, content_type, String::from_utf8_lossy(response.body()).to_string())
}

/// Percent-encode one `application/x-www-form-urlencoded` component, leaving only RFC
/// 3986's unreserved characters literal.
///
/// Stricter than [`form_value`], which leaves a value's `:` and `/` as a client's own
/// encoder would: a component that carries JSON (an IAM policy document) or a path (an IAM
/// instance profile's) has to survive the round trip whole, so every reserved byte goes
/// through. The ONE encoder the suites that drive ANOTHER emulated service share.
pub fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    encoded
}

/// One query-protocol call to `service` in `region`, presented as signed by the access key
/// id `akid` — the only place the credential appears on the wire, and so what a service
/// reads the caller's identity from.
///
/// The ONE hop for a suite that has to drive another emulated service beside EC2 — IAM for
/// the identities EC2's authorization gate reads and for the instance profiles it resolves a
/// reference against — so the envelope, the credential scope and the encoding are built
/// once rather than per suite. Both names and values are encoded through [`form_encode`].
pub async fn query_call_as(
    router: &MultiServiceRouter,
    region: &str,
    service: &str,
    api_version: &str,
    akid: &str,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={api_version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{service}.{region}.amazonaws.com/"))
        .header("host", format!("{service}.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={akid}/20260101/{region}/{service}/aws4_request, \
                 SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed query request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (
        status,
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// `vec!["a".to_string(), …]` for a slice of string literals — a table's expected values,
/// as owned `String`s, for comparing against the values a response reported.
pub fn owned(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

/// `ZoneName.N` / `VpcId.N` / `Filter.N.Name` form fields, as ec2Query flattens a list
/// into indexed keys.
pub fn indexed(prefix: &str, values: &[&str]) -> Vec<(String, String)> {
    values
        .iter()
        .enumerate()
        .map(|(index, value)| (format!("{prefix}.{}", index + 1), (*value).to_string()))
        .collect()
}

/// The form fields for one `Filters` entry at position `index` (counting from 1).
fn filter_fields(index: usize, name: &str, values: &[&str]) -> Vec<(String, String)> {
    let mut fields = vec![(format!("Filter.{index}.Name"), name.to_string())];
    fields.extend(indexed(&format!("Filter.{index}.Value"), values));
    fields
}

/// The form fields for a whole `Filters` list.
pub fn filters(entries: &[(&str, &[&str])]) -> Vec<(String, String)> {
    entries
        .iter()
        .enumerate()
        .flat_map(|(index, (name, values))| filter_fields(index + 1, name, values))
        .collect()
}

/// The form fields of one `NetworkInterfaces` entry at position `index` (counting from 1):
/// `NetworkInterface.<index>.<member>`, as ec2Query flattens a list of structures
/// (`RunInstancesRequest$NetworkInterfaces` carries the `ec2QueryName` `NetworkInterface`).
///
/// Here with the rest of the request plumbing rather than once per suite: every suite that
/// launches with interfaces spells the key form the same way, so none of them can drift from
/// the wire the service reads.
pub fn launch_interface(index: usize, members: &[(&str, &str)]) -> Vec<(String, String)> {
    members
        .iter()
        .map(|(name, value)| {
            (
                format!("NetworkInterface.{index}.{name}"),
                (*value).to_string(),
            )
        })
        .collect()
}

/// The `InstanceType` a launch from an AMI built for `architecture` may name — `None` where
/// the type this harness launches by default already runs it.
///
/// An instance runs the machine code its AMI holds, so a launch names an instance type whose
/// processor architecture is the AMI's: a suite launching a published AMI therefore reads the
/// AMI's own architecture and names a type for it, rather than leaving the pair to chance.
/// `i386` and the EC2 Mac architectures are left to the default type, which is a
/// previous-generation x86 type and runs a 32-bit AMI as well.
pub fn instance_type_for_architecture(architecture: &str) -> Option<&'static str> {
    match architecture {
        "arm64" => Some("t4g.micro"),
        "x86_64" => Some("t3.micro"),
        _ => None,
    }
}

/// The `InstanceType` parameters a launch from `image_id` has to carry so the AMI and the type
/// have matching architectures — empty where the default type already runs the AMI, and empty
/// for a value that names no AMI this account can see at all (there is then no architecture to
/// match, and the launch's own refusal is what the suite is asking about).
///
/// The architecture is read off the AMI through `DescribeImages`, the operation that owns it,
/// so no suite writes down which architecture a published AMI is built for.
pub async fn launch_type_for_image(
    router: &MultiServiceRouter,
    region: &str,
    _case: &str,
    image_id: &str,
) -> Vec<(String, String)> {
    let (status, body) = call(router, region, "DescribeImages", &indexed("ImageId", &[image_id])).await;
    if status != 200 {
        return Vec::new();
    }
    let architecture = element(&body, "architecture").unwrap_or_default();
    instance_type_for_architecture(&architecture)
        .map(|instance_type| vec![("InstanceType".to_string(), instance_type.to_string())])
        .unwrap_or_default()
}

/// The XML namespace this service's response envelopes carry, as the model binds it
/// (`smithy_query(query="service_info")`'s `xmlNamespace`).
pub const XML_NAMESPACE: &str = "http://ec2.amazonaws.com/doc/2016-11-15";

/// The text of every DIRECT child of an operation's `<{action}Response>` envelope named
/// `name`, in document order, having first pinned that the envelope's root is that element
/// in [`XML_NAMESPACE`].
///
/// Direct children only: a `<return>` or a `<requestId>` nested inside a reported resource
/// would be that resource's member, not the envelope's. Lives here, beside the plumbing
/// every suite shares, so the envelope is read one way rather than once per suite.
pub fn envelope_children(case: &str, body: &str, action: &str, name: &str) -> Vec<String> {
    let parsed = super::wire::document(case, body);
    let root = parsed.root_element();
    let expected = format!("{action}Response");
    assert_eq!(
        root.tag_name().name(),
        expected,
        "case {case:?}: expected a <{expected}> root, got {body}"
    );
    assert_eq!(
        root.tag_name().namespace(),
        Some(XML_NAMESPACE),
        "case {case:?}: expected the <{expected}> root in the namespace {XML_NAMESPACE:?}, \
         got {:?} in {body}",
        root.tag_name().namespace()
    );
    root.children()
        .filter(|node| node.is_element() && node.tag_name().name() == name)
        .map(|node| node.text().unwrap_or_default().to_string())
        .collect()
}

/// The text of the first `<name>…</name>` element in `xml`.
pub fn element(xml: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].to_string())
}

/// The text of every `<name>…</name>` element in `xml`, in document order.
pub fn elements(xml: &str, name: &str) -> Vec<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        rest = &rest[start + open.len()..];
        match rest.find(&close) {
            Some(end) => {
                found.push(rest[..end].to_string());
                rest = &rest[end + close.len()..];
            }
            None => break,
        }
    }
    found
}

/// An ISO 8601 timestamp element as the instant it names, or `None` when it is not one.
///
/// Every suite that asserts a timestamp member reads it the same way, so the parse lives
/// here with the rest of the response plumbing rather than once per suite.
pub fn as_timestamp(value: &str) -> Option<f64> {
    ::aws_smithy_types::DateTime::from_str(value, ::aws_smithy_types::date_time::Format::DateTime)
        .ok()
        .map(|at| at.as_secs_f64())
}

/// The TEXT a timestamp member of a response carries the instant `at`: ISO 8601 UTC with
/// exactly three fractional-second digits and a `Z` zone, the form EC2 writes every timestamp
/// member in.
///
/// Written here rather than per suite, because every suite that asserts a reported instant
/// asserts the same form. The digits are built from the instant's own milliseconds, so this
/// states the form independently of the service's own renderer rather than agreeing with it by
/// construction.
pub fn reported_instant(at: ::aws_smithy_types::DateTime) -> String {
    let whole = ::aws_smithy_types::DateTime::from_secs(at.secs())
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("a representable instant");
    format!(
        "{}.{:03}Z",
        whole.strip_suffix('Z').unwrap_or(whole.as_str()),
        at.subsec_nanos() / 1_000_000
    )
}

/// The same text for an instant held as a [`std::time::SystemTime`], which is how this
/// service's own store holds one.
pub fn reported_system_instant(at: std::time::SystemTime) -> String {
    let since_epoch = at
        .duration_since(std::time::UNIX_EPOCH)
        .expect("an instant after the Unix epoch");
    reported_instant(::aws_smithy_types::DateTime::from_secs_and_nanos(
        i64::try_from(since_epoch.as_secs()).expect("an instant inside the modelled calendar"),
        since_epoch.subsec_nanos(),
    ))
}

/// The `<Code>` of a failure body — EC2's error envelope is
/// `<Response><Errors><Error><Code/><Message/></Error></Errors></Response>`.
pub fn error_code(xml: &str) -> String {
    element(xml, "Code").unwrap_or_default()
}

/// The text of the response envelope's immediate `name` child: `None` when the element is
/// absent, `Some("")` when it is present and empty — the two cases a suite asserting an
/// optional member has to tell apart.
///
/// Read with the XML parser rather than by substring, so a member of the ENVELOPE is never
/// confused with one of the same name nested inside a result element.
pub fn member(body: &str, name: &str) -> Option<String> {
    let document = roxmltree::Document::parse(body)
        .unwrap_or_else(|error| panic!("the response body must be XML ({error}): {body}"));
    document
        .root_element()
        .children()
        .find(|node| node.is_element() && node.tag_name().name() == name)
        .map(|node| node.text().unwrap_or_default().to_string())
}

/// The `instanceState/name` `DescribeInstances` reports for one instance, as a string the
/// "nothing moved" assertions of any suite compare.
pub async fn described_instance_state(
    router: &MultiServiceRouter,
    region: &str,
    instance_id: &str,
) -> String {
    let (status, body) = call(
        router,
        region,
        "DescribeInstances",
        &[("InstanceId.1".to_string(), instance_id.to_string())],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeInstances for {instance_id} must succeed, got {status}: {body}"
    );
    let document = roxmltree::Document::parse(&body)
        .unwrap_or_else(|error| panic!("the response body must be XML ({error}): {body}"));
    document
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "instanceState")
        .and_then(|state| {
            state
                .children()
                .find(|node| node.is_element() && node.tag_name().name() == "name")
        })
        .and_then(|name| name.text())
        .unwrap_or_default()
        .to_string()
}

/// The deadline every poll of this harness gives up at: a large multiple of the service's own
/// transition span, so what a suite waits on is the CONDITION and never a span of time — all
/// the deadline bounds is a hang.
pub fn poll_deadline() -> Duration {
    ec2::state::TRANSITION_DELAY * 60
}

/// One look inside that deadline, short enough that the deadline costs many looks rather than
/// one.
pub const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Look again until `instance_id` reports `wanted`, or [`poll_deadline`] passes: what is waited
/// on is the STATE the instance reports, never a span of time.
///
/// Lives here, beside the plumbing every suite shares, because every suite that drives a launch
/// or a termination to its settled state waits for it the same way.
pub async fn poll_until_instance_state(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    instance_id: &str,
    wanted: &str,
) {
    let deadline = Instant::now() + poll_deadline();
    loop {
        let reported = described_instance_state(router, region, instance_id).await;
        if reported == wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {instance_id} never reached {wanted:?}, last reported {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until the guest of `instance_id` performs a program at all — which is a machine
/// that is running and whose operating system has come up — or [`poll_deadline`] passes.
///
/// Lives here, beside the plumbing every suite shares, because every suite that drives a
/// machine's own programs waits for that machine the same way: the launch's move to `running`
/// and the guest's first boot are stored due instants, so what is waited on is the CONDITION
/// that a program runs and never a span of time.
pub async fn when_guest_booted(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    instance_id: &str,
) {
    let deadline = Instant::now() + poll_deadline();
    loop {
        let performed = {
            let store = engine.state::<ec2::state::ComAmazonawsEc2Amazonec2State>();
            let mut guard = store.lock();
            guard.run_in_instance_guest(instance_id, &["true".to_string()])
        };
        if performed.is_some() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the guest of {instance_id} to come up"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Perform `script` in the guest of `instance_id` as ONE script, and answer what the run came
/// to — its two streams and the status it exited with.
///
/// Shared for the same reason as [`when_guest_booted`]: a suite that observes a machine from
/// inside it runs its programs through the one reader of that question this crate has.
pub fn ran_in_guest(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    instance_id: &str,
    script: &[String],
) -> ec2::state::GuestRun {
    let store = engine.state::<ec2::state::ComAmazonawsEc2Amazonec2State>();
    let mut guard = store.lock();
    guard
        .run_in_instance_guest(instance_id, script)
        .unwrap_or_else(|| panic!("case {case:?}: the running guest performs {script:?}"))
}

/// The lines the guest of `instance_id` holds at `path` — empty for a machine holding nothing
/// there.
pub fn guest_file_lines(
    engine: &Arc<engine::InMemoryEngine>,
    instance_id: &str,
    path: &str,
) -> Vec<String> {
    let store = engine.state::<ec2::state::ComAmazonawsEc2Amazonec2State>();
    let guard = store.lock();
    guard
        .read_in_instance_guest(instance_id, path)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// The interface ids the `subnet-id`-narrowed `DescribeNetworkInterfaces` reports for
/// `subnets`, in the order it reports them.
pub async fn interfaces_in_subnets(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    subnets: &[&str],
) -> Vec<String> {
    let (status, body) = call(
        router,
        region,
        "DescribeNetworkInterfaces",
        &filters(&[("subnet-id", subnets)]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeNetworkInterfaces must report the interfaces of {subnets:?}, \
         got {status} with body {body}"
    );
    elements(&body, "networkInterfaceId")
}

/// Assert `action` answered the `requestId` + `return=true` success envelope EC2 serves for a
/// call whose modelled output is `Unit`, which every detach and every delete of this service
/// is.
pub fn assert_unit_success(case: &str, action: &str, status: u16, body: &str) {
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must answer HTTP 200, got {status} with body {body}"
    );
    assert_eq!(
        envelope_children(case, body, action, "return"),
        vec!["true".to_string()],
        "case {case:?}: expected {action}Response to carry return=true, got {body}"
    );
    assert!(
        envelope_children(case, body, action, "requestId")
            .first()
            .is_some_and(|request_id| !request_id.is_empty()),
        "case {case:?}: expected {action}Response to carry a requestId, got {body}"
    );
}

/// The id of the PRIMARY network interface of `instance_id`: the interface attached to it at
/// the lowest device index, which is the one its launch created and the one an Elastic IP
/// association named with an `InstanceId` binds to.
///
/// Read back through `DescribeNetworkInterfaces` narrowed by `attachment.instance-id`, so an
/// expectation about it is the interface the account really holds. Lives here, beside the
/// plumbing every suite shares, because more than one suite needs that id.
pub async fn primary_network_interface(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    instance_id: &str,
) -> String {
    let (status, body) = call(
        router,
        region,
        "DescribeNetworkInterfaces",
        &filters(&[("attachment.instance-id", &[instance_id])]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeNetworkInterfaces must report the interfaces of \
         {instance_id}, got {status} with body {body}"
    );
    let parsed = super::wire::document(case, &body);
    let mut attached: Vec<(i32, String)> = parsed
        .descendants()
        .filter(|node| {
            node.is_element() && super::wire::child(*node, "networkInterfaceId").is_some()
        })
        .filter_map(|node| {
            let network_interface_id = super::wire::child_text(node, "networkInterfaceId")?;
            let device_index = super::wire::child(node, "attachment")
                .and_then(|attachment| super::wire::child_text(attachment, "deviceIndex"))
                .and_then(|index| index.parse::<i32>().ok())?;
            Some((device_index, network_interface_id))
        })
        .collect();
    attached.sort();
    attached
        .into_iter()
        .map(|(_, network_interface_id)| network_interface_id)
        .next()
        .unwrap_or_else(|| {
            panic!("case {case:?}: {instance_id} must hold a primary network interface: {body}")
        })
}

/// XML text as the service wrote it, with the five entities resolved — an error message
/// quoting a filter name reaches the wire as `&apos;…&apos;`.
pub fn unescaped(xml_text: &str) -> String {
    xml_text
        .replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The `<Message>` of a failure body, with the XML entities resolved — part of the same
/// envelope as [`error_code`], so every suite that asserts a refusal's wording reads it
/// the one way.
pub fn error_message(xml: &str) -> String {
    unescaped(&element(xml, "Message").unwrap_or_default())
}

/// What the pointer clause of an authorization refusal names just before the authorization id
/// it hands out — written out here as AWS words it, rather than taken from the service under
/// test, so a suite asserting it asserts AWS's own text.
const POINTER_API: &str = " for complete details, or call the GetRequestAuthorizationDetails \
                           API with the following authorization id: ";

/// The whole clause a refusal decided in `console_region` closes with: the console address of
/// that one request's authorization details and the API to read them from, naming
/// `authorization_id` in both.
fn pointer_clause(console_region: &str, authorization_id: &str) -> String {
    format!(
        ". Go to https://{console_region}.console.aws.amazon.com/iam/home?region=\
         {console_region}#/authorization-details/{authorization_id}{POINTER_API}\
         {authorization_id}"
    )
}

/// The authorization id the pointer clause of `message` hands out, or `None` for a refusal
/// that closes with no such pointer at all.
pub fn refusal_authorization_id(message: &str) -> Option<&str> {
    message
        .rsplit_once(POINTER_API)
        .map(|(_, authorization_id)| authorization_id)
        .filter(|authorization_id| !authorization_id.is_empty())
}

/// Assert that `message` states `sentence` and CLOSES with the pointer at the authorization
/// details of that decision — the console of `console_region` and the API to read them from,
/// naming one per-request authorization id in both — and answer that id.
///
/// The ONE reader of such a refusal in this crate, so every suite asserting one asserts the
/// same text: the id is minted per refused request and so is read out of the message rather
/// than written down, and every other character is compared. The clause opens with the full
/// stop that ends the sentence it closes, so a sentence this service closes with one of its own
/// — a refusal stated ON a resource — is separated from the clause by that one stop.
pub fn assert_refusal_pointer(
    case: &str,
    message: &str,
    sentence: &str,
    console_region: &str,
) -> String {
    let authorization_id = refusal_authorization_id(message).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected the refusal to close with the pointer at its \
             authorization details, got {message:?}"
        )
    });
    assert!(
        authorization_id
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit()),
        "case {case:?}: expected the authorization id to be spelled in lowercase \
         alphanumerics, got {authorization_id:?} in {message:?}"
    );
    let clause = pointer_clause(console_region, authorization_id);
    let expected = match sentence.ends_with('.') {
        true => format!("{sentence}{}", clause.trim_start_matches('.')),
        false => format!("{sentence}{clause}"),
    };
    assert_eq!(
        message, expected,
        "case {case:?}: expected the refusal to state {sentence:?} and to close with the \
         pointer at its authorization details"
    );
    authorization_id.to_string()
}

/// The body `DescribeInstanceTypes` answers for exactly one instance type, as that call's
/// own 200, signed for `region`.
///
/// The ONE hop for a suite that reads what the catalog publishes about a type, beside the
/// readers below, so every such suite asks for a type the same way.
pub async fn described_instance_type(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    instance_type: &str,
) -> String {
    let (status, body) = call(
        router,
        region,
        "DescribeInstanceTypes",
        &indexed("InstanceType", &[instance_type]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 for {instance_type}, got {status} with body {body}"
    );
    body
}

/// The megabits in a megabyte, which is all that separates the `Mbps` figures of
/// `EbsOptimizedInfo` from its `MB/s` ones.
///
/// Here rather than in one suite because more than one suite reads both units of the same
/// published bandwidth, and the two readings only agree if they divide by the one figure.
pub const MEGABITS_PER_MEGABYTE: f64 = 8.0;

/// One member of a reported structure, or a panic naming the case when it is absent.
///
/// Beside [`element`], which answers `None` for an absent member: a suite that asserts what a
/// published row serves needs the ABSENCE to fail the case rather than to read as an empty
/// string, and needs the case named when it does.
pub fn required(case: &str, xml: &str, name: &str) -> String {
    element(xml, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> reported, got {xml}"))
}

/// The same member read as a number, so a figure a suite compares is never compared as text.
pub fn number(case: &str, xml: &str, name: &str) -> f64 {
    let text = required(case, xml, name);
    text.parse()
        .unwrap_or_else(|_| panic!("case {case:?}: <{name}> must be a number, got {text:?}"))
}

/// The six `EbsOptimizedInfo` readings of one instance type, against the four figures
/// `(sustained Mbps, sustained IOPS, Mbps it reaches, IOPS it reaches)` AWS publishes for it.
///
/// The two throughput members are the bandwidth ones in the other unit — a megabyte being
/// [`MEGABITS_PER_MEGABYTE`] megabits — which is exactly how the published table's Mbps and
/// MB/s columns relate, so one claim covers all six readings and no suite can assert the two
/// units inconsistently.
pub fn assert_published_ebs(case: &str, body: &str, ebs: (f64, f64, f64, f64)) {
    let ebs_info = required(case, body, "ebsInfo");
    let performance = required(case, &ebs_info, "ebsOptimizedInfo");
    let (baseline_mbps, baseline_iops, maximum_mbps, maximum_iops) = ebs;
    for (member, expected) in [
        ("baselineBandwidthInMbps", baseline_mbps),
        ("baselineIops", baseline_iops),
        ("maximumBandwidthInMbps", maximum_mbps),
        ("maximumIops", maximum_iops),
        (
            "baselineThroughputInMBps",
            baseline_mbps / MEGABITS_PER_MEGABYTE,
        ),
        (
            "maximumThroughputInMBps",
            maximum_mbps / MEGABITS_PER_MEGABYTE,
        ),
    ] {
        let actual = number(case, &performance, member);
        assert!(
            (actual - expected).abs() < 0.001,
            "case {case:?}: expected <{member}> {expected}, got {actual}"
        );
    }
}

/// The text of the member at `path` inside the one reported instance type of `body`, or
/// `None` when the type reports no such member.
///
/// `path` names the members to walk through, outermost first (`["ebsInfo",
/// "ebsOptimizedInfo", "baselineIops"]`), and the walk starts at the element that carries an
/// `<instanceType>` of its own — the reported type. Reading the TREE rather than the text is
/// what keeps a member inside the structure it belongs to: an `EbsInfo$EbsCards` entry
/// carries a `baselineBandwidthInMbps` of its own beside the instance's.
pub fn reported_instance_type_member(case: &str, body: &str, path: &[&str]) -> Option<String> {
    let parsed = super::wire::document(case, body);
    let item = reported_instance_type(case, &parsed, body);
    let (member, enclosing) = path
        .split_last()
        .unwrap_or_else(|| panic!("case {case:?}: a member path cannot be empty"));
    let mut node = item;
    for name in enclosing {
        node = super::wire::child(node, name)?;
    }
    super::wire::child_text(node, member)
}

/// The same member, or a panic naming the case when the reported type carries none.
///
/// Beside [`reported_instance_type_member`], which answers `None` for an absent member: a suite
/// that asserts what a published catalog row serves needs the ABSENCE to fail the case rather
/// than to read as an empty string, and needs the case named when it does. Here rather than in
/// one suite because every suite that reads a published row needs this reading of it.
pub fn required_instance_type_member(case: &str, body: &str, path: &[&str]) -> String {
    reported_instance_type_member(case, body, path)
        .unwrap_or_else(|| panic!("case {case:?}: no {path:?} reported, got {body}"))
}

/// The same member read as a number, so a figure a suite compares is never compared as text.
pub fn instance_type_member_number(case: &str, body: &str, path: &[&str]) -> f64 {
    let text = required_instance_type_member(case, body, path);
    text.parse()
        .unwrap_or_else(|_| panic!("case {case:?}: {path:?} must be a number, got {text:?}"))
}

/// The entries of the list member at `path` of the one reported instance type, in the order
/// the type reported them.
pub fn reported_instance_type_list(case: &str, body: &str, path: &[&str]) -> Vec<String> {
    let parsed = super::wire::document(case, body);
    let item = reported_instance_type(case, &parsed, body);
    let mut node = item;
    for name in path {
        node = super::wire::child(node, name)
            .unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"));
    }
    node.children()
        .filter(roxmltree::Node::is_element)
        .map(|entry| entry.text().unwrap_or_default().to_string())
        .collect()
}

/// The core counts a size whose cores are spread over several memory domains publishes
/// (`VCpuInfo$ValidCores`): every count up to the cores of ONE of its domains, and above that
/// the multiples of them, up to the size's own `cores`.
///
/// Here, beside the rest of the plumbing every suite shares, because more than one suite reads
/// that ladder — a suite that writes the filter itself drifts from the others. The suites that
/// still spell a complex ladder of their own (`published_compute_complex_cores_and_adapter_forms`,
/// `published_card_queue_core_and_attachment_facts`,
/// `published_fpga_and_graphics_family_card_rows`) read the same shape and belong here too.
pub fn core_counts_in_domains_of(cores: i64, domain_cores: i64) -> Vec<i64> {
    (1..=cores)
        .filter(|count| *count <= domain_cores || count % domain_cores == 0)
        .collect()
}

/// The core counts a size whose memory domain hands ITS cores out in PAIRS publishes
/// (`VCpuInfo$ValidCores`): the even counts of one domain from [`PAIRED_DOMAIN_MINIMUM_CORES`]
/// up, and above that the multiples of a whole domain, up to the size's own `cores`.
///
/// The ladder of a width whose domain is wide enough for its cores to be configured a pair at a
/// time, which is what the widest sizes of a host publish beside the plain ladder above.
pub fn paired_core_counts_in_domains_of(cores: i64, domain_cores: i64) -> Vec<i64> {
    (1..=cores)
        .filter(|count| {
            *count >= PAIRED_DOMAIN_MINIMUM_CORES
                && ((*count <= domain_cores && count % PAIRED_DOMAIN_CORE_STEP == 0)
                    || count % domain_cores == 0)
        })
        .collect()
}

/// The step the published counts INSIDE such a domain go up in: its cores are configured a PAIR
/// at a time.
const PAIRED_DOMAIN_CORE_STEP: i64 = 2;

/// And the smallest count such a width publishes, inside a domain as well as above it.
const PAIRED_DOMAIN_MINIMUM_CORES: i64 = 4;

/// The one reported instance type of a parsed body: the element that carries an
/// `<instanceType>` of its own, so a member is never read out of a shape that merely shares
/// its name.
fn reported_instance_type<'a, 'i>(
    case: &str,
    parsed: &'a roxmltree::Document<'i>,
    body: &str,
) -> roxmltree::Node<'a, 'i> {
    parsed
        .descendants()
        .find(|node| {
            node.is_element() && super::wire::child(*node, "instanceType").is_some()
        })
        .unwrap_or_else(|| panic!("case {case:?}: no reported instance type in {body}"))
}

/// EVERY `<item>` of the reported instance type's `networkCards` list, in the order the type
/// reported them, each as its member names and their text.
///
/// Here, beside the rest of the plumbing every suite shares, because the readers above answer
/// the FIRST entry of a list of structures alone, and a type whose host carries one card per
/// processor socket is exactly the case where each entry has to be read.
pub fn reported_network_cards(
    case: &str,
    body: &str,
) -> Vec<std::collections::BTreeMap<String, String>> {
    let parsed = super::wire::document(case, body);
    let item = reported_instance_type(case, &parsed, body);
    let cards = super::wire::child(item, "networkInfo")
        .and_then(|network| super::wire::child(network, "networkCards"))
        .unwrap_or_else(|| panic!("case {case:?}: no networkCards reported, got {body}"));
    cards
        .children()
        .filter(roxmltree::Node::is_element)
        .map(|card| {
            card.children()
                .filter(roxmltree::Node::is_element)
                .map(|member| {
                    (
                        member.tag_name().name().to_string(),
                        member.text().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .collect()
}

/// The `ResourceId.N` and `Tag.N.*` form fields of a tagging request (`CreateTags` and
/// `DeleteTags`), as ec2Query flattens the `Resources` and `Tags` lists into indexed keys.
///
/// Lives here, beside the plumbing every suite shares, because more than one suite drives the
/// tag plane: both halves of it are asked for the one way rather than once per suite.
pub fn tagging(resource_id: &str, tags: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut params = vec![("ResourceId.1".to_string(), resource_id.to_string())];
    for (position, (key, value)) in tags.iter().enumerate() {
        params.push((format!("Tag.{}.Key", position + 1), (*key).to_string()));
        params.push((format!("Tag.{}.Value", position + 1), (*value).to_string()));
    }
    params
}

/// One row of a `DescribeTags` report: the resource, the kind it is reported under, and the
/// tag — `(resourceId, resourceType, key, value)`.
pub type DescribedTag = (String, String, String, String);

/// The `TagSpecification.1.*` form fields that assign `tags` to the one resource of
/// `resource_type` a create mints, and nothing at all for a create that assigns none.
///
/// Beside the tag-plane plumbing above, so a suite that seeds a resource's tags at its create
/// and a suite that writes them afterwards ask for them the same way.
pub fn tag_specification(resource_type: &str, tags: &[(&str, &str)]) -> Vec<(String, String)> {
    tag_specifications(&[(resource_type, tags)])
}

/// The `TagSpecification.N.*` form fields of a whole `TagSpecifications` list — one entry per
/// resource type the create assigns tags to, numbered from 1 as ec2Query numbers a list, and
/// an entry carrying no tag at all left out.
///
/// The general form of [`tag_specification`], which is this with a single entry: a create that
/// tags more than one of the resources it mints (an instance and its volumes) asks for them
/// the same way one that tags a single resource does.
///
/// The EMITTED entries are what is numbered, so the list a request carries is contiguous from
/// 1 whichever of the entries given carried no tag at all — an ec2Query list with a position
/// missing is not the list the caller asked for.
pub fn tag_specifications(entries: &[(&str, &[(&str, &str)])]) -> Vec<(String, String)> {
    let mut params = Vec::new();
    let mut index = 0;
    for (resource_type, tags) in entries {
        if tags.is_empty() {
            continue;
        }
        index += 1;
        params.push((
            format!("TagSpecification.{index}.ResourceType"),
            (*resource_type).to_string(),
        ));
        for (tag_position, (key, value)) in tags.iter().enumerate() {
            params.push((
                format!("TagSpecification.{index}.Tag.{}.Key", tag_position + 1),
                (*key).to_string(),
            ));
            params.push((
                format!("TagSpecification.{index}.Tag.{}.Value", tag_position + 1),
                (*value).to_string(),
            ));
        }
    }
    params
}

/// What `DescribeTags` reports for `resource_id`, as a set — "the order of the elements in the
/// response … might vary" (`DescribeTags`), so nothing a suite asserts depends on it.
pub async fn tag_report(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    resource_id: &str,
) -> std::collections::BTreeSet<DescribedTag> {
    let (status, body) = call(
        router,
        region,
        "DescribeTags",
        &filters(&[("resource-id", &[resource_id])]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeTags must succeed, got {status} with body {body}"
    );
    let parsed = super::wire::document(case, &body);
    super::wire::set_items(parsed.root_element(), "tagSet")
        .into_iter()
        .map(|item| {
            let text = |name: &str| super::wire::child_text(item, name).unwrap_or_default();
            (
                text("resourceId"),
                text("resourceType"),
                text("key"),
                text("value"),
            )
        })
        .collect()
}
