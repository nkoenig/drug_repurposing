use super::*;
use crate::test_support::{scratch, serve, serve_raw};

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A `'static` copy, since a spec's fields are.
fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn why(e: ModelError) -> String {
    e.to_string()
}

#[test]
fn the_models_folder_is_the_one_chosen_or_a_per_user_cache() {
    let s = |v: &str| Some(v.to_string());
    assert_eq!(
        models_dir_from(s("/chosen"), s("/lad"), s("/xdg"), s("/home/u")),
        Some(PathBuf::from("/chosen"))
    );
    assert_eq!(
        models_dir_from(s(" "), s("/lad"), s("/xdg"), s("/home/u")),
        Some(PathBuf::from("/lad/dr-models"))
    );
    assert_eq!(
        models_dir_from(None, None, s("/xdg"), s("/home/u")),
        Some(PathBuf::from("/xdg/dr-models"))
    );
    assert_eq!(
        models_dir_from(None, None, None, s("/home/u")),
        Some(PathBuf::from("/home/u/.cache/dr-models"))
    );
    assert_eq!(models_dir_from(None, None, None, None), None);
    assert_eq!(
        engine_in(Path::new("/m"), &ENGINE),
        PathBuf::from("/m/llama.cpp/llama-b13418/llama-server")
    );
    // Whatever this machine's environment says, the two agree.
    assert_eq!(engine_path(), models_dir().map(|d| engine_in(&d, &ENGINE)));
    assert_eq!(
        Install::at("/m").model_path(&QWEN_27B),
        PathBuf::from("/m/qwen3.8-27b/Qwen3.8-27B-UD-Q4_K_M.gguf")
    );
    assert_eq!(
        engine_is_built_for_this_computer(),
        cfg!(all(target_os = "linux", target_arch = "x86_64"))
    );
}

#[test]
fn a_model_is_known_by_its_id_and_its_settings_name_what_decides_an_answer() {
    assert_eq!(model("qwen3.8-27b"), Some(&QWEN_27B));
    assert_eq!(model("llama"), None);
    let settings = QWEN_27B.settings();
    assert_eq!(settings["weights_sha256"], QWEN_27B.sha256);
    assert_eq!(settings["engine"], "b13418");
    assert_eq!(settings["thinking_budget"], 2048);
    assert_eq!(settings["context"], 32768);
    assert_eq!(spec_for("qwen3.8-27b", false).unwrap(), &QWEN_27B);
    let e = why(spec_for("llama", false).unwrap_err());
    assert!(
        e.contains("no local model is called \"llama\"") && e.contains("qwen3.8-27b"),
        "{e}"
    );
    let e = why(spec_for("qwen3.8-27b", true).unwrap_err());
    assert!(e.contains("picture"), "{e}");
}

#[tokio::test]
async fn an_unknown_model_is_refused_before_anything_is_downloaded_or_started() {
    let e = answer(
        Path::new("/nowhere/llama-server"),
        "llama",
        "s",
        &serde_json::json!({}),
        "u",
        false,
    )
    .await
    .unwrap_err();
    assert!(why(e).contains("no local model is called"));

    // A known model through a server that is not there: nothing is
    // downloaded for an engine the person named.
    let e = answer(
        Path::new("/nowhere/llama-server"),
        QWEN_27B.id,
        "s",
        &serde_json::json!({}),
        "u",
        false,
    )
    .await
    .unwrap_err();
    assert!(why(e).contains("there is no llama.cpp server at"));
}

/// On a computer the program has no engine for, it says what to do and
/// downloads nothing.
#[tokio::test]
async fn where_no_engine_is_built_the_person_is_told_to_name_their_own() {
    let (_tmp, dir) = scratch("local-no-engine");
    let mut install = Install::at(&dir);
    install.downloads_engine = false;
    let own = engine_in(&dir, &install.engine);
    let e = why(ensure_engine(&install, &own).await.unwrap_err());
    assert!(
        e.contains("Linux on x86-64 only") && e.contains("--reader-tool"),
        "{e}"
    );
    assert!(!dir.join("llama.cpp").exists(), "nothing was downloaded");
}

