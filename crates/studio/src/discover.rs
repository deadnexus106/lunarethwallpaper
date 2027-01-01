// Native licensed collection and publisher landing pages. No provider scripts run in Studio.
use eframe::egui::{self, Align, Layout, Rect, RichText, ScrollArea, TextEdit, Ui, pos2};

use crate::{Studio, open_url, style};
use lunareth_shared::{Command, Kind, PerformanceProfile, Wallpaper};
use std::{collections::HashMap, path::PathBuf, sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering}, mpsc}, thread};

struct NativeListing {
    title: &'static str,
    category: &'static str,
    creator: &'static str,
    license: &'static str,
    license_url: &'static str,
    source: &'static str,
    url: &'static str,
    filename: &'static str,
    size: u64,
    sha1: &'static str,
    width: u32,
    height: u32,
}

const NATIVE: &[NativeListing] = &[
    NativeListing {
        title: "Moonlit Clouds", category: "Space / Nature", creator: "Johann Mynhardt",
        license: "CC BY 3.0", license_url: "https://creativecommons.org/licenses/by/3.0/",
        source: "https://commons.wikimedia.org/wiki/File:Clouds_over_full_moon_at_night_(Free_HD_stock_video).webm",
        url: "https://upload.wikimedia.org/wikipedia/commons/2/29/Clouds_over_full_moon_at_night_(Free_HD_stock_video).webm",
        filename: "Moonlit Clouds.webm", size: 1564461, sha1: "6bfc959f033d028a66891d5b8507c84966cde27e",
        width: 1280, height: 720,
    },
    NativeListing {
        title: "Earth Rotation", category: "Space", creator: "NASA / GSFC",
        license: "Public domain (US)", license_url: "https://www.nasa.gov/nasa-brand-center/images-and-media/",
        source: "https://commons.wikimedia.org/wiki/File:DSCOVR_EPIC_Earth_Rotation.webm",
        url: "https://upload.wikimedia.org/wikipedia/commons/9/94/DSCOVR_EPIC_Earth_Rotation.webm",
        filename: "Earth Rotation.webm", size: 6272734, sha1: "1ad8f3afa5077defa1faee41e66dfe1c77478a66",
        width: 1080, height: 1080,
    },
    NativeListing {
        title: "Flight over Clouds", category: "Nature / Landscape", creator: "L. Shyamal",
        license: "CC0", license_url: "https://creativecommons.org/publicdomain/zero/1.0/",
        source: "https://commons.wikimedia.org/wiki/File:Flight_over_clouds.webm",
        url: "https://upload.wikimedia.org/wikipedia/commons/2/2d/Flight_over_clouds.webm",
        filename: "Flight over Clouds.webm", size: 6232161, sha1: "1842a7d21ee5e8f26d7bc75a61bf620c67a136dd",
        width: 1080, height: 1920,
    },
    NativeListing {
        title: "Misty River", category: "Nature / Landscape", creator: "Digitura",
        license: "CC0", license_url: "https://creativecommons.org/publicdomain/zero/1.0/",
        source: "https://commons.wikimedia.org/wiki/File:Misty_river_47_seconds.webm",
        url: "https://upload.wikimedia.org/wikipedia/commons/9/9e/Misty_river_47_seconds.webm",
        filename: "Misty River.webm", size: 62533497, sha1: "a79dc0c67931fbd8589ec394f21ad65d14d83a20",
        width: 1920, height: 1080,
    },
    NativeListing {
        title: "Earth Flyover", category: "Space / Landscape", creator: "NASA / Nick Hague",
        license: "Public domain (US)", license_url: "https://www.nasa.gov/nasa-brand-center/images-and-media/",
        source: "https://commons.wikimedia.org/wiki/File:Time-lapse_Earth_Flyover_from_NASA_Astronaut_in_Space.webm",
        url: "https://upload.wikimedia.org/wikipedia/commons/2/24/Time-lapse_Earth_Flyover_from_NASA_Astronaut_in_Space.webm",
        filename: "Earth Flyover.webm", size: 12499995, sha1: "afbe301c42f3cce2f97c5b64080dec415d5eb140",
        width: 1920, height: 1080,
    },
    NativeListing {
        title: "Mountain Sunrise", category: "Nature / Landscape", creator: "Shenandoah NPS / N. Lewis",
        license: "CC BY 2.0", license_url: "https://creativecommons.org/licenses/by/2.0/",
        source: "https://commons.wikimedia.org/wiki/File:Sunrise_Timelapse_(30174294051).webm",
        url: "https://upload.wikimedia.org/wikipedia/commons/f/f1/Sunrise_Timelapse_(30174294051).webm",
        filename: "Mountain Sunrise.webm", size: 7046837, sha1: "3d9bfd2f8720774be3b4da75e52cfd7b4ac0cabd",
        width: 1920, height: 1080,
    },
    NativeListing {
        title: "Golden Sunset", category: "Nature / Landscape", creator: "John Fowler",
        license: "CC BY 2.0", license_url: "https://creativecommons.org/licenses/by/2.0/",
        source: "https://commons.wikimedia.org/wiki/File:Sunset_6-18-2017_1080p.webm",
        url: "https://upload.wikimedia.org/wikipedia/commons/e/ef/Sunset_6-18-2017_1080p.webm",
        filename: "Golden Sunset.webm", size: 5571541, sha1: "9cd101ec6b0bee54d890bc15e98815f82095b4ad",
        width: 1920, height: 1080,
    },
    NativeListing {
        title: "Clouds over Mount Wilson", category: "Nature / Landscape", creator: "Tom Hawkins",
        license: "CC BY-SA 3.0", license_url: "https://creativecommons.org/licenses/by-sa/3.0/",
        source: "https://commons.wikimedia.org/wiki/File:Angeles_National_Forest_from_Mount_Wilson.webm",
        url: "https://upload.wikimedia.org/wikipedia/commons/2/20/Angeles_National_Forest_from_Mount_Wilson.webm",
        filename: "Clouds over Mount Wilson.webm", size: 3668183, sha1: "d85c36f89249878dd9b4611078b399b4c825351d",
        width: 1280, height: 720,
    },
    NativeListing {
        title: "Sunset in 4K", category: "Nature / Landscape", creator: "Cayobo",
        license: "CC BY 2.0", license_url: "https://creativecommons.org/licenses/by/2.0/",
        source: "https://commons.wikimedia.org/wiki/File:Gopro_Sunset.webm",
        url: "https://upload.wikimedia.org/wikipedia/commons/7/71/Gopro_Sunset.webm",
        filename: "Sunset in 4K.webm", size: 49561424, sha1: "8fdeda084f943cfe0a302be98d1d03aa267664cb",
        width: 3840, height: 2160,
    },
    NativeListing {
        title: "Starfield Timelapse", category: "Space / Nature", creator: "Martin Bernardi",
        license: "CC BY-SA 4.0", license_url: "https://creativecommons.org/licenses/by-sa/4.0/",
        source: "https://commons.wikimedia.org/wiki/File:Astrophotography_Timelapse.webm",
        url: "https://upload.wikimedia.org/wikipedia/commons/0/05/Astrophotography_Timelapse.webm",
        filename: "Starfield Timelapse.webm", size: 55269674, sha1: "78b0c0d5712c8b3d9f21083a63e810d83ecce0d0",
        width: 1920, height: 1284,
    },
];

