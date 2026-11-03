use super::*;

impl Tools {
    pub(super) async fn get_context(&self, arguments: &Value) -> Result<String, String> {
        let read = context_read(arguments)?;
        if let Some(reference) = arguments.get("reference").and_then(Value::as_str) {
            crate::agent_context::parse_reference(reference)?;
            self.bridge
                .shared_context_read(reference.to_owned(), read)
                .await
        } else {
            self.bridge
                .agent_context_read(Some(number(arguments, "id")?), read)
                .await
        }
    }
    pub(super) async fn project_resource(
        &self,
        arguments: &Value,
        epoch: u64,
    ) -> Result<String, String> {
        let text = self
            .bridge
            .project_resources(Some(arg(arguments, "name")?.into()), String::new(), epoch)
            .await?;
        let value = serde_json::from_str(&text)
            .map_err(|error| format!("Invalid resource result: {error}"))?;
        Ok(crate::mcp::read::fields(value, &["value"], arguments)
            .map_err(invalid_read)?
            .to_string())
    }
    pub(super) async fn get_scope(&self) -> Result<String, String> {
        let hosts = self.bridge.get_scope().await?;
        Ok(json!({ "hosts": hosts }).to_string())
    }
    pub(super) async fn set_scope(&self, arguments: &Value) -> Result<String, String> {
        let hosts = string_list(arguments, "hosts")?;
        let cleaned = self.bridge.set_scope(hosts).await?;
        Ok(json!({ "hosts": cleaned }).to_string())
    }
    pub(super) async fn site_map(&self, arguments: &Value) -> Result<String, String> {
        let host = arguments
            .get("host")
            .and_then(Value::as_str)
            .filter(|host| !host.trim().is_empty())
            .map(|host| host.trim().to_string());
        let text = self.bridge.site_map(host).await?;
        Ok(json!({ "site_map": text }).to_string())
    }
    pub(super) async fn list_projects(&self, arguments: &Value) -> Result<String, String> {
        let projects = self.bridge.list_projects().await?;
        let items: Vec<Value> = projects
            .into_iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "name": p.name,
                    "current": p.current,
                    "archived": p.archived,
                })
            })
            .collect();
        Ok(paged("projects", items, arguments).to_string())
    }
    pub(super) async fn create_project(&self, arguments: &Value) -> Result<String, String> {
        let name = arg(arguments, "name")?.trim().to_string();
        if name.is_empty() {
            return Err("`name` must not be empty".to_string());
        }
        let project = self.bridge.create_project(name).await?;
        Ok(json!({ "id": project.id, "name": project.name, "current": true }).to_string())
    }
    pub(super) async fn switch_project(&self, arguments: &Value) -> Result<String, String> {
        let id = arg(arguments, "id")?.to_string();
        let project = self.bridge.switch_project(id).await?;
        Ok(json!({ "id": project.id, "name": project.name, "current": true }).to_string())
    }
}
