//! Captures d'écran du jeu : F12, `/capture` dans le chat, et les planches du banc d'essai des
//! compétences (`skill_bench`).
//!
//! Une capture demandée est copiée de l'image affichée vers un tampon, avec ou sans l'interface
//! (la copie sans interface est prise juste avant la passe egui). Le tampon est relu une fois
//! l'image envoyée, puis un fil à part écrit le PNG, pour ne pas retenir le jeu. Les planches
//! (plusieurs captures côte à côte) sont assemblées par le même fil, après leurs images.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};

/// Dossier des captures, sous le dossier des données du jeu
pub(crate) const CAPTURES_DIR: &str = "captures";

/// Une capture à prendre à la prochaine image
#[derive(Debug, Clone)]
pub(crate) struct CaptureRequest {
    pub path: PathBuf,
    /// Avec l'interface (HUD, chat, panneau du banc d'essai)
    pub with_ui: bool,
}

/// Une planche : les images `frames` (déjà demandées), recadrées au centre et mises côte à côte
#[derive(Debug, Clone)]
pub(crate) struct SheetRequest {
    pub frames: Vec<PathBuf>,
    pub out: PathBuf,
    pub columns: usize,
    /// Part de la largeur et de la hauteur gardée au centre de chaque image (1 : tout)
    pub crop: f32,
    /// Largeur d'une case de la planche, en pixels
    pub cell_width: u32,
}

/// Une animation GIF faite d'images déjà demandées, chacune montrée `delays[i]` centièmes de
/// seconde, réduites à `width` pixels de large
#[derive(Debug, Clone)]
pub(crate) struct GifRequest {
    pub frames: Vec<PathBuf>,
    pub delays: Vec<u16>,
    pub out: PathBuf,
    pub width: u32,
}

/// Une copie en cours : le tampon où l'image est copiée, et où l'écrire ensuite
pub(crate) struct PendingCapture {
    buffer: wgpu::Buffer,
    width: u32,
    height: u32,
    padded_row: u32,
    bgra: bool,
    path: PathBuf,
}

/// Travaux envoyés au fil des captures et pas encore finis
static PENDING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn send(job: Job) {
    PENDING.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if writer().lock().unwrap_or_else(|e| e.into_inner()).send(job).is_err() {
        PENDING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Attend que le fil des captures ait tout écrit (avant de quitter), au plus `timeout`
pub(crate) fn wait_idle(timeout: std::time::Duration) {
    let start = std::time::Instant::now();
    while PENDING.load(std::sync::atomic::Ordering::SeqCst) > 0 && start.elapsed() < timeout {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

enum Job {
    Frame { path: PathBuf, width: u32, height: u32, rgb: Vec<u8> },
    Sheet(SheetRequest),
    Gif(GifRequest),
}

/// Le fil d'écriture, lancé à la première capture
fn writer() -> &'static Mutex<Sender<Job>> {
    static WRITER: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();
    WRITER.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        std::thread::Builder::new()
            .name("captures".into())
            .spawn(move || {
                for job in rx {
                    let result = match job {
                        Job::Frame { path, width, height, rgb } => write_png(&path, width, height, &rgb).map(|_| path),
                        Job::Sheet(sheet) => write_sheet(&sheet).map(|_| sheet.out),
                        Job::Gif(gif) => write_gif(&gif).map(|_| gif.out),
                    };
                    match result {
                        Ok(path) => {
                            log::info!("Capture enregistrée : {}", path.display());
                            saved_list().lock().unwrap_or_else(|e| e.into_inner()).push(path);
                        }
                        Err(e) => log::warn!("Capture impossible : {e:#}"),
                    }
                    PENDING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                }
            })
            .expect("fil des captures");
        Mutex::new(tx)
    })
}

fn saved_list() -> &'static Mutex<Vec<PathBuf>> {
    static SAVED: OnceLock<Mutex<Vec<PathBuf>>> = OnceLock::new();
    SAVED.get_or_init(|| Mutex::new(Vec::new()))
}

/// Les fichiers écrits depuis l'appel précédent (pour les annoncer dans le chat)
pub(crate) fn take_saved() -> Vec<PathBuf> {
    std::mem::take(&mut *saved_list().lock().unwrap_or_else(|e| e.into_inner()))
}

