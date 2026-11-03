use crate::finding::{Severity, Status};
use crate::theme::Theme;

pub(crate) fn format_bytes(bytes: usize) -> String {
    const KIB: f64 = 1024.0;
    let value = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if value < KIB * KIB {
        format!("{:.1} KB", value / KIB)
    } else {
        format!("{:.2} MB", value / (KIB * KIB))
    }
}
pub(crate) fn format_count(count: usize) -> String {
    let digits = count.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}
pub(crate) fn show_native_windows() -> bool {
    // Windows applies the initial placement and sizes its DirectX target when shown.
    // Captures still use GPUI readback, rather than OS screen recording.
    cfg!(windows) || !cfg!(feature = "snapshot") || std::env::var_os("RECON_SNAPSHOT").is_none()
}

pub(crate) fn items(count: usize) -> String {
    rust_i18n::t!(
        "ui.extra.item_count",
        p0 = (format_count(count)).to_string(),
        p1 = (if count == 1 { "" } else { "s" }).to_string()
    )
    .to_string()
}
pub(crate) fn result_count(visible: usize, total: usize) -> String {
    if visible == total {
        items(total)
    } else {
        format!("{} / {}", format_count(visible), format_count(total))
    }
}
pub(crate) fn format_millis(millis: u128) -> String {
    if millis < 1000 {
        format!("{millis} ms")
    } else {
        format!("{:.2} s", millis as f64 / 1000.0)
    }
}

pub(super) fn severity_colour(severity: Severity, theme: &Theme) -> gpui_kit::Rgba {
    match severity {
        Severity::Info => theme.tertiary,
        Severity::Low => theme.risk_low,
        Severity::Medium => theme.warning,
        Severity::High => theme.danger,
        Severity::Critical => theme.critical,
    }
}

pub(super) fn short_status(status: Status) -> &'static str {
    match status {
        Status::Remediated => "Fixed",
        Status::FalsePositive => "Not a bug",
        other => other.label(),
    }
}
