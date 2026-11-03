use gpui_kit::SharedString;

pub(super) fn port_failure(port: u16, error: &std::io::Error) -> (SharedString, bool) {
    match error.kind() {
        std::io::ErrorKind::AddrInUse => (
            rust_i18n::t!("ui.feedback.port_in_use", port = (port).to_string())
                .to_string()
                .into(),
            true,
        ),
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::AddrNotAvailable => (
            rust_i18n::t!(
                "ui.feedback.port_unavailable",
                port = (port).to_string(),
                error = (error).to_string()
            )
            .to_string()
            .into(),
            true,
        ),
        _ => (error.to_string().into(), false),
    }
}