#[tokio::test]
async fn a_download_is_checked_against_its_sha256_and_then_trusted_by_its_note() {
    let (_tmp, dir) = scratch("local-fetch");
    let body = "weights".to_string();
    let (url, seen) = serve(vec![("200 OK", "", body.clone())]).await;
    let dest = dir.join("m").join("model.gguf");
    fetch_file(&url, &dest, &sha(body.as_bytes()), 7, "the model")
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&dest).unwrap(), "weights");
    assert_eq!(
        std::fs::read_to_string(checked_note(&dest)).unwrap(),
        sha(b"weights")
    );
    assert!(!dir.join("m").join("model.gguf.part").exists());
    // Asked for again: nothing is fetched.
    fetch_file(&url, &dest, &sha(body.as_bytes()), 7, "the model")
        .await
        .unwrap();
    assert_eq!(seen.hits(), 1);

    // The wrong contents are removed and reported, never kept.
    let bad = dir.join("m").join("bad.gguf");
    let e = why(fetch_file(&url, &bad, &sha(b"other"), 7, "the model")
        .await
        .unwrap_err());
    assert!(e.contains("does not match its published SHA-256"), "{e}");
    assert!(!bad.exists() && !dir.join("m").join("bad.gguf.part").exists());

    // A host that refuses is an error.
    let (down, _) = serve(vec![("500 Internal Server Error", "", String::new())]).await;
    let e = why(fetch_file(&down, &bad, &sha(b"x"), 1, "the model")
        .await
        .unwrap_err());
    assert!(e.contains("the host answered 500"), "{e}");
    // So is one that is not there.
    let e = why(
        fetch_file("http://127.0.0.1:1/x", &bad, &sha(b"x"), 1, "the model")
            .await
            .unwrap_err(),
    );
    assert!(e.contains("downloading the model"), "{e}");
}

#[tokio::test]
async fn a_file_already_there_is_hashed_once_and_a_wrong_one_is_never_used() {
    let (_tmp, dir) = scratch("local-present");
    std::fs::create_dir_all(&dir).unwrap();
    let dest = dir.join("model.gguf");
    std::fs::write(&dest, "weights").unwrap();
    // No host is asked: the URL goes nowhere.
    fetch_file(
        "http://127.0.0.1:1/x",
        &dest,
        &sha(b"weights"),
        7,
        "the model",
    )
    .await
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(checked_note(&dest)).unwrap(),
        sha(b"weights")
    );
    let e = why(fetch_file(
        "http://127.0.0.1:1/x",
        &dest,
        &sha(b"other"),
        7,
        "the model",
    )
    .await
    .unwrap_err());
    assert!(
        e.contains("is not the the model this program was scored with")
            || e.contains("SHA-256 differs"),
        "{e}"
    );
    assert!(dest.exists(), "a file the person put there is not removed");
}

#[tokio::test]
async fn a_download_that_stopped_is_carried_on_from_where_it_stopped() {
    let (_tmp, dir) = scratch("local-resume");
    std::fs::create_dir_all(&dir).unwrap();
    let dest = dir.join("model.gguf");
    std::fs::write(dir.join("model.gguf.part"), "wei").unwrap();
    let (url, seen) = serve(vec![("206 Partial Content", "", "ghts".to_string())]).await;
    fetch_file(&url, &dest, &sha(b"weights"), 7, "the model")
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&dest).unwrap(), "weights");
    assert!(
        seen.requests()[0]
            .to_lowercase()
            .contains("range: bytes=3-"),
        "{:?}",
        seen.requests()
    );

    // A host that ignores the range sends the whole file, which replaces the part.
    let dest = dir.join("whole.gguf");
    std::fs::write(dir.join("whole.gguf.part"), "junk").unwrap();
    let (url, _) = serve(vec![("200 OK", "", "weights".to_string())]).await;
    fetch_file(&url, &dest, &sha(b"weights"), 7, "the model")
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&dest).unwrap(), "weights");

    // A part that is already whole: the host has nothing more to send.
    let dest = dir.join("done.gguf");
    std::fs::write(dir.join("done.gguf.part"), "weights").unwrap();
    let (url, _) = serve(vec![("416 Range Not Satisfiable", "", String::new())]).await;
    fetch_file(&url, &dest, &sha(b"weights"), 7, "the model")
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&dest).unwrap(), "weights");
}

