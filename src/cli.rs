//! `recon <command>`: drive a running Recon from a shell.
//!
//! The command line is a thin client of the application's own MCP listener, so every call goes
//! through the same tool registry, approvals and Logger as an agent's MCP session. Nothing here
//! implements a tool; `tools` and `call` take whatever the listener offers.
use crate::mcp::server::ENDPOINT;
use serde_json::{Value, json};
use std::io::Read as _;
use std::time::Duration;

const COMMANDS: &[&str] = &[
    "tools",
    "call",
    "status",
    "skill",
    "help",
    "--help",
    "-h",
    "--version",
    "-V",
];
/// A send can wait on an approval in the app, so the wait is long but not unbounded.
const CALL_TIMEOUT: Duration = Duration::from_secs(600);
const UNREACHABLE: i32 = 2;

struct Failure {
    message: String,
    code: i32,
}
impl Failure {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: 1,
        }
    }
    fn unreachable(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: UNREACHABLE,
        }
    }
}

/// Runs the command line when the arguments name one; `None` starts the application as usual.
pub fn run() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !COMMANDS.contains(&args.first()?.as_str()) {
        return None;
    }
    Some(match dispatch(&args) {
        Ok(()) => 0,
        Err(failure) => {
            eprintln!("recon: {}", failure.message);
            failure.code
        }
    })
}

fn dispatch(args: &[String]) -> Result<(), Failure> {
    match args[0].as_str() {
        "help" | "--help" | "-h" => {
            print!("{HELP}");
            Ok(())
        }
        "--version" | "-V" => {
            println!("recon {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "skill" => {
            print!("{SKILL}");
            Ok(())
        }
        "status" => status(),
        "tools" => tools(&args[1..]),
        "call" => call(&args[1..]),
        _ => unreachable!("only listed commands reach dispatch"),
    }
}

fn status() -> Result<(), Failure> {
    let mut session = Session::connect()?;
    let count = session.list_tools()?.len();
    println!("ok {} · {count} tools", session.url);
    Ok(())
}

fn tools(args: &[String]) -> Result<(), Failure> {
    let mut json_out = false;
    let mut name = None;
    for arg in args {
        match arg.as_str() {
            "--json" => json_out = true,
            flag if flag.starts_with('-') => {
                return Err(Failure::new(format!("unknown option `{flag}` for tools")));
            }
            _ if name.is_none() => name = Some(arg.as_str()),
            _ => return Err(Failure::new("tools takes at most one tool name")),
        }
    }
    let mut session = Session::connect()?;
    let tools = session.list_tools()?;
    if let Some(name) = name {
        let tool = tools
            .iter()
            .find(|tool| tool["name"] == name)
            .ok_or_else(|| Failure::new(format!("no tool named `{name}`; run `recon tools`")))?;
        if json_out {
            println!("{}", pretty(tool));
        } else {
            print!("{}", describe(tool));
        }
    } else if json_out {
        println!("{}", pretty(&Value::Array(tools)));
    } else {
        let width = tools
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .map(str::len)
            .max()
            .unwrap_or(0);
        for tool in &tools {
            let name = tool["name"].as_str().unwrap_or("?");
            let summary = first_sentence(tool["description"].as_str().unwrap_or(""));
            println!("{name:<width$}  {summary}");
        }
    }
    Ok(())
}

struct CallOptions {
    tool: String,
    arguments: Value,
    out: Option<String>,
    raw: bool,
}

fn parse_call(args: &[String]) -> Result<CallOptions, Failure> {
    let mut tool = None;
    let mut base = None;
    let mut pairs = Vec::new();
    let mut out = None;
    let mut raw = false;
    let mut iter = args.iter();
    let value_of = |flag: &str, iter: &mut std::slice::Iter<String>| {
        iter.next()
            .cloned()
            .ok_or_else(|| Failure::new(format!("`{flag}` needs a value")))
    };
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--json" => base = Some(read_json_source(&value_of("--json", &mut iter)?)?),
            "-a" | "--arg" => pairs.push(value_of(arg, &mut iter)?),
            "--out" => out = Some(value_of("--out", &mut iter)?),
            "--raw" => raw = true,
            flag if flag.starts_with('-') && flag.len() > 1 => {
                return Err(Failure::new(format!("unknown option `{flag}` for call")));
            }
            _ if tool.is_none() => tool = Some(arg.clone()),
            _ => {
                return Err(Failure::new(format!(
                    "unexpected `{arg}`; pass arguments with -a name=value or --json"
                )));
            }
        }
    }
    let tool = tool.ok_or_else(|| Failure::new("usage: recon call <tool> [-a name=value]..."))?;
    Ok(CallOptions {
        tool,
        arguments: build_arguments(base, &pairs)?,
        out,
        raw,
    })
}

