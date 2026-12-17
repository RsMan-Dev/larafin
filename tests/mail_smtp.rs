use app::mail::smtp::{Smtp, SmtpTransport};
use laravel::Application;
use laravel::mail::{Message, Transport};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

fn mail_app() -> Application {
    app::testing::configure().create()
}

/// Answers one SMTP session as a server would, and returns the commands and the DATA the client sent.
async fn session(listener: TcpListener) -> (Vec<String>, String) {
    let (socket, _) = listener.accept().await.unwrap();
    let (reader, mut writer) = socket.into_split();
    let mut reader = BufReader::new(reader);
    let (mut commands, mut data) = (Vec::new(), String::new());
    writer.write_all(b"220 localhost ESMTP\r\n").await.unwrap();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).await.unwrap() == 0 {
            break;
        }
        let line = line.trim_end().to_owned();
        let reply: &[u8] = match line.split(' ').next().unwrap_or_default() {
            "EHLO" | "HELO" | "MAIL" | "RCPT" | "RSET" => b"250 ok\r\n",
            "DATA" => {
                writer.write_all(b"354 go ahead\r\n").await.unwrap();
                loop {
                    let mut body = String::new();
                    reader.read_line(&mut body).await.unwrap();
                    if body == ".\r\n" {
                        break;
                    }
                    data.push_str(&body);
                }
                b"250 queued\r\n"
            }
            "QUIT" => b"221 bye\r\n",
            _ => b"500 unknown\r\n",
        };
        commands.push(line.clone());
        writer.write_all(reply).await.unwrap();
        if line == "QUIT" {
            break;
        }
    }
    (commands, data)
}

#[laravel::test(app = mail_app)]
async fn smtp_sends_one_envelope_with_every_recipient(_app: Application) -> laravel::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(session(listener));
    let message = Message::new().to(["a@example.com", "b@example.com"]).subject("Hello").text("plain").html("<p>rich</p>");
    let email = laravel::mail::render(message)?;
    let transport = SmtpTransport::new(Smtp { host: "127.0.0.1".into(), port, username: None, password: None, encryption: "none".into() })?;
    transport.send(&email).await?;
    let (commands, data) = server.await.unwrap();
    assert_eq!(commands.iter().filter(|c| c.starts_with("RCPT TO:")).count(), 2);
    assert!(data.contains("Subject: Hello\r\n"), "{data}");
    assert!(data.contains("multipart/alternative"), "{data}");
    assert!(!data.contains("Bcc:"), "{data}");
    Ok(())
}
