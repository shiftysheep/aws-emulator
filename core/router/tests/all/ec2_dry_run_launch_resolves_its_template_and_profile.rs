// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose rule is read, over wider tables, in the crate that
//! owns the operation it drove.
//!
//! What it held was the two halves of one rule about a `DryRun` Amazon EC2 launch: that the
//! EFFECTIVE launch specification — the launch template version's parameters overlaid with the
//! members the request carries itself ("any additional parameters that you specify for the new
//! instance overwrite the corresponding parameters included in the launch template",
//! `RunInstancesRequest$LaunchTemplate`) — resolves `IamInstanceProfile` against the records IAM
//! really holds, refusing the whole launch `InvalidParameterValue` for a `Name` the account's IAM
//! holds no profile under; and that a launch whose members are all usable is answered 412
//! `DryRunOperation` and mints nothing, while the identical request without the flag launches and
//! gives every instance it mints that profile.
//!
//! Both halves are read in the EC2 crate's own test target, each over a table wider than the one
//! here, with IAM mounted beside Amazon EC2 on one engine exactly as `core/router/src/lib.rs`
//! mounts them:
//! `services/service-com-amazonaws-ec2-amazonec2/tests/all/run_instances_template_instance_profile.rs`
//! reads the overlay and the profile refusal over both sides of the overlay, every version
//! reference, both template keys and both spellings of the reference, and
//! `services/service-com-amazonaws-ec2-amazonec2/tests/all/dry_run_probe_against_request_validation.rs`
//! and `.../dry_run_probe_decides_on_iam.rs` read where the flag is answered among an operation's
//! own checks — the instance-profile row included — each with the same request made again WITHOUT
//! the flag. So nothing this file asserted is unasserted now.
//!
//! Why it is empty rather than kept: this crate's one integration-test target links every service
//! crate and every router suite, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A suite whose rule is spanned in a crate target that CAN carry it is where that
//! reach is bought most cheaply, which is what the husks beside it
//! (`ec2_instance_profile_resolved_at_launch`, `ec2_image_organization_path_stamping`) record
//! too.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