fn call(args: &[String]) -> Result<(), Failure> {
    let options = parse_call(args)?;
    let mut session = Session::connect()?;
    let result = session.request(
        "tools/call",
        json!({ "name": options.tool, "arguments": options.arguments }),
        CALL_TIMEOUT,
    )?;
    let text = if options.raw {
        pretty(&result)
    } else {
        result_text(&result)
    };
    let failed = result["isError"] == true;
    if failed {
        eprintln!("{text}");
        return Err(Failure::new(format!(
            "`{}` reported an error",
            options.tool
        )));
    }
    match options.out {
        Some(path) => {
            std::fs::write(&path, &text)
                .map_err(|error| Failure::new(format!("cannot write {path}: {error}")))?;
            println!("wrote {} bytes to {path}", text.len());
        }
        None => println!("{text}"),
    }
    Ok(())
}

/// The text a tool answered with. Other content (images, resources) stays as JSON so nothing is
/// dropped silently.
fn result_text(result: &Value) -> String {
    let parts: Vec<String> = result["content"]
        .as_array()
        .map(|content| {
            content
                .iter()
                .map(|part| match part["text"].as_str() {
                    Some(text) if part["type"] == "text" => text.to_string(),
                    _ => part.to_string(),
                })
                .collect()
        })
        .unwrap_or_default();
    if parts.is_empty() {
        return result
            .get("structuredContent")
            .map(pretty)
            .unwrap_or_default();
    }
    parts.join("\n")
}

/// `--json` takes literal JSON, `@file` or `-` for standard input.
fn read_json_source(source: &str) -> Result<Value, Failure> {
    let text = if source == "-" {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|error| Failure::new(format!("cannot read standard input: {error}")))?;
        text
    } else if let Some(path) = source.strip_prefix('@') {
        std::fs::read_to_string(path)
            .map_err(|error| Failure::new(format!("cannot read {path}: {error}")))?
    } else {
        source.to_string()
    };
    parse_json_object(&text)
}

fn parse_json_object(text: &str) -> Result<Value, Failure> {
    match serde_json::from_str::<Value>(text) {
        Ok(value @ Value::Object(_)) => Ok(value),
        Ok(_) => Err(Failure::new("--json must be a JSON object")),
        Err(error) => Err(Failure::new(format!("--json is not valid JSON: {error}"))),
    }
}

/// Starts from `--json`, then lets each `-a name=value` override it.
fn build_arguments(base: Option<Value>, pairs: &[String]) -> Result<Value, Failure> {
    let mut arguments = base.unwrap_or_else(|| json!({}));
    for pair in pairs {
        let (name, value) = pair
            .split_once('=')
            .filter(|(name, _)| !name.is_empty())
            .ok_or_else(|| Failure::new(format!("`{pair}` is not name=value")))?;
        arguments[name] = parse_value(value);
    }
    Ok(arguments)
}

