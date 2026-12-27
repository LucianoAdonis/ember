//! Talks to a tiny fake OpenAI-compatible server over real HTTP.

use ember_core::character::ModelSettings;
use ember_core::engine::{self, EngineConfig, EngineKind};
use ember_core::prompt::ChatMessage;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn serve(body: &'static str, content_type: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 65536];
            let _ = sock.read(&mut buf).await;
            let resp = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        }
    });
    format!("http://{addr}/v1")
}

fn cfg(url: String) -> EngineConfig {
    EngineConfig {
        id: "t".into(),
        name: "Test".into(),
        kind: EngineKind::Custom,
        base_url: url,
        api_key: String::new(),
        default_model: String::new(),
        region: String::new(),
    }
}

fn claude(url: String) -> EngineConfig {
    EngineConfig {
        kind: EngineKind::Anthropic,
        api_key: "test".into(),
        ..cfg(url)
    }
}

#[tokio::test]
async fn messages_api_stream_skips_thinking() {
    let sse = "event: message_start\ndata: {\"type\":\"message_start\"}\n\n\
               event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"hmm\"}}\n\n\
               event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello \"}}\n\n\
               event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"there\"}}\n\n\
               event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
    let url = serve(sse, "text/event-stream").await;
    let mut seen = String::new();
    let out = engine::chat_stream(
        &claude(url),
        &[ChatMessage::new("user", "hi")],
        &ModelSettings::default(),
        |t| seen.push_str(t),
        || false,
    )
    .await
    .unwrap();
    assert_eq!(out, "Hello there");
    assert_eq!(seen, "Hello there");
}

#[tokio::test]
async fn messages_api_refusal_is_an_error() {
    let sse = "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"refusal\"}}\n\n";
    let url = serve(sse, "text/event-stream").await;
    let r = engine::chat_stream(
        &claude(url),
        &[ChatMessage::new("user", "hi")],
        &ModelSettings::default(),
        |_| {},
        || false,
    )
    .await;
    assert!(r.is_err());
}

#[tokio::test]
async fn cloud_needs_key() {
    let c = EngineConfig {
        api_key: String::new(),
        ..claude("http://127.0.0.1:9/v1".into())
    };
    assert!(engine::chat_once(
        &c,
        &[ChatMessage::new("user", "x")],
        &ModelSettings::default()
    )
    .await
    .is_err());
}

#[tokio::test]
async fn streams_and_hides_thinking() {
    let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"<think>plan\"}}]}\n\n\
               data: {\"choices\":[{\"delta\":{\"content\":\"</think>\"}}]}\n\n\
               data: {\"choices\":[{\"delta\":{\"content\":\"Hey \"}}]}\n\n\
               data: {\"choices\":[{\"delta\":{\"content\":\"you\"}}]}\n\n\
               data: [DONE]\n\n";
    let url = serve(sse, "text/event-stream").await;
    let mut seen = String::new();
    let out = engine::chat_stream(
        &cfg(url),
        &[ChatMessage::new("user", "hi")],
        &ModelSettings::default(),
        |t| seen.push_str(t),
        || false,
    )
    .await
    .unwrap();
    assert_eq!(out, "Hey you");
    assert_eq!(seen, "Hey you");
}

#[tokio::test]
async fn lists_models() {
    let url = serve(
        r#"{"data":[{"id":"qwen"},{"id":"gemma"}]}"#,
        "application/json",
    )
    .await;
    let models = engine::list_models(&cfg(url)).await.unwrap();
    assert_eq!(models, vec!["gemma", "qwen"]);
}

#[tokio::test]
async fn one_shot() {
    let url = serve(
        r#"{"choices":[{"message":{"content":"{\"replies\":[\"a\",\"b\",\"c\"]}"}}]}"#,
        "application/json",
    )
    .await;
    let text = engine::chat_once(
        &cfg(url),
        &[ChatMessage::new("user", "x")],
        &ModelSettings::default(),
    )
    .await
    .unwrap();
    assert!(text.contains("replies"));
}

