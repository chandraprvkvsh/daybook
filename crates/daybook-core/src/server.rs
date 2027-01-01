//! Where the language model is. The address and the key are read when they are needed: from a file the user chose, from
//! the settings of opencode, or else from the environment. They are never stored, shown or logged by this app.

use ew_intel::{Config, Fault};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerChoice {
    /// An env file with `LOCAL_LLM_BASE_URL`, `LOCAL_LLM_MODEL` and `LOCAL_LLM_API_KEY`. Without it opencode's settings are used.
    pub env_file: Option<PathBuf>,
    /// `provider/model` in the settings of opencode. Without it, the ones opencode itself uses.
    pub model: Option<String>,
}

fn wrong(what: &str) -> Fault {
    Fault::Settings(what.to_owned())
}

/// `opencode` is its directory, usually `~/.config/opencode`.
pub fn load_server(choice: &ServerChoice, opencode: &Path) -> Result<Config, Fault> {
    if choice.env_file.is_some() {
        return Config::load(choice.env_file.as_deref());
    }
    from_opencode(choice, opencode).or_else(|e| {
        if Config::is_set(None) {
            Config::load(None)
        } else {
            Err(e)
        }
    })
}

fn from_opencode(choice: &ServerChoice, opencode: &Path) -> Result<Config, Fault> {
    let mut wanted: Vec<String> = choice.model.clone().into_iter().collect();
    let mut found = None;
    for name in ["opencode.json", "opencode.jsonc"] {
        let Ok(text) = std::fs::read_to_string(opencode.join(name)) else {
            continue;
        };
        // The error of the parser could show a part of the file.
        let all: Value =
            serde_json::from_str(&plain_json(&text)).map_err(|_| wrong("the settings of opencode cannot be read"))?;
        if choice.model.is_none() {
            wanted.extend(
                ["small_model", "model"]
                    .iter()
                    .filter_map(|k| all[*k].as_str().map(str::to_owned)),
            );
        }
        found = found.or_else(|| wanted.iter().find_map(|w| pick(&all, w, opencode)));
        if found.is_none() && choice.model.is_none() {
            found = any(&all, opencode);
        }
    }
    found.ok_or_else(|| wrong("no language model server is set up: choose a settings file, or set one up in opencode"))
}

fn pick(all: &Value, wanted: &str, dir: &Path) -> Option<Config> {
    let (provider, model) = wanted.split_once('/')?;
    config(&all["provider"][provider], model, dir)
}

/// The first server with an address of its own.
fn any(all: &Value, dir: &Path) -> Option<Config> {
    all["provider"].as_object()?.values().find_map(|p| {
        let model = p["models"].as_object()?.keys().next()?;
        config(p, model, dir)
    })
}

fn config(provider: &Value, model: &str, dir: &Path) -> Option<Config> {
    let url = expand(provider["options"]["baseURL"].as_str()?, dir)?;
    let entry = provider["models"].get(model)?;
    let id = entry["id"].as_str().unwrap_or(model);
    let key = match provider["options"]["apiKey"].as_str() {
        Some(k) => Some(expand(k, dir)?),
        None => None,
    };
    Some(Config::new(&url, id, key.as_deref()))
}

/// opencode writes `{env:NAME}` and `{file:path}` for values that are kept elsewhere.
fn expand(value: &str, dir: &Path) -> Option<String> {
    let mut out = String::new();
    let mut rest = value;
    while let Some(at) = rest.find('{') {
        let (before, tail) = rest.split_at(at);
        out += before;
        let end = tail.find('}')?;
        let inside = &tail[1..end];
        if let Some(name) = inside.strip_prefix("env:") {
            out += &std::env::var(name).ok()?;
        } else if let Some(path) = inside.strip_prefix("file:") {
            let path = match path.strip_prefix("~/") {
                Some(p) => PathBuf::from(std::env::var_os("HOME")?).join(p),
                None => dir.join(path),
            };
            out += std::fs::read_to_string(path).ok()?.trim();
        } else {
            out += &tail[..=end];
        }
        rest = &tail[end + 1..];
    }
    Some(out + rest)
}

/// JSON without the comments and the last commas that opencode allows.
fn plain_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut inside = false;
    while let Some(c) = chars.next() {
        if inside {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => inside = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                inside = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if (last, c) == ('*', '/') {
                        break;
                    }
                    last = c;
                }
            }
            ('}' | ']', _) => {
                let kept = out.trim_end().len();
                if out[..kept].ends_with(',') {
                    out.truncate(kept - 1);
                }
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ew_intel::{Client, Form, Model};
    use std::io::{Read, Write};

    /// What a server gets to see: the only way to look into the settings, which show nothing.
    fn request(config: impl FnOnce(u16) -> Config) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let config = config(listener.local_addr().unwrap().port());
        let server = std::thread::spawn(move || {
            let mut stream = listener.accept().unwrap().0;
            let mut seen = vec![0; 8192];
            let n = stream.read(&mut seen).unwrap();
            let _ = stream.write_all(b"HTTP/1.1 401 No\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            String::from_utf8_lossy(&seen[..n]).into_owned()
        });
        let form = Form {
            name: "x",
            system: "s",
            user: "u",
            schema: serde_json::json!({}),
            max_tokens: 1,
        };
        let _ = Client::new(&config).unwrap().fill(&form);
        server.join().unwrap()
    }

    #[test]
    fn the_settings_of_opencode_are_used_with_keys_kept_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("key"), "made-up-key\n").unwrap();
        let seen = request(|port| {
            let text = format!(
                r#"{{ // a comment with "quotes"
                "model": "gone/x", "small_model": "lan/fast", /* more */
                "provider": {{"lan": {{"options": {{"baseURL": "http://127.0.0.1:{port}/v1", "apiKey": "{{file:key}}"}},
                "models": {{"fast": {{"id": "the-model"}},}},}}}},}}"#
            );
            std::fs::write(dir.path().join("opencode.json"), text).unwrap();
            from_opencode(&ServerChoice::default(), dir.path()).unwrap()
        });
        assert!(seen.starts_with("POST /v1/chat/completions "), "{seen}");
        assert!(seen.contains("Bearer made-up-key"));
    }

    #[test]
    fn what_is_missing_or_broken_is_said_without_the_content() {
        let dir = tempfile::tempdir().unwrap();
        let load = || {
            from_opencode(&ServerChoice::default(), dir.path())
                .unwrap_err()
                .to_string()
        };
        assert!(load().contains("no language model server"));
        std::fs::write(dir.path().join("opencode.json"), "{\"secret-thing\" oops").unwrap();
        assert_eq!(load(), "the settings of opencode cannot be read");
        let missing = r#"{"model":"a/b","provider":{"a":{"options":{"baseURL":"http://127.0.0.1:1","apiKey":"{env:NO_SUCH_NAME_HERE}"},"models":{"b":{}}}}}"#;
        std::fs::write(dir.path().join("opencode.json"), missing).unwrap();
        assert!(load().contains("no language model server"));
    }
}
