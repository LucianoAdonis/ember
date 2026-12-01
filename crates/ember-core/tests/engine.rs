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