/// Serves a streaming response in separate writes, so chunk boundaries fall where the test says.
async fn serve_chunks(parts: Vec<Vec<u8>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = vec![0u8; 65536];
        let _ = sock.read(&mut buf).await;
        let _ = sock
            .write_all(
                b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n",
            )
            .await;
        for p in parts {
            let _ = sock.write_all(&p).await;
            let _ = sock.flush().await;
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    });
    format!("http://{addr}/v1")
}

fn delta(text: &str) -> String {
    format!(
        "data: {}\n\n",
        serde_json::json!({"choices":[{"delta":{"content": text}}]})
    )
}

#[tokio::test]
async fn emoji_split_across_chunks_survives() {
    let line = delta("hi 😀 there");
    let bytes = line.as_bytes();
    let cut = line.find('😀').unwrap() + 2; // in the middle of the 4-byte emoji
    let url = serve_chunks(vec![
        bytes[..cut].to_vec(),
        bytes[cut..].to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ])
    .await;
    let out = engine::chat_stream(
        &cfg(url),
        &[ChatMessage::new("user", "hi")],
        &ModelSettings::default(),
        |_| {},
        || false,
    )
    .await
    .unwrap();
    assert_eq!(out, "hi 😀 there");
}

#[tokio::test]
async fn last_line_without_newline_is_kept() {
    let last = delta("end");
    let url = serve_chunks(vec![
        delta("the ").into_bytes(),
        last.trim_end().as_bytes().to_vec(),
    ])
    .await;
    let out = engine::chat_stream(
        &cfg(url),
        &[ChatMessage::new("user", "hi")],
        &ModelSettings::default(),
        |_| {},
        || false,
    )
    .await
    .unwrap();
    assert_eq!(out, "the end");
}

#[tokio::test]
async fn error_mid_stream_is_an_error() {
    let url = serve_chunks(vec![
        delta("partial ").into_bytes(),
        b"data: {\"error\":{\"message\":\"out of memory\"}}\n\n".to_vec(),
    ])
    .await;
    let r = engine::chat_stream(
        &cfg(url),
        &[ChatMessage::new("user", "hi")],
        &ModelSettings::default(),
        |_| {},
        || false,
    )
    .await;
    assert!(r.unwrap_err().to_string().contains("out of memory"));
}

#[tokio::test]
async fn length_limit_is_reported() {
    let url = serve_chunks(vec![
        delta("a long reply that").into_bytes(),
        b"data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\ndata: [DONE]\n\n"
            .to_vec(),
    ])
    .await;
    let out = engine::chat_stream_full(
        &cfg(url),
        &[ChatMessage::new("user", "hi")],
        &ModelSettings::default(),
        |_| {},
        || false,
    )
    .await
    .unwrap();
    assert!(out.truncated);
    assert_eq!(out.text, "a long reply that");
}

#[tokio::test]
async fn thinking_tags_never_reach_the_live_view() {
    let url = serve_chunks(vec![
        delta("<thin").into_bytes(),
        delta("king>plan</thinking>").into_bytes(),
        delta("Hello").into_bytes(),
        b"data: [DONE]\n\n".to_vec(),
    ])
    .await;
    let mut seen = String::new();
    let out = engine::chat_stream(
        &cfg(url),
        &[ChatMessage::new("user", "hi")],
        &ModelSettings::default(),
        |t| seen.push_str(t),
        || false,
    )
    .await
    .unwrap();
    assert_eq!(out, "Hello");
    assert_eq!(seen, "Hello");
}

#[test]
fn trims_user_lines_and_name_prefix() {
    let stops = vec!["\nLeo:".to_string()];
    assert_eq!(
        engine::trim_reply("Mia: hey you\nLeo: hi back", "Mia", &stops),
        "hey you"
    );
}

