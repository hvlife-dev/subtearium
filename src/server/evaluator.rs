use crate::server::calls::get_lyric;
use crate::server::misc::{detect_lyric_status, is_synced, log, shift_lrc_timestamps};
use crate::server::state::{read_state, write_state, AppState, SongStatus};
use futures::stream::{self, StreamExt};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::Accessor;
use reqwest::Client;
use std::path::PathBuf;
use tokio::fs;

pub async fn offset_lrc(state: &AppState, path: String, offset: f32) {
    let lrc_path = PathBuf::from(&path).with_extension("lrc");
    let lrc_path_str = lrc_path.to_string_lossy().to_string();

    let result = tokio::task::spawn_blocking(move || shift_lrc_timestamps(&lrc_path_str, offset))
        .await
        .map_err(|e| e.to_string())
        .and_then(|res| res);

    match result {
        Ok(_) => log(
            state,
            2,
            &format!("Subtitle at path {} shifted by {}s", path, offset),
        ),
        Err(e) => log(
            state,
            3,
            &format!("Subtitle at path {} failed shifting with: {}", path, e),
        ),
    }
}

pub async fn lock_lrc(state: &AppState, path: String) {
    let current_status = { read_state(state).library.get(&path).cloned() };

    let Some(current_status) = current_status else {
        return;
    };

    if current_status == SongStatus::Locked {
        let path_clone = path.clone();
        let new_status = tokio::task::spawn_blocking(move || {
            match detect_lyric_status(PathBuf::from(&path_clone).as_path()) {
                SongStatus::Unaccounted => SongStatus::NoResult,
                status => status,
            }
        })
        .await
        .unwrap_or(SongStatus::NoResult);

        {
            let mut data = write_state(state);
            data.library.insert(path.clone(), new_status);
            data.library_version = data.library_version.wrapping_add(1);
            data.save_trig = true;
        }
        log(state, 1, &format!("Unlocked: {}", path));
    } else {
        {
            let mut data = write_state(state);
            data.library.insert(path.clone(), SongStatus::Locked);
            data.library_version = data.library_version.wrapping_add(1);
            data.save_trig = true;
        }
        log(state, 1, &format!("Locked: {}", path));
    }

    let _ = update_stats(state);
}

pub fn update_stats(state: &AppState) -> std::io::Result<()> {
    let mut data = write_state(state);
    let mut synced = 0;
    let mut plain = 0;
    let mut noresult = 0;
    let mut tagerr = 0;
    let mut unaccounted = 0;
    let mut locked = 0;

    for status in data.library.values() {
        match status {
            SongStatus::Unaccounted => unaccounted += 1,
            SongStatus::TagErr => tagerr += 1,
            SongStatus::NoResult => noresult += 1,
            SongStatus::Plain => plain += 1,
            SongStatus::Synced => synced += 1,
            SongStatus::Locked => locked += 1,
        }
    }

    data.songs_amount = data.library.len() as i32;
    data.songs_synced = synced;
    data.songs_plain = plain;
    data.songs_noresult = noresult;
    data.songs_tagerr = tagerr;
    data.songs_unaccounted = unaccounted;
    data.songs_locked = locked;
    Ok(())
}

pub async fn search_missing(state: &AppState) -> std::io::Result<()> {
    let (paths, client) = {
        let data = read_state(state);
        if !data.enable_synced && !data.enable_plain {
            return Ok(());
        }
        let enable_synced = data.enable_synced;
        let paths: Vec<String> = data
            .library
            .iter()
            .filter_map(|(path, status)| {
                if *status >= SongStatus::Synced
                    || (*status == SongStatus::Plain && !enable_synced)
                {
                    None
                } else {
                    Some(path.clone())
                }
            })
            .collect();
        (paths, data.client.clone())
    };

    let concurrency_limit = 4;

    stream::iter(paths)
        .for_each_concurrent(concurrency_limit, |path| {
            let state_clone = state.clone();
            let client_clone = client.clone();
            async move {
                let _ = search_single(&state_clone, &client_clone, &path).await;
            }
        })
        .await;

    Ok(())
}

pub async fn search_single(state: &AppState, client: &Client, path: &str) -> std::io::Result<()> {
    if let Ok(status) = handle_song(state, client, path.into()).await {
        let mut data = write_state(state);
        if let Some(val) = data.library.get_mut(path)
            && status > *val
        {
            let old_status = val.clone();
            *val = status.clone();
            match old_status {
                SongStatus::Unaccounted => data.songs_unaccounted -= 1,
                SongStatus::TagErr => data.songs_tagerr -= 1,
                SongStatus::NoResult => data.songs_noresult -= 1,
                SongStatus::Plain => data.songs_plain -= 1,
                SongStatus::Synced => data.songs_synced -= 1,
                SongStatus::Locked => data.songs_locked -= 1,
            }
            match status {
                SongStatus::Unaccounted => data.songs_unaccounted += 1,
                SongStatus::TagErr => data.songs_tagerr += 1,
                SongStatus::NoResult => data.songs_noresult += 1,
                SongStatus::Plain => data.songs_plain += 1,
                SongStatus::Synced => data.songs_synced += 1,
                SongStatus::Locked => data.songs_locked += 1,
            }
            data.library_version = data.library_version.wrapping_add(1);
        }
    }

    Ok(())
}

