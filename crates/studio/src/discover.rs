// Native licensed collection and publisher landing pages. No provider scripts run in Studio.
use eframe::egui::{self, Align, Layout, Rect, RichText, ScrollArea, TextEdit, Ui, pos2};

use crate::{Studio, open_url, style};
use lunareth_shared::{Command, Kind, Wallpaper};
use std::{path::PathBuf, sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering}, mpsc}, thread};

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
];

struct DownloadJob {
    index: usize,
    add: bool,
    received: mpsc::Receiver<Result<PathBuf, String>>,
    bytes: Arc<AtomicU64>,
    cancelled: Arc<AtomicBool>,
}

#[derive(Default)]
pub(super) struct Gallery {
    selected: Option<usize>,
    ready: Option<(usize, PathBuf)>,
    job: Option<DownloadJob>,
    error: Option<(usize, String)>,
}

impl Studio {
    fn begin_gallery(&mut self, index: usize, add: bool, ctx: &egui::Context) {
        if self.gallery.job.is_some() { return; }
        let item = &NATIVE[index];
        self.gallery.selected = Some(index);
        self.gallery.error = None;
        self.gallery.ready = None;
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
        self.gallery.job = Some(DownloadJob { index, add, received, bytes, cancelled });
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
                self.gallery.ready = Some((job.index, path.clone()));
                if job.add {
                    if self.connected && !self.importing {
                        if !self.snapshot.config.library.iter().any(|item| item.path.as_ref() == Some(&path)) {
                            self.command(Command::Import(vec![path]));
                        }
                    } else {
                        self.gallery.error = Some((job.index, "Video saved. Reconnect to the daemon and click Add to library again.".into()));
                    }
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
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(item.title).size(16.0).strong());
                        ui.label(RichText::new(format!("{} × {} · {:.1} MiB · {}", item.width, item.height, item.size as f64 / 1_048_576.0, item.category)).size(12.0).color(style::MUTED));
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(item.creator).color(style::MUTED).size(12.0));
                            if ui.link(item.license).clicked() { let _ = open_url(item.license_url); }
                            if ui.link("Source").clicked() { let _ = open_url(item.source); }
                        });
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let busy = self.gallery.job.is_some();
                        if ui.add_enabled(!busy && !added && self.connected && !self.importing, egui::Button::new(if added { "In library" } else { "Add to library" })).clicked() {
                            self.begin_gallery(index, true, ui.ctx());
                        }
                        if self.gallery.selected == Some(index) && self.gallery.ready.is_some() {
                            if ui.button("Close preview").clicked() {
                                self.gallery.selected = None;
                                self.gallery.ready = None;
                            }
                        } else if ui.add_enabled(!busy, egui::Button::new("Preview")).clicked() {
                            self.begin_gallery(index, false, ui.ctx());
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
                if self.gallery.selected == Some(index)
                    && let Some((ready, path)) = &self.gallery.ready && *ready == index
                {
                    let wallpaper = Wallpaper {
                        id: format!("discover-{index}"), title: item.title.into(), kind: Kind::Webm,
                        path: Some(path.clone()), favorite: false, width: item.width, height: item.height,
                        fps: None, thumbnail: None,
                    };
                    let width = ui.available_width().min(640.0);
                    let height = (width * item.height as f32 / item.width as f32).clamp(120.0, 280.0);
                    let (area, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
                    ui.painter().rect_filled(area, egui::CornerRadius::same(6), egui::Color32::from_rgb(16, 18, 22));
                    let playing = ui.is_rect_visible(area) && self.live.as_mut().is_some_and(|preview| preview.paint(ui, area, egui::CornerRadius::same(6), &wallpaper, &self.snapshot));
                    if !playing {
                        let unavailable = self.live.as_ref().is_none_or(|preview| preview.video_failed());
                        ui.painter().text(area.center(), egui::Align2::CENTER_CENTER,
                            if unavailable { "Preview unavailable · WebM / VP9 codec required" } else { "Loading preview…" },
                            egui::FontId::proportional(13.0), style::MUTED);
                    }
                    ui.label(RichText::new("Preview cached by Lunareth · add it to your library without downloading again.").size(11.0).color(style::MUTED));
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
        body.label(RichText::new("Preview and add licensed videos directly in Lunareth. Other collections link to their publishers.").color(style::MUTED).size(12.0));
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
                for index in native { self.native_card(ui, index); }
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
    fn native_catalog_has_pinned_licensed_media() {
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
