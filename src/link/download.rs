//! An OS image downloaded by the server on the owner's press, from reMarkable's two public hosts only: the list of
//! images from its storage bucket, the image itself from its download host. Over https, with their addresses checked
//! as public and no redirect followed. The image is kept in the tablet's folder only until the install has it, and
//! goes through the same checks and install as an uploaded one.

use super::os::{image_version, older, LARGEST_IMAGE};
use super::{LinkError, Links};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// The host that lists reMarkable's images (an S3 bucket's listing).
pub const LIST_HOST: &str = "remarkable-software.s3.us-east-2.amazonaws.com";
/// The host the images are downloaded from.
pub const IMAGE_HOST: &str = "dlqathbgqp3nv.cloudfront.net";
/// The names of reMarkable's images in the listing.
const PREFIX: &str = "remarkable-production-image-";
/// Most pages of the listing read (1000 names each).
const PAGES: usize = 20;
/// How long the listing may take.
const LIST_TIME: Duration = Duration::from_secs(60);
/// How long a download may take.
const DOWNLOAD_TIME: Duration = Duration::from_secs(60 * 60);

/// An image the listing offers for the tablet.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub version: String,
    pub key: String,
    pub size: u64,
}

/// The text of each `<tag>` in an S3 listing, in order.
fn tags<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find(&open) {
        let after = &rest[i + open.len()..];
        let Some(j) = after.find(&close) else { break };
        out.push(&after[..j]);
        rest = &after[j + close.len()..];
    }
    out
}

/// The images one page of the listing offers for `board`: reMarkable's own names for this model, 3.22 or later, of a
/// size the server takes; newest first.
pub fn offered(xml: &str, board: &str) -> Vec<Image> {
    let mut out: Vec<Image> = tags(xml, "Contents")
        .into_iter()
        .filter_map(|c| {
            let key = tags(c, "Key").first()?.trim().to_string();
            let size: u64 = tags(c, "Size").first()?.trim().parse().ok()?;
            let version = image_version(&key, board)?;
            (size > 0 && size <= LARGEST_IMAGE && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))).then_some(Image { version, key, size })
        })
        .collect();
    newest_first(&mut out);
    out
}

/// Sorts images newest first, each name once.
fn newest_first(images: &mut Vec<Image>) {
    images.sort_by(|a, b| if older(&a.version, &b.version) { std::cmp::Ordering::Greater } else if older(&b.version, &a.version) { std::cmp::Ordering::Less } else { a.key.cmp(&b.key) });
    images.dedup_by(|a, b| a.key == b.key);
}

/// The listing's next page, when it says there is one.
fn next_token(xml: &str) -> Option<String> {
    let truncated = tags(xml, "IsTruncated").first().is_some_and(|t| t.trim() == "true");
    tags(xml, "NextContinuationToken").first().filter(|_| truncated).map(|t| t.trim().to_string())
}

/// The tests' stand-in for the two hosts: the listing and the image's bytes.
#[cfg(test)]
pub static FAKE: std::sync::Mutex<Option<(String, Vec<u8>)>> = std::sync::Mutex::new(None);

/// The images for `board`, read from the listing host now.
pub async fn list(board: &str) -> Result<Vec<Image>, LinkError> {
    #[cfg(test)]
    if let Some((xml, _)) = FAKE.lock().unwrap().as_ref() {
        return Ok(offered(xml, board));
    }
    let http = crate::integrations::net::fixed_client(LIST_TIME).map_err(|e| LinkError::Failed(e.to_string()))?;
    let mut url = reqwest::Url::parse(&format!("https://{LIST_HOST}/")).map_err(|e| LinkError::Failed(e.to_string()))?;
    let mut token: Option<String> = None;
    let mut out = Vec::new();
    for _ in 0..PAGES {
        url.query_pairs_mut().clear().append_pair("list-type", "2").append_pair("prefix", PREFIX);
        if let Some(t) = &token {
            url.query_pairs_mut().append_pair("continuation-token", t);
        }
        let answer = http.get(url.clone()).send().await.map_err(|e| LinkError::Failed(format!("reMarkable's image list cannot be read: {}", e.without_url())))?;
        if !answer.status().is_success() {
            return Err(LinkError::Failed(format!("reMarkable's image list answered {}", answer.status())));
        }
        let xml = answer.text().await.map_err(|e| LinkError::Failed(format!("reMarkable's image list cannot be read: {}", e.without_url())))?;
        out.extend(offered(&xml, board));
        token = next_token(&xml);
        if token.is_none() {
            break;
        }
    }
    newest_first(&mut out);
    Ok(out)
}

