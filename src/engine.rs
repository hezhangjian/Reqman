use reqwest::{
    Client, Method, Url,
    header::{HeaderMap, HeaderName, HeaderValue},
};
use std::{sync::mpsc, time::Duration};
use tokio::{runtime::Runtime, sync::oneshot};

pub const BODY_LIMIT: usize = 4 * 1024 * 1024;

pub struct Request {
    pub method: Method,
    pub url: Url,
    pub headers: HeaderMap,
    pub body: String,
    pub timeout: Duration,
}

impl Request {
    pub fn parse(
        method: &str,
        url: &str,
        headers: &str,
        body: String,
        seconds: u64,
    ) -> Result<Self, String> {
        let method = Method::from_bytes(method.trim().as_bytes()).map_err(|_| "请求方法无效")?;
        let url = Url::parse(url.trim()).map_err(|_| "请输入完整的 http:// 或 https:// URL")?;
        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
            return Err("仅支持 HTTP 和 HTTPS".into());
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("请通过 Authorization 请求头设置认证，不要把凭据写进 URL".into());
        }
        let mut parsed = HeaderMap::new();
        for (index, line) in headers.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let (name, value) = line
                .split_once(':')
                .ok_or_else(|| format!("第 {} 行请求头需要 name: value 格式", index + 1))?;
            let name = HeaderName::from_bytes(name.trim().as_bytes())
                .map_err(|_| format!("第 {} 行请求头名称无效", index + 1))?;
            let value = HeaderValue::from_str(value.trim())
                .map_err(|_| format!("第 {} 行请求头值无效", index + 1))?;
            parsed.append(name, value);
        }
        if seconds == 0 || seconds > 3600 {
            return Err("超时需为 1–3600 秒".into());
        }
        Ok(Self {
            method,
            url,
            headers: parsed,
            body,
            timeout: Duration::from_secs(seconds),
        })
    }
}

#[derive(Debug)]
pub enum Event {
    Headers {
        status: u16,
        headers: String,
        url: String,
    },
    Text {
        text: String,
        bytes: usize,
    },
    End(Outcome),
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Completed,
    Cancelled,
    TimedOut,
    Failed(String),
}

pub struct Operation {
    cancel: Option<oneshot::Sender<()>>,
}
impl Operation {
    pub fn cancel(&mut self) {
        if let Some(tx) = self.cancel.take() {
            let _ = tx.send(());
        }
    }
}
impl Drop for Operation {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub struct Engine {
    runtime: Runtime,
    client: Client,
}
impl Engine {
    pub fn new() -> Self {
        Self {
            runtime: tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("HTTP runtime"),
            client: Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("HTTP client"),
        }
    }

    pub fn start(&self, request: Request) -> (Operation, mpsc::Receiver<Event>) {
        let (tx, rx) = mpsc::channel();
        let (cancel, cancelled) = oneshot::channel();
        let client = self.client.clone();
        self.runtime.spawn(async move {
            let timeout = request.timeout;
            let outcome = tokio::select! {
                biased;
                _ = cancelled => Outcome::Cancelled,
                result = tokio::time::timeout(timeout, execute(client, request, &tx)) => match result {
                    Ok(Ok(())) => Outcome::Completed,
                    Ok(Err(error)) => Outcome::Failed(error),
                    Err(_) => Outcome::TimedOut,
                }
            };
            let _ = tx.send(Event::End(outcome));
        });
        (
            Operation {
                cancel: Some(cancel),
            },
            rx,
        )
    }
}

async fn execute(client: Client, request: Request, tx: &mpsc::Sender<Event>) -> Result<(), String> {
    let mut response = client
        .request(request.method, request.url)
        .headers(request.headers)
        .body(request.body)
        .send()
        .await
        .map_err(network_error)?;
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| format!("{}: {}", name, String::from_utf8_lossy(value.as_bytes())))
        .collect::<Vec<_>>()
        .join("\n");
    tx.send(Event::Headers {
        status: response.status().as_u16(),
        headers,
        url: response.url().to_string(),
    })
    .map_err(|_| "窗口已关闭")?;
    let mut bytes = 0;
    let mut decoder = encoding_rs::UTF_8.new_decoder();
    while let Some(chunk) = response.chunk().await.map_err(network_error)? {
        if bytes + chunk.len() > BODY_LIMIT {
            return Err("响应超过试验版 4 MiB 上限，已停止接收；保留此前内容".into());
        }
        bytes += chunk.len();
        let mut text = String::with_capacity(chunk.len() * 3 + 16);
        let (result, _, _) = decoder.decode_to_string(&chunk, &mut text, false);
        debug_assert_eq!(result, encoding_rs::CoderResult::InputEmpty);
        tx.send(Event::Text { text, bytes })
            .map_err(|_| "窗口已关闭")?;
    }
    let mut tail = String::with_capacity(16);
    let _ = decoder.decode_to_string(&[], &mut tail, true);
    if !tail.is_empty() {
        let _ = tx.send(Event::Text { text: tail, bytes });
    }
    Ok(())
}