struct DownloadJob {
    index: usize,
    received: mpsc::Receiver<Result<PathBuf, String>>,
    bytes: Arc<AtomicU64>,
    cancelled: Arc<AtomicBool>,
}

#[derive(Default)]
pub(super) struct Gallery {
    thumbnails: HashMap<usize, Option<egui::TextureHandle>>,
    previews: HashMap<usize, Option<tempfile::TempPath>>,
    thumbnail_job: Option<PreloadJob<egui::ColorImage>>,
    preview_job: Option<PreloadJob<tempfile::TempPath>>,
    job: Option<DownloadJob>,
    error: Option<(usize, String)>,
}

struct PreloadJob<T> {
    index: usize,
    received: mpsc::Receiver<anyhow::Result<T>>,
}

fn poll_preload<T>(job: &mut Option<PreloadJob<T>>) -> Option<(usize, Option<T>)> {
    let value = match job.as_ref()?.received.try_recv() {
        Ok(result) => result.ok(),
        Err(mpsc::TryRecvError::Disconnected) => None,
        Err(mpsc::TryRecvError::Empty) => return None,
    };
    Some((job.take()?.index, value))
}

fn decode_thumbnail(bytes: Vec<u8>) -> anyhow::Result<egui::ColorImage> {
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(8 * 1024 * 1024);
    reader.limits(limits);
    let rgba = reader.decode()?.thumbnail(330, 330).to_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
}

