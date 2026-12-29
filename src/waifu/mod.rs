use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use tiny_http::{Header, Method, Request, Response, Server};

const ADDR: &str = "127.0.0.1:7878";
const ENGINE: &str = "http://127.0.0.1:50021"; // VOICEVOX
const MODEL: &str = "assets/waifu.vrm";
const MAX_BODY: u64 = 16 * 1024;
const MAX_AUDIO: u64 = 8 * 1024 * 1024;
const SCHEMA: &str = r#"{"type":"object","properties":{"emotion":{"type":"string","enum":["neutral","smile","laugh","blush","jealous","surprised","cry"]},"ja":{"type":"string"},"id":{"type":"string"}},"required":["emotion","ja","id"]}"#;

/// Goes with every message: older replies in the session are all Indonesian, and without it the model copies them.
const FORMAT: &str = r#"[Format: "ja" wajib bahasa Jepang dengan huruf Jepang, "id" terjemahannya dalam bahasa Indonesia.]"#;

/// Returns (session id, {emotion, ja, id}) from the CLI's JSON output. The reply is not checked yet.
fn parse_reply(out: &[u8]) -> Result<(String, Value), String> {
    let v: Value = serde_json::from_slice(out).map_err(|e| format!("Output Claude tidak valid: {e}"))?;
    if v["is_error"] == true && v["subtype"] != "error_max_structured_output_retries" {
        return Err(v["result"].as_str().unwrap_or("Claude tidak memberi jawaban").into());
    }
    let id = v["session_id"].as_str().ok_or("session_id tidak ada")?;
    let reply = if v["structured_output"].is_object() { v["structured_output"].clone() } else { json!({ "id": v["result"] }) };
    Ok((id.into(), reply))
}

/// Whether a text is written in Japanese letters rather than Latin ones.
fn japanese(text: &str) -> bool {
    let kana_kanji = text.chars().filter(|c| matches!(c, '\u{3041}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}')).count();
    kana_kanji > text.chars().filter(char::is_ascii_alphabetic).count()
}

/// The voice gets only "ja" and the screen only "id", so each has to be in its own language.
fn valid(reply: &Value) -> bool {
    let (ja, id) = (reply["ja"].as_str().unwrap_or(""), reply["id"].as_str().unwrap_or(""));
    japanese(ja) && !id.trim().is_empty() && !japanese(id)
}

/// Asks once more if the reply breaks the format. If that fails too, its text is shown without a voice.
fn ask(text: &str) -> Result<Value, String> {
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock(); // one question at a time keeps the session in order
    let first = send(&format!("{text}\n\n{FORMAT}"))?;
    if valid(&first) {
        return Ok(first);
    }
    eprintln!("Format balasan salah, minta ulang: {first}");
    let second = send(&format!("Balasan terakhirmu salah format. Tulis ulang balasan yang sama. {FORMAT}")).unwrap_or_default();
    if valid(&second) {
        return Ok(second);
    }
    eprintln!("Format masih salah, tampil tanpa suara: {second}");
    let shown = [&second, &first].into_iter().find(|r| r["id"].as_str().is_some_and(|t| !t.trim().is_empty()));
    let shown = shown.ok_or("Balasan AI tidak sesuai format, coba lagi.")?;
    Ok(json!({ "emotion": shown["emotion"].as_str().unwrap_or("neutral"), "ja": "", "id": shown["id"] }))
}

/// Looks for `rel` next to the exe, then in the folders above it: during development the
/// exe sits in target/…, a few levels below the project. The search stops there on purpose,
/// so a folder planted near the drive root is never picked up.
fn find(rel: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().skip(1).take(5).map(|dir| dir.join(rel)).find(|p| p.exists())
}

fn home() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default()
}

/// Where the session is kept. Claude Code ties a session to its folder, so it also runs there.
fn data_dir() -> Result<PathBuf, String> {
    let dir = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).ok_or("LOCALAPPDATA tidak ada")?.join("WaifuDashboard")
    } else {
        home().join(".local/share/waifu-dashboard")
    };
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat {}: {e}", dir.display()))?;
    Ok(dir)
}

