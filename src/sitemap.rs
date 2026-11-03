use serde::Serialize;
use std::collections::BTreeMap;

pub struct Visit<'a> {
    pub host: String,
    pub port: u16,
    pub tls: bool,
    pub method: &'a str,
    pub path: &'a str,
    pub status: Option<u16>,
    pub bytes: usize,
    pub content_type: &'a str,
}

#[derive(Debug, Default, Serialize)]
pub struct Node {
    pub name: String,
    pub path: String,
    pub endpoints: Vec<Endpoint>,
    pub children: Vec<Node>,
}
impl Node {
    pub fn endpoint_count(&self) -> usize {
        self.endpoints.len()
            + self
                .children
                .iter()
                .map(Node::endpoint_count)
                .sum::<usize>()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Endpoint {
    pub method: String,
    pub path: String,
    pub status: Option<u16>,
    pub content_type: String,
    pub bytes: usize,
    pub hits: usize,
}

#[derive(Debug, Serialize)]
pub struct Site {
    pub origin: String,
    pub host: String,
    pub secure: bool,
    pub root: Node,
    pub endpoints: usize,
}

#[derive(Default)]
struct Building {
    root: Node,
    endpoints: BTreeMap<(String, String), Endpoint>,
}

pub fn build<'a>(visits: impl IntoIterator<Item = Visit<'a>>) -> Vec<Site> {
    let mut sites: BTreeMap<String, (Building, String, bool)> = BTreeMap::new();
    for visit in visits {
        if visit.host.is_empty() {
            continue;
        }
        let scheme = if visit.tls { "https" } else { "http" };
        let default_port = if visit.tls { 443 } else { 80 };
        let origin = if visit.port == 0 || visit.port == default_port {
            format!("{scheme}://{}", visit.host)
        } else {
            format!("{scheme}://{}:{}", visit.host, visit.port)
        };
        let entry = sites
            .entry(origin)
            .or_insert_with(|| (Building::default(), visit.host.clone(), visit.tls));
        let path = path_only(visit.path);
        let key = (visit.method.to_string(), path.clone());
        entry
            .0
            .endpoints
            .entry(key)
            .and_modify(|endpoint| {
                endpoint.hits += 1;
                endpoint.status = visit.status;
                endpoint.content_type = visit.content_type.to_string();
                endpoint.bytes = visit.bytes;
            })
            .or_insert_with(|| Endpoint {
                method: visit.method.to_string(),
                path: path.clone(),
                status: visit.status,
                content_type: visit.content_type.to_string(),
                bytes: visit.bytes,
                hits: 1,
            });
    }
    sites
        .into_iter()
        .map(|(origin, (mut building, host, secure))| {
            for endpoint in building.endpoints.values() {
                place(&mut building.root, endpoint.clone());
            }
            sort(&mut building.root);
            let endpoints = building.root.endpoint_count();
            Site {
                origin,
                host,
                secure,
                root: building.root,
                endpoints,
            }
        })
        .collect()
}

pub fn path_only(target: &str) -> String {
    let without_query = target.split(['?', '#']).next().unwrap_or(target);
    let path = if let Some(rest) = without_query
        .strip_prefix("http://")
        .or_else(|| without_query.strip_prefix("https://"))
    {
        rest.find('/').map(|at| &rest[at..]).unwrap_or("/")
    } else {
        without_query
    };
    if path.is_empty() {
        "/".to_string()
    } else if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    }
}

const MAX_DEPTH: usize = 48;

fn place(root: &mut Node, endpoint: Endpoint) {
    let segments: Vec<&str> = endpoint
        .path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .take(MAX_DEPTH)
        .collect();
    let mut node = root;
    let mut built = String::new();
    for segment in segments {
        built.push('/');
        built.push_str(segment);
        let path = built.clone();
        let position = node.children.iter().position(|child| child.name == segment);
        node = match position {
            Some(index) => &mut node.children[index],
            None => {
                node.children.push(Node {
                    name: segment.to_string(),
                    path,
                    endpoints: Vec::new(),
                    children: Vec::new(),
                });
                node.children.last_mut().unwrap()
            }
        };
    }
    node.endpoints.push(endpoint);
}

fn sort(node: &mut Node) {
    node.endpoints.sort_by(|a, b| a.method.cmp(&b.method));
    node.children.sort_by(|a, b| a.name.cmp(&b.name));
    for child in &mut node.children {
        sort(child);
    }
}

pub fn outline(site: &Site) -> String {
    let mut out = format!("{} ({} endpoints)\n", site.origin, site.endpoints);
    write_node(&site.root, 0, &mut out);
    out
}
fn write_node(node: &Node, depth: usize, out: &mut String) {
    if depth > 0 {
        let indent = "  ".repeat(depth - 1);
        out.push_str(&format!("{indent}{}/\n", node.name));
    }
    for endpoint in &node.endpoints {
        let indent = "  ".repeat(depth);
        let status = endpoint
            .status
            .map(|code| code.to_string())
            .unwrap_or_else(|| "—".into());
        out.push_str(&format!(
            "{indent}{} {} [{status}]\n",
            endpoint.method, endpoint.path
        ));
    }
    for child in &node.children {
        write_node(child, depth + 1, out);
    }
}