impl Gallery {
    fn poll_preloads(&mut self, ctx: &egui::Context) {
        if let Some((index, image)) = poll_preload(&mut self.thumbnail_job) {
            self.thumbnails.insert(index, image.map(|image| ctx.load_texture(
                format!("discover-thumb-{index}"), image, egui::TextureOptions::LINEAR,
            )));
        }
        if let Some((index, file)) = poll_preload(&mut self.preview_job) {
            self.previews.insert(index, file);
        }
    }

    fn preload(&mut self, index: usize, motion: bool, ctx: &egui::Context) {
        let item = &NATIVE[index];
        if !self.thumbnails.contains_key(&index) && self.thumbnail_job.is_none() {
            let (tx, received) = mpsc::channel();
            let ctx = ctx.clone();
            self.thumbnail_job = Some(PreloadJob { index, received });
            thread::spawn(move || {
                let _ = tx.send(lunareth_shared::gallery::thumbnail(item.url).and_then(decode_thumbnail));
                ctx.request_repaint();
            });
        }
        if motion && !self.previews.contains_key(&index) && self.preview_job.is_none() {
            let (tx, received) = mpsc::channel();
            let ctx = ctx.clone();
            self.preview_job = Some(PreloadJob { index, received });
            thread::spawn(move || {
                let _ = tx.send(lunareth_shared::gallery::preview(item.url));
                ctx.request_repaint();
            });
        }
    }
}

impl Studio {
    fn begin_gallery(&mut self, index: usize, ctx: &egui::Context) {
        if self.gallery.job.is_some() { return; }
        let item = &NATIVE[index];
        self.gallery.error = None;
        let (tx, received) = mpsc::channel();
        let bytes = Arc::new(AtomicU64::new(0));
        let cancelled = Arc::new(AtomicBool::new(false));
        let progress = bytes.clone();
        let cancellation = cancelled.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = lunareth_shared::gallery::download(item.url, item.filename, item.size, item.sha1, |done| {
                anyhow::ensure!(!cancellation.load(Ordering::Relaxed), "Download cancelled");
                progress.store(done, Ordering::Relaxed);
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                Ok(())
            }).map_err(|error| format!("{error:#}"));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.gallery.job = Some(DownloadJob { index, received, bytes, cancelled });
    }

    pub(super) fn poll_gallery(&mut self) {
        let result = match self.gallery.job.as_ref().map(|job| job.received.try_recv()) {
            Some(Ok(value)) => value,
            Some(Err(mpsc::TryRecvError::Disconnected)) => Err("Download worker stopped".into()),
            _ => return,
        };
        let job = self.gallery.job.take().unwrap();
        if job.cancelled.load(Ordering::Relaxed) { return; }
        match result {
            Ok(path) => {
                if self.connected && !self.importing {
                    if !self.snapshot.config.library.iter().any(|item| item.path.as_ref() == Some(&path)) {
                        self.command(Command::Import(vec![path]));
                    }
                } else {
                    self.gallery.error = Some((job.index, "Video saved. Reconnect to the daemon and click Add to library again.".into()));
                }
            }
            Err(message) => self.gallery.error = Some((job.index, message)),
        }
    }

