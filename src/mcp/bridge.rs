use crate::logger::Summary;
use crate::net::Target;
use crate::query::Query;
use tokio::sync::{mpsc, oneshot};
/// A shell tool ready to run: its definition, the arguments it will receive and its working
/// directory.
pub type PreparedLocalTool = (
    crate::local_tool::LocalTool,
    serde_json::Value,
    Option<std::path::PathBuf>,
);
// One declaration owns each command's payload and typed bridge method. Project scoping,
// cancellation and transport errors remain in Bridge::ask, outside this field plumbing.
macro_rules! bridge_commands {
    ($( $mode:ident $variant:ident => $method:ident($($field:ident: $ty:ty),* $(,)?) -> $result:ty; )*) => {
        pub enum Command {
            /// Pins every workspace request, including reads, to the project at call entry.
            Scoped {
                epoch: u64,
                command: Box<Command>,
                rejection: oneshot::Sender<String>,
            },
            $($variant {
                $($field: $ty,)*
                reply: oneshot::Sender<bridge_commands!(@reply $mode, $result)>,
            },)*
            Activity { record: ActivityRecord },
        }
        impl Bridge {
            $(pub async fn $method(&self, $($field: $ty),*) -> Result<$result, String> {
                bridge_commands!(@call $mode, self.ask(|reply| Command::$variant { $($field,)* reply }))
            })*
        }
    };
    (@reply fallible, $result:ty) => { Result<$result, String> };
    (@reply direct, $result:ty) => { $result };
    (@call fallible, $request:expr) => { $request.await? };
    (@call direct, $request:expr) => { $request.await };
}
bridge_commands! {
    fallible ProjectResources => project_resources(
        name: Option<String>,
        query: String,
        epoch: u64,
    ) -> String;
    fallible ManageProjectResource => manage_project_resource(
        request: crate::resource::ManageResource,
        client: String,
        epoch: u64,
    ) -> String;
    fallible AgentContext => agent_context_read(
        id: Option<u64>,
        read: crate::agent_context::ContextRead,
    ) -> String;
    fallible SharedContext => shared_context_read(
        reference: String,
        read: crate::agent_context::ContextRead,
    ) -> String;
    fallible ManageTool => manage_tool(
        request: crate::local_tool::ManageTool,
        client: String,
        epoch: u64,
    ) -> String;
    fallible PrepareLocalTool => prepare_local_tool(
        name: String,
        arguments: serde_json::Value,
        client: String,
        epoch: u64,
    ) -> PreparedLocalTool;
    fallible Send => send(request: String, target: Target, client: String) -> Sent;
    direct History => history(count: usize, offset: usize, query: Query) -> Vec<Summary>;
    direct Exchange => exchange(id: u64) -> Option<(String, String)>;
    fallible NewRepeaterTab => new_repeater_tab(
        request: String,
        send: bool,
        target: Target,
        client: String,
    ) -> TabCreated;
    direct ListTabs => list_tabs() -> Vec<TabInfo>;
    direct GetTab => get_tab(id: usize) -> Option<TabDetail>;
    direct GetScope => get_scope() -> Vec<String>;
    fallible SetScope => set_scope(hosts: Vec<String>) -> Vec<String>;
    direct SiteMap => site_map(host: Option<String>) -> String;
    direct ListHeld => list_held() -> Vec<HeldInfo>;
    fallible ResolveHeld => resolve_held(id: u64, action: HeldAction) -> String;
    fallible SetIntercept => set_intercept(
        enabled: bool,
        requests: bool,
        responses: bool,
        hosts: Option<Vec<String>>,
    ) -> crate::proxy::server::Rules;
    direct ListFindings => list_findings() -> Vec<FindingInfo>;
    fallible ReadFinding => read_finding(id: u64, reference: Option<String>) -> serde_json::Value;
    fallible UpdateFinding => update_finding(
        id: u64,
        patch: FindingPatch,
        client: String,
    ) -> FindingDetail;
    fallible AddFinding => add_finding(
        title: String,
        severity: String,
        description: String,
        exchange_id: Option<u64>,
        evidence: Vec<crate::finding::EvidenceInput>,
        client: String,
    ) -> u64;
    direct PassiveScan => passive_scan(host: Option<String>) -> Vec<crate::passive::Note>;
    fallible ImportHar => import_har(text: String) -> usize;
    fallible MintCanary => mint_canary(note: String) -> String;
    direct CheckCanary => check_canary(token: String) -> Option<Vec<CanaryHit>>;
    fallible WebSocket => websocket(
        url: String,
        messages: Vec<(crate::websocket::Opcode, Vec<u8>)>,
        client: String,
    ) -> crate::websocket_client::Transcript;
    fallible SendRequests => send_requests(
        requests: Vec<String>,
        target: Target,
        client: String,
    ) -> Vec<Result<Sent, String>>;
    direct Status => status() -> StatusInfo;
    fallible ListProjects => list_projects() -> Vec<ProjectSummary>;
    fallible CreateProject => create_project(name: String) -> ProjectSummary;
    fallible SwitchProject => switch_project(id: String) -> ProjectSummary;
}
#[derive(Debug, Clone)]
pub struct StatusInfo {
    pub project: String,
    pub project_id: Option<String>,
    pub scope: Vec<String>,
    pub proxy_listening: bool,
    pub proxy: String,
    pub history: usize,
    pub findings: usize,
    pub canaries: usize,
    pub pending_approvals: usize,
}
#[derive(Debug, Clone)]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    pub current: bool,
    pub archived: bool,
}
#[derive(Debug, Clone)]
pub struct CanaryHit {
    pub exchange_id: u64,
    pub host: String,
    pub place: String,
}
#[derive(Debug, Clone)]
pub struct FindingInfo {
    pub project_id: String,
    pub project: String,
    pub reference: String,
    pub id: u64,
    pub title: String,
    pub severity: String,
    pub status: String,
    pub evidence: usize,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EvidenceInfo {
    pub reference: String,
    pub hash: String,
    pub sizes: serde_json::Value,
    pub label: String,
    pub host: String,
    pub at: u64,
    pub intact: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// `http`, `code` or `text`, as the app shows it.
    #[serde(default)]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FindingDetail {
    pub uri: String,
    pub project_id: String,
    pub project: String,
    pub id: u64,
    pub title: String,
    pub severity: String,
    pub status: String,
    pub description: String,
    pub evidence: Vec<EvidenceInfo>,
    pub created: u64,
    pub updated: u64,
}
#[derive(Debug, Clone, Default)]
pub struct FindingPatch {
    pub title: Option<String>,
    pub severity: Option<String>,
    pub description: Option<String>,
    /// Deprecated; sets the `## Reproduction` section of the description.
    pub reproduction: Option<String>,
    pub exchange_id: Option<u64>,
    pub evidence: Vec<crate::finding::EvidenceInput>,
    pub status: Option<String>,
}
#[derive(Debug, Clone)]
pub struct HeldInfo {
    pub id: u64,
    pub direction: &'static str,
    pub host: String,
    pub message: String,
}
#[derive(Debug, Clone)]
pub enum HeldAction {
    Forward(Option<String>),
    Drop,
}
#[derive(Debug, Clone, Default)]
pub struct ActivityRecord {
    pub id: u64,
    pub epoch: Option<u64>,
    pub arguments: String,
    pub output: Option<String>,
    pub failed: bool,
    pub elapsed: Option<u64>,
    pub client: String,
    pub tool: String,
    pub target: String,
    pub result: String,
    pub exchange_id: Option<u64>,
}
#[derive(Debug)]
pub struct Sent {
    pub id: u64,
    pub status: Option<u16>,
    pub head: String,
    pub body: String,
    pub truncated: bool,
    pub bytes: usize,
    pub millis: u64,
    pub error: String,
}
#[derive(Debug)]
pub struct TabCreated {
    pub id: usize,
    pub sent: Option<Sent>,
}
#[derive(Debug)]
pub struct TabInfo {
    pub id: usize,
    pub name: String,
    pub request_line: String,
    pub host: String,
}
#[derive(Debug)]
pub struct TabDetail {
    pub id: usize,
    pub name: String,
    pub request: String,
    pub response: String,
    pub status: Option<u16>,
}
pub const MAX_TOOL_BODY: usize = 8 * 1024;
#[derive(Clone, Default, PartialEq)]
pub struct ToolCatalog {
    pub tools: Vec<crate::local_tool::LocalTool>,
    pub project: Vec<crate::local_tool::ProjectTool>,
    pub disabled: Vec<String>,
    pub epoch: u64,
}
impl ToolCatalog {
    pub fn same_target(&self, other: &Self, name: &str) -> bool {
        self.epoch == other.epoch
            && self.tools.iter().find(|tool| tool.name == name)
                == other.tools.iter().find(|tool| tool.name == name)
            && self.project.iter().find(|tool| tool.name == name)
                == other.project.iter().find(|tool| tool.name == name)
            && self.disabled.iter().any(|tool| tool == name)
                == other.disabled.iter().any(|tool| tool == name)
    }

