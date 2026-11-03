# Changelog

## Unreleased

- Hovering a column title in the Proxy history and Logger tables draws the edges of that column, so its width is visible.

- Data tables (HTTP history, WebSockets, Target, Intruder results) set their cells in the smaller text size, a step below a list's, so long methods and hosts no longer truncate.

- The Repeater's baseline comparison panel is removed (nothing in the app could pin a Repeater baseline any more; Comparer does the comparing). Saved sessions that still carry the old fields load as before, and adding a Repeater response to a finding saves the current response only.

- A cleartext request sent as HTTP/2 no longer goes out twice when the server is slow to answer: Recon first asks the server whether it speaks HTTP/2 on a connection that carries no request, and sends the request once, on the protocol it answered with. The Intruder results heading lines up with its rows in every column.

- The HTTP history table's cells use the same text size as the WebSockets, Target and Intruder tables. A WebSocket upgrade the destination refuses now names the address (`host:443 refused the connection`) instead of "`the host`".

- Short motion where it carries information: menus fade in over 110 ms, a new status-bar notice fades in over 160 ms, and a request that just arrived in Proxy history or a result that just arrived in Intruder flashes its row once (about 0.6 s). All of it is skipped when the system asks for reduced motion.

- Evidence can be added to a finding that has not been saved yet (it is saved first), and leaving a finding with evidence half-written asks you to add or cancel it instead of dropping it. ⌘W off the Repeater closes the window. The Dashboard's Recent work lists requests and MCP calls, not the findings already shown beside it, and lets a title take two lines. The WebSockets message table is built once per change instead of on every repaint. The Intruder results heading lines up with its rows in the payload column.

- Lists and tables keep a selected row inside their card in Proxy history, WebSockets, Intruder results, Projects and the MCP context list, as Resources and Findings do. The Projects page has the same head as Findings and Resources (search beside New, then the count). On MCP Tools, Projects and the MCP context the cards fill the page height, so the tools list scrolls inside its card instead of running past the window, and the context page has the same inset as the others. Stacked cards (history table over its message, WebSockets) are one inset apart.

- Split pages (Findings, Resources, MCP tools, Projects, Target, Comparer, and the message cards) keep the same space between their cards as between a card and the page edge.

- The Dashboard opens with five tiles instead of a text line and chips: Requests (with the host count), Findings (pending, with the top severities), Scope, Proxy and MCP (state and address). Each opens the page that holds it.

- New in Resources opens a menu of Instructions, Variable and Secret, so the type is chosen when the resource is created instead of following the list filter (⌘N still follows the filter).

- The add-evidence form asks only for a name (HTTP takes its host from the request, text is plain text), and a finding's Details, Evidence and History tabs are set a size larger. The Text card of that form has no line-number gutter.