    fn native_card(&mut self, ui: &mut Ui, index: usize) {
        let item = &NATIVE[index];
        let added = self.snapshot.config.library.iter().any(|wall| {
            wall.path.as_ref().and_then(|p| p.parent()).and_then(|p| p.file_name()).is_some_and(|name| name == "discover-media")
                && wall.path.as_ref().and_then(|p| p.file_name()).is_some_and(|name| name == item.filename)
        });
        egui::Frame::new()
            .fill(egui::Color32::from_rgb(31, 34, 40))
            .stroke(egui::Stroke::new(1.0, style::EDGE)).corner_radius(6).inner_margin(12)
            .show(ui, |ui| {
                ui.set_min_width((ui.available_width() - 2.0).max(0.0));
                ui.vertical(|ui| {
                    let width = ui.available_width().max(110.0);
                    let (area, hover) = ui.allocate_exact_size(egui::vec2(width, (width * 9.0 / 16.0).max(80.0)), egui::Sense::hover());
                    ui.painter().rect_filled(area, egui::CornerRadius::same(6), egui::Color32::from_rgb(16, 18, 22));
                    let motion = self.snapshot.config.performance != PerformanceProfile::Eco;
                    if ui.is_rect_visible(area) {
                        self.gallery.preload(index, motion, ui.ctx());
                        let thumbnail = self.gallery.thumbnails.get(&index).and_then(Option::as_ref);
                        if let Some(texture) = thumbnail {
                            let size = texture.size_vec2();
                            let scale = (area.width() / size.x).min(area.height() / size.y);
                            let fitted = Rect::from_center_size(area.center(), size * scale);
                            egui::Image::from_texture(texture).corner_radius(6).paint_at(ui, fitted);
                        }
                        let animated = motion && hover.hovered() &&
                            self.gallery.previews.get(&index).and_then(Option::as_ref).is_some_and(|path| {
                                let wallpaper = Wallpaper {
                                    id: format!("discover-preview-{index}"), title: item.title.into(), kind: Kind::Webm,
                                    path: Some(path.to_path_buf()), favorite: false, width: item.width, height: item.height,
                                    fps: None, thumbnail: None,
                                };
                                self.live.as_mut().is_some_and(|preview| preview.paint(ui, area, egui::CornerRadius::same(6), &wallpaper, &self.snapshot))
                            });
                        if !animated && thumbnail.is_none() {
                            let failed = self.gallery.thumbnails.contains_key(&index)
                                && (!motion || self.gallery.previews.contains_key(&index));
                            ui.painter().text(area.center(), egui::Align2::CENTER_CENTER,
                                if motion && self.gallery.previews.get(&index).is_some_and(Option::is_some) {
                                    "Hover to play"
                                } else if failed { "Preview unavailable" } else { "Loading preview…" },
                                egui::FontId::proportional(12.0), style::MUTED);
                        }
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(item.title).size(16.0).strong());
                        ui.label(RichText::new(format!("{} × {} · {:.1} MiB", item.width, item.height, item.size as f64 / 1_048_576.0)).size(12.0).color(style::MUTED));
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(item.creator).color(style::MUTED).size(12.0));
                            if ui.link(item.license).clicked() { let _ = open_url(item.license_url); }
                            if ui.link("Source").clicked() { let _ = open_url(item.source); }
                        });
                        let busy = self.gallery.job.is_some();
                        if ui.add_enabled(!busy && !added && self.connected && !self.importing, egui::Button::new(if added { "In library" } else { "Add to library" })).clicked() {
                            self.begin_gallery(index, ui.ctx());
                        }
                    });
                });
                if let Some(job) = &self.gallery.job && job.index == index {
                    let progress = job.bytes.load(Ordering::Relaxed) as f32 / item.size as f32;
                    ui.horizontal(|ui| {
                        ui.add(egui::ProgressBar::new(progress.clamp(0.0, 1.0)).show_percentage().desired_width((ui.available_width() - 90.0).max(60.0)));
                        if ui.button("Cancel").clicked() { job.cancelled.store(true, Ordering::Relaxed); }
                    });
                    ui.label(RichText::new("Fetching and verifying video…").color(style::MUTED));
                }
                if let Some((failed, message)) = &self.gallery.error && *failed == index {
                    ui.label(RichText::new(message).color(style::DANGER));
                }
            });
        ui.add_space(4.0);
    }
}


const SOURCES: [(&str, &str); 5] = [
    ("All sources", ""),
    ("MoeWalls", "https://moewalls.com/"),
    ("MyLiveWallpapers", "https://mylivewallpapers.com/"),
    ("WallpaperWaifu", "https://wallpaperwaifu.com/"),
    ("Wikimedia Commons", "https://commons.wikimedia.org/"),
];

const CATEGORIES: [&str; 8] = ["All categories", "Nature", "Landscape", "Minimal", "Space", "City", "Fantasy", "Pixel art"];

struct Listing {
    title: &'static str,
    source: usize,
    category: &'static str,
    resolution: &'static str,
    url: &'static str,
}

