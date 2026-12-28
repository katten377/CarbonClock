use super::*;
use std::io::Read;
fn mock(code: u16, data: Value) -> (String, std::thread::JoinHandle<String>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/files", server.local_addr().unwrap());
    let handle = std::thread::spawn(move || {
        let (mut socket, _) = server.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        let mut input = std::io::BufReader::new(&socket);
        let mut received = String::new();
        loop {
            let mut header = String::new();
            input.read_line(&mut header).unwrap();
            if header.trim().is_empty() {
                break;
            }
            received += &header;
        }
        let len = received
            .lines()
            .find_map(|h| {
                h.to_lowercase()
                    .strip_prefix("content-length: ")
                    .and_then(|s| s.parse().ok())
            })
            .unwrap_or(0);
        let mut body = vec![0; len];
        input.read_exact(&mut body).unwrap();
        write!(socket,"HTTP/1.1 {code} Response\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",data.to_string().len()).unwrap();
        received + &String::from_utf8_lossy(&body)
    });
    (url, handle)
}
#[test]
fn drive_listing_finds_other_device() {
    let (url, h) = mock(
        200,
        json!({"files":[{"id":"alpha","size":"426","appProperties":{"app":"carbonclock","uuid":"one","created":"1000"}}]}),
    );
    let files = list(&agent(), &url, "Bearer test").unwrap();
    let request = h.join().unwrap();
    assert!(request.contains("spaces=appDataFolder"));
    let mut link = Link::default();
    assert!(changed(&link, &files));
    link.known.push("one".into());
    assert!(!changed(&link, &files))
}
#[test]
fn drive_upload_is_private() {
    let b = Backup {
        schema: 1,
        uuid: id(),
        created: 1000,
        device: id(),
        revision: 1,
        parent: None,
        sessions: vec![],
        profile: Default::default(),
    };
    let size = b.bytes().unwrap().len();
    let (url, h) = mock(200, json!({"id":"abc","size":size.to_string()}));
    let file = upload(&agent(), &url, "Bearer test", &b).unwrap();
    let req = h.join().unwrap();
    assert_eq!(file.size, size as i64);
    assert!(
        req.contains("uploadType=multipart")
            && req.contains("appDataFolder")
            && req.contains(&b.uuid)
            && !req.contains("refresh_token")
    )
}
#[test]
fn revoked_token_is_an_error() {
    let (url, h) = mock(400, json!({"error":"invalid_grant"}));
    let c = Client {
        client_id: "client".into(),
        client_secret: "".into(),
    };
    assert!(token(&agent(), &url, &c, &[("grant_type", "refresh_token")]).is_err());
    assert!(h.join().unwrap().contains("grant_type=refresh_token"))
}
#[cfg(windows)]
#[test]
fn dpapi_roundtrip() {
    let bytes = b"carbonclock test";
    let encoded = protect(bytes, true).unwrap();
    assert_ne!(bytes.as_slice(), encoded);
    assert_eq!(protect(&encoded, false).unwrap(), bytes)
}