- Fixes from a project-wide audit: a compressed WebSocket message that ends its deflate stream no longer freezes the proxy; deleting one history row no longer erases the older rows behind it on disk; reports list only the current project's findings and redact `Proxy-Authorization`, `X-Auth-Token`, `access_token` and JSON `password` values; a config file that does not parse is kept beside the file as `.unreadable` instead of being silently replaced by defaults; redirects to another origin never carry the original credentials; an emptied response body keeps `Content-Length: 0`; edited held responses get their new length; UTF-8 response headers pass through the proxy intact; requests to the proxy's own address are caught in any letter case or mapped form; HTTP/2 connections are limited to 32 concurrent streams, and a large download to an HTTP/2 browser is streamed in pace with the client instead of being held whole in memory; agents can no longer re-enable a tool without approval, read saved credentials through history filters or evidence, and `get_history` pages from the newest row as documented; shortcuts for Repeater tabs, redirects and request edits do nothing on other pages; the clear-history confirmation no longer follows you to another page; the Target detail no longer reformats both messages on every repaint. The Logger filter and scope matching no longer crash on CJK or other non-ASCII text, scope entries written as `host:port`, `[::1]` or `host.` now match, a chunked request keeps its framing when Content-Length is updated, cookie flags are read from the attributes and not from the cookie's name or path, HAR bodies are decoded and their stale encoding and length headers dropped, the diff gives up after 150 ms instead of freezing the window, Intruder refreshes its outliers in batches on large runs, approvals show what the agent asked to change, held-request edits and `set_scope` are checked against the guardrails, error messages, history fields and evidence labels shown to an agent no longer quote a saved credential, history files are owner-only, switching projects keeps the proxy rules in step and drops any open clear/delete confirmation, a failed project create no longer blocks the retry, a hand-typed line feed before the blank line no longer turns the body into headers, the MCP port field shows the saved port instead of the default (leaving it used to reset the listener), a typed proxy port applies when you leave the field, an upstream proxy that cannot work is refused instead of silently sending traffic direct, report code fences cannot be closed by the text they hold, a report lists only the current project's findings, a download that breaks part-way is reset for an HTTP/2 client instead of ending as if whole, deleting or clearing history rows no longer brings back or loses the wrong older rows (clearing one tool removes only that tool's), and on Windows the update helper no longer inherits the app's working folder, which made every update after the first fail.

- Finding evidence has a kind: HTTP keeps its request and response cards, text is one body: it reads as code (monospaced, numbered, with its file path and line range) when it names a path, lines or a language, and as wrapped text otherwise. Evidence saved earlier reads as HTTP, or as text when it has no request and its response is not an HTTP message; evidence saved as `code` reads as text. Evidence can be added by hand from the Evidence tab (the kind picked first decides the fields), MCP `add_finding` and `update_finding` take `kind` (`http` or `text`), `content`, `path`, `lines` and `language`, and exported reports show code as a fenced block and other text as a quote.

- Each project is marked by its first letter on a tile whose colour follows its name.

- Buttons and other action controls keep the arrow cursor on hover instead of the pointing hand.

- A softer, more consistent look: the page is one rounded card beside a flat sidebar; buttons and tab tracks are pills, secondary buttons use a soft fill instead of an outline, top bars are white with a hairline, and page-level tabs share one pill style (view tabs inside a card keep the underline). The sidebar and Settings use coloured icon tiles; Settings has a search field and soft grouped cards.

- The Proxy page has underlined tabs (Intercept, HTTP history, WebSockets, Match and replace) with the filter on its own row. Match and replace moved here from Settings → Proxy. The "Filters and notes" panel, with quick filters, saved filters, marks and notes, is removed; existing saved data is left in place.

- The sidebar always shows its labels: the icon-only rail is removed. It can be dragged between 160 and 360 px, and a narrow window hides it until the toggle opens it. A saved narrow width is reset to the default.

## 0.2.8 — 2026-10-24

- The window now has one full-width toolbar across the top, like Finder and Mail: the sidebar toggle keeps a fixed position at the leading edge (after the window controls) whether the sidebar is shown, collapsed to the icon rail, or hidden, and the sidebar sits below the toolbar instead of running full height. Collapsing the sidebar no longer makes the toggle jump.
- A deterministic design lint (`scripts/check_design.py`) now enforces the token rules on feature views — colours, cursors, radii and font sizes must come from theme/typography tokens, not raw values — so the design system can't drift silently; documented exceptions annotate their own line.
- Calibrate the theme against the exported macOS Kit tokens: accent blue, window and panel surfaces, the sidebar tint, primary label and the corner-radius scale now match Kit exactly, pinned by tests. Deliberate divergences are kept and documented — secondary/tertiary text and table separators stay higher-contrast for dense technical content, and the 28 px Medium control height holds — and an invariant test now guards the resting < hover < pressed fill order so a future token import can't scramble it. DESIGN.md carries the full Kit audit and the token-governance rule.

- In the icon rail and hidden-sidebar states the sidebar toggle now sits in the title bar right after the window controls, like a native toolbar, so collapsing or expanding the sidebar is always within reach.
- Every draggable divider now looks the same: one centred grip that turns accent on hover or drag, across the sidebar, master/detail panes and the message area, instead of a mix of plain lines and grips.
- The collapsed icon rail is now one continuous column from the window's top edge: the window controls float on the rail instead of sitting in a boxed-in corner, and only the rail's right edge separates it from the content.
- Guide and finding Markdown now fills the width of its detail pane instead of stopping at a narrow column and leaving the right half blank.
- Panics are now recorded in `crash.log` in the state folder (`~/.local/state/recon` on macOS), with the message, source location and a named backtrace; release builds keep function names for this. In the translucent icon rail the title row no longer paints a solid block under the window controls, and numbered Repeater tabs are wide enough that the hover × no longer covers the number.
- GPUI Kit is updated to 0.8.0. With Show desktop through window on, macOS 26 and later put system Liquid Glass behind the window instead of a blur; older systems keep the blur. The sidebar is now the translucent surface (before, it stayed opaque, so the material never showed); pages and cards stay solid. History table right-click menus and filter completion keep working under the new kit's event handling. The download page drops eyebrows that repeated their headings; feature cards keep the tool name in normal case.
- Findings and Resources now share the page structure of Projects, MCP, Proxy and Logger: rounded cards on the grey page surface with the same 12 px inset and gap, instead of edge-to-edge white panels. The Projects count includes the unsaved session row it lists.
- Empty states follow one rule everywhere: Proxy history and Logger drop their column headings until something is recorded, Findings with no matches uses the same search empty state and Clear filters button as the traffic tables, Projects shows a proper empty state while nothing is selected, MCP Activity counts calls as items like other lists, and the shared-requests hint reads as a sentence.
- Empty Resources and Findings pages now look alike: one centred empty state under full-width search and filters, with no split list, placeholder detail or column headings.
- View switches (Pretty / Raw / Headers / Body and Request | Response) return to underlined tabs. Built-in MCP tools can be switched on or off from their detail header, and the tool detail keeps a working scrollbar. A new guide draft stays quiet until it has a valid name: no early name error and no save failure. Descriptions that only repeated a title or the layout are gone from Settings, MCP tools, guardrails and credentials.
- Enabled buttons, switches, menu items, tabs and navigation show the pointing hand; disabled controls keep the arrow. Settings → General offers the colour scheme again (System, Light or Dark), and a chosen scheme survives a restart. The response status, size and time sit in the status bar. The icon rail's title row runs unbroken across the window controls. "Copy complete HTTP context" and "Add to Agent context" are removed from message menus; Copy for Agent covers them.
- Small fixes: Dashboard actions use the standard 28 px control, Markdown documents start on the same edge as the fields above, the WebSocket ID column is narrower, WebSocket replay is an icon action like the HTTP detail's, Match & replace uses the settings group surface, approval previews are sized in whole lines, three snapshot steps now capture their state, and Clippy runs clean.
- GitHub Actions are removed: tests, packaging and releases run locally (see the usage guide). The Windows and Linux packaging scripts remain for local builds.
- The title row keeps only the tool name: command search (⌘K) and keyboard shortcuts (⌘/) are in the menu bar. Request and Response cards outside Repeater line up with the table, evidence strip or filters above them instead of sitting inset on a grey tray. Intruder grep hints read in the interface font. Findings evidence no longer keeps a footer of labels: details open from an info button in the evidence strip, and a red row appears only when saved content changed; documents show their save state in the title row only while work is unsaved, saving or failed.
- MCP Setup names a taken port once beside its field (the toolbar keeps the service status), the compact MCP status dot has a name, a search that hides the inspected tool closes its detail, and the save-error details dialog shows the message on the dialog's inset with Close and Retry save.
- A second consistency pass, found by parallel visual review: hand-built table headers match DataTable (24 px, same separator); list/detail pages share one 12 px page inset and gap; disclosure toggles (Record info, Event log, Configuration, Input schema) share the ghost style; severity lists run Critical first everywhere; "More actions" tooltips stay out of their open menus; Settings steppers line up without unit labels; a failed MCP server keeps a red status-bar pill; narrow Settings text wraps and narrow message headers drop the split reset that has nothing to reset in the tabs layout.
- Controls that belong together now match: icon actions beside a value share one size and centre line, actions inside a field use the small control, status dots are one size, Projects and MCP list headers match Findings and Resources, Decoder transforms use the standard control height, tool arguments are included with a checkbox, Logger shows Sending and Cancelled in full, and long context menus use the window height before scrolling.
- The sidebar groups tools into capture and send, analysis and records with hairlines, and the project switcher sits at its foot with a menu that opens upward.
- Table rows are 24 px.
- Repeater tabs mark unsent edits in amber and sends that finished out of sight in blue; × floats over the tab so hovering no longer shifts the strip. A stale response offers Resend beside Open sent request and keeps its full height under the notice, and a waiting response counts the elapsed time.

- Request and Response retain individual rounded panels with a compact resize grip. Dragging a Repeater divider stops automatic centring immediately, so both horizontal and vertical splits follow the pointer and retain the chosen size.

- The interface defaults to English on every system. Chinese is enabled only by choosing 简体中文 in Settings → General; the choice persists across restarts. The former System language option is removed, and existing automatic-language preferences resolve to English.
- Settings opens in a separate window with independent focus, category keyboard navigation and Escape handling. The sidebar and Repeater tab strip follow the current design; Request and Response use individual panels, and narrow windows adapt without losing the saved layout preference. Intruder is available from navigation and request menus, with stacked editors in narrow windows.
- Explicit storage overrides isolate legacy migration from the default user folders. Older Documents projects are retained when a same-name destination already exists, preserving both copies instead of deleting the original.
- The GitHub README focuses on installation and the main workflows; operational details live in the usage guide. macOS continues to use ad-hoc signing without notarization.

- MCP keeps independent typed tools for native client discovery and adds project tool-set presets for traffic review, active validation and finding reports. Tool descriptions distinguish saved traffic, shared snapshots, drafts and sends; canary tools clarify that they only correlate observed traffic. Catalogs sort deterministically, and a tools guide is available as a resource. Existing individual switches, shell tools and execution permissions are preserved.

- Recon has a new packet-and-observation-ring app icon with simplified small-size artwork and matching macOS/Windows assets. Proxy, Repeater, Logger, Comparer and MCP use distinct destination icons across navigation and related controls; sending a request retains its paper-plane icon.

- Tool parameter forms retain independent default and test values while editing parameter information; HTTP and evidence menus share action definitions while preserving per-surface ordering, shortcuts and selection rules. MCP schemas reuse argument definitions, and tool drafts share their existing field mapping across loading, saving and recovery.


- Dragging the sidebar below the label width switches to centred square icon controls and snaps to a 52 px rail on release, with the title row moving clear of the window controls. Tooltips, keyboard shortcuts and selection feedback remain available; dragging wider restores labels. Narrow windows use an expandable icon rail without changing the saved desktop width.

- Dark reading surfaces use neutral charcoal, Low risk uses teal distinct from Fixed/success green, secondary text has clearer hierarchy, and panel boundaries stay stronger than internal separators.
- macOS buttons, focused selections and controls follow the system accent colour, with contrast adjustments for readable text and button labels.

- Sidebar labels, Dashboard record titles and summaries, Target sort headers, and shared name labels keep their full line height so letters with descenders remain visible at every supported interface text size.
- Command palette and suggestion rows keep labels, current-item notes, colour markers and shortcuts on one line without overlapping neighbouring entries.

## 0.2.7 — 2026-10-17

- Tool and resource-type icons use consistent category colours, workspace surfaces have a cooler tint, and HTTP/Markdown syntax uses clearer blue, green, amber and purple highlights. Light and dark themes preserve selection, focus and status meanings with checked colour contrast.

## 0.2.6 — 2026-10-17

- Short Findings windows show the full detail pane with a return to the retained list. Resources and Findings expose contextual New commands in File, the command palette and ⌘N; guides and variables support deletion undo with focus-aware native Edit menu labels.

- Repeater, Resources and Findings use edge-to-edge work panels and shared dividers. Collection selection follows keyboard focus and window activation, ordinary add actions are quieter, guide metadata uses Edit info, Settings keeps a bounded content width, and finding details give more room to the document.

- Findings and resource guides use a bounded reading column on wide windows while still filling compact panes. Markdown block editing preserves inter-block whitespace without expanding it into the active editor, repeated finding-title headings stay out of the reading view, and finding details use the standard close icon.
- Saved credentials can be copied directly from their masked detail view without revealing the value. Agent-facing actions continue to copy only references and instructions.

## 0.2.5 — 2026-10-15

- Requests use one preparation path across Repeater, MCP and Intruder, preserving raw headers and bodies while consistently applying targets, Content-Length handling and actionable errors.
- Findings and Resources share document behavior, text commands, navigation and persistence rules. Finding changes keep their history and evidence provenance, resource lifetimes use one validated limit, and external links require confirmation from either page.
- Lists across Projects, Resources, MCP, Findings, Target, WebSockets and Comparer share keyboard navigation, split sizing and pointer feedback. Enabled switches use the action cursor while disabled controls retain the default cursor.
- Large saved messages are reclaimed only after all session, recovery, history and archive references are checked. JSON saves stop at their byte limit without replacing valid data, and network clients reuse the application runtime.
- Search, scope matching, header parsing, UTF-8 paging, hashes and Copy as curl now follow shared implementations with focused regression coverage. A parallel history restart test no longer changes process-wide storage paths.
- Compact windows use the full workspace with an overlay sidebar and single-pane HTTP views. Traffic tables keep request identity ahead of secondary metrics, severity is named as well as coloured, and Dashboard sections share one quieter project surface.
- Documentation and website screenshots retain the same pixels with smaller PNG files, reducing the checked-in image set by about 9 MB.

## 0.2.4 — 2026-10-14

- Request shortcuts act on the visible Repeater; saving a resource with Command/Ctrl+S saves that form. Opening a new Repeater tab waits for unsaved local-tool changes to be saved or discarded, and cancellation restores focus without creating hidden work.
- Projects, Findings, Comparer and WebSocket lists support keyboard navigation. Delete confirmations cancel with Escape, and menu dismissal restores the selected collection's focus. Shared dialogs keep both Tab directions inside the decision, regardless of background list size.
- Filled buttons, status labels, search matches and diff text retain readable contrast in light and dark themes. Findings show severity text as well as colour, including narrow panels.
- HTTPQL and certificate help scroll within small windows. Instruction metadata and content scroll separately; usage fields fit three lines. Target preserves request paths as space narrows, and the empty Dashboard offers Open Repeater.
- Linux instructions and shortcut hints match the actual platform. TLS passthrough clearly shows that an empty list bypasses no hosts, and Chinese certificate/deletion help preserves the full effects of each action.

## 0.2.3 — 2026-10-14

- **Findings editing is quicker.** Enter in a finding description continues Markdown lists, tasks and quotes (numbers count up and later items renumber); Enter on an empty item ends the list. The unsaved-changes bar offers only Discard and Save. Evidence can be renamed in place, and a Repeater exchange can be added to a finding from its Request or Response menu.

- **The sidebar follows the testing workflow.** The flat tool list follows the working order Dashboard, Proxy, Target, Logger, Repeater, Comparer, Decoder, Findings and Resources; MCP sits at the bottom beside Settings, and a project switcher heads the sidebar (or the titlebar when the sidebar is hidden). Findings and Resources have their own icons.

- **Sending never pulls you away.** Send to Repeater, Comparer, Decoder and Findings keep the current page; the destination pulses and the status bar notice, visible from every tool, offers Open. Message panes, evidence and Decoder text gain Send to Decoder.

- **One rule for destructive actions.** Deleting several history rows, Drop all, and clearing WebSockets or the Comparer ask once in a shared confirmation. Single deletes — a history row, finding, evidence, shared context or Comparer item — happen at once and offer Undo in the status bar.

- **Panes remember their size.** Target's host list and endpoint table, the WebSockets frame viewer, Decoder input/output and the stacked Findings list are draggable and keep their size across launches.

- **Keyboard and menus.** ⌘1–⌘9 switch tools in sidebar order; Repeater tabs move to ⌃1–⌃9 (Alt on Windows) and ⌥⌘←/→. ⌘T opens a Repeater tab from any tool. A Go menu lists every tool, and File gains Export HAR and Export Findings Report.

- **One menu for request rows.** Target hosts and endpoints, WebSocket connections, Comparer items and Decoder text offer the same send, add-to-Findings, scope and copy commands as history rows. Add to Findings asks for a new or a recent finding.

- **Tool pages.** Every page shares the title row and a 44px action bar. Comparer items can be placed left or right, swapped and removed. Decoder transforms chain into editable steps that re-run as the input changes, with Copy output. Finding rows set severity from the menu; High and Critical keep distinct colours everywhere. Exported reports link to their file, or go to the clipboard in a temporary project. Pending MCP approvals float over every tool and count on the status pill.

- **Fixes.** Returning to Proxy keeps the board you left, the MCP result field shows its focus ring, and the Intruder target reads as text rather than an inactive field.

## 0.2.1 — 2026-10-09

- **Continue where you left off.** Project sessions remember the active page across restarts and project switches, with focus kept on the visible page. Reopened Repeater tabs retain wrapping, the target and response history. Dashboard is now a compact project overview with prioritized pending findings, recent work that opens the original record, conditional running tasks and collapsible event history; narrow windows stack the summaries.

- **Familiar technical names stay recognizable in Chinese.** Tool pages and HTTP views retain their English names. Commands, hints and feedback name curl, Token, destination tools and Agent context explicitly while ordinary actions remain natural Chinese; the copy catalogue follows the same vocabulary.

- **Context menus open once and fit their content.** HTTP panes, evidence, finding descriptions and MCP result surfaces use only the Recon menu throughout a complete right click; ordinary fields retain their native editing menu. Menu widths follow translated labels, font size, shortcuts and selection indicators instead of leaving a fixed wide frame.

- **Action buttons share one appearance.** Clear and delete entries now have the same framed surface as ordinary actions, with red labels and restrained hover feedback. Shared action buttons keep consistent icon sizes and spacing, resist shrinking, and use neutral disabled styling; destructive confirmations remain filled red.

- **Shared controls use GPUI Kit.** Context menus use PopupMenu, finding properties use Select, form fields use Input/Textarea/Form, and HTTP and shell-command editing uses Editor. Settings numbers use NumberInput; suggestions and command rows use ListItem; sidebar navigation, tooltips, loading indicators and the listener notice use Kit components. Recon keeps its theme, domain commands and complete HTTP text while Kit handles editing, IME, selection, history and menu interactions.

- **Tool editing has a clear exit.** Add tool is a primary button with a plus icon; the editor keeps a title and Close action visible while scrolling. Closing or pressing Escape preserves Save / Discard / Cancel for unsaved changes. Add parameter uses a compact button instead of a full-width strip.

- **Finding previews are easier to read.** Markdown uses a bounded reading column, looser line and paragraph spacing, quieter inline code, and matching code-block and table styling across themes and text sizes.

- **Chinese input follows the rendered text.** Shared editors use the same shaped glyphs for clicking, IME positioning and horizontal caret scrolling, including mixed scripts, larger UI text and wrapped descriptions.

- **Confirmation dialogs stay consistent.** Shared confirmations compose GPUI Kit dialog parts, keep backgrounds undimmed, and use matching action sizes. Finding deletion separates the decision from the complete finding name; long content scrolls while the actions remain visible.

- **Development leaves the installed app alone.** Debug builds default to proxy port 18080 and MCP port 19877, with separate configuration, state, certificates and project roots. Release builds retain their existing ports and directories; explicit settings remain respected.

- **Chinese and English menus.** Language follows macOS by default and can be changed in Settings → Appearance. Everyday Chinese labels and short help cover navigation, actions, settings and feedback; necessary protocol and format names remain recognizable. Translation changes no tool identifiers, commands or HTTP bytes.
- **Copy content from its context menu.** Request, response, tool arguments, results and shared context use right-click copy actions. HTTP views always copy the complete original message; copying context saves and includes current notes. Connection addresses, tokens and snippets retain their configuration copy buttons.

- **HTTP details use the existing message components.** MCP Activity and Context share Repeater/history view tabs, wrap, find and responsive layouts. Copy request and Copy response retain the complete original message in every display mode.
- **Compact views keep the work readable.** Findings use list-to-detail navigation on narrow windows, retain selection and scroll on return, and show severity names. MCP connection settings collapse, shell-tool save feedback reflects availability, and Context copies explicitly name their scope and confirm completion in the status bar.
- **Fewer repeated approvals.** Metadata, defaults and availability changes proceed without another Ask; only new or changed commands need review. Unrelated tool changes keep pending approvals valid. Proxy control defaults to Allow, Scope enforcement and sending limits are optional, shell timeouts accept longer values, and large output is truncated without losing exit status. Existing configured preferences are preserved.

- **Agents can manage tools through one API.** `manage_tool` lists, adds, updates and disables tools. Shell definitions are global, availability and defaults belong to the project, and add can register and enable in one approval. New or changed commands are reviewed; approved commands can run repeatedly in that project. Previews show a readable summary, command before/after and expandable JSON. Dirty drafts and stale approvals are protected, failed saves restore the previous registration, and connected clients receive tool-list change notifications.

- **Saving failures keep your work available.** Failed history writes remain pending for retry; failed compaction no longer clears its retry flag or duplicates pending rows. Recon checks saves before quitting or changing projects, and File → Save workspace retries a failed save. New projects, promotion and duplication report disk errors instead of claiming success. Damaged sessions keep their original bytes in a recovery file before replacement; unreadable project indexes are reported and protected from overwrite.
- **Safer tool editing and clearer navigation.** Tool drafts survive restarts, switching offers Save / Discard / Cancel, and global deletion requires confirmation. Typed parameter forms retain advanced JSON. Tools and MCP calls can be filtered; detail supports full copy, find and wrap. Narrow views use list-to-detail navigation, lists support keyboard selection, and notes show save state.

- **UI adapts to smaller windows and larger text.** MCP keeps Activity readable with a separate Controls view on narrow windows, Guardrails stack labels above controls, and Findings wrap filters and metadata. Context notes save before navigation, use proportional text and wrap; activity rows have keyboard focus rings. Tool tests use compact actions, nearby errors and a disabled state until enabled.

- **MCP results stay in MCP.** Calls show inputs, running state, duration and complete results, with HTTP request/response detail. The table uses Arguments and keeps client identity in the detail.
- **Tools can be managed.** Enable built-in tools per project, register shell tools with descriptions and usage conditions, configure project parameters, and test or remove registrations. Local command execution starts at Ask and receives parameters as JSON on stdin.
- **HTTP context for agents.** HTTP item menus can copy a Markdown packet or save a project snapshot. Review and annotate snapshots in MCP → Context; agents read them through tools or resources.
- **Project scope lives in Target.** Settings opens on the main window’s display; Intruder entries are hidden. Blank Repeater tabs show a target prompt, Findings filters and dropdowns are refined, and Clear history uses a compact confirmation without dimming the workspace.

- **A new Repeater tab starts blank** (a bare `GET /` with an empty `Host`) instead of copying the open request. The request pane's right-click menu has Send to Repeater (also Cmd-R in the Repeater) to open a copy in a new tab; Duplicate tab is gone.
- **The split divider sits in the middle of the gap** between the request and response cards, and dragging it can reach exactly the minimum width on both sides. Saved split positions are migrated once so cards keep their width.
- **Less stutter under traffic.** History tables refresh at most about eight times a second while requests arrive, and rows are found by id without scanning the whole log.
- **MCP tools, tidied.** Every tool now carries annotations (read-only, destructive, idempotent, open-world) so clients can decide when to ask first; fixed choices (severity, status, action, granularity, encoding) are enums and counts have ranges; wrong arguments come back with what to fix. List tools take `limit` and `offset` and report `next_offset`. `get_exchange` takes `max_bytes`. The six encode and decode tools became `encode_text` and `decode_text` with a `format`, so there are 34 built-in tools including the two shared-context tools. The server also offers resources (`recon://findings`, `recon://status`, …) and three prompts.
- Findings: the separate Reproduction box is gone; its text is moved into the description under a ‘Reproduction’ heading when a project is opened. update_finding still accepts `reproduction` and writes that section.

## 0.2.0

### New
- **Findings, rebuilt.** A grouped list on the left and a detail card with Details, Evidence and History tabs. The Evidence tab uses the same request and response panes as the Repeater. Descriptions render as Markdown in a Preview (images and links stay inert), the description and reproduction boxes can be dragged to size, and rows, text fields and evidence panes have right-click menus.
- **Findings keep a history.** Every change records who made it and when. Findings added by an agent or by the passive scan are filed as Open; there is no review step to clear.
- **MCP page, redone.** One connection bar (enable, port, endpoint, token) with an Add client popover for the JSON, Claude Code and Prompt snippets, a larger Activity table, and the Guardrails, Agents and Tools beside it. The Listening pill is gone; state shows in the bar.
- **Agents can read and edit findings.** New `get_finding` and `update_finding` tools; `update_finding` can also set the status. 36 tools in all.
- **Projects page, redone.** A list with a detail pane: request count, hosts, findings by severity and the busiest hosts, computed in the background. Right-click a project for rename, duplicate, archive and delete.
- **Command palette.** Opens at the top with your recent commands, highlights matches, tells identical Repeater tabs apart and shows how many commands match.
- **Keyboard shortcuts sheet** on Cmd-/, built from the real menus and keymap. The Help menu also lists Documentation and Report an Issue.
- **Recon opens on the Dashboard.**

### Changed
- The Repeater request and response panes start even and follow the window until you drag the divider; Reset Split puts them back.
- The height of the request and response area under the Logger and Proxy tables is remembered.
- The request history file no longer grows without limit. Past 200,000 rows or 256 MiB the oldest half moves to a compressed archive and the five newest archives are kept. Startup reads only the recent tail.
- Buttons read shorter: Rotate (the token) and Add client.

### Fixed
- Findings saved in a project are loaded when Recon starts. Before, they were on disk but the page started empty, and the next save replaced the file.

### Compatibility
- Existing projects open as they are: the old Proposed status reads as Open and old split sizes are kept. Using a 0.2.0 project in 0.1.5 works, but dragged divider positions go back to the old defaults.