const LISTINGS: &[Listing] = &[
    Listing { title: "Forest Pines", source: 1, category: "Nature", resolution: "3840 × 2160", url: "https://moewalls.com/landscape/forest-pines-live-wallpaper/" },
    Listing { title: "Forest Village", source: 1, category: "Landscape", resolution: "3440 × 1440", url: "https://moewalls.com/landscape/forest-village-live-wallpaper/" },
    Listing { title: "Autumn Forest", source: 1, category: "Nature", resolution: "2560 × 1440", url: "https://moewalls.com/landscape/autumn-forest-2-live-wallpaper/" },
    Listing { title: "Flat Forest", source: 1, category: "Minimal", resolution: "1920 × 1080", url: "https://moewalls.com/landscape/flat-forest-live-wallpaper/" },
    Listing { title: "Stardust Galaxy Pixel", source: 1, category: "Space / Pixel art", resolution: "1920 × 1080", url: "https://moewalls.com/pixel-art/stardust-galaxy-pixel-live-wallpaper/" },
    Listing { title: "Astronaut Cat", source: 1, category: "Space", resolution: "1920 × 1080", url: "https://moewalls.com/sci-fi/astronaut-cat-live-wallpaper/" },
    Listing { title: "Cosmic Fragments", source: 1, category: "Space", resolution: "1920 × 1080", url: "https://moewalls.com/sci-fi/cosmic-fragments-live-wallpaper/" },
    Listing { title: "Nature", source: 2, category: "Nature", resolution: "1080p / 4K", url: "https://mylivewallpapers.com/nature/nature-live-wallpaper/" },
    Listing { title: "City Rain", source: 2, category: "City", resolution: "1920 × 1080", url: "https://mylivewallpapers.com/city/city-rain-animated-wallpaper-2/" },
    Listing { title: "Cute City", source: 2, category: "City", resolution: "1080p / 4K", url: "https://mylivewallpapers.com/city/cute-city-live-wallpaper/" },
    Listing { title: "Cyberpunk Rain City", source: 2, category: "City", resolution: "1920 × 1080", url: "https://mylivewallpapers.com/sci-fi/cyberpunk-rain-city-live-wallpaper/" },
    Listing { title: "Dreaming Islands", source: 3, category: "Landscape", resolution: "1920 × 1080", url: "https://wallpaperwaifu.com/landscape/dreaming-islands-live-wallpaper-1427/" },
    Listing { title: "Stream in the Forest", source: 3, category: "Nature", resolution: "1920 × 1080", url: "https://wallpaperwaifu.com/landscape/stream-in-the-forest-live-wallpaper-552/" },
    Listing { title: "Puddle in the Forest", source: 3, category: "Nature", resolution: "3840 × 2160", url: "https://wallpaperwaifu.com/landscape/puddle-in-the-forest-live-wallpaper-2083/" },
    Listing { title: "Glowing Woods", source: 3, category: "Fantasy", resolution: "3840 × 2160", url: "https://wallpaperwaifu.com/landscape/glowing-woods-live-wallpaper-2163/" },
    Listing { title: "Lone Tree Reflection Lake", source: 3, category: "Nature", resolution: "1920 × 1080", url: "https://wallpaperwaifu.com/landscape/lone-tree-reflection-lake-live-wallpaper-1794/" },
    Listing { title: "Sunset at the Ocean", source: 3, category: "Landscape", resolution: "1920 × 1080", url: "https://wallpaperwaifu.com/landscape/sunset-at-the-ocean-live-wallpaper-1495/" },
];

