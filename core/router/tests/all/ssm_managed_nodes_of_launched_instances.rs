// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the ASSEMBLED router, of a rule the owning
//! crate pins over a wider table. It is kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: a client resolving an image id through a Systems Manager public parameter,
//! building a role and an instance profile through IAM, launching through Amazon EC2 and then
//! asking Systems Manager which of those instances are MANAGED NODES. The RULE behind every row
//! — an instance is a managed node exactly when the three components that own the evidence say
//! so (Amazon EC2 holds it running and associated with an instance profile, and IAM holds that
//! profile carrying a role Amazon EC2 may act as whose policies let the agent perform the call
//! it registers with), reported a span after the launch with `PingStatus` `Online`,
//! `ResourceType` `EC2Instance`, a `LastPingDateTime`, the image's `PlatformType` and the
//! role's name as `IamRole`, while an instance running as no such profile is absent from the
//! report though Amazon EC2 goes on holding it running — is stated and spanned over a WIDER
//! table by the owning crate's own
//! `services/service-com-amazonaws-ssm-amazonssm/tests/all/ec2_managed_node_registration.rs`:
//! the managed-policy attachment, the inline statement, the inline wildcard, no policy at all,
//! an explicit deny beside a wildcard grant, a role another service may act as, no instance
//! profile, a profile IAM no longer holds, each platform of the launching image, the node's
//! regional scope, its inventory item, its tags and an association running on it — each driven
//! through the same wires (`ec2Query` for Amazon EC2, `awsQuery` for IAM, `awsJson1_1` for
//! Systems Manager) against a router that crate's own test target assembles with those three
//! services mounted on one engine. So what this file added was the ASSEMBLED router, which is
//! the axis the sibling husks of this directory record as the one to give up first.
//!
//! Why it is empty: this one test target links every service crate of the workspace and every
//! suite of this directory, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release. A second driving of a rule the owning crate already pins over a wider table is the
//! coverage that costs that binary the most and buys the least. It asserts nothing, on purpose,
//! and the next change to touch this directory should delete the file.