/// Un chemin de capture libre : `captures/<nom>.png`, ou `captures/<nom>-2.png`…
pub(crate) fn path_for(name: &str) -> PathBuf {
    let dir = herocraft_common::paths::data_path(CAPTURES_DIR);
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    let first = dir.join(format!("{clean}.png"));
    if !first.exists() {
        return first;
    }
    (2..).map(|i| dir.join(format!("{clean}-{i}.png"))).find(|p| !p.exists()).unwrap_or(first)
}

/// Un nom daté pour une capture sans nom
pub(crate) fn timestamp_name() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format!("capture-{secs}")
}

/// Le format de la surface se relit-il en octets RGBA ou BGRA ?
pub(crate) fn readable(format: wgpu::TextureFormat) -> bool {
    matches!(
        format,
        wgpu::TextureFormat::Bgra8Unorm
            | wgpu::TextureFormat::Bgra8UnormSrgb
            | wgpu::TextureFormat::Rgba8Unorm
            | wgpu::TextureFormat::Rgba8UnormSrgb
    )
}

/// Copie l'image `texture` (la surface, qui doit permettre `COPY_SRC`) dans un tampon
pub(crate) fn encode(device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, texture: &wgpu::Texture, path: PathBuf) -> PendingCapture {
    let (width, height) = (texture.width(), texture.height());
    let padded_row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Capture"),
        size: (padded_row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded_row), rows_per_image: Some(height) },
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    let bgra = matches!(texture.format(), wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
    PendingCapture { buffer, width, height, padded_row, bgra, path }
}

/// Relit les copies (l'image doit avoir été envoyée au GPU) et confie leur écriture au fil
pub(crate) fn finish(device: &wgpu::Device, pending: Vec<PendingCapture>) {
    for p in &pending {
        p.buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    for p in pending {
        let Ok(data) = p.buffer.slice(..).get_mapped_range() else {
            log::warn!("Capture {} : tampon illisible", p.path.display());
            continue;
        };
        let mut rgb = Vec::with_capacity((p.width * p.height * 3) as usize);
        for row in 0..p.height {
            let start = (row * p.padded_row) as usize;
            for px in data[start..start + (p.width * 4) as usize].chunks_exact(4) {
                if p.bgra {
                    rgb.extend_from_slice(&[px[2], px[1], px[0]]);
                } else {
                    rgb.extend_from_slice(&px[..3]);
                }
            }
        }
        drop(data);
        p.buffer.unmap();
        let job = Job::Frame { path: p.path, width: p.width, height: p.height, rgb };
        send(job);
    }
}

/// Assemble une planche, une fois ses images écrites (le fil les traite dans l'ordre)
pub(crate) fn sheet(request: SheetRequest) {
    send(Job::Sheet(request));
}

/// Assemble une animation GIF, une fois ses images écrites
pub(crate) fn gif(request: GifRequest) {
    send(Job::Gif(request));
}

fn write_gif(request: &GifRequest) -> anyhow::Result<()> {
    anyhow::ensure!(!request.frames.is_empty(), "animation vide");
    if let Some(dir) = request.out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut encoder: Option<gif::Encoder<std::io::BufWriter<std::fs::File>>> = None;
    for (i, path) in request.frames.iter().enumerate() {
        let (w, h, rgb) = read_png(path)?;
        let (cw, ch, small) = cell(w, h, &rgb, 1.0, request.width);
        let encoder = match encoder.as_mut() {
            Some(e) => e,
            None => {
                let file = std::io::BufWriter::new(std::fs::File::create(&request.out)?);
                let mut e = gif::Encoder::new(file, cw as u16, ch as u16, &[])?;
                e.set_repeat(gif::Repeat::Infinite)?;
                encoder.insert(e)
            }
        };
        let mut frame = gif::Frame::from_rgb_speed(cw as u16, ch as u16, &small, 10);
        frame.delay = request.delays.get(i).copied().unwrap_or(4);
        encoder.write_frame(&frame)?;
    }
    Ok(())
}

fn write_png(path: &Path, width: u32, height: u32, rgb: &[u8]) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = std::fs::File::create(path)?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(rgb)?;
    Ok(())
}