impl Studio {
    pub(super) fn discover(&mut self, ui: &mut Ui, bounds: Rect) {
        self.gallery.poll_preloads(ui.ctx());
        let area = Rect::from_min_max(pos2(bounds.left(), bounds.top() + 64.0), bounds.max);
        let mut body = style::child(ui, area, "discover-list");
        body.set_min_width(area.width());
        body.horizontal(|ui| {
            let search = ui.add_sized(
                [(ui.available_width() - 170.0).clamp(140.0, 360.0), 34.0],
                TextEdit::singleline(&mut self.discover_search).hint_text("Search wallpapers…"),
            );
            if self.focus_search {
                search.request_focus();
                self.focus_search = false;
            }
            egui::ComboBox::from_id_salt("discover-source")
                .selected_text(SOURCES[self.discover_source].0)
                .show_ui(ui, |ui| {
                    for (index, (name, _)) in SOURCES.iter().enumerate() {
                        ui.selectable_value(&mut self.discover_source, index, *name);
                    }
                });
        });
        body.horizontal_wrapped(|ui| {
            for (index, category) in CATEGORIES.iter().enumerate() {
                if ui.selectable_label(self.discover_category == index, *category).clicked() {
                    self.discover_category = index;
                }
            }
        });
        body.horizontal_wrapped(|ui| {
            if ui.add_enabled(!self.importing && self.connected, egui::Button::new("Import local video")).clicked() {
                self.pick(false);
            }
            for &(name, url) in &SOURCES[1..] {
                if ui.link(name).clicked() && let Err(error) = open_url(url) {
                    self.external_error(error.to_string());
                }
            }
        });
        body.label(RichText::new("Previews load automatically as you browse. Hover to animate; add to download the original. Eco mode shows stills only.").color(style::MUTED).size(12.0));
        body.separator();
        let query = self.discover_search.trim().to_lowercase();
        let matches: Vec<_> = LISTINGS.iter().filter(|entry| {
            (self.discover_source == 0 || self.discover_source == entry.source)
                && (self.discover_category == 0 || entry.category.contains(CATEGORIES[self.discover_category]))
                && format!("{} {} {} {}", entry.title, entry.category, entry.resolution, SOURCES[entry.source].0)
                    .to_lowercase().contains(&query)
        }).collect();
        let native: Vec<usize> = NATIVE.iter().enumerate().filter(|(_, item)| {
            (self.discover_source == 0 || self.discover_source == 4)
                && (self.discover_category == 0 || item.category.contains(CATEGORIES[self.discover_category]))
                && format!("{} {} {} Wikimedia Commons", item.title, item.category, item.creator).to_lowercase().contains(&query)
        }).map(|(i, _)| i).collect();
        body.label(RichText::new(format!("{} wallpapers · {} available in-app", matches.len() + native.len(), native.len())).color(style::MUTED).size(12.0));
        ScrollArea::vertical().auto_shrink([false; 2]).show(&mut body, |ui| {
            if matches.is_empty() && native.is_empty() {
                ui.label("No matching wallpapers.");
                if ui.button("Clear filters").clicked() {
                    self.discover_source = 0;
                    self.discover_category = 0;
                    self.discover_search.clear();
                }
            }
            if !native.is_empty() {
                ui.label(RichText::new("Available in Lunareth").strong());
                if (self.gallery.thumbnails.values().any(Option::is_none)
                    || self.gallery.previews.values().any(Option::is_none))
                    && ui.small_button("Retry unavailable previews").clicked() {
                    self.gallery.thumbnails.retain(|_, value| value.is_some());
                    self.gallery.previews.retain(|_, value| value.is_some());
                }
                let columns = ((ui.available_width() / 255.0).floor() as usize).clamp(1, 4);
                for row in native.chunks(columns) {
                    ui.columns(columns, |cols| {
                        for (&index, col) in row.iter().zip(cols.iter_mut()) {
                            col.push_id(index, |ui| self.native_card(ui, index));
                        }
                    });
                }
            }
            if !matches.is_empty() { ui.label(RichText::new("More from publishers").strong()); }
            for entry in matches {
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(31, 34, 40))
                    .stroke(egui::Stroke::new(1.0, style::EDGE))
                    .corner_radius(6)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.set_min_width((ui.available_width() - 2.0).max(0.0));
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new(entry.title).size(15.0).strong());
                                ui.label(RichText::new(format!("{}  ·  {}  ·  {}", SOURCES[entry.source].0, entry.category, entry.resolution)).size(12.0).color(style::MUTED));
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Open publisher ↗").clicked() && let Err(error) = open_url(entry.url) {
                                    self.external_error(error.to_string());
                                }
                            });
                        });
                    });
                ui.add_space(4.0);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preload_worker_results_are_consumed_once() {
        let (tx, received) = mpsc::channel();
        let mut job = Some(PreloadJob { index: 7, received });
        assert!(poll_preload(&mut job).is_none());
        tx.send(Ok(42)).unwrap();
        assert_eq!(poll_preload(&mut job), Some((7, Some(42))));
        assert!(job.is_none());
        let (tx, received) = mpsc::channel::<anyhow::Result<u8>>();
        let mut job = Some(PreloadJob { index: 3, received });
        drop(tx);
        assert_eq!(poll_preload(&mut job), Some((3, None)));
    }

    #[test]
    fn native_catalog_has_pinned_licensed_media() {
        assert!(NATIVE.len() >= 10);
        let mut filenames = std::collections::HashSet::new();
        for item in NATIVE {
            assert!(item.url.starts_with("https://upload.wikimedia.org/wikipedia/commons/"));
            assert!(item.source.starts_with("https://commons.wikimedia.org/wiki/File:"));
            assert!(item.url.ends_with(".webm") && item.filename.ends_with(".webm"));
            assert!(item.size > 0 && item.size <= 80 * 1024 * 1024);
            assert!(item.sha1.len() == 40 && item.sha1.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(filenames.insert(item.filename));
            assert!(!item.creator.is_empty() && !item.license.is_empty());
        }
    }

    #[test]
    fn catalog_has_unique_secure_publisher_links() {
        let mut seen = std::collections::HashSet::new();
        for item in LISTINGS {
            assert!(item.source > 0 && item.source < SOURCES.len());
            assert!(item.url.starts_with(SOURCES[item.source].1));
            assert!(seen.insert(item.url));
        }
    }
}