pub async fn handle_song(
    state: &AppState,
    client: &Client,
    path: PathBuf,
) -> std::io::Result<SongStatus> {
    let (enable_synced, enable_plain, plain_as_txt) = {
        let data = read_state(state);
        (data.enable_synced, data.enable_plain, data.plain_as_txt)
    };

    if !enable_synced && !enable_plain {
        return Ok(SongStatus::Unaccounted);
    }

    // to avoid blocking tokio with slow drives
    let path_clone = path.clone();
    let blocking_result = tokio::task::spawn_blocking(move || {
        let parse_options = lofty::config::ParseOptions::new().read_cover_art(false);
        lofty::probe::Probe::open(&path_clone)?
            .options(parse_options)
            .guess_file_type()?
            .read()
    })
    .await;
    let tag = match blocking_result {
        Ok(Ok(t)) => t,
        _ => {
            log(
                state,
                0,
                &format!(
                    "Corrupted tags: {}",
                    path.to_str().unwrap_or("Logging err")
                ),
            );
            return Ok(SongStatus::TagErr);
        }
    };

    let duration = tag.properties().duration().as_secs() as u32;
    let primary = match tag.primary_tag().or_else(|| tag.first_tag()) {
        Some(t) => t,
        None => {
            log(
                state,
                0,
                &format!("No tags found: {}", path.to_str().unwrap_or("Logging err")),
            );
            return Ok(SongStatus::TagErr);
        }
    };
    let title = primary.title().unwrap_or_default();
    let artist = primary.artist().unwrap_or_default();
    let album = primary.album().unwrap_or_default();

    if title.trim().is_empty() {
        log(
            state,
            0,
            &format!(
                "Missing title: {} | {}",
                path.to_str().unwrap_or("Logging err"),
                title
            ),
        );
        return Ok(SongStatus::TagErr);
    } else if artist.trim().is_empty() {
        log(
            state,
            0,
            &format!(
                "Missing artist: {} | {}",
                path.to_str().unwrap_or("Logging err"),
                artist
            ),
        );
        return Ok(SongStatus::TagErr);
    } else if album.trim().is_empty() {
        log(
            state,
            0,
            &format!(
                "Missing album: {} | {}",
                path.to_str().unwrap_or("Logging err"),
                album
            ),
        );
        return Ok(SongStatus::TagErr);
    } else if !(3..=36000).contains(&duration) {
        log(
            state,
            0,
            &format!(
                "Missing duration: {} | {}",
                path.to_str().unwrap_or("Logging err"),
                duration
            ),
        );
        return Ok(SongStatus::TagErr);
    }
    let duration = duration.to_string();

    match get_lyric(client, &title, &artist, &album, &duration).await {
        Ok(track) => {
            let synced = track
                .synced_lyrics
                .as_deref()
                .filter(|s| !s.trim().is_empty());
            let plain = track
                .plain_lyrics
                .as_deref()
                .filter(|s| !s.trim().is_empty());

            let lrc_path = path.with_extension("lrc");
            let txt_path = path.with_extension("txt");

            if enable_synced && let Some(lyrics) = synced {
                fs::write(&lrc_path, lyrics.as_bytes()).await?;
                let _ = fs::remove_file(&txt_path).await;
                log(
                    state,
                    0,
                    &format!(
                        "Found synced lyrics: {}",
                        path.to_str().unwrap_or("Logging err")
                    ),
                );
                Ok(SongStatus::Synced)
            } else if enable_plain && let Some(lyrics) = plain {
                if plain_as_txt {
                    fs::write(&txt_path, lyrics.as_bytes()).await?;
                    // Remove any old plain .lrc so players that prefer .lrc don't ignore .txt.
                    // Never remove a synced .lrc.
                    let lrc_check = lrc_path.clone();
                    let remove_plain_lrc = tokio::task::spawn_blocking(move || {
                        lrc_check.exists() && !is_synced(&lrc_check)
                    })
                    .await
                    .unwrap_or(false);
                    if remove_plain_lrc {
                        let _ = fs::remove_file(&lrc_path).await;
                    }
                } else {
                    fs::write(&lrc_path, lyrics.as_bytes()).await?;
                    let _ = fs::remove_file(&txt_path).await;
                }
                log(
                    state,
                    0,
                    &format!(
                        "Found only plain lyrics: {}",
                        path.to_str().unwrap_or("Logging err")
                    ),
                );
                Ok(SongStatus::Plain)
            } else {
                log(
                    state,
                    0,
                    &format!(
                        "Found no results: {}",
                        path.to_str().unwrap_or("Logging err")
                    ),
                );
                Ok(SongStatus::NoResult)
            }
        }
        Err(e) => {
            if e.code == 400 {
                log(
                    state,
                    3,
                    &format!(
                        "400 api error: {} | {}. Sent -> Title: {}, Artist: {}, Album: {}, Duration: {}s",
                        e.message,
                        path.to_str().unwrap_or("Logging err"),
                        title,
                        artist,
                        album,
                        duration
                    ),
                );
                Ok(SongStatus::TagErr)
            } else if e.is_transient() {
                log(
                    state,
                    0,
                    &format!(
                        "Transient API error ({} {}): {} | {}",
                        e.code,
                        e.name,
                        e.message,
                        path.to_str().unwrap_or("Logging err")
                    ),
                );
                Err(std::io::Error::other(e.message))
            } else {
                log(
                    state,
                    0,
                    &format!(
                        "Found no results: {}",
                        path.to_str().unwrap_or("Logging err")
                    ),
                );
                Ok(SongStatus::NoResult)
            }
        }
    }
}
