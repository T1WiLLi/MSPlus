use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage};
use std::{
    ffi::OsStr,
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

const MAX_BYTES: u64 = 5 * 1024 * 1024;

pub struct PhotoRequest {
    pub model: String,
    pub index: usize,
    pub allow_web: bool,
}

pub struct PhotoResult {
    pub model: String,
    pub image: Result<RgbaImage, String>,
}

pub fn worker(
    cache: PathBuf,
    legacy: Option<PathBuf>,
    wake: impl Fn() + Send + 'static,
) -> (Sender<PhotoRequest>, Receiver<PhotoResult>) {
    let (request_tx, request_rx) = mpsc::channel::<PhotoRequest>();
    let (result_tx, result_rx) = mpsc::channel();
    thread::spawn(move || {
        let agent = photo_agent();
        while let Ok(request) = request_rx.recv() {
            let image = load(&agent, &cache, legacy.as_deref(), &request);
            if result_tx
                .send(PhotoResult {
                    model: request.model,
                    image,
                })
                .is_err()
            {
                break;
            }
            wake();
        }
    });
    (request_tx, result_rx)
}

fn photo_agent() -> Result<ureq::Agent, String> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(8));
    #[cfg(any(windows, target_os = "macos"))]
    let agent = agent.tls_connector(std::sync::Arc::new(
        native_tls::TlsConnector::new().map_err(|err| err.to_string())?,
    ));
    Ok(agent.build())
}

fn load(
    agent: &Result<ureq::Agent, String>,
    cache: &Path,
    legacy: Option<&Path>,
    request: &PhotoRequest,
) -> Result<RgbaImage, String> {
    let stem = file_stem(&request.model);
    let destination = cache.join(format!("{stem}.png"));
    if request.index == 0 {
        for file in [
            Some(destination.clone()),
            legacy.map(|dir| dir.join(format!("{}.png", stem.trim_start_matches('_')))),
        ]
        .into_iter()
        .flatten()
        {
            if let Ok(file) = fs::File::open(file) {
                if let Ok(photo) = decode(file) {
                    return Ok(photo);
                }
            }
        }
    }
    if !request.allow_web {
        return Err("No cached photo".into());
    }
    let searches = [
        "monitor front view white background",
        "monitor front",
        "monitor product photo",
        "display front png",
    ];
    let search = format!(
        "{} {}",
        request.model,
        searches[request.index % searches.len()]
    );
    let response = agent
        .as_ref()
        .map_err(Clone::clone)?
        .get("https://tse1.mm.bing.net/th")
        .query("q", &search)
        .query("w", "600")
        .query("h", "450")
        .query("adlt", "strict")
        .call()
        .map_err(|err| err.to_string())?;
    let mut photo = decode(response.into_reader())?;
    remove_background(&mut photo);
    save(&photo, cache, &destination)?;
    Ok(photo)
}

fn decode(reader: impl Read) -> Result<RgbaImage, String> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| err.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Photo exceeds the download limit".into());
    }
    let mut decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|err| err.to_string())?
        .into_decoder()
        .map_err(|err| err.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(3_000);
    limits.max_image_height = Some(3_000);
    limits.max_alloc = Some(40 * 1024 * 1024);
    decoder.set_limits(limits).map_err(|err| err.to_string())?;
    let photo = DynamicImage::from_decoder(decoder).map_err(|err| err.to_string())?;
    Ok(photo.thumbnail(600, 450).into_rgba8())
}

fn save(photo: &RgbaImage, cache: &Path, destination: &Path) -> Result<(), String> {
    fs::create_dir_all(cache).map_err(|err| err.to_string())?;
    let mut temporary = tempfile::Builder::new()
        .suffix(OsStr::new(".png"))
        .tempfile_in(cache)
        .map_err(|err| err.to_string())?;
    photo
        .write_to(temporary.as_file_mut(), ImageFormat::Png)
        .map_err(|err| err.to_string())?;
    temporary
        .persist(destination)
        .map_err(|err| err.to_string())?;
    Ok(())
}

fn file_stem(model: &str) -> String {
    let clean: String = model
        .chars()
        .take(120)
        .map(|ch| {
            if ch.is_alphanumeric() || matches!(ch, ' ' | '_' | '-') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    format!("_{clean}").trim_end_matches(' ').to_owned()
}

fn remove_background(photo: &mut RgbaImage) {
    use std::collections::VecDeque;
    let (width, height) = photo.dimensions();
    if width == 0 || height == 0 || photo.pixels().any(|pixel| pixel[3] < 255) {
        return;
    }
    let white = |pixel: &image::Rgba<u8>| pixel.0[..3].iter().all(|&value| value >= 239);
    let border: Vec<_> = photo
        .enumerate_pixels()
        .filter(|&(x, y, _)| x == 0 || y == 0 || x + 1 == width || y + 1 == height)
        .collect();
    if border.iter().filter(|(_, _, pixel)| white(pixel)).count() * 5 < border.len() * 4 {
        return;
    }
    let mut queue: VecDeque<_> = border
        .into_iter()
        .filter_map(|(x, y, pixel)| white(pixel).then_some((x, y)))
        .collect();
    while let Some((x, y)) = queue.pop_front() {
        let pixel = photo.get_pixel_mut(x, y);
        if pixel[3] == 0 || !white(pixel) {
            continue;
        }
        pixel[3] = 0;
        if x > 0 {
            queue.push_back((x - 1, y));
        }
        if y > 0 {
            queue.push_back((x, y - 1));
        }
        if x + 1 < width {
            queue.push_back((x + 1, y));
        }
        if y + 1 < height {
            queue.push_back((x, y + 1));
        }
    }
}
