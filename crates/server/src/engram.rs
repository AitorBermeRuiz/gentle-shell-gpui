//! `engram`: one of the four reads the app's Memory makes
//! (`pi_rpc::remote::relay::EngramRead`), asked of this machine's own Engram
//! for its owner, as the app asks its own: over HTTP at `ENGRAM_URL`, else
//! on loopback at `ENGRAM_PORT` (or Engram's 7437), with `ENGRAM_HTTP_TOKEN`
//! as a bearer token when set, never following a redirect. Only `GET`s of
//! those four paths: nothing here writes. The caller reads on a thread of
//! its own: it blocks up to [`wire::ENGRAM_TIMEOUT_MS`].

use std::time::Duration;

use pi_rpc::remote::relay::{self as wire, EngramAnswer, EngramRead};

/// Why there is no answer when Engram can't be reached.
const NOT_RUNNING: &str = "Engram is not running on this machine";

/// Where this machine's Engram listens, from the server's environment.
fn base_url() -> String {
    if let Ok(url) = std::env::var("ENGRAM_URL")
        && !url.trim().is_empty()
    {
        return url.trim().trim_end_matches('/').to_string();
    }
    let port = std::env::var("ENGRAM_PORT")
        .ok()
        .filter(|p| p.parse::<u16>().is_ok())
        .unwrap_or_else(|| "7437".into());
    format!("http://127.0.0.1:{port}")
}

/// Ask this machine's Engram `read`: its status and body (`None` when the
/// body isn't JSON), or why it couldn't be asked.
pub fn read(read: &EngramRead) -> Result<EngramAnswer, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_millis(wire::ENGRAM_TIMEOUT_MS)))
        .build()
        .into();
    let mut request = agent.get(format!("{}{}", base_url(), read.path()));
    if let Ok(token) = std::env::var("ENGRAM_HTTP_TOKEN")
        && !token.is_empty()
    {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let mut response = request.call().map_err(|_| NOT_RUNNING.to_string())?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|error| format!("could not read Engram's answer: {error}"))?;
    Ok(EngramAnswer {
        status,
        body: serde_json::from_str(&body).ok(),
    })
}