/// A `.tar.gz` holding `folder/name` with `contents`, executable.
fn archive(folder: &str, name: &str, contents: &str) -> Vec<u8> {
    let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(gz);
    let mut header = tar::Header::new_gnu();
    header.set_size(contents.len() as u64);
    header.set_mode(0o755);
    header.set_cksum();
    tar.append_data(&mut header, format!("{folder}/{name}"), contents.as_bytes())
        .unwrap();
    tar.into_inner().unwrap().finish().unwrap()
}

/// Serve `bytes` once as a file.
async fn serve_bytes(bytes: Vec<u8>) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf).await;
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                bytes.len()
            );
            let _ = stream.write_all(head.as_bytes()).await;
            let _ = stream.write_all(&bytes).await;
        }
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn the_programs_own_engine_is_downloaded_and_unpacked_and_a_named_one_must_exist() {
    let (_tmp, dir) = scratch("local-engine");
    let bytes = archive("llama-test", "llama-server", "#!/bin/sh\nexit 0\n");
    let mut install = Install::at(&dir);
    install.engine = EngineSpec {
        build: "test",
        url: leak(serve_bytes(bytes.clone()).await),
        sha256: leak(sha(&bytes)),
        bytes: bytes.len() as u64,
        folder: "llama-test",
        server: "llama-server",
        server_sha256: leak(sha(b"#!/bin/sh\nexit 0\n")),
    };
    let own = engine_in(&dir, &install.engine);
    if engine_is_built_for_this_computer() {
        ensure_engine(&install, &own).await.unwrap();
        assert!(own.is_file());
        // There already: nothing to do.
        ensure_engine(&install, &own).await.unwrap();

        // An archive without the server in it.
        let (_tmp2, dir2) = scratch("local-engine-empty");
        let mut other = Install::at(&dir2);
        other.engine = EngineSpec {
            server: "missing",
            ..install.engine
        };
        let e = why(ensure_engine(&other, &engine_in(&dir2, &other.engine))
            .await
            .unwrap_err());
        assert!(e.contains("holds no missing"), "{e}");

        // An archive that is not one.
        let (_tmp3, dir3) = scratch("local-engine-junk");
        let mut junk = Install::at(&dir3);
        junk.engine = EngineSpec {
            url: leak(serve_bytes(b"not an archive".to_vec()).await),
            sha256: leak(sha(b"not an archive")),
            ..install.engine
        };
        let e = why(ensure_engine(&junk, &engine_in(&dir3, &junk.engine))
            .await
            .unwrap_err());
        assert!(e.contains("unpacking llama.cpp"), "{e}");
    }
    // One the person named is never downloaded.
    let e = why(ensure_engine(&install, &dir.join("elsewhere"))
        .await
        .unwrap_err());
    assert!(e.contains("there is no llama.cpp server at"), "{e}");
}