/// Runs a command with `input` on stdin and kills it after `secs` seconds.
fn run(cmd: &mut Command, input: &[u8], secs: u64) -> Result<Output, String> {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(cmd, 0x0800_0000); // CREATE_NO_WINDOW
    let name = cmd.get_program().to_string_lossy().into_owned();
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => format!("{name} tidak ditemukan."),
            _ => format!("{name}: {e}"),
        })?;
    // Every pipe gets its own thread, so a full one cannot stall the child. Dropping stdin
    // after the write gives the child its EOF. If the child died early the write fails too,
    // but its own output explains why, so that is what we return.
    let (mut stdin, input) = (child.stdin.take().unwrap(), input.to_vec());
    thread::spawn(move || stdin.write_all(&input));
    fn drain(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<Vec<u8>> {
        thread::spawn(move || {
            let mut out = Vec::new();
            let _ = pipe.read_to_end(&mut out);
            out
        })
    }
    let (stdout, stderr) = (drain(child.stdout.take().unwrap()), drain(child.stderr.take().unwrap()));
    let deadline = Instant::now() + Duration::from_secs(secs);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{name} terlalu lama, coba lagi."));
        }
        thread::sleep(Duration::from_millis(50));
    };
    Ok(Output { status, stdout: stdout.join().unwrap_or_default(), stderr: stderr.join().unwrap_or_default() })
}

/// Sends one message to Claude in Ruka's session.
fn send(text: &str) -> Result<Value, String> {
    let model = std::env::var("WAIFU_MODEL").unwrap_or_else(|_| "haiku".into());
    let dir = data_dir()?;
    let session = dir.join("session-ruka");
    // The native installer's folder is not always on the PATH a desktop app gets.
    let native = home().join(".local/bin").join(format!("claude{}", std::env::consts::EXE_SUFFIX));
    let mut cmd = Command::new(if native.exists() { native } else { "claude".into() });
    cmd.current_dir(&dir)
        .args(["-p", "--safe-mode", "--strict-mcp-config", "--tools", ""])
        .args(["--output-format", "json", "--json-schema", SCHEMA, "--model", &model])
        .args(["--system-prompt", include_str!("persona.txt")]);
    if let Ok(id) = fs::read_to_string(&session) {
        cmd.args(["--resume", id.trim()]);
    }
    let out = run(&mut cmd, text.as_bytes(), 90).map_err(|e| {
        if e.ends_with("tidak ditemukan.") {
            "Claude Code (claude) tidak ditemukan. Pasang, jalankan `claude` sekali untuk login, lalu buka ulang aplikasi ini.".into()
        } else {
            e
        }
    })?;
    if out.stdout.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        // The saved session is gone (cleared history, another PC): start a new one.
        if err.contains("No conversation found") && fs::remove_file(&session).is_ok() {
            return send(text);
        }
        return Err(if err.is_empty() { "Claude tidak memberi jawaban".into() } else { err });
    }
    let (id, reply) = parse_reply(&out.stdout)?;
    fs::write(&session, id).map_err(|e| format!("Gagal menyimpan sesi: {e}"))?;
    Ok(reply)
}

/// The VOICEVOX character: the name its credit needs, then a style id for each row of TONES.
fn voice() -> (&'static str, [u32; 7]) {
    match std::env::var("WAIFU_VOICE").as_deref() {
        Ok("mochiko") => ("もち子(cv 明日葉よもぎ)", [20, 79, 79, 80, 78, 79, 77]),
        _ => ("ずんだもん", [3, 1, 3, 1, 7, 3, 76]),
    }
}

/// (emotion, speed, pitch, intonation)
const TONES: [(&str, f64, f64, f64); 7] = [
    ("neutral", 1.05, 0.0, 1.1),
    ("smile", 1.08, 0.01, 1.2),
    ("laugh", 1.15, 0.03, 1.4),
    ("blush", 0.95, 0.01, 1.0),
    ("jealous", 1.1, 0.0, 1.2),
    ("surprised", 1.15, 0.04, 1.4),
    ("cry", 0.95, 0.0, 1.1),
];

/// Turns Japanese text into a WAV with the local VOICEVOX engine.
fn speak(text: &str, emotion: &str) -> Result<Vec<u8>, String> {
    if !japanese(text) {
        return Err(format!("bukan huruf Jepang, tidak dikirim: {text}"));
    }
    let i = TONES.iter().position(|t| t.0 == emotion).unwrap_or(0);
    let (style, (_, speed, pitch, intonation)) = (voice().1[i], TONES[i]);
    println!("/audio_query speaker={style} text={text}");
    let query = engine(&format!("/audio_query?speaker={style}"), &["-G", "--data-urlencode", "text@-"], text.as_bytes())?;
    let mut query: Value = serde_json::from_slice(&query).map_err(|e| e.to_string())?;
    query["speedScale"] = json!(speed);
    query["pitchScale"] = json!(pitch);
    query["intonationScale"] = json!(intonation);
    query["volumeScale"] = json!(1.4); // the voices are quiet; the loudest one peaks at 0.63 before this
    let json = ["-H", "Content-Type: application/json", "--data-binary", "@-"];
    engine(&format!("/synthesis?speaker={style}"), &json, query.to_string().as_bytes())
}

