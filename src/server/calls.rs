use reqwest::Client;
use serde::Deserialize;
use tokio::time::{sleep, Duration};

#[allow(unused)]
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LrcTrack {
    pub id: u64,
    pub track_name: String,
    pub artist_name: String,
    #[serde(default)]
    pub album_name: Option<String>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub instrumental: bool,
    pub plain_lyrics: Option<String>,
    pub synced_lyrics: Option<String>,
}

#[allow(unused)]
#[derive(Debug, Deserialize)]
pub struct LrcError {
    pub code: u16,
    pub name: String,
    pub message: String,
}

impl LrcError {
    pub fn is_transient(&self) -> bool {
        matches!(self.code, 429 | 500..=599 | 2137 | 2139)
    }
}

pub async fn get_lyric(
    client: &Client,
    title: &str,
    artist: &str,
    album: &str,
    duration: &str,
) -> Result<LrcTrack, LrcError> {
    let url = "https://lrclib.net/api/get";

    let params = [
        ("artist_name", artist),
        ("track_name", title),
        ("album_name", album),
        ("duration", duration),
    ];

    let max_retries = 3;
    let mut attempt = 0;

    loop {
        attempt += 1;

        let response_result = client.get(url).query(&params).send().await;

        match response_result {
            Ok(response) => {
                let status = response.status();
                if status.is_success() {
                    let body_text = response.text().await.unwrap_or_default();
                    return match serde_json::from_str::<LrcTrack>(&body_text) {
                        Ok(track) => Ok(track),
                        Err(e) => Err(LrcError {
                            code: 2137,
                            name: "serde".to_string(),
                            message: e.to_string(),
                        }),
                    };
                } else if status.as_u16() == 429 || status.is_server_error() {
                    let code = status.as_u16();
                    if attempt >= max_retries {
                        return Err(LrcError {
                            code,
                            name: if code == 429 {
                                "RateLimit".to_string()
                            } else {
                                "ServerError".to_string()
                            },
                            message: format!("Max retries exceeded (HTTP {code})."),
                        });
                    }

                    let backoff = attempt * 3;
                    sleep(Duration::from_secs(backoff as u64)).await;
                    continue;
                } else {
                    let code = status.as_u16();
                    let message = response.text().await.unwrap_or_default();
                    return match serde_json::from_str::<LrcError>(&message) {
                        Ok(err) => Err(err),
                        Err(_) => Err(LrcError {
                            code,
                            name: "ApiError".to_string(),
                            message,
                        }),
                    };
                }
            }
            Err(e) => {
                if attempt >= max_retries {
                    return Err(LrcError {
                        code: 2139,
                        name: "Network".to_string(),
                        message: e.to_string(),
                    });
                }

                sleep(Duration::from_secs(2)).await;
                continue;
            }
        }
    }
}
