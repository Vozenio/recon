#[path = "intruder_view.rs"]
mod view;

use super::logger_view::Which;
use super::message_area::header_row;
use super::{INTRUDER, Icon, PANE_PAD, Workspace, format_bytes, format_millis, items, status_of};
use crate::attack::{
    Attack, MARKER, MARKER_LEN, grep_hit, grep_pull, grep_terms, markers, outliers,
    parse_number_spec, plan_details,
};
use crate::editor::{Editor, Highlight};
use crate::theme::{Theme, Typography};
use crate::ui::{self, ButtonStyle};
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    AnyElement, Context, Div, Entity, IntoElement, SharedString, Subscription, Task, div,
    prelude::*, px,
};
use std::time::Instant;

pub(super) struct Outcome {
    payload: SharedString,
    status: SharedString,
    duration: SharedString,
    length: usize,
    length_label: SharedString,
    notes: SharedString,
    response: String,
    outlier: bool,
    failed: bool,
    matched: bool,
    extracted: SharedString,
    millis: Option<u128>,
    /// When the result came in, so a fresh row can flash once.
    arrived: std::time::Instant,
}

struct Work {
    index: usize,
    payload: String,
    raw: String,
    url: String,
    log_id: Option<u64>,
}

struct ShotResult {
    index: usize,
    payload: String,
    log_id: Option<u64>,
    outcome: super::SendResult,
}