fn engine(path: &str, args: &[&str], body: &[u8]) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new("curl");
    cmd.args(["-sSf", "--noproxy", "*", "--connect-timeout", "2", "--max-time", "30", "-X", "POST"]).args(args).arg(format!("{ENGINE}{path}"));
    let out = run(&mut cmd, body, 35)?;
    match out.status.code() {
        Some(0) => Ok(out.stdout),
        Some(7 | 28) => Err("Tanpa suara: VOICEVOX tidak jalan. Buka aplikasi VOICEVOX dulu.".into()),
        _ => Err(String::from_utf8_lossy(&out.stderr).trim().into()),
    }
}

/// Turns a microphone recording into text with the local Whisper model.
fn listen(req: &mut Request) -> Result<Value, String> {
    let mut audio = Vec::new();
    req.as_reader().take(MAX_AUDIO).read_to_end(&mut audio).map_err(|e| e.to_string())?;
    let setup = if cfg!(windows) { "setup-voice.ps1" } else { "setup-voice.sh" };
    let missing = || format!("Rekaman gagal dibaca. Kalau belum, jalankan {setup}");
    let absent = || format!("Whisper belum terpasang. Jalankan {setup} dulu.");
    let tts = find("tts").ok_or_else(absent)?;
    let mut cmd = Command::new(tts.join(if cfg!(windows) { "venv/Scripts/python.exe" } else { "venv/bin/python" }));
    // UTF-8 mode: Windows would otherwise write the text in the local code page.
    cmd.current_dir(tts.parent().ok_or_else(missing)?).env("PYTHONUTF8", "1").args(["-c", include_str!("listen.py")]);
    let out = run(&mut cmd, &audio, 60).map_err(|e| {
        eprintln!("whisper: {e}");
        absent()
    })?;
    if !out.status.success() {
        eprintln!("whisper: {}", String::from_utf8_lossy(&out.stderr));
        return Err(missing());
    }
    Ok(json!({ "text": String::from_utf8_lossy(&out.stdout).trim() }))
}

fn header<'a>(req: &'a Request, name: &'static str) -> &'a str {
    req.headers().iter().find(|h| h.field.equiv(name)).map_or("", |h| h.value.as_str())
}

/// Reads a JSON body and returns it with its trimmed, non-empty `text`.
fn read_text(req: &mut Request) -> Result<(String, Value), String> {
    let mut body = String::new();
    req.as_reader().take(MAX_BODY).read_to_string(&mut body).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&body).map_err(|_| "Pesan tidak valid atau terlalu panjang")?;
    match v["text"].as_str().map(str::trim) {
        Some(t) if !t.is_empty() => Ok((t.into(), v.clone())),
        _ => Err("Pesannya kosong".into()),
    }
}

/// Starts Ruka's server in the background and returns its address.
pub fn start() -> Result<String, String> {
    let server = Server::http(ADDR).map_err(|e| format!("Server waifu gagal di {ADDR}: {e}"))?;
    // ponytail: a thread per request, enough for one user; a pool if it is ever opened to more
    thread::spawn(move || {
        for req in server.incoming_requests() {
            thread::spawn(move || handle(req));
        }
    });
    Ok(format!("http://{ADDR}"))
}

