//! Talks to a language model through the OpenAI chat API.
//!
//! Ollama, LM Studio, llama.cpp, vLLM and `LiteLLM` all offer it, so a local
//! Gemma and one behind a company gateway work the same way.

use std::{fmt, fs, path::PathBuf, time::Duration};

use serde::{Deserialize, Serialize};
use ureq::{
    Agent,
    http::Uri,
    tls::{PemItem, RootCerts, TlsConfig, parse_pem},
};

use crate::{Error, Result};

/// Local models can take minutes for a long meeting.
const TIMEOUT: Duration = Duration::from_secs(600);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Something that answers a prompt.
pub trait ChatModel {
    /// Answers `user`, following the instructions in `system`.
    ///
    /// # Errors
    ///
    /// Fails if there is no usable answer.
    fn complete(&self, system: &str, user: &str) -> Result<String>;
}

/// A value that must never be shown or logged.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    /// Wraps a secret.
    #[must_use]
    pub const fn new(value: String) -> Self {
        Self(value)
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<hidden>)")
    }
}

/// How to reach a model.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LlmConfig {
    /// Base address, usually ending in `/v1`.
    pub url: String,
    /// Name of the model on that server.
    pub model: String,
    /// Key, if the server needs one.
    pub api_key: Option<Secret>,
    /// PEM file with the certificate authority of a private server. Only this
    /// authority is then trusted.
    pub ca_cert: Option<PathBuf>,
}

impl LlmConfig {
    /// The computer that meetings are sent to, or `None` if the model runs on
    /// this one.
    ///
    /// # Errors
    ///
    /// Fails if the address cannot be used.
    pub fn remote_host(&self) -> Result<Option<String>> {
        check_address(&self.url)
    }
}

/// A model behind an OpenAI-compatible server.
pub struct OpenAiClient {
    agent: Agent,
    endpoint: String,
    model: String,
    api_key: Option<Secret>,
}

impl OpenAiClient {
    /// Prepares the client. Nothing is sent yet.
    ///
    /// # Errors
    ///
    /// Fails if the address is invalid or would send meetings unencrypted to
    /// another computer, or if the certificate cannot be read.
    pub fn new(config: LlmConfig) -> Result<Self> {
        check_address(&config.url)?;
        let mut builder = Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .http_status_as_error(false)
            // A redirect could take the meeting to another server.
            .max_redirects(0);
        if let Some(path) = &config.ca_cert {
            let pem = fs::read(path).map_err(Error::io(path))?;
            let certificates: Vec<_> = parse_pem(&pem)
                .filter_map(|item| match item {
                    Ok(PemItem::Certificate(certificate)) => Some(certificate),
                    _ => None,
                })
                .collect();
            if certificates.is_empty() {
                return Err(Error::NoCertificate(path.clone()));
            }
            let tls = TlsConfig::builder().root_certs(RootCerts::from(certificates));
            builder = builder.tls_config(tls.build());
        }
        Ok(Self {
            agent: builder.build().into(),
            endpoint: format!("{}/chat/completions", config.url.trim_end_matches('/')),
            model: config.model,
            api_key: config.api_key,
        })
    }
}

impl ChatModel for OpenAiClient {
    fn complete(&self, system: &str, user: &str) -> Result<String> {
        let body = Request {
            model: &self.model,
            temperature: 0.2,
            messages: [
                Message {
                    role: "system",
                    content: system,
                },
                Message {
                    role: "user",
                    content: user,
                },
            ],
        };
        // Sent as bytes and not as a stream, so that it has a length: some
        // gateways refuse a chunked body.
        let body = serde_json::to_vec(&body).map_err(|error| Error::Llm(error.to_string()))?;
        let mut request = self
            .agent
            .post(&self.endpoint)
            .header("Content-Type", "application/json");
        if let Some(Secret(key)) = &self.api_key {
            request = request.header("Authorization", format!("Bearer {key}"));
        }
        let failed = |error: ureq::Error| Error::Llm(error.to_string());
        let mut response = request.send(&body).map_err(failed)?;
        if !response.status().is_success() {
            // The body may repeat the prompt, so only the status is reported.
            return Err(Error::Llm(format!(
                "the server answered {}",
                response.status()
            )));
        }
        let response: Response = response.body_mut().read_json().map_err(failed)?;
        response
            .choices
            .into_iter()
            .next()
            .and_then(|choice| choice.message.content)
            .filter(|content| !content.trim().is_empty())
            .ok_or_else(|| Error::Llm("the answer is empty".to_owned()))
    }
}