/// Lit un PNG RGB ou RGBA 8 bits
fn read_png(path: &Path) -> anyhow::Result<(u32, u32, Vec<u8>)> {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path)?));
    let mut reader = decoder.read_info()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf)?;
    let channels = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        other => anyhow::bail!("{} : format {other:?} non pris en charge", path.display()),
    };
    let rgb = buf[..info.buffer_size()].chunks_exact(channels).flat_map(|p| [p[0], p[1], p[2]]).collect();
    Ok((info.width, info.height, rgb))
}

/// Une image recadrée au centre (`crop`) puis réduite à `cell_width` de large (moyenne des pixels)
fn cell(width: u32, height: u32, rgb: &[u8], crop: f32, cell_width: u32) -> (u32, u32, Vec<u8>) {
    let crop = crop.clamp(0.1, 1.0);
    let (cw, ch) = (((width as f32) * crop) as u32, ((height as f32) * crop) as u32);
    let (x0, y0) = ((width - cw) / 2, (height - ch) / 2);
    let out_w = cell_width.min(cw).max(1);
    let out_h = ((ch as f32) * out_w as f32 / cw as f32).round().max(1.0) as u32;
    let mut out = vec![0u8; (out_w * out_h * 3) as usize];
    for y in 0..out_h {
        let (sy0, sy1) = (y0 + y * ch / out_h, (y0 + (y + 1) * ch / out_h).max(y0 + y * ch / out_h + 1));
        for x in 0..out_w {
            let (sx0, sx1) = (x0 + x * cw / out_w, (x0 + (x + 1) * cw / out_w).max(x0 + x * cw / out_w + 1));
            let mut sum = [0u32; 3];
            for sy in sy0..sy1.min(height) {
                for sx in sx0..sx1.min(width) {
                    let i = ((sy * width + sx) * 3) as usize;
                    for c in 0..3 {
                        sum[c] += rgb[i + c] as u32;
                    }
                }
            }
            let n = ((sy1.min(height) - sy0) * (sx1.min(width) - sx0)).max(1);
            let o = ((y * out_w + x) * 3) as usize;
            for c in 0..3 {
                out[o + c] = (sum[c] / n) as u8;
            }
        }
    }
    (out_w, out_h, out)
}

