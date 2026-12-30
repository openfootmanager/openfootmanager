//! The HTTP side of the MCP server: which requests it takes, and how it stops.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::ServerHandler;

fn transport_config(allowed_hosts: Vec<String>) -> StreamableHttpServerConfig {
    StreamableHttpServerConfig::default()
        .with_sse_keep_alive(Some(Duration::from_secs(30)))
        .with_sse_retry(Some(Duration::from_secs(3)))
        .with_legacy_session_mode(true)
        .with_json_response(false)
        .with_allowed_hosts(allowed_hosts)
        // An agent's client sends no `Origin`; a web page always does, and none may play the game.
        .enforce_origin_validation()
}

/// Serves `handler` until `shutdown` resolves.
pub(super) async fn serve<H>(
    listener: tokio::net::TcpListener,
    handler: H,
    allowed_hosts: Vec<String>,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()>
where
    H: ServerHandler + Clone,
{
    let config = transport_config(allowed_hosts);
    let open_streams = config.cancellation_token.clone();
    let service = StreamableHttpService::new(
        move || Ok(handler.clone()),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    let app = axum::Router::new()
        .fallback(axum::routing::any(move |request| {
            let service = service.clone();
            async move { service.handle(request).await }
        }))
        .into_make_service();

    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown.await;
            // axum waits for every open response, and a client's event stream never ends by itself.
            open_streams.cancel();
        })
        .await
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::sync::mpsc;

    use rmcp::model::{ServerCapabilities, ServerConfig};
    use serde_json::{json, Value};

    use super::*;

    const PATIENCE: Duration = Duration::from_secs(20);

    #[derive(Clone)]
    struct NoTools;

    impl ServerHandler for NoTools {
        fn get_info(&self) -> ServerConfig {
            ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
        }
    }

    struct Running {
        address: SocketAddr,
        stop: tokio::sync::oneshot::Sender<()>,
        stopped: mpsc::Receiver<()>,
    }

    fn start() -> Running {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, stopping) = tokio::sync::oneshot::channel::<()>();
        let (tell, stopped) = mpsc::channel();
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap();
            runtime
                .block_on(async {
                    let listener = tokio::net::TcpListener::from_std(listener).unwrap();
                    let shutdown = async {
                        let _ = stopping.await;
                    };
                    serve(listener, NoTools, vec!["127.0.0.1".into()], shutdown).await
                })
                .unwrap();
            let _ = tell.send(());
        });
        Running {
            address,
            stop,
            stopped,
        }
    }

    /// A response being read: its headers, then its body line by line.
    struct Response {
        head: String,
        body: BufReader<TcpStream>,
    }

    impl Response {
        fn status(&self) -> &str {
            self.head.split_whitespace().nth(1).unwrap()
        }

        fn header(&self, name: &str) -> Option<&str> {
            self.head.lines().find_map(|line| {
                let (key, value) = line.split_once(": ")?;
                key.eq_ignore_ascii_case(name).then_some(value)
            })
        }

        /// The first JSON-RPC message of the event stream.
        fn message(&mut self) -> Value {
            loop {
                let mut line = String::new();
                assert_ne!(self.body.read_line(&mut line).unwrap(), 0, "no message");
                let data = line.trim_end().strip_prefix("data: ");
                if let Some(message) = data.and_then(|data| serde_json::from_str(data).ok()) {
                    return message;
                }
            }
        }
    }

    fn send(server: &Running, method: &str, headers: &[(&str, &str)], body: &str) -> Response {
        let mut stream = TcpStream::connect(server.address).unwrap();
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        let mut request = format!(
            "{method} /mcp HTTP/1.1\r\nHost: {}\r\nAccept: application/json, text/event-stream\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\n",
            server.address,
            body.len()
        );
        for (name, value) in headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        request.push_str("\r\n");
        request.push_str(body);
        stream.write_all(request.as_bytes()).unwrap();

        let mut body = BufReader::new(stream);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            assert_ne!(body.read_line(&mut head).unwrap(), 0, "cut short: {head}");
        }
        Response { head, body }
    }

    fn initialize(server: &Running, version: &str, headers: &[(&str, &str)]) -> Response {
        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": version,
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1"}
            }
        });
        send(server, "POST", headers, &request.to_string())
    }

    /// Given a client that keeps its event stream open,
    /// when the server is told to stop,
    /// then it stops without waiting for the client to leave.
    #[test]
    fn an_open_event_stream_does_not_hold_up_a_shutdown() {
        let server = start();
        let opened = initialize(&server, "2025-11-25", &[]);
        let session = opened.header("Mcp-Session-Id").unwrap().to_string();
        let in_session = [
            ("Mcp-Session-Id", session.as_str()),
            ("MCP-Protocol-Version", "2025-11-25"),
        ];
        let initialized = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        send(&server, "POST", &in_session, &initialized.to_string());
        let stream = send(&server, "GET", &in_session, "");
        assert_eq!(stream.status(), "200");

        server.stop.send(()).unwrap();

        let stopped = server.stopped.recv_timeout(PATIENCE);
        drop(stream);
        assert_eq!(stopped, Ok(()));
    }

    /// Given a running server,
    /// when a web page and then an agent's client connect,
    /// then the page is refused and the client is served.
    #[test]
    fn a_web_page_is_refused_and_a_client_without_an_origin_is_served() {
        let server = start();
        let page = initialize(&server, "2025-11-25", &[("Origin", "http://evil.example")]);
        let client = initialize(&server, "2025-11-25", &[]);
        assert_eq!((page.status(), client.status()), ("403", "200"));
    }

    /// Given a client that opens a session asking for the newest protocol, which has none,
    /// when the server answers,
    /// then it offers the last protocol with sessions, and that session works.
    #[test]
    fn a_session_asked_for_in_the_newest_protocol_gets_the_last_one_that_has_sessions() {
        let server = start();
        let mut opened = initialize(&server, "2026-07-28", &[]);
        assert_eq!(opened.message()["result"]["protocolVersion"], "2025-11-25");
        let session = opened.header("Mcp-Session-Id").unwrap().to_string();
        let in_session = [
            ("Mcp-Session-Id", session.as_str()),
            ("MCP-Protocol-Version", "2025-11-25"),
        ];
        let initialized = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        send(&server, "POST", &in_session, &initialized.to_string());

        let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}});
        let mut listed = send(&server, "POST", &in_session, &list.to_string());

        assert_eq!(listed.message()["result"]["tools"], json!([]));
    }

    /// Given a client of the newest protocol, which opens no session,
    /// when it lists the tools,
    /// then the server answers with the list.
    #[test]
    fn the_newest_protocol_is_served_without_a_session() {
        let server = start();
        let list = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/list",
            "params": {"_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "1"},
                "io.modelcontextprotocol/clientCapabilities": {}
            }}
        });
        let headers = [
            ("MCP-Protocol-Version", "2026-07-28"),
            ("Mcp-Method", "tools/list"),
        ];
        let mut listed = send(&server, "POST", &headers, &list.to_string());
        assert_eq!(listed.status(), "200");
        assert_eq!(listed.header("Mcp-Session-Id"), None);
        // A failed call can also come with status 200.
        let answer = listed.message();
        assert_eq!(
            (&answer["id"], &answer["result"]["tools"]),
            (&json!(1), &json!([]))
        );
    }
}
