use super::*;
use crate::updater::{DownloadEvent, Prepared, Release};
use futures::StreamExt;

pub(super) enum UpdateState {
    Idle,
    Checking,
    Current,
    Available(Release),
    Downloading { received: u64, total: u64 },
    Verifying,
    Ready(Prepared),
    Installing,
    Failed(String),
}
impl UpdateState {
    pub(super) fn busy(&self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Downloading { .. } | Self::Verifying | Self::Installing
        )
    }
    pub(super) fn label(&self) -> String {
        let key = match self {
            Self::Available(_) => "ui.update.download",
            Self::Ready(_) => "ui.update.restart",
            Self::Downloading { .. } => "ui.update.downloading",
            Self::Verifying => "ui.update.verifying",
            Self::Installing => "ui.update.installing",
            Self::Checking => "ui.update.checking",
            Self::Failed(_) => "ui.update.retry",
            _ => "ui.update.check",
        };
        rust_i18n::t!(key).to_string()
    }
    pub(super) fn message(&self) -> String {
        match self {
            Self::Idle => rust_i18n::t!("ui.update.prompt").to_string(),
            Self::Checking => rust_i18n::t!("ui.update.checking").to_string(),
            Self::Current => rust_i18n::t!("ui.update.current").to_string(),
            Self::Available(release) => {
                rust_i18n::t!("ui.update.available", version = release.tag_name).to_string()
            }
            Self::Downloading { received, total } => rust_i18n::t!(
                "ui.update.progress",
                received = format!("{:.1}", *received as f64 / 1048576.),
                total = format!("{:.1}", *total as f64 / 1048576.)
            )
            .to_string(),
            Self::Verifying => rust_i18n::t!("ui.update.verifying").to_string(),
            Self::Ready(_) => rust_i18n::t!("ui.update.ready").to_string(),
            Self::Installing => rust_i18n::t!("ui.update.installing").to_string(),
            Self::Failed(error) => {
                rust_i18n::t!("ui.update.failure", error = crate::i18n::text(error)).to_string()
            }
        }
    }
}

impl Workspace {
    pub fn check_for_updates(
        &mut self,
        _: &CheckForUpdates,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.about(&About, window, cx);
        if self.update.busy() || matches!(self.update, UpdateState::Ready(_)) {
            return;
        }
        self.begin_update_check(cx);
    }
    fn begin_update_check(&mut self, cx: &mut Context<Self>) {
        self.update = UpdateState::Checking;
        cx.notify();
        let (send, receive) = futures::channel::oneshot::channel();
        crate::net::background().spawn(async move {
            let _ = send.send(crate::updater::latest().await);
        });
        cx.spawn(async move |this, cx| {
            let result = receive
                .await
                .unwrap_or_else(|_| Err("Update check was interrupted.".into()));
            this.update(cx, |this, cx| {
                this.update = match result.and_then(|release| {
                    release
                        .newer_than(env!("CARGO_PKG_VERSION"))
                        .map(|newer| (release, newer))
                }) {
                    Ok((release, true)) => UpdateState::Available(release),
                    Ok((_, false)) => UpdateState::Current,
                    Err(error) => UpdateState::Failed(error),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
    pub(super) fn update_action(&mut self, cx: &mut Context<Self>) {
        if self.update.busy() {
            return;
        }
        match &self.update {
            UpdateState::Available(release) => {
                if let Err(error) = crate::updater::installed_location() {
                    self.update = UpdateState::Failed(error);
                    cx.notify();
                    return;
                }
                let release = release.clone();
                let total = release.package_size();
                self.update = UpdateState::Downloading { received: 0, total };
                cx.notify();
                let (send, mut receive) = futures::channel::mpsc::unbounded();
                crate::net::background().spawn(crate::updater::download(release, send));
                cx.spawn(async move |this, cx| {
                    while let Some(event) = receive.next().await {
                        if this
                            .update(cx, |this, cx| {
                                this.update = match event {
                                    DownloadEvent::Progress(received, total) => {
                                        UpdateState::Downloading { received, total }
                                    }
                                    DownloadEvent::Verifying => UpdateState::Verifying,
                                    DownloadEvent::Finished(Ok(package)) => {
                                        UpdateState::Ready(package)
                                    }
                                    DownloadEvent::Finished(Err(error)) => {
                                        UpdateState::Failed(error)
                                    }
                                };
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                })
                .detach();
            }
            UpdateState::Ready(_) => self.restart_to_update(cx),
            _ => self.begin_update_check(cx),
        }
    }
    fn restart_to_update(&mut self, cx: &mut Context<Self>) {
        if !self.flush_and_save(cx) {
            self.report_failure(rust_i18n::t!("ui.update.save_failed").to_string(), cx);
            return;
        }
        let UpdateState::Ready(package) =
            std::mem::replace(&mut self.update, UpdateState::Installing)
        else {
            return;
        };
        cx.notify();
        let target = match crate::updater::installed_location() {
            Ok(target) => target,
            Err(error) => {
                self.update = UpdateState::Failed(error);
                cx.notify();
                return;
            }
        };
        let preparation = cx.background_spawn(async move { package.prepare_install(&target) });
        cx.spawn(async move |this, cx| {
            let result = preparation.await;
            this.update(cx, |this, cx| {
                // Work may change while files are copied. Save again immediately before exit.
                if !this.prepare_to_close(cx) {
                    this.update =
                        UpdateState::Failed(rust_i18n::t!("ui.update.save_failed").to_string());
                    cx.notify();
                    return;
                }
                match result.and_then(|installer| installer.launch()) {
                    Ok(()) => cx.quit(),
                    Err(error) => {
                        this.update = UpdateState::Failed(error);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }
}
