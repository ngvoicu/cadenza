//! The MCP servers that every agent is given besides its own: a browser, for one. The person lists
//! them once, in the form other programs have them in too.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use agent_client_protocol::v1::schema::{EnvVariable, HttpHeader, McpServer, McpServerHttp, McpServerStdio};
use serde::Deserialize;

use crate::launch;

#[derive(Deserialize)]
struct List {
    #[serde(rename = "mcpServers")]
    servers: BTreeMap<String, Entry>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(rename = "type")]
    kind: Option<String>,
    command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    url: Option<String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
}

/// Where the list is.
pub fn file() -> Option<PathBuf> {
    let set = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|folder| folder.is_absolute());
    let folder = set.or_else(|| Some(std::env::home_dir()?.join(".config")))?;
    Some(folder.join("cadenza").join("mcp.json"))
}

/// The servers listed in `file`, none when there is no such file. Their programs are looked for in
/// `path`. When it cannot be made out, what is wrong with it.
pub fn listed(file: &Path, path: &OsStr) -> Result<Vec<McpServer>, String> {
    let wrong = |why: String| format!("{}: {why}", file.display());
    let written = match std::fs::read_to_string(file) {
        Ok(written) => written,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(wrong(error.to_string())),
    };
    let list: List = serde_json::from_str(&written).map_err(|error| wrong(error.to_string()))?;
    list.servers.into_iter().map(|(name, entry)| server(name, entry, path).map_err(wrong)).collect()
}

fn server(name: String, entry: Entry, path: &OsStr) -> Result<McpServer, String> {
    match (entry.command, entry.url, entry.kind.as_deref()) {
        (Some(command), None, None | Some("stdio")) => {
            // The protocol wants the whole path of it.
            let program = launch::program(&command, path)
                .ok_or_else(|| format!("the server \"{name}\" runs \"{command}\", which is not installed"))?;
            let env = entry.env.into_iter().map(|(name, value)| EnvVariable::new(name, value)).collect();
            Ok(McpServer::Stdio(McpServerStdio::new(name, program).args(entry.args).env(env)))
        }
        (None, Some(url), None | Some("http" | "streamable-http")) => {
            let headers = entry.headers.into_iter().map(|(name, value)| HttpHeader::new(name, value)).collect();
            Ok(McpServer::Http(McpServerHttp::new(name, url).headers(headers)))
        }
        _ => Err(format!("the server \"{name}\" needs either a \"command\" or the \"url\" of an HTTP server")),
    }
}

pub fn name(server: &McpServer) -> &str {
    match server {
        McpServer::Stdio(server) => &server.name,
        McpServer::Http(server) => &server.name,
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(test: &str, written: &str) -> Result<Vec<McpServer>, String> {
        let file = std::env::temp_dir().join(format!("cadenza-servers-{test}-{}.json", std::process::id()));
        std::fs::write(&file, written).unwrap();
        let listed = listed(&file, OsStr::new("/usr/bin:/bin"));
        std::fs::remove_file(&file).unwrap();
        listed
    }

    #[test]
    fn a_program_and_an_address_are_servers() {
        let written = r#"{"mcpServers": {
            "docs": {"type": "http", "url": "https://a.ro/mcp", "headers": {"Authorization": "Bearer x"}},
            "browser": {"command": "sh", "args": ["-c", "true"], "env": {"KEY": "y"}}
        }}"#;
        let listed = read("both", written).unwrap();
        let program = launch::program("sh", OsStr::new("/usr/bin:/bin")).unwrap();
        assert!(program.is_absolute());
        let browser = McpServerStdio::new("browser", program)
            .args(vec!["-c".to_owned(), "true".to_owned()])
            .env(vec![EnvVariable::new("KEY", "y")]);
        let docs =
            McpServerHttp::new("docs", "https://a.ro/mcp").headers(vec![HttpHeader::new("Authorization", "Bearer x")]);
        assert_eq!(listed, [McpServer::Stdio(browser), McpServer::Http(docs)]);
        assert_eq!(listed.iter().map(name).collect::<Vec<_>>(), ["browser", "docs"]);
        assert_eq!(super::listed(Path::new("/nowhere/mcp.json"), OsStr::new("")), Ok(Vec::new()));
    }

    #[test]
    fn what_is_wrong_with_the_list_is_told() {
        for (at, (written, why)) in [
            ("{", "line 1"),
            ("{}", "mcpServers"),
            (r#"{"mcpServers": {"a": {"command": "no-such-program"}}}"#, "\"no-such-program\", which is not installed"),
            (r#"{"mcpServers": {"a": {"type": "sse", "url": "https://a.ro"}}}"#, "\"a\" needs either"),
            (r#"{"mcpServers": {"a": {}}}"#, "\"a\" needs either"),
        ]
        .into_iter()
        .enumerate()
        {
            let told = read(&format!("wrong-{at}"), written).unwrap_err();
            assert!(told.contains(why) && told.contains("cadenza-servers"), "{told}");
        }
    }
}
