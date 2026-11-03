use gpui_kit::{AssetSource, Result, SharedString};
use std::borrow::Cow;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Sidebar,
    Plus,
    Close,
    Check,
    ChevronLeft,
    ChevronRight,
    Search,
    Send,
    Repeat,
    Stop,
    Copy,
    Wrap,
    Gear,
    Palette,
    Type,
    Braces,
    Exchange,
    Plug,
    ArrowUp,
    ArrowDown,
    Route,
    Clock,
    Log,
    Bolt,
    Trash,
    Help,
    Undo,
    Spinner,
    ChevronDown,
    ChevronUp,
    Columns,
    Eye,
    EyeOff,
    Info,
    Rows,
    Tabs,
    Hand,
    Globe,
    Crosshair,
    Target,
    Diff,
    Folder,
    Ellipsis,
    Grid,
    Pause,
    Flag,
    Book,
    Pencil,
    Key,
}
impl Icon {
    pub fn path(self) -> SharedString {
        SharedString::new_static(match self {
            Icon::Sidebar => "icons/sidebar.svg",
            Icon::Plus => "icons/plus.svg",
            Icon::Close => "icons/close.svg",
            Icon::Check => "icons/check.svg",
            Icon::Trash => "icons/trash.svg",
            Icon::ChevronLeft => "icons/chevron-left.svg",
            Icon::ChevronRight => "icons/chevron-right.svg",
            Icon::Search => "icons/search.svg",
            Icon::Send => "icons/send.svg",
            Icon::Repeat => "icons/repeat.svg",
            Icon::Stop => "icons/stop.svg",
            Icon::Copy => "icons/copy.svg",
            Icon::Wrap => "icons/wrap.svg",
            Icon::Gear => "icons/gear.svg",
            Icon::Palette => "icons/palette.svg",
            Icon::Type => "icons/type.svg",
            Icon::Braces => "icons/braces.svg",
            Icon::Exchange => "icons/exchange.svg",
            Icon::Plug => "icons/plug.svg",
            Icon::ArrowUp => "icons/arrow-up.svg",
            Icon::ArrowDown => "icons/arrow-down.svg",
            Icon::Route => "icons/route.svg",
            Icon::Clock => "icons/clock.svg",
            Icon::Log => "icons/log.svg",
            Icon::Bolt => "icons/bolt.svg",
            Icon::Help => "icons/help.svg",
            Icon::Undo => "icons/undo.svg",
            Icon::Spinner => "icons/spinner.svg",
            Icon::ChevronDown => "icons/chevron-down.svg",
            Icon::ChevronUp => "icons/chevron-up.svg",
            Icon::Eye => "icons/reveal.svg",
            Icon::EyeOff => "icons/conceal.svg",
            Icon::Info => "icons/about.svg",
            Icon::Columns => "icons/columns.svg",
            Icon::Rows => "icons/rows.svg",
            Icon::Tabs => "icons/tabs.svg",
            Icon::Hand => "icons/hand.svg",
            Icon::Globe => "icons/globe.svg",
            Icon::Crosshair => "icons/crosshair.svg",
            Icon::Target => "icons/target.svg",
            Icon::Diff => "icons/diff.svg",
            Icon::Folder => "icons/folder.svg",
            Icon::Ellipsis => "icons/ellipsis.svg",
            Icon::Grid => "icons/grid.svg",
            Icon::Pause => "icons/pause.svg",
            Icon::Flag => "icons/flag.svg",
            Icon::Book => "icons/book.svg",
            Icon::Pencil => "icons/pencil.svg",
            Icon::Key => "icons/key.svg",
        })
    }
}
const ICONS: &[(&str, &str)] = &[
    // Own names, so Kit's eye in password inputs keeps its artwork. Drawn on a 24 px grid;
    // 2.25 there is the 1.5 px stroke of the 16 px icons.
    (
        "icons/about.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6.25"/><path d="M8 7.25v3.5"/><circle cx="8" cy="5" r=".5" fill="black" stroke="none"/></svg>"#,
    ),
    (
        "icons/reveal.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0"/><circle cx="12" cy="12" r="3"/></svg>"#,
    ),
    (
        "icons/conceal.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2.25" stroke-linecap="round" stroke-linejoin="round"><path d="M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.747 10.747 0 0 1-1.444 2.49"/><path d="M14.084 14.158a3 3 0 0 1-4.242-4.242"/><path d="M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143"/><path d="m2 2 20 20"/></svg>"#,
    ),
    (
        "icons/key.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="10.5" cy="5.5" r="3.25"/><path d="M8.2 7.8L2.25 13.75v-3l2-2h2l1.95-1.95"/><circle cx="11.25" cy="4.75" r=".5" fill="black" stroke="none"/></svg>"#,
    ),
    (
        "icons/pencil.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M10.75 2.75l2.5 2.5L5.5 13H3v-2.5z"/><path d="M9.25 4.25l2.5 2.5"/></svg>"#,
    ),
    (
        "icons/flag.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 14.25V2.5"/><path d="M3.5 3h8.75l-1.9 3.25 1.9 3.25H3.5"/></svg>"#,
    ),
    (
        "icons/book.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12.75V3.5A1.5 1.5 0 0 1 4.5 2h8.25v9.25H4.5A1.5 1.5 0 0 0 3 12.75a1.5 1.5 0 0 0 1.5 1.5h8.25"/><path d="M6 5.25h4"/></svg>"#,
    ),
    (
        "icons/folder.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M2 5A1.5 1.5 0 0 1 3.5 3.5h2.7c.4 0 .78.16 1.06.44L8.5 5.1h4A1.5 1.5 0 0 1 14 6.6v4.9A1.5 1.5 0 0 1 12.5 13h-9A1.5 1.5 0 0 1 2 11.5z"/></svg>"#,
    ),
    (
        "icons/ellipsis.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="black" stroke="none"><circle cx="3.25" cy="8" r="1.1"/><circle cx="8" cy="8" r="1.1"/><circle cx="12.75" cy="8" r="1.1"/></svg>"#,
    ),
    (
        "icons/grid.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="2.5" y="2.5" width="4.5" height="4.5" rx="1"/><rect x="9" y="2.5" width="4.5" height="4.5" rx="1"/><rect x="2.5" y="9" width="4.5" height="4.5" rx="1"/><rect x="9" y="9" width="4.5" height="4.5" rx="1"/></svg>"#,
    ),
    (
        "icons/pause.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round"><path d="M5.75 3.5v9M10.25 3.5v9"/></svg>"#,
    ),
    (
        "icons/globe.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/><path d="M2 8h12"/><path d="M8 2a9 9 0 0 1 0 12"/><path d="M8 2a9 9 0 0 0 0 12"/></svg>"#,
    ),
    (
        "icons/diff.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M5.5 2.5H2.25v11H5.5M10.5 2.5h3.25v11H10.5M4.5 8h2.75M10.75 6.5v3M9.25 8h3"/></svg>"#,
    ),
    (
        "icons/crosshair.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="5"/><path d="M8 1v2.5"/><path d="M8 12.5V15"/><path d="M1 8h2.5"/><path d="M12.5 8H15"/></svg>"#,
    ),
    (
        "icons/target.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="5.5"/><circle cx="8" cy="8" r="1.75"/><path d="M8 1v1.75"/><path d="M8 13.25V15"/><path d="M1 8h1.75"/><path d="M13.25 8H15"/></svg>"#,
    ),
    (
        "icons/hand.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M11.5 7.25V4.5a1.25 1.25 0 0 0-2.5 0v2.5"/><path d="M9 6.5V3a1.25 1.25 0 0 0-2.5 0v3.5"/><path d="M6.5 6.75V4.5a1.25 1.25 0 0 0-2.5 0V9.5a4.75 4.75 0 0 0 9.5 0V7.5a1.25 1.25 0 0 0-2.5 0"/></svg>"#,
    ),
    (
        "icons/columns.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="1.75" y="3" width="12.5" height="10" rx="2"/><path d="M8 3v10"/></svg>"#,
    ),
    (
        "icons/rows.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="1.75" y="3" width="12.5" height="10" rx="2"/><path d="M1.75 8h12.5"/></svg>"#,
    ),
    (
        "icons/tabs.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="1.75" y="5.5" width="12.5" height="7.5" rx="2"/><path d="M1.75 7.5V4c0-.4.35-.75.75-.75h4V5.5"/><path d="M6.5 3.25h3.75c.4 0 .75.35.75.75v1.5"/></svg>"#,
    ),
    (
        "icons/palette.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M8 2.25a5.75 5.75 0 1 0 0 11.5c.9 0 1.25-.6 1.25-1.15 0-.5-.35-.9-.35-1.35 0-.5.4-.85.9-.85h1.2a3 3 0 0 0 3-3A5.75 5.75 0 0 0 8 2.25z"/><circle cx="5.5" cy="7" r=".9"/><circle cx="9" cy="5.25" r=".9"/></svg>"#,
    ),
    (
        "icons/type.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M3 3.5h10"/><path d="M8 3.5v9"/><path d="M6 12.5h4"/></svg>"#,
    ),
    (
        "icons/check.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M3.25 8.5l3.25 3.25L12.75 5"/></svg>"#,
    ),
    (
        "icons/braces.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M6 2.5c-1.5 0-2 .8-2 2v1.5c0 1-.6 1.5-1.5 2 .9.5 1.5 1 1.5 2V11.5c0 1.2.5 2 2 2"/><path d="M10 2.5c1.5 0 2 .8 2 2v1.5c0 1 .6 1.5 1.5 2-.9.5-1.5 1-1.5 2V11.5c0 1.2-.5 2-2 2"/></svg>"#,
    ),
    (
        "icons/exchange.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 5.5h11"/><path d="M11 3l2.5 2.5L11 8"/><path d="M13.5 10.5h-11"/><path d="M5 8l-2.5 2.5L5 13"/></svg>"#,
    ),
    (
        "icons/plug.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M5.5 2v3M10.5 2v3M3.5 5h9M4.5 5v2.5a3.5 3.5 0 0 0 7 0V5M8 11v3"/></svg>"#,
    ),
    (
        "icons/trash.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M2.75 4.25h10.5"/><path d="M6.25 4.25V3c0-.55.45-1 1-1h1.5c.55 0 1 .45 1 1v1.25"/><path d="M12.25 4.25l-.6 8.4c-.05.75-.65 1.35-1.4 1.35H5.75c-.75 0-1.35-.6-1.4-1.35l-.6-8.4"/><path d="M6.75 7v4"/><path d="M9.25 7v4"/></svg>"#,
    ),
    (
        "icons/sidebar.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="1.75" y="3" width="12.5" height="10" rx="2.5"/><path d="M6 3v10"/></svg>"#,
    ),
    (
        "icons/plus.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3.5v9M3.5 8h9"/></svg>"#,
    ),
    (
        "icons/close.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M5 5l6 6M11 5l-6 6"/></svg>"#,
    ),
    (
        "icons/chevron-left.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M10.25 3.5L5.25 8l5 4.5"/></svg>"#,
    ),
    (
        "icons/undo.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 4.5v4h4"/><path d="M13.5 11.5a6 6 0 0 0-10-4.5L2.5 8.5"/></svg>"#,
    ),
    (
        "icons/spinner.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"><path d="M8 2.5a5.5 5.5 0 1 1-5.5 5.5"/></svg>"#,
    ),
    (
        "icons/chevron-down.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 5.75L8 10.75l4.5-5"/></svg>"#,
    ),
    (
        "icons/chevron-up.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 10.25L8 5.25l4.5 5"/></svg>"#,
    ),
    (
        "icons/chevron-right.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M5.75 3.5L10.75 8 5.75 12.5"/></svg>"#,
    ),
    (
        "icons/help.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/><path d="M6.15 6.3a1.9 1.9 0 1 1 2.6 1.8c-.5.3-.75.7-.75 1.25v.15"/><path d="M8 11.7v.05"/></svg>"#,
    ),
    (
        "icons/search.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="7.25" cy="7.25" r="4.25"/><path d="M10.5 10.5l3 3"/></svg>"#,
    ),
    (
        "icons/send.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M13 3L7.6 8.4"/><path d="M13.5 2.5L9.5 13.5 7 9 2.5 6.5z"/></svg>"#,
    ),
    (
        "icons/repeat.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M2.75 6.5v-1a2 2 0 0 1 2-2h8.5M11 1.75l2.25 1.75L11 5.25M13.25 9.5v1a2 2 0 0 1-2 2h-8.5M5 10.75l-2.25 1.75L5 14.25"/></svg>"#,
    ),
    (
        "icons/stop.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="black" stroke="none"><rect x="4" y="4" width="8" height="8" rx="1.8"/></svg>"#,
    ),
    (
        "icons/copy.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="5.5" y="5.5" width="8" height="8" rx="2"/><path d="M10.5 5.5v-1a2 2 0 0 0-2-2h-4a2 2 0 0 0-2 2v4a2 2 0 0 0 2 2h1"/></svg>"#,
    ),
    (
        "icons/wrap.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 2.5h11"/><path d="M2.5 6.5h8a2.5 2.5 0 0 1 0 5H8"/><path d="M9.5 9.5L8 11.5l1.5 2"/></svg>"#,
    ),
    (
        "icons/gear.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M6.96 2.09L9.04 2.09L9.54 3.77L10.89 4.55L12.60 4.14L13.64 5.95L12.43 7.22L12.43 8.78L13.64 10.05L12.60 11.86L10.89 11.45L9.54 12.23L9.04 13.91L6.96 13.91L6.46 12.23L5.11 11.45L3.40 11.86L2.36 10.05L3.57 8.78L3.57 7.22L2.36 5.95L3.40 4.14L5.11 4.55L6.46 3.77Z"/><circle cx="8" cy="8" r="2"/></svg>"#,
    ),
    (
        "icons/arrow-up.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M8 12.5v-9M4 7.5L8 3.5l4 4"/></svg>"#,
    ),
    (
        "icons/arrow-down.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3.5v9M4 8.5l4 4 4-4"/></svg>"#,
    ),
    (
        "icons/route.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="5.75" y="2.75" width="4.5" height="10.5" rx="1.5"/><path d="M1.5 8h4.25M10.25 8h4.25M12.5 6l2 2-2 2"/></svg>"#,
    ),
    (
        "icons/log.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M6.25 3.5h7M6.25 8h7M6.25 12.5h7"/><g fill="black" stroke="none"><circle cx="2.75" cy="3.5" r=".9"/><circle cx="2.75" cy="8" r=".9"/><circle cx="2.75" cy="12.5" r=".9"/></g></svg>"#,
    ),
    (
        "icons/clock.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="5.25"/><path d="M8 5V8l2 1.5"/></svg>"#,
    ),
    (
        "icons/bolt.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M9.25 1.75L3.75 9.5H7.5l-.75 4.75 5.5-7.75H8.5z"/></svg>"#,
    ),
];
pub struct Assets;
impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, body)) = ICONS.iter().find(|(name, _)| *name == path) {
            return Ok(Some(Cow::Borrowed(body.as_bytes())));
        }
        gpui_kit::assets::Assets.load(path)
    }
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(
            ICONS
                .iter()
                .filter(|(name, _)| name.starts_with(path))
                .map(|(name, _)| SharedString::new_static(name)),
        );
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}