struct RunSnapshot {
    template: String,
    attack: Attack,
    payloads: Vec<Vec<String>>,
    grep: Vec<String>,
    extract: Option<regex::Regex>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ResultFilter {
    All,
    Anomalies,
    Matched,
    Extracted,
    Failed,
}
impl ResultFilter {
    const ALL: [Self; 5] = [
        Self::All,
        Self::Anomalies,
        Self::Matched,
        Self::Extracted,
        Self::Failed,
    ];
    fn label(self) -> &'static str {
        match self {
            Self::All => "All results",
            Self::Anomalies => "Anomalies",
            Self::Matched => "Matched",
            Self::Extracted => "Extracted",
            Self::Failed => "Failed",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum ResultSort {
    Number,
    Payload,
    Status,
    Duration,
    Length,
    Match,
    Extract,
}
pub(super) struct Intruder {
    pub(super) target: crate::net::Target,
    pub(super) request: Entity<Editor>,
    payload_field: Entity<Editor>,
    response: Entity<Editor>,
    sent_request: Entity<Editor>,
    baseline_response: Entity<Editor>,
    snapshot_request: Entity<Editor>,
    snapshot_payloads: Entity<Editor>,
    snapshot: Option<RunSnapshot>,
    captures: Vec<String>,
    visible: Vec<usize>,
    scroll: gpui_kit::component::VirtualListScrollHandle,
    filter: ResultFilter,
    sort: ResultSort,
    descending: bool,
    pub(super) list_focus: gpui_kit::FocusHandle,
    configuration_open: bool,
    snapshot_open: bool,
    detail_request: bool,
    baseline: Option<usize>,
    comparing: bool,
    stopped: bool,
    elapsed: Option<std::time::Duration>,
    attack: Attack,
    sets: Vec<Vec<String>>,
    active_set: usize,
    numbers: bool,
    payload_limit_reached: bool,
    grep_field: Entity<Editor>,
    extract_field: Entity<Editor>,
    results: Vec<Option<Outcome>>,
    pending_logs: Vec<(u64, Instant)>,
    selected: Option<usize>,
    running: bool,
    paused: bool,
    paused_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
    resume: std::sync::Arc<tokio::sync::Notify>,
    sent: usize,
    total: usize,
    planned_total: usize,
    started: Option<Instant>,
    generation: u64,
    task: Option<Task<()>>,
    _subscription: Subscription,
}
impl Intruder {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let request = cx.new(|cx| {
            Editor::new("", cx).placeholder(
                "Send a request here from Repeater or history, then mark insertion points.",
            )
        });
        let payload_field = cx.new(|cx| {
            let mut field = Editor::new("", cx);
            field.context = "PayloadField";
            field.placeholder = Some("One payload per line".into());
            field.placeholder_ui_font = true;
            field
        });
        let response = cx.new(|cx| Editor::read_only("", cx));
        let grep_field = cx.new(|cx| {
            let mut field = Editor::single_line(cx);
            field.context = "PayloadField";
            field.placeholder = Some("Flag text, comma-separated".into());
            // Typed patterns stay monospaced; the hint reads in the interface face and fits.
            field.placeholder_ui_font = true;
            field
        });
        let extract_field = cx.new(|cx| {
            let mut field = Editor::single_line(cx);
            field.context = "PayloadField";
            field.placeholder = Some("Extract with a regex".into());
            // Typed patterns stay monospaced; the hint reads in the interface face and fits.
            field.placeholder_ui_font = true;
            field
        });
        let subscription = cx.observe(&request, |this: &mut Workspace, _, cx| {
            this.refresh_marker_highlights(cx)
        });
        Self {
            target: crate::net::Target::default(),
            request,
            payload_field,
            response,
            sent_request: cx.new(|cx| Editor::read_only("", cx)),
            baseline_response: cx.new(|cx| Editor::read_only("", cx)),
            snapshot_request: cx.new(|cx| Editor::read_only("", cx)),
            snapshot_payloads: cx.new(|cx| Editor::read_only("", cx)),
            snapshot: None,
            captures: Vec::new(),
            visible: Vec::new(),
            scroll: gpui_kit::component::VirtualListScrollHandle::new(),
            filter: ResultFilter::All,
            sort: ResultSort::Number,
            descending: false,
            list_focus: cx.focus_handle().tab_stop(true),
            configuration_open: true,
            snapshot_open: false,
            detail_request: false,
            baseline: None,
            comparing: false,
            stopped: false,
            elapsed: None,
            attack: Attack::Sniper,
            sets: Vec::new(),
            active_set: 0,
            numbers: false,
            payload_limit_reached: false,
            grep_field,
            extract_field,
            results: Vec::new(),
            pending_logs: Vec::new(),
            selected: None,
            running: false,
            paused: false,
            paused_flag: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            resume: std::sync::Arc::new(tokio::sync::Notify::new()),
            sent: 0,
            total: 0,
            planned_total: 0,
            started: None,
            generation: 0,
            task: None,
            _subscription: subscription,
        }
    }
}
pub(super) struct IntruderTask {
    pub method: String,
    pub path: String,
    pub sent: usize,
    pub total: usize,
    pub paused: bool,
    pub rate: f64,
}
impl Workspace {
    pub(super) fn intruder_focus(&self, cx: &gpui_kit::App) -> gpui_kit::FocusHandle {
        if self.intruder.configuration_open {
            self.intruder.request.read(cx).focus_handle.clone()
        } else {
            self.intruder.list_focus.clone()
        }
    }
    pub(super) fn intruder_task(&self, _cx: &gpui_kit::App) -> Option<IntruderTask> {
        if !self.intruder.running {
            return None;
        }
        let line = self.intruder.snapshot.as_ref()?.template.as_str();
        let mut parts = line.lines().next().unwrap_or("").split_whitespace();
        let method = parts.next().unwrap_or("").to_string();
        let path = parts.next().unwrap_or("/").to_string();
        let rate = self
            .intruder
            .started
            .map(|start| {
                let secs = start.elapsed().as_secs_f64();
                if secs > 0.0 {
                    self.intruder.sent as f64 / secs
                } else {
                    0.0
                }
            })
            .unwrap_or(0.0);
        Some(IntruderTask {
            method,
            path,
            sent: self.intruder.sent,
            total: self.intruder.total,
            paused: self.intruder.paused,
            rate,
        })
    }
    pub(super) fn refresh_marker_highlights(&mut self, cx: &mut Context<Self>) {
        let editor = self.intruder.request.clone();
        editor.update(cx, |editor, cx| {
            let spans = markers(editor.text())
                .into_iter()
                .map(|range| (range, Highlight::Marker))
                .collect::<Vec<_>>();
            if editor.highlights != spans {
                editor.highlights = spans;
                cx.notify();
            }
        });
        cx.notify();
    }
    pub(super) fn load_into_intruder(
        &mut self,
        raw: String,
        origin: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let origin = origin.into();
        self.intruder.target = crate::net::parse_request(&raw)
            .ok()
            .map(|parsed| crate::net::Target::from_url(&parsed.url))
            .unwrap_or_default();
        self.intruder.request.update(cx, |editor, cx| {
            editor.set_text(raw, cx);
        });
        // Import changes only the next-run draft. An active or completed run remains
        // analyzable against its original captures and frozen match/extract rules.
        if self.intruder.snapshot.is_none() {
            self.intruder.configuration_open = true;
        }
        self.refresh_marker_highlights(cx);
        self.pulse_tool(INTRUDER, cx);
        self.notify_user(format!("Sent to Intruder · {origin}"), cx);
        cx.notify();
    }
    pub(super) fn request_to_intruder(&mut self, cx: &mut Context<Self>) {
        let raw = self.active_tab().request.read(cx).text().to_string();
        let origin = rust_i18n::t!(
            "ui.label.test_tab",
            p0 = (self.tab_label(self.repeater.active, cx)).to_string()
        )
        .to_string();
        self.load_into_intruder(raw, origin, cx);
    }
    pub(super) fn row_to_intruder(&mut self, which: Which, cx: &mut Context<Self>) {
        let Some(id) = self.menu_row(which, cx) else {
            return;
        };
        let Some(entry) = self.log.get(id) else {
            return;
        };
        let raw = entry.request.clone();
        let name = match which {
            Which::Proxy => "Proxy",
            Which::Logger => "Logger",
        };
        self.load_into_intruder(raw, format!("{name} · #{id}"), cx);
    }
    pub(super) fn add_marker(&mut self, cx: &mut Context<Self>) {
        let editor = self.intruder.request.clone();
        editor.update(cx, |editor, cx| {
            let text = editor.text().to_string();
            let selection = editor.selection();
            let spans = markers(&text);
            if let Some(range) = spans
                .iter()
                .find(|range| range.start <= selection.start && selection.end <= range.end)
            {
                let inner = text[range.start + MARKER_LEN..range.end - MARKER_LEN].to_string();
                editor.replace_range(range.clone(), &inner, cx);
                editor.select_range(range.start..range.start + inner.len(), cx);
                return;
            }
            if selection.is_empty() {
                return;
            }
            let selected = text[selection.clone()].to_string();
            let wrapped = format!("{MARKER}{selected}{MARKER}");
            editor.replace_range(selection.clone(), &wrapped, cx);
            editor.select_range(selection.start..selection.start + wrapped.len(), cx);
        });
        self.refresh_marker_highlights(cx);
        cx.notify();
    }
    #[cfg(feature = "snapshot")]
    pub(super) fn intruder_seed_payloads(&mut self, list: Vec<String>, cx: &mut Context<Self>) {
        self.ensure_sets(cx);
        let active = self.intruder.active_set;
        self.intruder.sets[active] = list;
        cx.notify();
    }
    pub(super) fn ensure_sets(&mut self, cx: &mut Context<Self>) {
        let points = markers(self.intruder.request.read(cx).text()).len();
        let want = points.max(1);
        while self.intruder.sets.len() < want {
            self.intruder.sets.push(Vec::new());
        }
        self.intruder.sets.truncate(want);
        if self.intruder.active_set >= self.intruder.sets.len() {
            self.intruder.active_set = 0;
        }
    }
    fn active_payloads(&self) -> &[String] {
        self.intruder
            .sets
            .get(self.intruder.active_set)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
    fn add_payload(&mut self, cx: &mut Context<Self>) {
        self.ensure_sets(cx);
        let field = self.intruder.payload_field.clone();
        let text = field.read(cx).text().to_string();
        let active = self.intruder.active_set;
        let mut added = 0;
        if self.intruder.numbers {
            if let Some(spec) = parse_number_spec(&text) {
                let (expanded, truncated) = spec.expand_limited();
                self.intruder.payload_limit_reached |= truncated;
                for value in expanded {
                    self.intruder.sets[active].push(value);
                    added += 1;
                }
            }
        } else {
            for line in text.lines() {
                let line = line.trim();
                if !line.is_empty() {
                    self.intruder.sets[active].push(line.to_string());
                    added += 1;
                }
            }
        }
        if added == 0 {
            return;
        }
        field.update(cx, |editor, cx| editor.set_text("", cx));
        cx.notify();
    }
    fn remove_payload(&mut self, index: usize, cx: &mut Context<Self>) {
        let active = self.intruder.active_set;
        if let Some(set) = self.intruder.sets.get_mut(active)
            && index < set.len()
        {
            set.remove(index);
            cx.notify();
        }
    }
    fn select_payload_set(&mut self, position: usize, cx: &mut Context<Self>) {
        self.ensure_sets(cx);
        if position < self.intruder.sets.len() {
            self.intruder.active_set = position;
            cx.notify();
        }
    }
    fn toggle_payload_numbers(&mut self, cx: &mut Context<Self>) {
        self.intruder.numbers = !self.intruder.numbers;
        cx.notify();
    }
    fn set_intruder_attack(&mut self, attack: Attack, cx: &mut Context<Self>) {
        if self.intruder.attack != attack {
            self.intruder.attack = attack;
            cx.notify();
        }
    }
    fn select_intruder_row(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self
            .intruder
            .results
            .get(index)
            .is_some_and(Option::is_some)
        {
            return;
        }
        self.intruder.selected = Some(index);
        self.refresh_intruder_detail(cx);
        cx.notify();
    }
    fn refresh_intruder_detail(&mut self, cx: &mut Context<Self>) {
        let request = self
            .intruder
            .selected
            .and_then(|index| self.intruder.captures.get(index))
            .cloned()
            .unwrap_or_default();
        let response = self
            .intruder
            .selected
            .and_then(|index| self.intruder.results.get(index))
            .and_then(Option::as_ref)
            .map(|outcome| outcome.response.clone())
            .unwrap_or_default();
        let baseline = self
            .intruder
            .baseline
            .and_then(|index| self.intruder.results.get(index))
            .and_then(Option::as_ref)
            .map(|outcome| outcome.response.clone())
            .unwrap_or_default();
        let difference = if self.intruder.comparing {
            crate::diff::diff(&baseline, &response, crate::diff::Granularity::Words)
        } else {
            crate::diff::Diff::default()
        };
        self.intruder
            .sent_request
            .update(cx, |editor, cx| editor.set_text(request, cx));
        self.intruder.response.update(cx, |editor, cx| {
            editor.set_text(response, cx);
            editor.matches = difference.added;
            cx.notify();
        });
        self.intruder.baseline_response.update(cx, |editor, cx| {
            editor.set_text(baseline, cx);
            editor.matches = difference.removed;
            cx.notify();
        });
    }
    pub(super) fn stop_attack(&mut self, cx: &mut Context<Self>) {
        if self.intruder.running {
            self.intruder.stopped = true;
            self.intruder.elapsed = self.intruder.started.map(|start| start.elapsed());
        }
        self.intruder.generation = self.intruder.generation.wrapping_add(1);
        self.intruder.running = false;
        self.intruder.paused = false;
        self.intruder
            .paused_flag
            .store(false, std::sync::atomic::Ordering::Relaxed);
        self.intruder.resume.notify_waiters();
        self.intruder.task = None;
        for (id, started) in std::mem::take(&mut self.intruder.pending_logs) {
            self.complete_log_entry(
                id,
                None,
                String::new(),
                0,
                started.elapsed().as_millis() as u64,
                "Cancelled".into(),
                String::new(),
                cx,
            );
        }
        self.intruder.started = None;
        cx.notify();
    }
    pub(super) fn toggle_intruder_pause(&mut self, cx: &mut Context<Self>) {
        if !self.intruder.running {
            return;
        }
        self.intruder.paused = !self.intruder.paused;
        self.intruder
            .paused_flag
            .store(self.intruder.paused, std::sync::atomic::Ordering::Relaxed);
        if !self.intruder.paused {
            self.intruder.resume.notify_waiters();
        }
        cx.notify();
    }
    pub(super) fn toggle_intruder_run(&mut self, cx: &mut Context<Self>) {
        if self.intruder.running {
            self.stop_attack(cx);
            return;
        }
        self.ensure_sets(cx);
        let template = self.intruder.request.read(cx).text().to_string();
        let sets = self.intruder.sets.clone();
        let attack = self.intruder.attack;
        let (shots, planned_total) = plan_details(&template, attack, &sets);
        let grep = grep_terms(self.intruder.grep_field.read(cx).text());
        let extract_source = self.intruder.extract_field.read(cx).text().to_string();
        let extract = if extract_source.trim().is_empty() {
            None
        } else {
            match regex::Regex::new(&extract_source) {
                Ok(regex) => Some(regex),
                Err(error) => {
                    self.report_failure(
                        rust_i18n::t!("ui.intruder.invalid_extract", error = error.to_string())
                            .to_string(),
                        cx,
                    );
                    return;
                }
            }
        };
        if shots.is_empty() {
            self.report_failure(
                "Mark at least one insertion point with §…§ and add at least one payload.",
                cx,
            );
            return;
        }
        self.intruder.paused = false;
        self.intruder
            .paused_flag
            .store(false, std::sync::atomic::Ordering::Relaxed);
        let update = self.settings.sending.update_content_length;
        let mut work = Vec::with_capacity(shots.len());
        let mut prefilled: Vec<Option<Outcome>> = (0..shots.len()).map(|_| None).collect();
        let mut immediate = 0usize;
        let mut captures = Vec::with_capacity(shots.len());
        for (index, shot) in shots.iter().enumerate() {
            let raw = crate::net::content_length_applied(update, &shot.request);
            captures.push(raw.clone());
            match crate::net::prepare_request(raw, &self.intruder.target, false) {
                Ok(crate::net::PreparedRequest { raw, parsed }) => {
                    captures[index] = raw.clone();
                    let url = parsed.url;
                    work.push(Work {
                        index,
                        payload: shot.payload.clone(),
                        raw,
                        url,
                        log_id: None,
                    });
                }
                Err(error) => {
                    prefilled[index] =
                        Some(failed_outcome(shot.payload.clone(), error.to_string()));
                    immediate += 1;
                }
            }
        }
        for which in Which::ALL {
            self.refresh_history(which, cx);
        }
        self.intruder.scroll = gpui_kit::component::VirtualListScrollHandle::new();
        self.intruder.results = prefilled;
        self.intruder.captures = captures;
        self.intruder
            .snapshot_request
            .update(cx, |editor, cx| editor.set_text(template.clone(), cx));
        let snapshot_payloads = sets
            .iter()
            .enumerate()
            .map(|(index, payloads)| format!("§{}\n{}", index + 1, payloads.join("\n")))
            .collect::<Vec<_>>()
            .join("\n\n");
        self.intruder
            .snapshot_payloads
            .update(cx, |editor, cx| editor.set_text(snapshot_payloads, cx));
        self.intruder.snapshot = Some(RunSnapshot {
            template,
            attack,
            payloads: sets,
            grep,
            extract,
        });
        self.intruder.configuration_open = false;
        self.intruder.snapshot_open = false;
        self.intruder.stopped = false;
        self.intruder.elapsed = None;
        self.intruder.baseline = None;
        self.intruder.comparing = false;
        self.intruder.selected = None;
        self.intruder.sent = immediate;
        self.intruder.total = shots.len();
        self.intruder.planned_total = planned_total;
        self.intruder.running = true;
        self.intruder.started = Some(Instant::now());
        self.intruder.generation = self.intruder.generation.wrapping_add(1);
        self.intruder
            .response
            .update(cx, |editor, cx| editor.set_text("", cx));
        self.recompute_intruder_outliers();
        let generation = self.intruder.generation;
        let verify_tls = self.settings.sending.verify_tls;
        let timeout = self.send_timeout();
        let proxy = self.upstream_proxy();
        let concurrency = (self.settings.intruder.concurrency as usize).clamp(1, work.len().max(1));
        let client = cx.http_client();
        let paused_flag = self.intruder.paused_flag.clone();
        let resume = self.intruder.resume.clone();
        self.intruder.task = Some(cx.spawn(async move |this, cx| {
            use futures::stream::{FuturesUnordered, StreamExt};
            let mut pending = work.into_iter().peekable();
            let mut inflight = FuturesUnordered::new();
            loop {
                // Pausing stops new sends, but replies already in flight still belong
                // to this run and must reach the results table and Logger promptly.
                let resumed = resume.notified();
                while !paused_flag.load(std::sync::atomic::Ordering::Relaxed)
                    && inflight.len() < concurrency
                {
                    let Some(mut item) = pending.next() else {
                        break;
                    };
                    let started = this
                        .update(&mut *cx, |this, cx| {
                            if this.intruder.generation != generation || !this.intruder.running {
                                return false;
                            }
                            let method =
                                item.raw.split_whitespace().next().unwrap_or("").to_string();
                            item.log_id = this.record_sent(
                                crate::logger::Tool::Intruder,
                                String::new(),
                                &item.raw,
                                &item.url,
                                &method,
                                cx,
                            );
                            if let Some(id) = item.log_id {
                                this.intruder.pending_logs.push((id, Instant::now()));
                            }
                            true
                        })
                        .unwrap_or(false);
                    if !started {
                        return;
                    }
                    inflight.push(run_shot(
                        client.clone(),
                        item,
                        verify_tls,
                        timeout,
                        proxy.clone(),
                    ));
                }
                if inflight.is_empty() {
                    if pending.peek().is_none() {
                        break;
                    }
                    resumed.await;
                    continue;
                }
                futures::pin_mut!(resumed);
                let result = match futures::future::select(inflight.next(), resumed).await {
                    futures::future::Either::Left((Some(result), _)) => result,
                    futures::future::Either::Left((None, _)) => break,
                    futures::future::Either::Right(_) => continue,
                };
                let keep = this
                    .update(&mut *cx, |this, cx| {
                        this.absorb_intruder_result(generation, result, cx)
                    })
                    .unwrap_or(false);
                if !keep {
                    return;
                }
            }
            this.update(&mut *cx, |this, cx| this.finish_intruder(generation, cx))
                .ok();
        }));
        cx.notify();
    }
    fn absorb_intruder_result(
        &mut self,
        generation: u64,
        result: ShotResult,
        cx: &mut Context<Self>,
    ) -> bool {
        if generation != self.intruder.generation || !self.intruder.running {
            return false;
        }
        let ShotResult {
            index,
            payload,
            log_id,
            outcome,
        } = result;
        let (status, text, bytes, millis, error, notes) = super::send::log_result(&outcome);
        if let Some(id) = log_id {
            self.intruder
                .pending_logs
                .retain(|(pending, _)| *pending != id);
            self.complete_log_entry(id, status, text, bytes, millis, error, notes, cx);
        }
        let snapshot = self.intruder.snapshot.as_ref();
        let (matched, extracted) = match &outcome {
            Ok((text, ..)) => {
                let matched = snapshot.is_some_and(|snapshot| grep_hit(text, &snapshot.grep));
                let extracted = snapshot
                    .and_then(|snapshot| snapshot.extract.as_ref())
                    .and_then(|regex| grep_pull(text, regex))
                    .unwrap_or_default();
                (matched, extracted)
            }
            Err(_) => (false, String::new()),
        };
        let outcome = match outcome {
            Ok((text, bytes, millis, _, notes)) => Outcome {
                payload: payload.into(),
                status: status_of(&text)
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| "—".into())
                    .into(),
                duration: format_millis(millis).into(),
                millis: Some(millis),
                length: bytes,
                length_label: format_bytes(bytes).into(),
                notes: notes.join(" · ").into(),
                matched,
                extracted: extracted.into(),
                arrived: std::time::Instant::now(),
                response: text,
                outlier: false,
                failed: false,
            },
            Err(error) => failed_outcome(payload, error),
        };
        if let Some(slot) = self.intruder.results.get_mut(index) {
            *slot = Some(outcome);
        }
        self.intruder.sent += 1;
        // The outlier pass sorts every result, so a large run refreshes it in batches; the run's
        // end recomputes it once more.
        if self.intruder.sent <= 200
            || self.intruder.sent.is_multiple_of(25)
            || self.intruder.sent == self.intruder.results.len()
        {
            self.recompute_intruder_outliers();
        }
        if self.intruder.selected == Some(index) {
            self.refresh_intruder_detail(cx);
        }
        cx.notify();
        true
    }
    fn finish_intruder(&mut self, generation: u64, cx: &mut Context<Self>) {
        if generation != self.intruder.generation {
            return;
        }
        self.intruder.running = false;
        self.intruder.paused = false;
        self.intruder
            .paused_flag
            .store(false, std::sync::atomic::Ordering::Relaxed);
        self.intruder.elapsed = self.intruder.started.take().map(|start| start.elapsed());
        self.intruder.task = None;
        self.recompute_intruder_outliers();
        cx.notify();
    }
    fn recompute_intruder_outliers(&mut self) {
        let mut indices = Vec::new();
        let mut lengths = Vec::new();
        for (index, slot) in self.intruder.results.iter().enumerate() {
            if let Some(outcome) = slot
                && !outcome.failed
            {
                indices.push(index);
                lengths.push(outcome.length);
            }
        }
        let flags = outliers(&lengths);
        for outcome in self.intruder.results.iter_mut().flatten() {
            outcome.outlier = false;
        }
        for (position, &index) in indices.iter().enumerate() {
            if flags[position]
                && let Some(Some(outcome)) = self.intruder.results.get_mut(index)
            {
                outcome.outlier = true;
            }
        }
        self.rebuild_intruder_visible();
    }
    fn rebuild_intruder_visible(&mut self) {
        let intruder = &mut self.intruder;
        intruder.visible = intruder
            .results
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| {
                let outcome = slot.as_ref()?;
                let included = match intruder.filter {
                    ResultFilter::All => true,
                    ResultFilter::Anomalies => outcome.outlier || outcome.failed || outcome.matched,
                    ResultFilter::Matched => outcome.matched,
                    ResultFilter::Extracted => !outcome.extracted.is_empty(),
                    ResultFilter::Failed => outcome.failed,
                };
                included.then_some(index)
            })
            .collect();
        let results = &intruder.results;
        intruder.visible.sort_by(|left, right| {
            let a = results[*left].as_ref().unwrap();
            let b = results[*right].as_ref().unwrap();
            let order = match intruder.sort {
                ResultSort::Number => left.cmp(right),
                ResultSort::Payload => a.payload.cmp(&b.payload),
                ResultSort::Status => a.status.cmp(&b.status),
                ResultSort::Duration => a.millis.cmp(&b.millis),
                ResultSort::Length => (!a.failed, a.length).cmp(&(!b.failed, b.length)),
                ResultSort::Match => a.matched.cmp(&b.matched),
                ResultSort::Extract => a.extracted.cmp(&b.extracted),
            };
            (if intruder.descending {
                order.reverse()
            } else {
                order
            })
            .then(left.cmp(right))
        });
    }
    fn set_intruder_filter(&mut self, filter: ResultFilter, cx: &mut Context<Self>) {
        self.intruder.filter = filter;
        self.rebuild_intruder_visible();
        cx.notify();
    }
    fn sort_intruder_results(&mut self, sort: ResultSort, cx: &mut Context<Self>) {
        if self.intruder.sort == sort {
            self.intruder.descending = !self.intruder.descending;
        } else {
            self.intruder.sort = sort;
            self.intruder.descending = false;
        }
        self.rebuild_intruder_visible();
        cx.notify();
    }
    fn pin_intruder_baseline(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.intruder.selected else {
            return;
        };
        self.intruder.baseline = Some(index);
        self.refresh_intruder_detail(cx);
        cx.notify();
    }
    fn toggle_intruder_comparison(&mut self, cx: &mut Context<Self>) {
        if self.intruder.baseline.is_none() || self.intruder.selected.is_none() {
            return;
        }
        self.intruder.comparing = !self.intruder.comparing;
        self.intruder.detail_request = false;
        self.refresh_intruder_detail(cx);
        cx.notify();
    }
    fn intruder_evidence(&self) -> Option<crate::finding::Evidence> {
        let index = self.intruder.selected?;
        let outcome = self.intruder.results.get(index)?.as_ref()?;
        let request = self.intruder.captures.get(index)?.clone();
        let host = crate::net::parse_request(&request)
            .ok()
            .map(|parsed| super::split_url(&parsed.url).0)
            .unwrap_or_default();
        let mut evidence = crate::finding::Evidence::capture(
            format!("Intruder · #{}", index + 1),
            host,
            request,
            if outcome.failed {
                String::new()
            } else {
                outcome.response.clone()
            },
            crate::logger::now_ms(),
        );
        evidence.source = Some(if outcome.failed {
            format!(
                "Intruder · #{} · {} · {}",
                index + 1,
                outcome.payload,
                outcome.notes
            )
        } else {
            format!("Intruder · #{} · {}", index + 1, outcome.payload)
        });
        Some(evidence)
    }
    fn save_intruder_evidence(&mut self, cx: &mut Context<Self>) {
        let Some(evidence) = self.intruder_evidence() else {
            return;
        };
        let host = evidence.host.clone();
        self.offer_finding_picker(vec![evidence], host, cx);
    }
    fn intruder_to_repeater(&mut self, cx: &mut Context<Self>) {
        let Some(evidence) = self.intruder_evidence() else {
            return;
        };
        let active = self.repeater.active;
        self.new_tab_with(&evidence.request, cx);
        self.delivered(super::REPEATER, "Sent to Repeater · Intruder result", cx);
        self.repeater.active = active;
    }
    pub(in crate::app) fn run_intruder_action(
        &mut self,
        action: super::IntruderAction,
        cx: &mut Context<Self>,
    ) {
        use super::IntruderAction::*;
        match action {
            SendToRepeater => self.intruder_to_repeater(cx),
            AddToFindings => self.save_intruder_evidence(cx),
            CopyResponse => self.copy_intruder_result(cx),
            PinBaseline => self.pin_intruder_baseline(cx),
            CompareBaseline => self.toggle_intruder_comparison(cx),
            ShowRequest => {
                if self.intruder.selected.is_some() {
                    self.intruder.detail_request = !self.intruder.detail_request;
                    cx.notify();
                }
            }
        }
    }
    pub(in crate::app) fn intruder_action_enabled(&self, action: super::IntruderAction) -> bool {
        match action {
            super::IntruderAction::CompareBaseline => {
                self.intruder.baseline.is_some() && self.intruder.selected.is_some()
            }
            _ => self.intruder.selected.is_some(),
        }
    }
    pub(in crate::app) fn intruder_action_active(&self, action: super::IntruderAction) -> bool {
        match action {
            super::IntruderAction::CompareBaseline => self.intruder.comparing,
            super::IntruderAction::ShowRequest => self.intruder.detail_request,
            super::IntruderAction::PinBaseline => {
                self.intruder.baseline.is_some() && self.intruder.baseline == self.intruder.selected
            }
            _ => false,
        }
    }
    fn copy_intruder_result(&mut self, cx: &mut Context<Self>) {
        let Some(evidence) = self.intruder_evidence() else {
            return;
        };
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(format!(
            "{}\n\n{}",
            evidence.request, evidence.response
        )));
        self.notify_user("Copied request and response", cx);
    }
    pub(super) fn intruder_effective_target(&self, cx: &gpui_kit::App) -> String {
        if self.intruder.target.is_set() {
            return self.intruder.target.address();
        }
        crate::net::parse_request(&self.intruder.request.read(cx).text().replace('§', ""))
            .map(|request| crate::net::Target::from_url(&request.url).address())
            .unwrap_or_default()
    }
}

