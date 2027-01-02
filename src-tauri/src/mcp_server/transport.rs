//! The HTTP side of the MCP server: which requests it takes, and how it stops.

use std::future::{Future, IntoFuture};
use std::io;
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

const DRAIN_LIMIT: Duration = Duration::from_secs(3);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Shutdown {
    Drained,
    TimedOut,
}

pub(super) async fn serve(
    port: u16,
    handler: impl ServerHandler + Clone,
    allowed_hosts: Vec<String>,
    signal: impl Future<Output = io::Result<()>>,
    exit: impl FnOnce(Shutdown),
) -> io::Result<()> {
    // Polling the signal future installs process-wide handlers. Leave them alone if bind fails.
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    log::info!(
        "[mcp] MCP SSE server listening on {}",
        listener.local_addr()?
    );
    serve_on(listener, handler, allowed_hosts, signal, exit).await
}

async fn serve_on(
    listener: tokio::net::TcpListener,
    handler: impl ServerHandler + Clone,
    allowed_hosts: Vec<String>,
    signal: impl Future<Output = io::Result<()>>,
    exit: impl FnOnce(Shutdown),
) -> io::Result<()> {
    let config = transport_config(allowed_hosts);
    let open_streams = config.cancellation_token.clone();
    // Axum spawns a separate waiter. Release it even if signal registration fails.
    let _cancel_on_drop = open_streams.drop_guard_ref();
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

    let server = axum::serve(listener, app)
        .with_graceful_shutdown(open_streams.clone().cancelled_owned())
        .into_future();
    stop_on_signal(server, signal, || open_streams.cancel(), DRAIN_LIMIT, exit).await
}

async fn stop_on_signal(
    mut server: impl Future<Output = io::Result<()>> + Unpin,
    signal: impl Future<Output = io::Result<()>>,
    close_streams: impl FnOnce(),
    limit: Duration,
    exit: impl FnOnce(Shutdown),
) -> io::Result<()> {
    tokio::select! {
        biased;
        result = &mut server => {
            result?;
            return Err(io::Error::other("MCP server stopped without a signal"));
        }
        received = signal => received?,
    }

    // Axum waits for every response. Event streams have no natural end.
    close_streams();
    match tokio::time::timeout(limit, server).await {
        // The signal asked the game to stop, so an error on the way out does not keep it open.
        Ok(result) => {
            exit(Shutdown::Drained);
            result
        }
        Err(_) => {
            exit(Shutdown::TimedOut);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::future::{pending, ready};
    use std::io::{BufRead, BufReader, Read, Write};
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
        stopped: mpsc::Receiver<Shutdown>,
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
                        Ok(())
                    };
                    serve_on(
                        listener,
                        NoTools,
                        vec!["127.0.0.1".into()],
                        shutdown,
                        |reason| {
                            let _ = tell.send(reason);
                        },
                    )
                    .await
                })
                .unwrap();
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

    /// Given no clients, when the interrupt arrives, then the idle server drains and requests exit.
    #[tokio::test]
    async fn an_interrupt_requests_exit_after_the_idle_server_stops() {
        let mut exit = None;
        serve(0, NoTools, vec![], ready(Ok(())), |reason| {
            exit = Some(reason)
        })
        .await
        .unwrap();
        assert_eq!(exit, Some(Shutdown::Drained));
    }

    /// Given a port in use, when the server tries to start, then the game receives no exit request.
    #[tokio::test]
    async fn a_busy_port_leaves_the_game_running() {
        let occupied = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = occupied.local_addr().unwrap().port();
        let mut exit = None;
        let mut polled = false;
        let signal = async {
            polled = true;
            Ok(())
        };
        let result = serve(port, NoTools, vec![], signal, |reason| exit = Some(reason)).await;
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::AddrInUse);
        assert!(!polled);
        assert_eq!(exit, None);
    }

    /// Given a client that never finishes, when shutdown reaches its limit,
    /// then the streams have been cancelled and the game can exit.
    #[tokio::test]
    async fn a_stuck_client_cannot_hold_the_game_open() {
        let mut cancelled = false;
        let mut exit = None;
        let shutdown = stop_on_signal(
            pending(),
            ready(Ok(())),
            || cancelled = true,
            Duration::ZERO,
            |reason| exit = Some(reason),
        );
        tokio::time::timeout(PATIENCE, shutdown)
            .await
            .unwrap()
            .unwrap();
        assert!(cancelled);
        assert_eq!(exit, Some(Shutdown::TimedOut));
    }

    /// Given an interrupt, when the server fails while it closes its connections,
    /// then the game is still asked to exit, and the failure reaches the caller.
    #[tokio::test]
    async fn a_failure_while_closing_does_not_keep_the_game_open() {
        let closing = tokio::sync::Notify::new();
        let server = Box::pin(async {
            closing.notified().await;
            Err(io::Error::other("server failed"))
        });
        let mut exit = None;
        let result = stop_on_signal(
            server,
            ready(Ok(())),
            || closing.notify_one(),
            PATIENCE,
            |reason| exit = Some(reason),
        )
        .await;
        assert_eq!(result.unwrap_err().to_string(), "server failed");
        assert_eq!(exit, Some(Shutdown::Drained));
    }

    /// Given a server that fails before any signal, when it stops,
    /// then the failure reaches the caller without asking the game to exit.
    #[tokio::test]
    async fn a_server_failure_is_not_an_interrupt() {
        let failure = ready(Err(io::Error::other("server failed")));
        let error = stop_on_signal(
            failure,
            pending(),
            || panic!("unexpected signal"),
            Duration::ZERO,
            |_| panic!("unexpected exit"),
        )
        .await
        .unwrap_err();
        assert_eq!(error.to_string(), "server failed");
    }

    /// Given no signal, when the server returns successfully on its own,
    /// then the game gets no reason to exit.
    #[tokio::test]
    async fn a_clean_stop_without_a_signal_does_not_request_exit() {
        let result = stop_on_signal(
            ready(Ok(())),
            pending(),
            || panic!("unexpected signal"),
            Duration::ZERO,
            |_| panic!("unexpected exit"),
        )
        .await;
        assert!(result.is_err());
    }

    /// Given a running server, when the signal handler cannot be installed,
    /// then the error is reported without treating it as an interrupt.
    #[tokio::test]
    async fn a_signal_handler_error_does_not_request_exit() {
        let signal = ready(Err(io::Error::other("handler unavailable")));
        let result = stop_on_signal(
            pending(),
            signal,
            || panic!("unexpected signal"),
            Duration::ZERO,
            |_| panic!("unexpected exit"),
        )
        .await;
        assert_eq!(result.unwrap_err().to_string(), "handler unavailable");
    }

    /// Given an open event stream, when the interrupt arrives,
    /// then the server finishes the response before reporting a clean stop.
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
        let mut stream = send(&server, "GET", &in_session, "");
        assert_eq!(stream.status(), "200");

        server.stop.send(()).unwrap();

        assert_eq!(server.stopped.recv_timeout(PATIENCE), Ok(Shutdown::Drained));
        let mut response = Vec::new();
        stream.body.read_to_end(&mut response).unwrap();
        assert!(response.ends_with(b"0\r\n\r\n"), "missing final HTTP chunk");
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