/// Downloads `image` into `to`, at most its listed size; `bytes` follows it. A file that is not whole is removed.
pub async fn fetch(image: &Image, to: &Path, bytes: &AtomicU64) -> Result<(), LinkError> {
    use futures::StreamExt;
    use tokio::io::AsyncWriteExt;
    #[cfg(test)]
    if let Some((_, data)) = FAKE.lock().unwrap().clone() {
        std::fs::write(to, &data).map_err(|e| LinkError::Failed(e.to_string()))?;
        bytes.store(data.len() as u64, Ordering::Relaxed);
        return Ok(());
    }
    let http = crate::integrations::net::fixed_client(DOWNLOAD_TIME).map_err(|e| LinkError::Failed(e.to_string()))?;
    let url = format!("https://{IMAGE_HOST}/{}", image.key);
    let got = async {
        let answer = http.get(&url).send().await.map_err(|e| format!("the download did not start: {}", e.without_url()))?;
        if !answer.status().is_success() {
            return Err(format!("the download answered {}", answer.status()));
        }
        if answer.content_length().is_some_and(|l| l != image.size) {
            return Err("the download is not the size the list says".to_string());
        }
        let mut file = tokio::fs::File::create(to).await.map_err(|e| e.to_string())?;
        super::restrict(to, 0o600);
        let mut stream = answer.bytes_stream();
        let mut seen = 0u64;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| format!("the download stopped: {}", e.without_url()))?;
            seen += chunk.len() as u64;
            if seen > image.size {
                return Err("the download is larger than the list says".to_string());
            }
            file.write_all(&chunk).await.map_err(|e| e.to_string())?;
            bytes.store(seen, Ordering::Relaxed);
        }
        file.flush().await.map_err(|e| e.to_string())?;
        if seen != image.size {
            return Err("the download ended before the whole image arrived".to_string());
        }
        Ok(())
    }
    .await;
    if let Err(e) = got {
        let _ = std::fs::remove_file(to);
        return Err(LinkError::Failed(format!("{e}; nothing was sent to the tablet")));
    }
    Ok(())
}

/// The words the second confirmation of an older image (or of one whose running version is not known) must be.
pub fn confirmation(image: &Image, model: &str) -> String {
    format!("{} {} {}", image.version, model, IMAGE_HOST)
}

impl Links {
    /// The images reMarkable offers for this tablet's model, newest first, each with whether it needs the second
    /// confirmation and its words.
    pub async fn os_images(&self, device: &str) -> Result<Value, LinkError> {
        let info = self.info(device).filter(|i| i.linked).ok_or(LinkError::NotLinked)?;
        let model = model_of(&info.board).ok_or_else(|| LinkError::Refused("this tablet's model is not known, so no image is offered".into()))?;
        let images = list(&info.board).await?;
        let running = (!info.version.is_empty()).then_some(info.version.as_str());
        Ok(json!({
            "model": model,
            "host": IMAGE_HOST,
            "images": images.iter().map(|i| {
                let second = super::os::needs_downgrade(&i.version, running);
                json!({"version": i.version, "size": i.size, "older": second, "confirm": second.then(|| confirmation(i, &model))})
            }).collect::<Vec<_>>(),
        }))
    }

