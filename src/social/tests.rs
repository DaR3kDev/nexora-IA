//! Every network against a local server that answers like the real one: nothing is
//! published and no account is needed.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, channel};
use std::thread;

use super::account::Keys;
use super::http::FAKE;
use super::network::Network;
use super::post::{Post, Progress, Published};
use super::{instagram, oauth, tiktok, x, youtube};

#[derive(Debug)]
struct Request {
    /// "PUT /upload".
    line: String,
    /// Lower case.
    head: String,
    body: Vec<u8>,
}

impl Request {
    /// The body; JSON without its spaces.
    fn text(&self) -> String {
        serde_json::from_slice::<serde_json::Value>(&self.body)
            .map(|v| v.to_string())
            .unwrap_or_else(|_| String::from_utf8_lossy(&self.body).into_owned())
    }
}

/// Answers with (status, extra headers, body); `{base}` becomes the server's address.
fn server(
    answer: impl Fn(&Request) -> (u16, &'static str, &'static str) + Send + 'static,
) -> Receiver<Request> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    FAKE.with(|f| *f.borrow_mut() = Some(base.clone()));
    let (seen, requests) = channel();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                continue;
            }
            let line = line.trim().trim_end_matches(" HTTP/1.1").to_string();
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") && head != "\r\n" {
                if reader.read_line(&mut head).unwrap() == 0 {
                    break;
                }
            }
            let head = head.to_lowercase();
            assert!(
                !head.contains("chunked"),
                "the networks want the size: {line}"
            );
            let size = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .map_or(0, |n| n.parse::<usize>().unwrap());
            let mut body = vec![0; size];
            reader.read_exact(&mut body).unwrap();
            let request = Request { line, head, body };
            let (status, headers, body) = answer(&request);
            let headers = headers.replace("{base}", &base);
            let body = body.replace("{base}", &base);
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            if seen.send(request).is_err() {
                return;
            }
        }
    });
    requests
}

fn video(name: &str, size: usize) -> PathBuf {
    let path = std::env::temp_dir().join(format!("nexora-{}-{name}.mp4", std::process::id()));
    let bytes: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
    std::fs::write(&path, bytes).unwrap();
    path
}

fn post(file: PathBuf) -> Post {
    Post {
        file,
        title: "Un <gran> final".into(),
        text: "Qué partida.\n\n#gaming #clips".into(),
        privacy: 1,
        kids: false,
    }
}

fn run(
    post: &Post,
    f: impl Fn(&Post, u64, &Progress) -> anyhow::Result<Published>,
) -> anyhow::Result<Published> {
    let size = post.file.metadata().unwrap().len();
    let result = f(
        post,
        size,
        &Progress {
            cancel: &AtomicBool::new(false),
            report: &|_, _| {},
        },
    );
    std::fs::remove_file(&post.file).unwrap();
    result
}