impl Intruder {
    fn rate(&self) -> String {
        let elapsed = self
            .elapsed
            .or_else(|| self.started.map(|started| started.elapsed()));
        let Some(elapsed) = elapsed else {
            return "0".into();
        };
        let secs = elapsed.as_secs_f64();
        if secs < 0.001 || self.sent == 0 {
            return "0".into();
        }
        format!("{:.0}", self.sent as f64 / secs)
    }
}
fn failed_outcome(payload: String, error: String) -> Outcome {
    Outcome {
        payload: payload.into(),
        status: "Failed".into(),
        duration: "—".into(),
        millis: None,
        length: 0,
        length_label: "—".into(),
        notes: error.clone().into(),
        response: format!("Network error\n\n{error}"),
        outlier: false,
        failed: true,
        matched: false,
        extracted: String::new().into(),
        arrived: std::time::Instant::now(),
    }
}
async fn run_shot(
    client: std::sync::Arc<dyn http_client::HttpClient>,
    work: Work,
    verify_tls: bool,
    timeout: std::time::Duration,
    proxy: Option<crate::wire::Proxy>,
) -> ShotResult {
    let outcome = super::perform(
        client, work.raw, work.url, verify_tls, timeout, proxy, false,
    )
    .await;
    ShotResult {
        index: work.index,
        payload: work.payload,
        log_id: work.log_id,
        outcome,
    }
}