fn write_sheet(sheet: &SheetRequest) -> anyhow::Result<()> {
    anyhow::ensure!(!sheet.frames.is_empty(), "planche vide");
    let cells: Vec<(u32, u32, Vec<u8>)> = sheet
        .frames
        .iter()
        .map(|f| read_png(f).map(|(w, h, rgb)| cell(w, h, &rgb, sheet.crop, sheet.cell_width)))
        .collect::<anyhow::Result<_>>()?;
    let columns = sheet.columns.clamp(1, cells.len());
    let rows = cells.len().div_ceil(columns);
    let (cw, ch) = (cells[0].0, cells[0].1);
    const GAP: u32 = 4;
    let width = columns as u32 * cw + (columns as u32 + 1) * GAP;
    let height = rows as u32 * ch + (rows as u32 + 1) * GAP;
    let mut out = vec![18u8; (width * height * 3) as usize];
    for (i, (w, h, rgb)) in cells.iter().enumerate() {
        let (cx, cy) = ((i % columns) as u32, (i / columns) as u32);
        let (ox, oy) = (GAP + cx * (cw + GAP), GAP + cy * (ch + GAP));
        for y in 0..(*h).min(ch) {
            let src = (y * w * 3) as usize;
            let dst = (((oy + y) * width + ox) * 3) as usize;
            let n = ((*w).min(cw) * 3) as usize;
            out[dst..dst + n].copy_from_slice(&rgb[src..src + n]);
        }
    }
    write_png(&sheet.out, width, height, &out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_keeps_the_centre_and_shrinks_it() {
        // 4 × 2, moitié gauche noire, moitié droite blanche
        let rgb: Vec<u8> = (0..8).flat_map(|i| if i % 4 < 2 { [0, 0, 0] } else { [255, 255, 255] }).collect();
        let (w, h, out) = cell(4, 2, &rgb, 1.0, 2);
        assert_eq!((w, h), (2, 1));
        assert_eq!(&out, &[0, 0, 0, 255, 255, 255]);
        let (w, _, out) = cell(4, 2, &rgb, 0.5, 8);
        assert_eq!(w, 2);
        assert_eq!(&out[..6], &[0, 0, 0, 255, 255, 255]);
    }

    #[test]
    fn a_gif_keeps_every_frame_and_its_delay() {
        let dir = std::env::temp_dir().join(format!("herocraft-gif-{}", std::process::id()));
        let frames: Vec<PathBuf> = (0..3).map(|i| dir.join(format!("f{i}.png"))).collect();
        for (i, f) in frames.iter().enumerate() {
            write_png(f, 8, 4, &[(i * 100) as u8; 8 * 4 * 3]).unwrap();
        }
        let out = dir.join("anim.gif");
        write_gif(&GifRequest { frames, delays: vec![3, 12, 3], out: out.clone(), width: 8 }).unwrap();
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(std::fs::File::open(&out).unwrap()).unwrap();
        let mut delays = Vec::new();
        while let Some(frame) = decoder.read_next_frame().unwrap() {
            delays.push(frame.delay);
        }
        assert_eq!(delays, vec![3, 12, 3]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_sheet_puts_its_frames_side_by_side() {
        let dir = std::env::temp_dir().join(format!("herocraft-planche-{}", std::process::id()));
        let frames: Vec<PathBuf> = (0..3).map(|i| dir.join(format!("f{i}.png"))).collect();
        for (i, f) in frames.iter().enumerate() {
            write_png(f, 8, 4, &[(i * 100) as u8; 8 * 4 * 3]).unwrap();
        }
        let out = dir.join("planche.png");
        write_sheet(&SheetRequest { frames, out: out.clone(), columns: 2, crop: 1.0, cell_width: 8 }).unwrap();
        let (w, h, rgb) = read_png(&out).unwrap();
        assert_eq!((w, h), (2 * 8 + 3 * 4, 2 * 4 + 3 * 4));
        // Troisième image, en bas à gauche
        let i = (((4 + 4 + 4) * w + 4) * 3) as usize;
        assert_eq!(rgb[i], 200);
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Capture automatique de la scène du menu, pour le suivi de ressemblance
/// (`tools/similarite`) : `--capture-menu chemin.png [--capture-apres secondes]` prend une
/// capture sans interface après ce délai (8 s par défaut), puis quitte le jeu.
pub(crate) mod menu_auto {
    use std::path::PathBuf;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU8, Ordering};
    use std::time::{Duration, Instant};

    fn arg(name: &str) -> Option<String> {
        let args: Vec<String> = std::env::args().collect();
        args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
    }

    fn settings() -> &'static Option<(PathBuf, Duration)> {
        static S: OnceLock<Option<(PathBuf, Duration)>> = OnceLock::new();
        S.get_or_init(|| {
            let path = PathBuf::from(arg("--capture-menu")?);
            let secs = arg("--capture-apres").and_then(|s| s.parse::<f32>().ok()).unwrap_or(8.0);
            Some((path, Duration::from_secs_f32(secs.max(0.5))))
        })
    }

    /// 0 : en attente, 1 : capture demandée, 2+ : images écoulées depuis
    static STATE: AtomicU8 = AtomicU8::new(0);

    /// À appeler à chaque image du menu : la capture à demander maintenant, s'il y en a une
    pub(crate) fn due() -> Option<PathBuf> {
        static START: OnceLock<Instant> = OnceLock::new();
        let (path, delay) = settings().as_ref()?;
        let start = *START.get_or_init(Instant::now);
        if STATE.load(Ordering::SeqCst) == 0 && start.elapsed() >= *delay {
            STATE.store(1, Ordering::SeqCst);
            return Some(path.clone());
        }
        None
    }

    /// Vrai quelques images après la capture : le jeu peut quitter
    pub(crate) fn should_exit() -> bool {
        let s = STATE.load(Ordering::SeqCst);
        if s == 0 {
            return false;
        }
        if s < 10 {
            STATE.store(s + 1, Ordering::SeqCst);
            return false;
        }
        true
    }
}