#[test]
fn youtube_continues_an_upload_that_was_cut() {
    let puts = std::sync::atomic::AtomicUsize::new(0);
    let requests = server(move |r| {
        if r.line.starts_with("POST /www.googleapis.com/upload") {
            return (200, "Location: {base}/session\r\n", "{}");
        }
        match puts.fetch_add(1, std::sync::atomic::Ordering::Relaxed) {
            0 => (503, "", ""),
            1 => (308, "Range: bytes=0-399\r\n", ""),
            _ => (
                201,
                "",
                r#"{"id":"abc","status":{"privacyStatus":"private"}}"#,
            ),
        }
    });
    let done = run(&post(video("yt", 1000)), |p, size, progress| {
        youtube::publish("tok", p, size, progress)
    })
    .unwrap();
    assert_eq!(done.url.unwrap(), "https://www.youtube.com/watch?v=abc");
    assert!(done.note.contains("lo dejó en privado"), "{}", done.note);

    let start = requests.recv().unwrap();
    assert!(start.head.contains("authorization: bearer tok"));
    assert!(start.head.contains("x-upload-content-length: 1000"));
    let body = start.text();
    assert!(body.contains(r#""privacyStatus":"unlisted""#), "{body}");
    assert!(!body.contains('<'), "YouTube rejects < and >: {body}");
    assert_eq!(requests.recv().unwrap().body.len(), 1000);
    assert!(
        requests
            .recv()
            .unwrap()
            .head
            .contains("content-range: bytes */1000")
    );
    let rest = requests.recv().unwrap();
    assert!(rest.head.contains("content-range: bytes 400-999/1000"));
    assert_eq!(rest.body.len(), 600);
    assert_eq!(rest.body[0], (400 % 251) as u8);
}

#[test]
fn tiktok_gets_a_draft() {
    let requests = server(|r| match r.line.as_str() {
        "PUT /upload?id=1" => (201, "", ""),
        l if l.contains("status/fetch") => (
            200,
            "",
            r#"{"data":{"status":"SEND_TO_USER_INBOX"},"error":{"code":"ok"}}"#,
        ),
        _ => (
            200,
            "",
            r#"{"data":{"publish_id":"p1","upload_url":"{base}/upload?id=1"},"error":{"code":"ok"}}"#,
        ),
    });
    let done = run(&post(video("tt", 500)), |p, size, progress| {
        tiktok::publish("tok", p, size, progress)
    })
    .unwrap();
    assert!(done.note.contains("buzón"));
    let start = requests.recv().unwrap().text();
    assert!(start.contains(r#""chunk_size":500"#) && start.contains(r#""total_chunk_count":1"#));
    let upload = requests.recv().unwrap();
    assert!(upload.head.contains("content-range: bytes 0-499/500"));
    assert!(upload.head.contains("content-type: video/mp4"));
    assert!(
        !upload.head.contains("authorization"),
        "the upload address is enough"
    );
}

#[test]
fn a_rejection_is_explained() {
    server(|_| {
        (
            403,
            "",
            r#"{"error":{"code":"spam_risk_too_many_pending_share","message":"x"}}"#,
        )
    });
    let error = run(&post(video("tt2", 5)), |p, size, progress| {
        tiktok::publish("tok", p, size, progress)
    })
    .unwrap_err();
    assert!(error.to_string().contains("5 borradores"), "{error}");
}

#[test]
fn instagram_uploads_then_publishes() {
    let requests = server(|r| match r.line.as_str() {
        l if l.contains("rupload.facebook.com") => (200, "", r#"{"success":true}"#),
        l if l.contains("status_code") => (200, "", r#"{"status_code":"FINISHED"}"#),
        l if l.contains("permalink") => (200, "", r#"{"permalink":"https://instagram.com/r/1"}"#),
        l if l.contains("media_publish") => (200, "", r#"{"id":"m1"}"#),
        _ => (200, "", r#"{"id":"c1"}"#),
    });
    let done = run(&post(video("ig", 700)), |p, size, progress| {
        instagram::publish("tok", "17", p, size, progress)
    })
    .unwrap();
    assert_eq!(done.url.unwrap(), "https://instagram.com/r/1");
    let start = requests.recv().unwrap();
    assert_eq!(start.line, "POST /graph.facebook.com/v27.0/17/media");
    assert!(start.text().contains(r#""upload_type":"resumable""#));
    let upload = requests.recv().unwrap();
    assert_eq!(
        upload.line,
        "POST /rupload.facebook.com/ig-api-upload/v27.0/c1"
    );
    assert!(upload.head.contains("file_size: 700") && upload.head.contains("offset: 0"));
    assert_eq!(upload.body.len(), 700);
    requests.recv().unwrap();
    assert!(
        requests
            .recv()
            .unwrap()
            .text()
            .contains(r#""creation_id":"c1""#)
    );
}

#[test]
fn instagram_links_the_account_of_the_page() {
    let requests = server(|r| {
        if r.line.contains("oauth/access_token") {
            (200, "", r#"{"access_token":"lasting"}"#)
        } else {
            (
                200,
                "",
                r#"{"data":[{"access_token":"other"},{"access_token":"page","instagram_business_account":{"id":"17","username":"yo"}}]}"#,
            )
        }
    });
    let keys = Keys {
        id: "1".into(),
        secret: "s".into(),
    };
    let account = instagram::link(&keys, "short").unwrap();
    assert_eq!(
        (account.name, account.user, account.token),
        ("@yo".into(), "17".into(), "page".into())
    );
    // The keys go in the body, never in an address that could end up in a log.
    let exchange = requests.recv().unwrap();
    assert!(!exchange.line.contains('?') && exchange.text().contains("client_secret=s"));
}

#[test]
fn x_uploads_segments_and_posts() {
    let requests = server(|r| match r.line.as_str() {
        l if l.ends_with("/append") => (200, "", "{}"),
        l if l.ends_with("/finalize") => (
            200,
            "",
            r#"{"data":{"id":"9","processing_info":{"state":"pending","check_after_secs":1}}}"#,
        ),
        l if l.contains("STATUS") => (
            200,
            "",
            r#"{"data":{"processing_info":{"state":"succeeded"}}}"#,
        ),
        l if l.ends_with("/tweets") => (201, "", r#"{"data":{"id":"77"}}"#),
        _ => (200, "", r#"{"data":{"id":"9"}}"#),
    });
    let size = 4 * 1024 * 1024 + 10;
    let done = run(&post(video("x", size)), |p, size, progress| {
        x::publish("tok", p, size, progress)
    })
    .unwrap();
    assert_eq!(done.url.unwrap(), "https://x.com/i/web/status/77");
    assert!(requests.recv().unwrap().text().contains("tweet_video"));
    assert!(requests.recv().unwrap().body.len() > 4 * 1024 * 1024);
    let second = requests.recv().unwrap();
    assert!(
        second
            .text()
            .contains("name=\"segment_index\"\r\n\r\n1\r\n")
    );
    assert!(second.body.len() < 1000, "only the ten bytes left");
    requests.recv().unwrap();
    requests.recv().unwrap();
    assert!(
        requests
            .recv()
            .unwrap()
            .text()
            .contains(r#""media_ids":["9"]"#)
    );
}

#[test]
fn permission_comes_back_from_the_browser() {
    let requests = server(|_| {
        (
            200,
            "",
            r#"{"access_token":"a","refresh_token":"r","expires_in":7200,"scope":"tweet.read tweet.write"}"#,
        )
    });
    let keys = Keys {
        id: "mi app".into(),
        secret: String::new(),
    };
    let visit = |target: String| {
        let mut s = std::net::TcpStream::connect("127.0.0.1:8934").unwrap();
        write!(s, "GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut answer = String::new();
        s.read_to_string(&mut answer).unwrap();
        answer
    };
    let browser = |url: &str| {
        assert!(url.contains("client_id=mi%20app"), "{url}");
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A8934%2Fcallback%2F"));
        let state = oauth::parameter(url, "state").unwrap();
        thread::spawn(move || {
            // Another page guessing the address gets nothing.
            assert!(visit("/callback/?code=malo&state=otro".into()).starts_with("HTTP/1.1 404"));
            let page = visit(format!("/callback/?state={state}&code=c%2B1"));
            assert!(page.contains("Ya puedes cerrar"), "{page}");
        });
        Ok(())
    };
    let tokens = oauth::authorize(Network::X, &keys, &AtomicBool::new(false), &browser).unwrap();
    assert_eq!(
        (tokens.access.as_str(), tokens.refresh.as_deref()),
        ("a", Some("r"))
    );
    let exchange = requests.recv().unwrap().text();
    assert!(exchange.contains("code=c%2B1") && exchange.contains("code_verifier="));
    assert!(!exchange.contains("client_secret"));
}

#[test]
fn a_permission_that_is_not_enough_is_refused() {
    let keys = Keys {
        id: "app".into(),
        secret: "clave".into(),
    };
    let requests = server(|_| (200, "", r#"{"access_token":"a","scope":"tweet.read"}"#));
    let error = oauth::exchange(Network::X, &keys, "c", "v").unwrap_err();
    assert!(error.to_string().contains("Falta el permiso"), "{error}");
    assert!(
        requests
            .recv()
            .unwrap()
            .text()
            .contains("client_secret=clave")
    );

    // TikTok says no with a 200.
    server(|_| {
        (
            200,
            "",
            r#"{"error":"invalid_grant","error_description":"caducado"}"#,
        )
    });
    let error = oauth::refresh(Network::TikTok, &keys, "r").unwrap_err();
    assert!(format!("{error:#}").contains("caducado"), "{error:#}");

    // Without a new one to renew it, the old one stays.
    server(|_| (200, "", r#"{"access_token":"b"}"#));
    let tokens = oauth::refresh(Network::YouTube, &keys, "r").unwrap();
    assert_eq!((tokens.access.as_str(), tokens.refresh), ("b", None));
}

#[test]
fn each_network_wants_its_own_challenge() {
    // Example of RFC 7636.
    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    assert_eq!(
        oauth::challenge(Network::X, verifier),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
    let hex = oauth::challenge(Network::TikTok, verifier);
    assert!(hex.len() == 64 && hex.starts_with("13d31e96"), "{hex}");
}

#[test]
fn texts_fit_each_network() {
    let mut p = post(PathBuf::new());
    assert_eq!(p.youtube_title(), "Un  gran  final");
    assert_eq!(
        p.x_text(),
        "Un <gran> final\n\nQué partida.\n\n#gaming #clips"
    );
    p.text = format!("{}\n\n#gaming #clips", "largo ".repeat(100));
    assert_eq!(p.x_text(), "Un <gran> final #gaming #clips");
    p.title = "🎮".repeat(200);
    assert_eq!(p.x_text().chars().filter(|c| *c == '🎮').count(), 140);
    p.title = "palabra ".repeat(40);
    assert!(p.youtube_title().chars().count() <= 100);
    assert!(p.youtube_title().ends_with("palabra"));
    p.text = "#a ".repeat(40);
    assert_eq!(p.instagram_caption().matches('#').count(), 30);
}