/// Allows HTTPS anywhere, and plain HTTP only on this computer. Returns the
/// host if it is another computer.
pub(crate) fn check_address(url: &str) -> Result<Option<String>> {
    let invalid = || Error::LlmAddress(url.to_owned());
    let uri: Uri = url.parse().map_err(|_| invalid())?;
    let host = uri.host().ok_or_else(invalid)?;
    let is_local = matches!(host, "localhost" | "127.0.0.1" | "[::1]");
    match uri.scheme_str() {
        Some("https" | "http") if is_local => Ok(None),
        Some("https") => Ok(Some(host.to_owned())),
        _ => Err(invalid()),
    }
}

/// Whether both addresses lead to the same program on the same computer.
pub(crate) fn same_server(a: &str, b: &str) -> bool {
    let server = |url: &str| {
        let uri: Uri = url.parse().ok()?;
        Some((uri.scheme().cloned()?, uri.authority().cloned()?))
    };
    server(a).is_some_and(|a| server(b) == Some(a))
}

#[derive(Serialize)]
struct Request<'a> {
    model: &'a str,
    temperature: f32,
    messages: [Message<'a>; 2],
}

#[derive(Serialize)]
struct Message<'a> {
    role: &'static str,
    content: &'a str,
}

#[derive(Deserialize)]
struct Response {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: Answer,
}

#[derive(Deserialize)]
struct Answer {
    content: Option<String>,
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread::{self, JoinHandle},
    };

    use super::*;

    /// Answers one request and returns its headers and body.
    fn serve(status: &str, body: &str) -> (String, JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1/", listener.local_addr().unwrap());
        let answer = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(socket.try_clone().unwrap());
            let mut request = String::new();
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                request += &line;
                if line == "\r\n" {
                    break;
                }
            }
            let mut content = vec![0; length];
            reader.read_exact(&mut content).unwrap();
            socket.write_all(answer.as_bytes()).unwrap();
            request + &String::from_utf8(content).unwrap()
        });
        (url, server)
    }

    fn client(url: &str) -> OpenAiClient {
        OpenAiClient::new(LlmConfig {
            url: url.to_owned(),
            model: "gemma".to_owned(),
            api_key: Some(Secret::new("test-key".to_owned())),
            ca_cert: None,
        })
        .unwrap()
    }

    #[test]
    fn sends_the_prompt_and_returns_the_answer() {
        let (url, server) = serve("200 OK", r#"{"choices":[{"message":{"content":"γεια"}}]}"#);
        assert_eq!(client(&url).complete("rules", "text").unwrap(), "γεια");
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /v1/chat/completions "));
        assert!(
            request
                .to_lowercase()
                .contains("authorization: bearer test-key")
        );
        assert!(request.contains(r#""model":"gemma""#));
        assert!(request.contains(r#"{"role":"system","content":"rules"}"#));
    }

    #[test]
    fn a_refusal_is_an_error_without_the_body() {
        let (url, server) = serve("401 Unauthorized", r#"{"error":"test-key"}"#);
        let error = client(&url).complete("a", "b").unwrap_err().to_string();
        server.join().unwrap();
        assert!(error.contains("401"), "{error}");
        assert!(!error.contains("test-key"), "{error}");
    }

    #[test]
    fn meetings_never_travel_unencrypted() {
        let host = check_address("https://llm.example.com/v1").unwrap();
        assert_eq!(host.as_deref(), Some("llm.example.com"));
        assert_eq!(check_address("http://localhost:11434/v1").unwrap(), None);
        for url in [
            "http://llm.example.com/v1",
            "http://localhost.example.com",
            "ftp://localhost",
            "/v1",
            "",
        ] {
            assert!(check_address(url).is_err(), "{url}");
        }
    }

    #[test]
    fn a_server_is_more_than_its_name() {
        let url = "https://llm.example.com/v1";
        assert!(same_server(url, "https://LLM.example.com/v2"));
        for other in [
            "https://llm.example.com:8443/v1",
            "http://llm.example.com/v1",
            "https://example.com/v1",
            "",
        ] {
            assert!(!same_server(url, other), "{other}");
        }
        assert!(!same_server("", ""));
    }

    #[test]
    fn a_secret_is_hidden_in_debug_output() {
        let secret = Secret::new("test-key".to_owned());
        assert_eq!(format!("{secret:?}"), "Secret(<hidden>)");
    }
}