/// Numbers, booleans, null, arrays and objects are taken as JSON; everything else is text. Use
/// `--json` to send text that looks like one of those.
fn parse_value(value: &str) -> Value {
    match serde_json::from_str::<Value>(value) {
        Ok(parsed) if !parsed.is_string() => parsed,
        _ => Value::String(value.to_string()),
    }
}

fn first_sentence(description: &str) -> String {
    let line = description.lines().next().unwrap_or("").trim();
    match line.find(". ") {
        Some(end) => line[..=end].to_string(),
        None => line.to_string(),
    }
}

fn describe(tool: &Value) -> String {
    let mut text = format!(
        "{}\n\n{}\n",
        tool["name"].as_str().unwrap_or("?"),
        tool["description"].as_str().unwrap_or("").trim()
    );
    let required: Vec<&str> = tool["inputSchema"]["required"]
        .as_array()
        .map(|names| names.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if let Some(properties) = tool["inputSchema"]["properties"].as_object()
        && !properties.is_empty()
    {
        text.push_str("\nArguments (-a name=value):\n");
        for (name, schema) in properties {
            let kind = schema["type"].as_str().unwrap_or("any");
            let marker = if required.contains(&name.as_str()) {
                ", required"
            } else {
                ""
            };
            let detail = first_sentence(schema["description"].as_str().unwrap_or(""));
            text.push_str(&format!("  {name} ({kind}{marker})  {detail}\n"));
        }
    }
    text
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

struct Session {
    runtime: tokio::runtime::Runtime,
    client: reqwest::Client,
    url: String,
    token: String,
    id: Option<String>,
    next: u64,
}

impl Session {
    /// Reads the port and token the application itself uses, then opens an MCP session.
    fn connect() -> Result<Self, Failure> {
        let settings = crate::settings::load();
        if settings.mcp.token.is_empty() {
            return Err(Failure::unreachable(
                "MCP has no token yet. Open Recon and turn on MCP → Listening.",
            ));
        }
        let url = format!("http://127.0.0.1:{}{ENDPOINT}", settings.mcp.port);
        Self::open(url, settings.mcp.token)
    }

    fn open(url: String, token: String) -> Result<Self, Failure> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| Failure::new(error.to_string()))?;
        // The listener is on this machine, so a system proxy must never see the token.
        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .map_err(|error| Failure::new(error.to_string()))?;
        let mut session = Self {
            runtime,
            client,
            url,
            token,
            id: None,
            next: 0,
        };
        session.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "recon-cli", "version": env!("CARGO_PKG_VERSION") },
            }),
            Duration::from_secs(10),
        )?;
        session.send(
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            Duration::from_secs(10),
        )?;
        Ok(session)
    }

    fn list_tools(&mut self) -> Result<Vec<Value>, Failure> {
        let mut tools = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let params = match &cursor {
                Some(cursor) => json!({ "cursor": cursor }),
                None => json!({}),
            };
            let page = self.request("tools/list", params, Duration::from_secs(30))?;
            if let Some(items) = page["tools"].as_array() {
                tools.extend(items.iter().cloned());
            }
            match page["nextCursor"].as_str() {
                Some(next) => cursor = Some(next.to_string()),
                None => return Ok(tools),
            }
        }
    }

    fn request(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, Failure> {
        self.next += 1;
        let message = json!({
            "jsonrpc": "2.0",
            "id": self.next,
            "method": method,
            "params": params,
        });
        let body = self.send(message, timeout)?;
        let reply: Value = serde_json::from_str(&body)
            .map_err(|_| Failure::new(format!("unexpected reply from Recon: {body}")))?;
        if let Some(error) = reply.get("error") {
            let message = error["message"].as_str().unwrap_or("request failed");
            return Err(Failure::new(message));
        }
        Ok(reply["result"].clone())
    }

    fn send(&mut self, message: Value, timeout: Duration) -> Result<String, Failure> {
        let mut request = self
            .client
            .post(&self.url)
            .timeout(timeout)
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream")
            .header("authorization", format!("Bearer {}", self.token))
            .body(message.to_string());
        if let Some(id) = &self.id {
            request = request.header("mcp-session-id", id);
        }
        let url = self.url.clone();
        let (status, session, body) = self
            .runtime
            .block_on(async {
                let response = request.send().await?;
                let status = response.status().as_u16();
                let session = response
                    .headers()
                    .get("mcp-session-id")
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_string);
                Ok::<_, reqwest::Error>((status, session, response.text().await?))
            })
            .map_err(|error| {
                if error.is_connect() {
                    Failure::unreachable(format!(
                        "Recon is not listening at {url}. Open Recon and turn on MCP → Listening."
                    ))
                } else if error.is_timeout() {
                    Failure::new("timed out waiting for Recon (an approval may be pending)")
                } else {
                    Failure::new(error.to_string())
                }
            })?;
        if let Some(session) = session {
            self.id = Some(session);
        }
        match status {
            200 | 202 => Ok(body),
            401 => Err(Failure::unreachable(
                "Recon rejected the token. If MCP's token was regenerated, run the command again.",
            )),
            _ => Err(Failure::new(format!("Recon answered {status}: {body}"))),
        }
    }
}