    /// The image of `version` downloaded now, then sent and installed as an uploaded one is. `confirm` is the second
    /// confirmation's words, needed for an older image or when the running version is not known.
    pub async fn os_download_start(self: &Arc<Self>, device: &str, version: &str, confirm: &str) -> Result<String, LinkError> {
        let info = self.info(device).filter(|i| i.linked).ok_or(LinkError::NotLinked)?;
        let model = model_of(&info.board).ok_or_else(|| LinkError::Refused("this tablet's model is not known, so no image is downloaded".into()))?;
        let image = list(&info.board).await?.into_iter().find(|i| i.version == version).ok_or_else(|| LinkError::Refused(format!("reMarkable offers no {version} for this tablet")))?;
        let running = (!info.version.is_empty()).then_some(info.version.as_str());
        let downgrade = super::os::needs_downgrade(&image.version, running);
        if downgrade && confirm != confirmation(&image, &model) {
            return Err(LinkError::Refused(format!("{} is older than what the tablet runs, or that is not known: confirm {} for {model} from {IMAGE_HOST} first", image.version, image.version)));
        }
        // the download does not hold the tablet, which it does not reach: the page reads the tablet meanwhile. One
        // download or install at a time, and none while another action holds the tablet.
        if self.busy.lock().unwrap().contains(device) {
            return Err(LinkError::Busy);
        }
        let to = self.download_path(device);
        let mut job = super::backup::Job::new("os-download");
        job.total = image.size;
        let bytes = job.bytes.clone();
        {
            let mut jobs = self.jobs.lock().unwrap();
            if jobs.get(device).is_some_and(|j| matches!(j.kind, "os-download" | "os-install") && j.ended.is_empty()) {
                return Err(LinkError::Busy);
            }
            jobs.insert(device.to_string(), job);
        }
        let (links, device) = (self.clone(), device.to_string());
        tokio::spawn(async move {
            let got = fetch(&image, &to, &bytes).await;
            tracing::info!(target: "audit", "tablet link: os-download of device {device}: {} from {IMAGE_HOST}", if got.is_ok() { "downloaded" } else { "failed" });
            // the downloaded image takes the uploaded one's way from here, which removes it when it ends
            let started = got.and_then(|()| links.os_install_start(&device, &image.key, to.clone(), downgrade).map(|_| ()));
            if let Err(e) = started {
                let _ = std::fs::remove_file(&to);
                if let Some(j) = links.jobs.lock().unwrap().get_mut(&device) {
                    j.ended = "failed".into();
                    j.error = e.to_string();
                }
            }
        });
        Ok(version.to_string())
    }

