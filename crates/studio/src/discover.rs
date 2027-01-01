// Curated public landing pages, not direct media links or a scraped mirror.
// Users download from the publisher, then import a local video through the
// daemon's existing media validation pipeline. No provider code runs in Studio.
use eframe::egui::{self, Align, Layout, Rect, RichText, ScrollArea, TextEdit, Ui, pos2};

use crate::{Studio, open_url, style};

const SOURCES: [(&str, &str); 4] = [
    ("All sources", ""),
    ("MoeWalls", "https://moewalls.com/"),
    ("MyLiveWallpapers", "https://mylivewallpapers.com/"),
    ("WallpaperWaifu", "https://wallpaperwaifu.com/"),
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
            if ui.add_enabled(!self.importing && self.connected, egui::Button::new("Import downloaded video")).clicked() {
                self.pick(false);
            }
            for &(name, url) in &SOURCES[1..] {
                if ui.link(name).clicked() && let Err(error) = open_url(url) {
                    self.external_error(error.to_string());
                }
            }
        });
        body.label(RichText::new("Open a wallpaper to preview and download it on the source website. Choose a desktop video file, then import it here.").color(style::MUTED).size(12.0));
        body.separator();
        let query = self.discover_search.trim().to_lowercase();
        let matches: Vec<_> = LISTINGS.iter().filter(|entry| {
            (self.discover_source == 0 || self.discover_source == entry.source)
                && (self.discover_category == 0 || entry.category.contains(CATEGORIES[self.discover_category]))
                && format!("{} {} {} {}", entry.title, entry.category, entry.resolution, SOURCES[entry.source].0)
                    .to_lowercase().contains(&query)
        }).collect();
        body.label(RichText::new(format!("{} wallpapers · curated catalog", matches.len())).color(style::MUTED).size(12.0));
        ScrollArea::vertical().auto_shrink([false; 2]).show(&mut body, |ui| {
            if matches.is_empty() {
                ui.label("No matching wallpapers.");
                if ui.button("Clear filters").clicked() {
                    self.discover_source = 0;
                    self.discover_category = 0;
                    self.discover_search.clear();
                }
            }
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
                                if ui.button("Preview & download ↗").clicked() && let Err(error) = open_url(entry.url) {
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
    fn catalog_has_unique_secure_publisher_links() {
        let mut seen = std::collections::HashSet::new();
        for item in LISTINGS {
            assert!(item.source > 0 && item.source < SOURCES.len());
            assert!(item.url.starts_with(SOURCES[item.source].1));
            assert!(seen.insert(item.url));
        }
    }
}
