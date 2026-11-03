pub const SAMPLE_REQUEST: &str = r#"POST /post HTTP/2
Host: httpbin.org
Authorization: Bearer example-token-not-a-real-credential
Content-Type: application/json
Accept: application/json, text/plain, */*
Accept-Language: en-US,en;q=0.9
User-Agent: Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)
Origin: https://httpbin.org
Sec-Ch-Ua-Platform: "macOS"
Sec-Ch-Ua-Mobile: ?0
X-Request-Id: 3a7d0e63-39f1-4989-9704-79a9764421b9

{
    "url": "https://httpbin.org/status/200"
}"#;