    pub fn local(
        &self,
        name: &str,
    ) -> Option<(
        &crate::local_tool::LocalTool,
        &crate::local_tool::ProjectTool,
    )> {
        if super::tools::is_builtin(name) {
            return None;
        }
        let project = self
            .project
            .iter()
            .find(|tool| tool.name == name && tool.enabled)?;
        let tool = self
            .tools
            .iter()
            .find(|tool| tool.name == name && tool.validate().is_ok())?;
        Some((tool, project))
    }
}
#[derive(Clone)]
pub struct Bridge {
    commands: mpsc::UnboundedSender<Command>,
    catalog: std::sync::Arc<std::sync::RwLock<ToolCatalog>>,
    catalog_changes: tokio::sync::watch::Sender<()>,
    context_resources: std::sync::Arc<std::sync::RwLock<Vec<(String, String)>>>,
    resource_changes: tokio::sync::watch::Sender<()>,
    project_epoch: Option<u64>,
}
impl Bridge {
    pub fn new() -> (Self, mpsc::UnboundedReceiver<Command>) {
        let (commands, receiver) = mpsc::unbounded_channel();
        (
            Self {
                commands,
                catalog: Default::default(),
                catalog_changes: tokio::sync::watch::channel(()).0,
                context_resources: Default::default(),
                resource_changes: tokio::sync::watch::channel(()).0,
                project_epoch: None,
            },
            receiver,
        )
    }
    pub fn set_catalog(&self, catalog: ToolCatalog) {
        if let Ok(mut current) = self.catalog.write()
            && *current != catalog
        {
            *current = catalog;
            self.catalog_changes.send_replace(());
        }
    }
    pub fn watch_catalog(&self) -> tokio::sync::watch::Receiver<()> {
        self.catalog_changes.subscribe()
    }
    pub fn set_context_resources(&self, resources: Vec<(String, String)>) {
        if let Ok(mut current) = self.context_resources.write()
            && *current != resources
        {
            *current = resources;
            self.resource_changes.send_replace(());
        }
    }
    pub fn context_resources(&self) -> Vec<(String, String)> {
        self.context_resources
            .read()
            .map(|resources| resources.clone())
            .unwrap_or_default()
    }
    pub fn watch_resources(&self) -> tokio::sync::watch::Receiver<()> {
        self.resource_changes.subscribe()
    }
    pub fn catalog(&self) -> ToolCatalog {
        self.catalog
            .read()
            .map(|catalog| catalog.clone())
            .unwrap_or_default()
    }
    pub fn for_project(&self, epoch: u64) -> Self {
        let mut bridge = self.clone();
        bridge.project_epoch = Some(epoch);
        bridge
    }
    pub async fn agent_context(&self, id: Option<u64>) -> Result<String, String> {
        self.agent_context_read(id, Default::default()).await
    }
    async fn ask<T>(&self, make: impl FnOnce(oneshot::Sender<T>) -> Command) -> Result<T, String> {
        let (reply, mut answer) = oneshot::channel();
        let (rejection, rejected) = oneshot::channel();
        let command = make(reply);
        let epoch = self.project_epoch.unwrap_or_else(|| match &command {
            Command::ManageProjectResource { epoch, .. }
            | Command::ProjectResources { epoch, .. }
            | Command::ManageTool { epoch, .. }
            | Command::PrepareLocalTool { epoch, .. } => *epoch,
            _ => self.catalog().epoch,
        });
        self.commands
            .send(Command::Scoped {
                epoch,
                command: Box::new(command),
                rejection,
            })
            .map_err(|_| "Recon is not running".to_string())?;
        tokio::select! {
            biased;
            rejected = rejected => match rejected {
                Ok(error) => Err(error),
                Err(_) => answer.await.map_err(|_| "Recon is not running".to_string()),
            },
            result = &mut answer => result.map_err(|_| "Recon is not running".to_string()),
        }
    }
    pub fn note_activity(&self, record: ActivityRecord) {
        let _ = self.commands.send(Command::Activity { record });
    }
}
