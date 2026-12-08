//! Provider sign-in without a terminal. Pi has no RPC login command, so this
//! drives Pi's own `ModelRuntime.login` through a small Node helper
//! (`login-helper.mjs`) that speaks JSONL, and which writes `auth.json` itself.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::{Arc, Mutex};

use anyhow::{Context as _, Result, anyhow};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::home::{Homes, gentle_pi_root, pi_package};
use crate::launch::{LaunchSpec, child_path, resolve_node};
use crate::remote::relay;

const SCRIPT: &str = include_str!("login-helper.mjs");

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ProviderInfo {
    pub id: String,
    pub name: String,
    pub configured: bool,
    pub source: Option<String>,
    pub oauth: Option<OAuthInfo>,
    #[serde(rename = "apiKey")]
    pub api_key: Option<ApiKeyInfo>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct OAuthInfo {
    pub label: String,
    pub subscription: bool,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ApiKeyInfo {
    pub interactive: bool,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct PromptOption {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AuthPrompt {
    Text {
        message: String,
        placeholder: Option<String>,
    },
    Secret {
        message: String,
        placeholder: Option<String>,
    },
    Select {
        message: String,
        options: Vec<PromptOption>,
    },
    ManualCode {
        message: String,
        placeholder: Option<String>,
    },
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AuthEvent {
    Info {
        message: String,
    },
    AuthUrl {
        url: String,
        instructions: Option<String>,
    },
    DeviceCode {
        #[serde(rename = "userCode")]
        user_code: String,
        #[serde(rename = "verificationUri")]
        verification_uri: String,
    },
    Progress {
        message: String,
    },
    #[serde(other)]
    Other,
}

/// One request to the helper, as `login-helper.mjs` reads it.
#[derive(Clone, PartialEq, Eq)]
pub enum LoginRequest {
    /// The providers, answered `providers`.
    List,
    /// Sign in to `provider`, with an account (`oauth`) or an API key.
    Login { provider: String, oauth: bool },
    /// Remove `provider`'s stored credentials.
    Logout { provider: String },
    /// The answer to prompt `id` (an API key, a code, a choice).
    Answer { id: u64, value: String },
    /// Prompt `id` goes unanswered: the sign-in it belongs to fails.
    CancelPrompt { id: u64 },
    /// Stop the sign-in in progress.
    Cancel,
}

impl LoginRequest {
    /// As the helper reads it, one JSON line.
    pub fn to_json(&self) -> Value {
        match self {
            Self::List => json!({"type": "list"}),
            Self::Login { provider, oauth } => {
                json!({"type": "login", "provider": provider, "authType": if *oauth { "oauth" } else { "api_key" }})
            }
            Self::Logout { provider } => json!({"type": "logout", "provider": provider}),
            Self::Answer { id, value } => json!({"type": "response", "id": id, "value": value}),
            Self::CancelPrompt { id } => json!({"type": "cancel_prompt", "id": id}),
            Self::Cancel => json!({"type": "cancel"}),
        }
    }
}

/// Never an answer's value: it may be an API key or a code.
impl std::fmt::Debug for LoginRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::List => write!(f, "List"),
            Self::Login { provider, oauth } => write!(f, "Login({provider}, oauth: {oauth})"),
            Self::Logout { provider } => write!(f, "Logout({provider})"),
            Self::Answer { id, .. } => write!(f, "Answer({id})"),
            Self::CancelPrompt { id } => write!(f, "CancelPrompt({id})"),
            Self::Cancel => write!(f, "Cancel"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum LoginMessage {
    Ready,
    Providers(Vec<ProviderInfo>),
    Prompt { id: u64, prompt: AuthPrompt },
    PromptDismissed(u64),
    Event(AuthEvent),
    Done,
    Error(String),
    Exited,
}

fn parse(line: &str) -> Option<LoginMessage> {
    parse_message(&serde_json::from_str(line).ok()?)
}

/// One of the helper's messages, as it wrote it (a line of its output, or
/// one relayed from another machine's helper); `None` for anything else.
pub fn parse_message(value: &Value) -> Option<LoginMessage> {
    Some(match value["type"].as_str()? {
        "ready" => LoginMessage::Ready,
        "providers" => {
            LoginMessage::Providers(serde_json::from_value(value["providers"].clone()).ok()?)
        }
        "prompt" => LoginMessage::Prompt {
            id: value["id"].as_u64()?,
            prompt: serde_json::from_value(value["prompt"].clone()).ok()?,
        },
        "prompt_dismissed" => LoginMessage::PromptDismissed(value["id"].as_u64()?),
        "event" => LoginMessage::Event(serde_json::from_value(value["event"].clone()).ok()?),
        "done" => LoginMessage::Done,
        "error" => LoginMessage::Error(
            value["message"]
                .as_str()
                .unwrap_or("Sign-in failed")
                .to_string(),
        ),
        _ => return None,
    })
}

/// The helper's arguments: the script, the Pi package, and — when the launch
/// knows it — the gentle-pi package, which publishes the providers the helper
/// registers ([`gentle_pi_root`], `runtime/provider-configs.mjs`). Without it
/// the helper signs in exactly as it did before.
fn helper_args(script: &Path, package: &Path, gentle_pi: Option<&Path>) -> Vec<OsString> {
    let mut args = vec![
        script.as_os_str().to_owned(),
        package.as_os_str().to_owned(),
    ];
    args.extend(gentle_pi.map(|root| root.as_os_str().to_owned()));
    args
}

pub struct LoginHelper {
    stdin: Mutex<Option<ChildStdin>>,
    child: Arc<Mutex<Child>>,
}

impl LoginHelper {
    /// Start the helper for `spec`'s Gentle Shell, on `homes`' `auth.json`:
    /// its messages, and [`LoginMessage::Exited`] once it ends.
    pub fn spawn(
        spec: &LaunchSpec,
        homes: &Homes,
    ) -> Result<(Self, async_channel::Receiver<LoginMessage>)> {
        let (helper, stdout) = Self::start(spec, homes)?;
        let (tx, rx) = async_channel::unbounded();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if let Some(message) = parse(&line)
                    && tx.send_blocking(message).is_err()
                {
                    return;
                }
            }
            let _ = tx.send_blocking(LoginMessage::Exited);
        });
        Ok((helper, rx))
    }

    /// [`Self::spawn`], for a server that relays the helper to another
    /// machine (`pi_rpc::remote::relay`'s `login_message`): its messages as
    /// it wrote them, only the ones [`parse_message`] knows, a line longer
    /// than [`relay::LOGIN_LINE_LIMIT`] skipped. The channel closes once it
    /// ends.
    pub fn spawn_relayed(
        spec: &LaunchSpec,
        homes: &Homes,
    ) -> Result<(Self, async_channel::Receiver<Value>)> {
        let (helper, stdout) = Self::start(spec, homes)?;
        let (tx, rx) = async_channel::unbounded();
        std::thread::spawn(move || {
            read_lines(
                stdout,
                relay::LOGIN_LINE_LIMIT,
                |line| match serde_json::from_slice::<Value>(line) {
                    Ok(message) if parse_message(&message).is_some() => {
                        tx.send_blocking(message).is_ok()
                    }
                    _ => true,
                },
            );
        });
        Ok((helper, rx))
    }

    fn start(spec: &LaunchSpec, homes: &Homes) -> Result<(Self, ChildStdout)> {
        let package = pi_package(spec)?;
        // A Shell without a locatable gentle-pi package keeps the providers it
        // already had: the helper treats the argument as optional.
        let gentle_pi = gentle_pi_root(spec);
        // A self-contained or managed install runs its own Node; the PATH may have none.
        let node = match &spec.bundled {
            Some(bundled) => bundled.node.clone(),
            None => resolve_node(&spec.cwd)?,
        };
        let script = std::env::temp_dir().join(format!(
            "gentle-shell-gpui-login-{}.mjs",
            env!("CARGO_PKG_VERSION")
        ));
        if std::fs::read_to_string(&script).ok().as_deref() != Some(SCRIPT) {
            std::fs::write(&script, SCRIPT)?;
        }
        let mut command = crate::command(node);
        command
            .args(helper_args(&script, &package, gentle_pi.as_deref()))
            .current_dir(&spec.cwd)
            .env("PI_CODING_AGENT_DIR", &homes.agent)
            .env("PATH", child_path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command
            .spawn()
            .context("failed to start the sign-in helper")?;
        crate::job::contain(&child);
        let stdin = child.stdin.take().context("helper stdin")?;
        let stdout = child.stdout.take().context("helper stdout")?;
        Ok((
            Self {
                stdin: Mutex::new(Some(stdin)),
                child: Arc::new(Mutex::new(child)),
            },
            stdout,
        ))
    }

    fn send(&self, value: Value) -> Result<()> {
        let mut guard = self.stdin.lock().unwrap();
        let stdin = guard
            .as_mut()
            .ok_or_else(|| anyhow!("sign-in helper closed"))?;
        let mut line = serde_json::to_vec(&value)?;
        line.push(b'\n');
        stdin.write_all(&line)?;
        stdin.flush()?;
        Ok(())
    }

    /// Send `request` to the helper.
    pub fn request(&self, request: &LoginRequest) -> Result<()> {
        self.send(request.to_json())
    }
}

/// Each line of `reader`, without its newline, to `line` until it ends or
/// `line` says to stop (`false`); one longer than `limit` bytes is skipped
/// whole, never held.
fn read_lines(reader: impl Read, limit: usize, mut line: impl FnMut(&[u8]) -> bool) {
    let mut reader = BufReader::new(reader);
    let mut buf = Vec::new();
    // Up to `limit` bytes and the newline after them.
    let mut next = |buf: &mut Vec<u8>| {
        buf.clear();
        (&mut reader)
            .take(limit as u64 + 1)
            .read_until(b'\n', buf)
            .unwrap_or(0)
    };
    loop {
        if next(&mut buf) == 0 {
            return;
        }
        if buf.last() == Some(&b'\n') {
            buf.pop();
        } else if buf.len() > limit {
            // Too long: what is left of it goes unread up to its newline.
            loop {
                if next(&mut buf) == 0 {
                    return;
                }
                if buf.last() == Some(&b'\n') {
                    break;
                }
            }
            continue;
        }
        if !line(&buf) {
            return;
        }
    }
}

impl Drop for LoginHelper {
    fn drop(&mut self) {
        self.stdin.lock().unwrap().take();
        let mut child = self.child.lock().unwrap();
        let _ = child.kill();
        // Reaped, or it stays a zombie until the app exits.
        let _ = child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines up to the limit come whole, without their newline, the last
    /// one too; a longer one is skipped whole, and the next comes after it.
    #[test]
    fn lines_past_the_limit_are_skipped_whole() {
        let lines = |text: &str, limit: usize| {
            let mut seen = Vec::new();
            read_lines(text.as_bytes(), limit, |line| {
                seen.push(String::from_utf8_lossy(line).into_owned());
                true
            });
            seen
        };
        assert_eq!(lines("ab\ncd\nef", 4), ["ab", "cd", "ef"]);
        assert_eq!(lines("abcd\nabcde\nxy\n", 4), ["abcd", "xy"]);
        assert_eq!(
            lines(&format!("{}\nok\n", "z".repeat(50)), 4),
            ["ok"],
            "many reads past the limit"
        );
        assert_eq!(lines("abcdefgh", 4), Vec::<String>::new());
        let mut first = Vec::new();
        read_lines("a\nb\n".as_bytes(), 4, |line| {
            first.push(line.to_vec());
            false
        });
        assert_eq!(first, [b"a".to_vec()], "stops when told");
    }

    /// The helper's arguments as the app builds them: the script and the Pi
    /// package as before, and the gentle-pi package only when one is known.
    #[test]
    fn helper_args_carry_the_gentle_pi_root_only_when_known() {
        let args = |gentle_pi: Option<&Path>| {
            helper_args(
                Path::new("helper.mjs"),
                Path::new("pi-coding-agent"),
                gentle_pi,
            )
            .into_iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
        };
        assert_eq!(args(None), ["helper.mjs", "pi-coding-agent"]);
        assert_eq!(
            args(Some(Path::new("gentle-pi"))),
            ["helper.mjs", "pi-coding-agent", "gentle-pi"]
        );
    }

    #[test]
    fn helper_records_parse() {
        let providers = r#"{"type":"providers","providers":[{"id":"anthropic","name":"Anthropic","configured":false,"source":null,"oauth":{"label":"Anthropic (Claude Pro/Max)","subscription":true},"apiKey":{"interactive":true}}]}"#;
        let LoginMessage::Providers(list) = parse(providers).unwrap() else {
            panic!()
        };
        assert_eq!(
            list[0].oauth.as_ref().unwrap().label,
            "Anthropic (Claude Pro/Max)"
        );
        assert!(list[0].api_key.as_ref().unwrap().interactive);

        let prompt = r#"{"type":"prompt","id":3,"prompt":{"type":"select","message":"How?","options":[{"id":"browser","label":"Browser"}]}}"#;
        assert!(matches!(
            parse(prompt),
            Some(LoginMessage::Prompt {
                id: 3,
                prompt: AuthPrompt::Select { .. }
            })
        ));

        let device = r#"{"type":"event","event":{"type":"device_code","userCode":"AB-12","verificationUri":"https://github.com/login/device","intervalSeconds":5}}"#;
        assert_eq!(
            parse(device),
            Some(LoginMessage::Event(AuthEvent::DeviceCode {
                user_code: "AB-12".into(),
                verification_uri: "https://github.com/login/device".into()
            }))
        );
        assert_eq!(
            parse(r#"{"type":"event","event":{"type":"new_kind"}}"#),
            Some(LoginMessage::Event(AuthEvent::Other))
        );
    }
}