const HELP: &str = "\
Drive a running Recon from the shell. Calls go through the app's MCP listener, so they use the
same tools, approvals and Logger as an agent. Turn on MCP → Listening in Recon first.

Usage:
  recon status                         Check that Recon is reachable
  recon tools [--json]                 List the tools
  recon tools <tool> [--json]          Describe one tool and its arguments
  recon call <tool> [options]          Run a tool and print its answer
  recon skill                          Print a guide for agents
  recon --version

Options for call:
  -a, --arg name=value    One argument; numbers, true/false and JSON are parsed, the rest is text
  --json <object|@file|-> Arguments as a JSON object, from a file, or from standard input
  --out <file>            Write the answer to a file instead of printing it
  --raw                   Print the full result, including its content structure

Exit status: 0 on success, 1 when a tool or the command fails, 2 when Recon cannot be reached.
";

const SKILL: &str = "\
# Driving Recon from a shell

Recon is an HTTP repeater; everything you send through it appears in its Logger, where the user
can see it and take over. `recon` is the command line for the running app.

1. `recon status` — confirms the app is up. Exit status 2 means it is not; ask the user to open
   Recon and turn on MCP → Listening.
2. `recon tools` — lists every tool. `recon tools <tool>` shows one tool's arguments.
3. `recon call <tool> -a name=value ...` — runs it. Use `--json '{...}'` (or `--json @file`) for
   nested values, and `--out file` to keep a large answer out of your context.