/// Serves `/models` and `/chat/completions`, and hands back each chat request body.
async fn ollama(
    models: &'static str,
    chat: &'static str,
) -> (
    EngineConfig,
    tokio::sync::mpsc::UnboundedReceiver<serde_json::Value>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut req = Vec::new();
            let mut buf = [0u8; 8192];
            let (head, body) = loop {
                let n = sock.read(&mut buf).await.unwrap();
                req.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&req).to_string();
                if let Some((h, b)) = text.split_once("\r\n\r\n") {
                    let len = h
                        .lines()
                        .find_map(|l| {
                            l.to_lowercase()
                                .strip_prefix("content-length:")
                                .map(str::to_string)
                        })
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    if b.len() >= len {
                        break (h.to_string(), b.to_string());
                    }
                }
                assert!(n > 0, "request ended early");
            };
            let reply = if head.contains("/models") {
                models
            } else if head.contains("/api/ps") {
                r#"{"models":[{"name":"other:7b","context_length":2048},{"name":"gemma3:4b","context_length":8192}]}"#
            } else {
                let _ = tx.send(serde_json::from_str(&body).unwrap());
                chat
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                reply.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        }
    });
    let cfg = EngineConfig {
        kind: EngineKind::Ollama,
        name: "Ollama".into(),
        ..cfg(format!("http://{addr}/v1"))
    };
    (cfg, rx)
}

const HELLO: &str = r#"{"choices":[{"message":{"content":"Hello"},"finish_reason":"stop"}]}"#;

#[tokio::test]
async fn ollama_gets_a_local_chat_model_and_no_thinking() {
    let models = r#"{"data":[{"id":"aya:cloud"},{"id":"gpt-oss:120b-cloud"},{"id":"all-minilm:latest"},{"id":"mxbai-embed-large"},{"id":"qwen3.5:9b"}]}"#;
    let (c, mut sent) = ollama(models, HELLO).await;
    let hi = [ChatMessage::new("user", "hi")];
    let out = engine::chat_once(&c, &hi, &ModelSettings::default())
        .await
        .unwrap();
    assert_eq!(out, "Hello");
    let body = sent.recv().await.unwrap();
    assert_eq!(body["model"], "qwen3.5:9b");
    assert_eq!(body["reasoning_effort"], "none");

    // A chosen model is left alone.
    let s = ModelSettings {
        model: "aya:cloud".into(),
        ..Default::default()
    };
    engine::chat_once(&c, &hi, &s).await.unwrap();
    assert_eq!(sent.recv().await.unwrap()["model"], "aya:cloud");
}

/// The context size has to be that of the model that will answer, not of another loaded one.
#[tokio::test]
async fn ollama_context_is_that_of_the_model_it_will_use() {
    let models = r#"{"data":[{"id":"aya:cloud"},{"id":"other:7b"},{"id":"gemma3:4b"}]}"#;
    let (c, _sent) = ollama(models, HELLO).await;
    let size = engine::loaded_context(&c, &ModelSettings::default()).await;
    assert_eq!(size, Some(8192));
}

#[tokio::test]
async fn ollama_without_models_says_so() {
    let (c, _sent) = ollama(r#"{"data":null}"#, HELLO).await;
    let e = engine::chat_once(
        &c,
        &[ChatMessage::new("user", "hi")],
        &ModelSettings::default(),
    )
    .await
    .unwrap_err();
    assert!(e.to_string().contains("no chat model"), "{e}");
}

#[tokio::test]
async fn a_reply_that_is_only_thinking_is_explained() {
    let hi = [ChatMessage::new("user", "hi")];
    let once = serve(
        r#"{"choices":[{"message":{"content":"","reasoning_content":"Let me plan"},"finish_reason":"length"}]}"#,
        "application/json",
    )
    .await;
    let e = engine::chat_once(&cfg(once), &hi, &ModelSettings::default())
        .await
        .unwrap_err();
    assert!(e.to_string().contains("thinking"), "{e}");
    let sse =
        "data: {\"choices\":[{\"delta\":{\"content\":\"\",\"reasoning\":\"Let me plan\"}}]}\n\n\
               data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\n\
               data: [DONE]\n\n";
    let url = serve(sse, "text/event-stream").await;
    let e = engine::chat_stream(&cfg(url), &hi, &ModelSettings::default(), |_| {}, || false)
        .await
        .unwrap_err();
    assert!(e.to_string().contains("thinking"), "{e}");
}