    /// Where a download is kept until the install has it: in the tablet's folder, under a name of its own.
    fn download_path(&self, device: &str) -> PathBuf {
        let mut bytes = [0u8; 8];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut bytes);
        self.folder(device).join(format!(".download-{}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()))
    }
}

/// The model's name in reMarkable's image names, from the tablet's board ("reMarkable Chiappa" is chiappa).
pub fn model_of(board: &str) -> Option<String> {
    let m = board.rsplit(' ').next()?.to_ascii_lowercase();
    (!m.is_empty() && m.bytes().all(|b| b.is_ascii_lowercase())).then_some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    // a made-up listing: the names follow reMarkable's pattern, the versions and sizes are invented
    const LISTING: &str = "<ListBucketResult><IsTruncated>true</IsTruncated>\
        <Contents><Key>remarkable-production-image-3.90.0.1-chiappa-public.swu</Key><Size>400000000</Size></Contents>\
        <Contents><Key>remarkable-production-image-3.91.0.2-chiappa-public.swu</Key><Size>410000000</Size></Contents>\
        <Contents><Key>remarkable-production-image-3.91.0.2-ferrari-public.swu</Key><Size>420000000</Size></Contents>\
        <Contents><Key>remarkable-production-image-3.10.0.1-chiappa-public.swu</Key><Size>300000000</Size></Contents>\
        <Contents><Key>remarkable-production-image-3.92.0.1-chiappa-public.swu</Key><Size>99999999999</Size></Contents>\
        <Contents><Key>other-3.95.0.1-chiappa-public.swu</Key><Size>1</Size></Contents>\
        <NextContinuationToken>CHANGE_ME</NextContinuationToken></ListBucketResult>";

    #[test]
    fn the_list_offers_this_model_s_recent_images_only() {
        let images = offered(LISTING, "reMarkable Chiappa");
        assert_eq!(images.iter().map(|i| i.version.as_str()).collect::<Vec<_>>(), ["3.91.0.2", "3.90.0.1"], "newest first; no other model, none before 3.22, none too large");
        assert_eq!(images[0].key, "remarkable-production-image-3.91.0.2-chiappa-public.swu");
        assert_eq!(next_token(LISTING).as_deref(), Some("CHANGE_ME"));
        assert_eq!(next_token("<IsTruncated>false</IsTruncated><NextContinuationToken>x</NextContinuationToken>"), None);
        assert!(offered(LISTING, "").is_empty());
        assert_eq!(model_of("reMarkable Ferrari").as_deref(), Some("ferrari"));
        assert_eq!(model_of(""), None);
    }

    #[tokio::test]
    async fn a_download_is_confirmed_when_older_and_removed_when_it_is_not_an_image() {
        let data = tempfile::tempdir().unwrap();
        let links = Arc::new(Links::new(data.path()));
        let device = "00000000-0000-4000-8000-0000000000d1";
        let info = super::super::LinkInfo { linked: true, version: "3.91.0.2".into(), board: "reMarkable Chiappa".into(), ..Default::default() };
        std::fs::create_dir_all(links.folder(device)).unwrap();
        links.save(device, &info).unwrap();
        *FAKE.lock().unwrap() = Some((LISTING.to_string(), b"not an image".to_vec()));
        let offered = links.os_images(device).await.unwrap();
        assert_eq!(offered["model"], "chiappa");
        assert_eq!(offered["images"][1]["older"], true);
        assert_eq!(offered["images"][1]["confirm"], format!("3.90.0.1 chiappa {IMAGE_HOST}"));
        assert_eq!(offered["images"][0]["older"], false);
        // an older one needs its second confirmation, word for word; a version not offered is refused
        for confirm in ["", "3.90.0.1 ferrari dlqathbgqp3nv.cloudfront.net", "yes"] {
            assert!(matches!(links.os_download_start(device, "3.90.0.1", confirm).await, Err(LinkError::Refused(_))), "{confirm}");
        }
        assert!(matches!(links.os_download_start(device, "3.99.0.1", "").await, Err(LinkError::Refused(_))));
        // downloaded, then refused by the checks an upload gets: nothing is sent, and nothing is left here
        links.os_download_start(device, "3.91.0.2", "").await.unwrap();
        for _ in 0..50 {
            if links.jobs.lock().unwrap().get(device).is_some_and(|j| !j.ended.is_empty()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let job = links.jobs.lock().unwrap().get(device).cloned().unwrap();
        assert_eq!(job.ended, "failed");
        assert!(job.error.contains("sw-description"), "{}", job.error);
        let left: Vec<_> = std::fs::read_dir(links.folder(device)).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.starts_with(".download-")).collect();
        assert!(left.is_empty(), "{left:?}");
        *FAKE.lock().unwrap() = None;
    }

    #[test]
    fn an_older_image_is_confirmed_by_its_version_model_and_host() {
        let image = Image { version: "3.90.0.1".into(), key: "k".into(), size: 1 };
        assert_eq!(confirmation(&image, "chiappa"), format!("3.90.0.1 chiappa {IMAGE_HOST}"));
    }
}