Notes:
- Answers are printed as the tool returned them, usually JSON; pipe them to `jq`.
- A tool that sends traffic or touches the user's data may wait for approval in the app.
- `-a id=5` sends the number 5. To send the text \"5\", use `--json '{\"id\":\"5\"}'`.
- A tool failure prints the message on stderr and exits with status 1.
";

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| part.to_string()).collect()
    }

    #[test]
    fn only_listed_commands_stay_out_of_the_application() {
        assert!(COMMANDS.contains(&"call"));
        assert!(!COMMANDS.contains(&"-psn_0_12345"));
    }

    #[test]
    fn argument_values_are_json_when_they_parse_and_text_otherwise() {
        assert_eq!(parse_value("5"), json!(5));
        assert_eq!(parse_value("true"), json!(true));
        assert_eq!(parse_value("[1,2]"), json!([1, 2]));
        assert_eq!(
            parse_value("https://example.test/a"),
            json!("https://example.test/a")
        );
        assert_eq!(parse_value("\"7\""), json!("\"7\""));
        assert_eq!(parse_value(""), json!(""));
    }

    #[test]
    fn pairs_override_the_json_object_and_need_a_name() {
        let base = Some(json!({"format": "url", "text": "old"}));
        let arguments = build_arguments(base, &strings(&["text=new value", "limit=3"]))
            .unwrap_or_else(|failure| panic!("{}", failure.message));
        assert_eq!(
            arguments,
            json!({"format": "url", "text": "new value", "limit": 3})
        );
        assert!(build_arguments(None, &strings(&["novalue"])).is_err());
        assert!(build_arguments(None, &strings(&["=x"])).is_err());
    }

    #[test]
    fn json_arguments_must_be_an_object() {
        assert!(parse_json_object("{\"a\":1}").is_ok());
        assert!(parse_json_object("[1]").is_err());
        assert!(parse_json_object("{").is_err());
    }

    #[test]
    fn call_options_take_a_tool_pairs_and_flags_in_any_order() {
        let options = parse_call(&strings(&[
            "encode_text",
            "-a",
            "format=url",
            "--out",
            "answer.txt",
            "--arg",
            "text=a b",
            "--raw",
        ]))
        .unwrap_or_else(|failure| panic!("{}", failure.message));
        assert_eq!(options.tool, "encode_text");
        assert_eq!(options.arguments, json!({"format": "url", "text": "a b"}));
        assert_eq!(options.out.as_deref(), Some("answer.txt"));
        assert!(options.raw);
        assert!(parse_call(&strings(&[])).is_err());
        assert!(parse_call(&strings(&["a", "b"])).is_err());
        assert!(parse_call(&strings(&["a", "--nope"])).is_err());
        assert!(parse_call(&strings(&["a", "-a"])).is_err());
    }

    #[test]
    fn a_result_prints_its_text_and_keeps_other_content() {
        let result = json!({"content": [
            {"type": "text", "text": "one"},
            {"type": "image", "data": "AA==", "mimeType": "image/png"},
        ]});
        let text = result_text(&result);
        assert!(text.starts_with("one\n"));
        assert!(text.contains("\"image\""));
        let structured = json!({"content": [], "structuredContent": {"n": 1}});
        assert!(result_text(&structured).contains("\"n\": 1"));
    }

    #[test]
    fn a_tool_is_described_with_its_required_arguments() {
        let tool = json!({
            "name": "encode_text",
            "description": "Encode text. Formats vary.",
            "inputSchema": {
                "type": "object",
                "required": ["text"],
                "properties": {
                    "text": {"type": "string", "description": "What to encode. More."},
                    "format": {"type": "string"},
                },
            },
        });
        let text = describe(&tool);
        assert!(text.starts_with("encode_text\n"));
        assert!(text.contains("text (string, required)  What to encode."));
        assert!(text.contains("format (string)"));
        assert_eq!(first_sentence("Encode text. Formats vary."), "Encode text.");
        assert_eq!(first_sentence("No full stop"), "No full stop");
    }

    #[test]
    fn the_client_lists_and_calls_tools_through_the_real_listener() {
        let (bridge, _commands) = crate::mcp::bridge::Bridge::new();
        let server = crate::mcp::server::start(0, "cli-token".into(), bridge).unwrap();
        let mut session = Session::open(server.url(), "cli-token".into())
            .unwrap_or_else(|failure| panic!("{}", failure.message));
        let tools = session
            .list_tools()
            .unwrap_or_else(|failure| panic!("{}", failure.message));
        assert!(tools.iter().any(|tool| tool["name"] == "encode_text"));
        let result = session
            .request(
                "tools/call",
                json!({"name": "encode_text", "arguments": {"format": "url", "text": "a b"}}),
                Duration::from_secs(10),
            )
            .unwrap_or_else(|failure| panic!("{}", failure.message));
        assert!(result_text(&result).contains("a%20b"));
        let failure = Session::open(server.url(), "wrong".into()).err().unwrap();
        assert_eq!(failure.code, UNREACHABLE);
    }
}