fn handle(mut req: Request) {
    // Other websites must not be able to spend the user's quota: the Host check stops
    // DNS rebinding, and these content types force a CORS preflight we never approve.
    let host_ok = [ADDR, "localhost:7878"].contains(&header(&req, "Host"));
    let json_ok = header(&req, "Content-Type") == "application/json";
    let (code, mime, body): (u16, &str, Vec<u8>) = match (req.method().clone(), req.url()) {
        _ if !host_ok => (403, "text/plain", "forbidden".into()),
        (Method::Get, "/") => (200, "text/html; charset=utf-8", include_str!("index.html").replace("{{VOICE}}", voice().0).into()),
        (Method::Get, "/ruka.js") => (200, "text/javascript", include_str!("ruka.js").into()),
        (Method::Get, "/three.module.js") => (200, "text/javascript", include_str!("vendor/three.module.js").into()),
        (Method::Get, "/three.core.js") => (200, "text/javascript", include_str!("vendor/three.core.js").into()),
        (Method::Get, "/vendor/three-vrm.module.min.js") => (200, "text/javascript", include_str!("vendor/three-vrm.module.min.js").into()),
        (Method::Get, "/vendor/loaders/GLTFLoader.js") => (200, "text/javascript", include_str!("vendor/loaders/GLTFLoader.js").into()),
        (Method::Get, "/vendor/utils/BufferGeometryUtils.js") => (200, "text/javascript", include_str!("vendor/utils/BufferGeometryUtils.js").into()),
        (Method::Get, "/vendor/utils/SkeletonUtils.js") => (200, "text/javascript", include_str!("vendor/utils/SkeletonUtils.js").into()),
        (Method::Get, "/fredoka.woff2") => (200, "font/woff2", include_bytes!("vendor/fredoka.woff2").into()),
        // Read on every request, so a new model only needs a page reload.
        (Method::Get, "/waifu.vrm") => match find(MODEL).map(fs::read) {
            Some(Ok(model)) => (200, "model/gltf-binary", model),
            _ => (404, "text/plain", format!("{MODEL} tidak ditemukan di dekat program").into()),
        },
        (Method::Post, "/listen") if header(&req, "Content-Type") == "application/octet-stream" => match listen(&mut req) {
            Ok(v) => (200, "application/json", v.to_string().into()),
            Err(e) => (502, "application/json", json!({ "error": e }).to_string().into()),
        },
        (Method::Post, _) if !json_ok => (415, "text/plain", "json only".into()),
        (Method::Post, "/chat") => match read_text(&mut req).and_then(|(t, _)| ask(&t)) {
            Ok(v) => (200, "application/json", v.to_string().into()),
            Err(e) => (502, "application/json", json!({ "error": e }).to_string().into()),
        },
        (Method::Post, "/speak") => match read_text(&mut req).and_then(|(t, v)| speak(&t, v["emotion"].as_str().unwrap_or(""))) {
            Ok(audio) => (200, "audio/wav", audio),
            Err(e) => {
                eprintln!("VOICEVOX: {e}"); // the page shows this under the text
                (503, "application/json", json!({ "error": e }).to_string().into())
            }
        },
        _ => (404, "text/plain", "not found".into()),
    };
    let h = Header::from_bytes("Content-Type", mime).unwrap();
    let _ = req.respond(Response::from_data(body).with_status_code(code).with_header(h));
}

#[test]
fn parses_replies_and_errors() {
    let ok = br#"{"is_error":false,"session_id":"abc","structured_output":{"emotion":"blush","id":"hai","ja":"\u3084\u3042"}}"#;
    let (id, r) = parse_reply(ok).unwrap();
    assert_eq!((id.as_str(), &r["emotion"]), ("abc", &json!("blush")));
    assert_eq!(parse_reply(br#"{"is_error":true,"result":"limit"}"#).unwrap_err(), "limit");
    assert!(parse_reply(b"oops").is_err());
}

#[test]
fn only_japanese_reaches_the_voice() {
    assert!(japanese("わあ、合格おめでとう！") && japanese("了解！") && japanese("ＡＩってOKだよ"));
    assert!(!japanese("Halo lagi, halo lagi!") && !japanese("Konnichiwa! Genki?") && !japanese(""));
    assert!(valid(&json!({ "ja": "やあ", "id": "Hai" })));
    for bad in [json!({ "ja": "Hai", "id": "Hai" }), json!({ "ja": "やあ", "id": "やあ" }), json!({ "ja": "やあ" }), json!({ "id": "Hai" })] {
        assert!(!valid(&bad), "{bad}");
    }
}

#[test]
fn slow_commands_are_killed() {
    let mut cmd = Command::new(if cfg!(windows) { "ping" } else { "sleep" });
    cmd.args(if cfg!(windows) { &["-n", "10", "127.0.0.1"][..] } else { &["10"][..] });
    let began = Instant::now();
    assert!(run(&mut cmd, b"", 1).unwrap_err().contains("terlalu lama"));
    assert!(began.elapsed() < Duration::from_secs(5));
}