#[cfg(feature = "snapshot")]
impl Workspace {
    pub(super) fn seed_intruder_results_snapshot(&mut self, cx: &mut Context<Self>) {
        let template = self.intruder.request.read(cx).text().to_string();
        let payloads = vec![vec!["alpha".into(), "beta".into(), "gamma".into()]];
        let (shots, _) = plan_details(&template, Attack::Sniper, &payloads);
        self.intruder.captures = shots
            .iter()
            .take(3)
            .map(|shot| crate::net::content_length_applied(true, &shot.request))
            .collect();
        self.intruder.results = ["alpha", "beta", "gamma"].into_iter().enumerate()
            .map(|(index, payload)| {
                let text = format!("HTTP/1.1 {} OK\r\nContent-Type: application/json\r\n\r\n{{\"role\":\"{}\",\"id\":{}}}",
                    if index == 2 { 403 } else { 200 },
                    if index == 1 { "admin" } else { "user" }, index + 1);
                Some(Outcome {
                    payload: payload.into(),
                    status: if index == 2 { "403".into() } else { "200".into() },
                    duration: format_millis(23 + index as u128 * 9).into(),
                    millis: Some(23 + index as u128 * 9),
                    length: text.len(),
                    length_label: format_bytes(text.len()).into(),
                    notes: "".into(),
                    response: text,
                    outlier: false,
                    failed: false,
                    matched: index == 1,
                    extracted: (index + 1).to_string().into(),
                    arrived: std::time::Instant::now() - std::time::Duration::from_secs(60),
                })
            }).collect();
        self.intruder
            .snapshot_request
            .update(cx, |editor, cx| editor.set_text(template.clone(), cx));
        self.intruder.snapshot_payloads.update(cx, |editor, cx| {
            editor.set_text("§1\nalpha\nbeta\ngamma", cx)
        });
        self.intruder.snapshot = Some(RunSnapshot {
            template,
            attack: Attack::Sniper,
            payloads,
            grep: vec!["admin".into()],
            extract: regex::Regex::new("id=(\\d+)").ok(),
        });
        self.intruder.configuration_open = false;
        self.intruder.total = 3;
        self.intruder.sent = 3;
        self.recompute_intruder_outliers();
        cx.notify();
    }
}