#[cfg(unix)]
fn stand_in(dir: &Path, name: &str, script: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

/// A model whose weights are the text `weights`, served at `url`.
#[cfg(unix)]
fn tiny_model(url: String) -> ModelSpec {
    ModelSpec {
        id: "tiny",
        title: "a tiny model",
        folder: "tiny",
        file: "tiny.gguf",
        url: leak(url),
        sha256: leak(sha(b"weights")),
        bytes: 7,
        context: 4096,
        thinking_budget: 64,
        license: "none",
        page: "",
    }
}

/// The port of `http://127.0.0.1:<port>`.
#[cfg(unix)]
fn port_of(url: &str) -> u16 {
    url.rsplit(':').next().unwrap().parse().unwrap()
}

#[cfg(unix)]
fn reply(finish: &str, content: &str) -> String {
    serde_json::json!({
        "choices": [{ "finish_reason": finish, "message": { "content": content } }]
    })
    .to_string()
}

/// Everything that starts a server is in this one test: the servers are
/// shared by the process, and it ends by stopping them all.
#[cfg(unix)]
#[tokio::test]
async fn the_model_is_started_once_asked_over_http_and_stopped() {
    let _one_at_a_time = SERVER_TESTS.lock().await;
    let (_tmp, dir) = scratch("local-server");
    let (weights_url, weights_seen) = serve(vec![("200 OK", "", "weights".to_string())]).await;
    let spec = tiny_model(weights_url);
    let schema = serde_json::json!({ "type": "object" });
    let json = "Content-Type: application/json\r\n";
    let health = ("200 OK", json, r#"{"status":"ok"}"#.to_string());

    // One engine and one stand-in host per case: a server is known by its
    // engine and weights, so each case gets its own.
    let case = |name: &'static str, script: &'static str| {
        let home = dir.join(name);
        (Install::at(&home), stand_in(&home, "engine", script))
    };

    // Loaded, asked twice, started once.
    let (host, seen) = serve(vec![
        health.clone(),
        ("200 OK", json, reply("stop", r#"{"a":1}"#)),
    ])
    .await;
    let (mut install, engine) = case("good", "exec sleep 20");
    install.port = Some(port_of(&host));
    for _ in 0..2 {
        let got = answer_in(&install, &engine, &spec, "system", &schema, "user")
            .await
            .unwrap();
        assert_eq!(got, r#"{"a":1}"#);
    }
    assert_eq!(seen.hits(), 3, "one health check and two questions");
    assert_eq!(weights_seen.hits(), 1, "the weights are downloaded once");
    let asked = &seen.requests()[1];
    assert!(asked.contains("POST /v1/chat/completions"), "{asked}");
    assert!(
        asked.contains(r#""json_schema""#) && asked.contains(r#""temperature":0"#),
        "{asked}"
    );
    assert!(
        asked.contains(r#""content":"system","role":"system""#),
        "{asked}"
    );
    assert_eq!(SERVERS.lock().await.len(), 1);

    // An answer cut off at the window is not a reading.
    let (host, _) = serve(vec![
        health.clone(),
        ("200 OK", json, reply("length", r#"{"a":"#)),
    ])
    .await;
    let (mut install, engine) = case("cut", "exec sleep 20");
    install.port = Some(port_of(&host));
    let e = answer_in(&install, &engine, &spec, "s", &schema, "u")
        .await
        .unwrap_err();
    assert!(
        matches!(e, ModelError::Truncated { max_tokens: 4096 }),
        "{e}"
    );

    // An empty answer, a reply that is not JSON, and a refusal by the engine.
    for (name, status, body, want) in [
        ("empty", "200 OK", reply("stop", " "), "no text block"),
        (
            "garbled",
            "200 OK",
            "<html>".to_string(),
            "its reply is not JSON",
        ),
        (
            "refused",
            "500 Internal Server Error",
            "out of memory".to_string(),
            "answered 500",
        ),
    ] {
        let (host, _) = serve(vec![health.clone(), (status, json, body)]).await;
        let (mut install, engine) = case(name, "exec sleep 20");
        install.port = Some(port_of(&host));
        let e = why(answer_in(&install, &engine, &spec, "s", &schema, "u")
            .await
            .unwrap_err());
        assert!(e.contains(want), "{name}: {e}");
    }

    // A host that hangs up on the question.
    let (host, _) = serve_raw(vec![
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: 15\r\nConnection: close\r\n\r\n{}",
            r#"{"status":"ok"}"#
        ),
        String::new(),
    ])
    .await;
    let (mut install, engine) = case("hangup", "exec sleep 20");
    install.port = Some(port_of(&host));
    let e = why(answer_in(&install, &engine, &spec, "s", &schema, "u")
        .await
        .unwrap_err());
    assert!(e.contains("the local model:"), "{e}");

    // An engine that stops while loading says what it logged.
    let (install, engine) = case("dies", "echo 'no graphics card' >&2; exit 3");
    let e = why(answer_in(&install, &engine, &spec, "s", &schema, "u")
        .await
        .unwrap_err());
    assert!(
        e.contains("stopped while loading") && e.contains("no graphics card"),
        "{e}"
    );

    // It did not load, so the run's next piece does not start it again.
    let e = why(answer_in(&install, &engine, &spec, "s", &schema, "u")
        .await
        .unwrap_err());
    assert!(
        e.contains("not asked again in this run") && e.contains("no graphics card"),
        "{e}"
    );

    // One that never answers its health check is given up on.
    let (mut install, engine) = case("never", "exec sleep 20");
    install.load_timeout = Duration::from_millis(300);
    let e = why(answer_in(&install, &engine, &spec, "s", &schema, "u")
        .await
        .unwrap_err());
    assert!(e.contains("did not load within"), "{e}");

    // One that cannot be run at all.
    let (install, engine) = case("unrunnable", "");
    std::fs::set_permissions(&engine, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
    let e = why(answer_in(&install, &engine, &spec, "s", &schema, "u")
        .await
        .unwrap_err());
    assert!(e.contains("could not start"), "{e}");

    // A models folder that cannot be written to.
    let blocked = dir.join("good").join("engine").join("under-a-file");
    let e = why(answer_in(
        &Install::at(&blocked),
        &engine_in(&dir.join("good"), &ENGINE),
        &spec,
        "s",
        &schema,
        "u",
    )
    .await
    .unwrap_err());
    assert!(e.contains("llama.cpp") || e.contains("folder"), "{e}");

    assert!(!SERVERS.lock().await.is_empty());
    stop_all().await;
    assert!(SERVERS.lock().await.is_empty());
    assert_eq!(last_lines(&dir.join("no-such-log")), "it wrote no log");
}

/// The servers a process runs are one list, and `stop_all` empties it, so
/// the tests that start one take turns.
static SERVER_TESTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A host that answers the health check and then never answers a question.
#[cfg(unix)]
async fn serve_silence() -> u16 {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut first = true;
        while let Ok((mut socket, _)) = listener.accept().await {
            let healthy = std::mem::take(&mut first);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                if healthy {
                    let ok = r#"{"status":"ok"}"#;
                    let head = "HTTP/1.1 200 OK\r\nConnection: close\r\n";
                    let reply = format!("{head}Content-Length: {}\r\n\r\n{ok}", ok.len());
                    let _ = socket.write_all(reply.as_bytes()).await;
                } else {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
            });
        }
    });
    port
}

/// A computer too slow for the model must not make every piece of a run
/// wait out the time limit.
#[cfg(unix)]
#[tokio::test]
async fn after_two_answers_in_a_row_run_out_of_time_the_run_stops_asking() {
    let _one_at_a_time = SERVER_TESTS.lock().await;
    let (_tmp, dir) = scratch("local-slow");
    let (weights_url, _) = serve(vec![("200 OK", "", "weights".to_string())]).await;
    let spec = tiny_model(weights_url);
    let schema = serde_json::json!({ "type": "object" });
    let mut install = Install::at(&dir);
    let engine = stand_in(&dir, "engine", "exec sleep 20");
    install.port = Some(serve_silence().await);
    install.answer_timeout = Duration::from_millis(200);
    for _ in 0..2 {
        let e = why(answer_in(&install, &engine, &spec, "s", &schema, "u")
            .await
            .unwrap_err());
        assert!(e.contains("no answer within"), "{e}");
    }
    let started = std::time::Instant::now();
    let e = why(answer_in(&install, &engine, &spec, "s", &schema, "u")
        .await
        .unwrap_err());
    assert!(
        e.contains("not asked again in this run") && e.contains("too slow"),
        "{e}"
    );
    assert!(started.elapsed() < Duration::from_millis(150));
    stop_all().await;
}