fn network_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "请求超时".into()
    } else if error.is_connect() {
        "连接失败，请检查地址、网络和证书".into()
    } else {
        error.without_url().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    fn server(f: impl FnOnce(std::net::TcpStream) + Send + 'static) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut buf = [0; 4096];
            let _ = stream.read(&mut buf);
            f(stream);
        });
        url
    }
    fn request(url: &str) -> Request {
        Request::parse("GET", url, "", "".into(), 2).unwrap()
    }
    fn collect(rx: mpsc::Receiver<Event>) -> (String, Outcome, Option<u16>) {
        let mut text = String::new();
        let mut status = None;
        loop {
            match rx.recv_timeout(Duration::from_secs(4)).unwrap() {
                Event::Headers { status: code, .. } => status = Some(code),
                Event::Text { text: chunk, .. } => text.push_str(&chunk),
                Event::End(outcome) => {
                    assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
                    return (text, outcome, status);
                }
            }
        }
    }
    #[test]
    fn validates_and_preserves_duplicate_headers() {
        let req = Request::parse(
            "POST",
            "https://example.com",
            "X-Test: one\nX-Test: two",
            "{}".into(),
            30,
        )
        .unwrap();
        assert_eq!(req.headers.get_all("x-test").iter().count(), 2);
        assert!(Request::parse("GET", "file:///tmp/a", "", "".into(), 1).is_err());
        assert!(Request::parse("GET", "https://example.com", "invalid", "".into(), 1).is_err());
    }
    #[test]
    fn retains_http_error_body() {
        let url = server(|mut s| {
            s.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 5\r\n\r\nerror")
                .unwrap();
        });
        let engine = Engine::new();
        let (_op, rx) = engine.start(request(&url));
        assert_eq!(collect(rx), ("error".into(), Outcome::Completed, Some(400)));
    }
    #[test]
    fn decodes_utf8_across_chunks() {
        let url = server(|mut s| {
            s.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
                .unwrap();
            for byte in "中文🌍".as_bytes() {
                s.write_all(&[b'1', b'\r', b'\n', *byte, b'\r', b'\n'])
                    .unwrap();
                thread::sleep(Duration::from_millis(5));
            }
            s.write_all(b"0\r\n\r\n").unwrap();
        });
        let engine = Engine::new();
        let (_op, rx) = engine.start(request(&url));
        assert_eq!(collect(rx).0, "中文🌍");
    }
    #[test]
    fn cancels_before_headers() {
        let url = server(|_| thread::sleep(Duration::from_millis(300)));
        let engine = Engine::new();
        let (mut op, rx) = engine.start(request(&url));
        op.cancel();
        assert_eq!(collect(rx).1, Outcome::Cancelled);
    }
    #[test]
    fn cancels_during_body_and_keeps_partial_content() {
        let url = server(|mut s| {
            s.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\none\r\n")
                .unwrap();
            thread::sleep(Duration::from_millis(300));
        });
        let engine = Engine::new();
        let (mut op, rx) = engine.start(request(&url));
        loop {
            if let Event::Text { text, .. } = rx.recv_timeout(Duration::from_secs(2)).unwrap() {
                assert_eq!(text, "one");
                break;
            }
        }
        op.cancel();
        assert_eq!(collect(rx).1, Outcome::Cancelled);
    }
    #[test]
    fn times_out() {
        let url = server(|_| thread::sleep(Duration::from_millis(300)));
        let engine = Engine::new();
        let mut req = request(&url);
        req.timeout = Duration::from_millis(40);
        let (_op, rx) = engine.start(req);
        assert_eq!(collect(rx).1, Outcome::TimedOut);
    }
    #[test]
    fn detects_truncated_response() {
        let url = server(|mut s| {
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\npartial")
                .unwrap();
        });
        let engine = Engine::new();
        let (_op, rx) = engine.start(request(&url));
        let (body, outcome, _) = collect(rx);
        assert_eq!(body, "partial");
        assert!(matches!(outcome, Outcome::Failed(_)));
    }
}
