//! Snapshot setup for the resources steps.
use super::*;

/// Prepares `step` when it belongs here; returns whether it did.
pub(super) fn prepare(this: &mut Workspace, step: &str, cx: &mut Context<Workspace>) -> bool {
    match step {
        "resources-hover" | "resources-selected-hover" | "sidebar-hover" => {
            super::prepare(this, "resources", cx);
        }
        "resources-link" | "findings-link" => {
            super::prepare(
                this,
                if step == "resources-link" {
                    "resources-guide-preview"
                } else {
                    "findings-markdown"
                },
                cx,
            );
            this.ask_open_link("https://example.invalid/document", cx);
        }
        "resources-empty" => {
            this.resources.store = crate::resource::Resources::default();
            this.select_tool(Tool::Resources, cx);
        }
        "resources"
        | "resources-credential"
        | "resources-variable"
        | "resources-no-match"
        | "resources-edit"
        | "resources-secret-visible"
        | "resources-secret-detail-visible"
        | "resources-guide-edit"
        | "resources-guide-info"
        | "resources-usage"
        | "resources-guide-preview"
        | "resources-markdown-menu"
        | "resources-list"
        | "resources-type-menu"
        | "resources-new-menu"
        | "resources-unsaved"
        | "resources-delete" => {
            // Filters set by an earlier step (resources-no-match) would hide the record this one
            // shows; start every other resource step from the unfiltered list.
            if step != "resources-no-match" {
                let view = cx.entity().downgrade();
                let main = this.main_window;
                cx.defer(move |cx| {
                    main.update(cx, |_, window, cx| {
                        view.update(cx, |this, cx| this.clear_resource_filters(window, cx))
                            .ok();
                    })
                    .ok();
                });
            }
            this.resources.store = crate::resource::Resources::default();
            for resource in [
                crate::resource::Resource { name:"login.guide".into(), kind:crate::resource::ResourceKind::Guide, description:"Sandbox sign-in instructions".into(), value:"## Sign in\n\n1. Use the test account for this project.\n2. Fill the password with `{{recon:login.password}}`.\n3. Ask for a fresh verification code when `login.otp` expires.\n\n### Test identity\n\nThe account belongs to the sandbox environment. Use `test.organization_id` when selecting the test organization.".into(), ..Default::default() },
                crate::resource::Resource { name:"login.password".into(), kind:crate::resource::ResourceKind::Credential, description:"Sandbox test account password".into(), value:"snapshot-example-password".into(), ..Default::default() },
                crate::resource::Resource { name:"login.otp".into(), kind:crate::resource::ResourceKind::Credential, description:"Current verification code".into(), expires_at:Some(1), ..Default::default() },
                crate::resource::Resource { name:"acme.endpoint.accounts".into(), kind:crate::resource::ResourceKind::Variable, description:"Accounts API 的 Sandbox 服务地址".into(), value:"https://example.com".into(), ..Default::default() },
                crate::resource::Resource { name:"test.organization_id".into(), kind:crate::resource::ResourceKind::Variable, description:"Organization used for this project's tests".into(), value:"9d677cae-7653-4e06-9eb1-01a13f3b9042".into(), ..Default::default() },
            ] { this.resources.store.upsert(resource).unwrap(); }
            this.select_tool(Tool::Resources, cx);
            let mut resource = this
                .resources
                .store
                .get(
                    if step == "resources"
                        || step == "resources-markdown-menu"
                        || step.starts_with("resources-guide-")
                    {
                        "login.guide"
                    } else if step == "resources-variable" {
                        "acme.endpoint.accounts"
                    } else {
                        "login.password"
                    },
                )
                .cloned()
                .unwrap();
            if step == "resources-usage" {
                resource.description =
                    "Sandbox sign-in password.\nUse only for this project.\nDelete after testing."
                        .into();
            }
            this.show_snapshot_resource(resource.id, cx);
            if step == "resources-edit"
                || step == "resources-secret-visible"
                || step == "resources-usage"
                || step == "resources-unsaved"
                || step.starts_with("resources-guide-")
            {
                let view = cx.entity().downgrade();
                let main = this.main_window;
                let dirty = step == "resources-unsaved";
                cx.defer(move |cx| {
                    main.update(cx, |_, window, cx| {
                        view.update(cx, |this, cx| {
                            this.populate_resource(Some(&resource), window, cx);
                            if dirty {
                                this.mark_snapshot_resource_dirty(cx);
                            }
                        })
                        .ok();
                    })
                    .ok();
                });
            }
        }
        _ => return false,
    }
    true
}
