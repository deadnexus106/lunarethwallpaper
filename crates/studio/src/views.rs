use std::{
    ops::RangeInclusive,
    process::Command as Process,
    time::{Duration, Instant},
};

use eframe::egui::{
    self, Align2, Color32, ComboBox, CornerRadius, FontId, Key, Rect, RichText, ScrollArea, Sense,
    Stroke, StrokeKind, TextEdit, Ui, Vec2, pos2, vec2,
};
use lunareth_shared::{Command, Fps, PerformanceProfile, Scaling, Wallpaper, config_dir, system_executable};

use crate::{
    Dialog, Filter, Page, SortOrder, Studio, UpdateState, open_discord, open_url,
    style::{
        self, ACCENT, DANGER, EDGE, FAINT, MUTED, ON_ACCENT, SOFT, SUCCESS, TEXT, Tone, WARN,
        button, child, icon, rect, tag, toggle,
    },
};

impl Studio {
    fn page_header(&self) -> (&'static str, String) {
        let config = &self.snapshot.config;
        match self.page {
            Page::Library => {
                if config.library.is_empty() {
                    ("Library", "Your live wallpaper collection".into())
                } else {
                    let favorites = config.library.iter().filter(|item| item.favorite).count();
                    (
                        "Library",
                        format!(
                            "{} wallpaper{} · {} favorite{}",
                            config.library.len(),
                            if config.library.len() == 1 { "" } else { "s" },
                            favorites,
                            if favorites == 1 { "" } else { "s" }
                        ),
                    )
                }
            }
            Page::Discover => ("Discover", "Preview, download and add wallpapers".into()),
            Page::Shaders => {
                let count = config
                    .library
                    .iter()
                    .filter(|item| item.kind.shader())
                    .count();
                (
                    "Shaders",
                    format!(
                        "{} live shader{} · WGSL",
                        count,
                        if count == 1 { "" } else { "s" }
                    ),
                )
            }
            Page::Audio => (
                "Audio Reactive",
                "Drive shader wallpapers with your system audio".into(),
            ),
            Page::Displays => {
                let count = self.snapshot.displays.len();
                (
                    "Displays",
                    format!(
                        "{} connected display{}",
                        count,
                        if count == 1 { "" } else { "s" }
                    ),
                )
            }
            Page::Settings => ("Settings", "Tune Lunareth to match your setup".into()),
        }
    }

    pub(super) fn content(&mut self, ui: &mut Ui, bounds: Rect) {
        let (x, y, w) = (bounds.left(), bounds.top(), bounds.width());
        let (title, subtitle) = self.page_header();
        style::text_sb(
            ui.painter(),
            pos2(x, y),
            Align2::LEFT_TOP,
            title,
            24.0,
            TEXT,
        );
        style::text(
            ui.painter(),
            pos2(x + 1.0, y + 36.0),
            Align2::LEFT_TOP,
            &subtitle,
            12.2,
            MUTED,
        );
        match self.page {
            Page::Library | Page::Shaders => self.library(ui, bounds),
            Page::Discover => self.discover(ui, bounds),
            Page::Audio | Page::Displays | Page::Settings => {
                let area = Rect::from_min_max(pos2(x, y + 64.0), bounds.max);
                let mut body = child(ui, area, "tools");
                ScrollArea::vertical()
                    .auto_shrink([false; 2])
                    .max_height(area.height())
                    .show(&mut body, |ui| {
                        ui.set_min_width((w - 6.0).max(180.0));
                        match self.page {
                            Page::Audio => self.audio(ui),
                            Page::Displays => self.displays(ui),
                            Page::Settings => self.settings(ui),
                            _ => {}
                        }
                        ui.add_space(36.0);
                    });
            }
        }
    }

    fn library(&mut self, ui: &mut Ui, bounds: Rect) {
        let shaders = self.page == Page::Shaders;
        let (x, y, width) = (bounds.left(), bounds.top(), bounds.width());
        let y_search = y + 66.0;

        let add_w = 158.0;
        let add_label = if self.importing {
            "Importing…"
        } else if shaders {
            "Add Shader"
        } else {
            "Add Wallpaper"
        };
        if button(
            ui,
            rect(x + width - add_w, y - 2.0, add_w, 38.0),
            add_label,
            Some("plus"),
            Tone::Primary,
        )
        .clicked()
        {
            self.pick(shaders);
        }

        let search = rect(x, y_search, width - 46.0, 38.0);
        style::panel(ui.painter(), search, 11);
        icon(
            ui,
            rect(search.left() + 13.0, search.center().y - 8.0, 16.0, 16.0),
            "search",
        );
        let clear_w = if self.search.is_empty() { 0.0 } else { 30.0 };
        let field_rect = rect(
            search.left() + 36.0,
            search.top() + 4.0,
            search.width() - 44.0 - clear_w,
            30.0,
        );
        let field = ui.put(
            field_rect,
            TextEdit::singleline(&mut self.search)
                .hint_text(if shaders {
                    "Search shaders…"
                } else {
                    "Search wallpapers…"
                })
                .frame(egui::Frame::NONE)
                .desired_width(f32::INFINITY)
                .align(Align2::LEFT_CENTER),
        );
        if self.focus_search {
            field.request_focus();
            self.focus_search = false;
        }
        if field.has_focus() {
            ui.painter()
                .rect_stroke(search, 11, Stroke::new(1.2, ACCENT), StrokeKind::Inside);
        }
        if !self.search.is_empty() {
            let clear_r = rect(search.right() - 32.0, search.center().y - 13.0, 26.0, 26.0);
            if button(ui, clear_r, "", Some("win_close"), Tone::Ghost)
                .on_hover_text("Clear search")
                .clicked()
            {
                self.search.clear();
                field.request_focus();
            }
        }

        let sort_r = rect(x + width - 38.0, y_search, 38.0, 38.0);
        let sort_resp =
            button(ui, sort_r, "", Some("sort"), Tone::Neutral).on_hover_text("Sort wallpapers");
        egui::Popup::menu(&sort_resp)
            .id(sort_resp.id.with("sort-menu"))
            .show(|ui| {
                ui.set_min_width(168.0);
                for (order, label) in [
                    (SortOrder::Default, "Library order"),
                    (SortOrder::Name, "Name (A–Z)"),
                    (SortOrder::Favorites, "Favorites first"),
                ] {
                    if ui.selectable_label(self.sort == order, label).clicked() {
                        self.sort = order;
                        ui.close();
                    }
                }
            });

        let mut grid_top = y_search + 38.0 + 14.0;
        if !shaders {
            let row_y = y_search + 38.0 + 10.0;
            let filters = [
                (Filter::All, "All", self.snapshot.config.library.len()),
                (
                    Filter::Videos,
                    "Videos",
                    self.snapshot
                        .config
                        .library
                        .iter()
                        .filter(|item| item.kind.video())
                        .count(),
                ),
                (
                    Filter::Shaders,
                    "Shaders",
                    self.snapshot
                        .config
                        .library
                        .iter()
                        .filter(|item| item.kind.shader())
                        .count(),
                ),
                (
                    Filter::Favorites,
                    "Favorites",
                    self.snapshot
                        .config
                        .library
                        .iter()
                        .filter(|item| item.favorite)
                        .count(),
                ),
            ];
            let mut fx = x;
            for (filter, label, count) in filters {
                let w = filter_width(ui, label, count);
                if filter_tab(
                    ui,
                    rect(fx, row_y, w, 30.0),
                    label,
                    count,
                    self.filter == filter,
                ) {
                    self.filter = filter;
                }
                fx += w + 6.0;
            }
            grid_top = row_y + 30.0 + 14.0;
        }

        let mut grid = child(
            ui,
            Rect::from_min_max(pos2(x - 2.0, grid_top), bounds.max),
            "gallery",
        );
        let query = self.search.trim().to_lowercase();
        let mut items: Vec<Wallpaper> = self
            .snapshot
            .config
            .library
            .iter()
            .filter(|item| {
                let format = if shaders {
                    item.kind.shader()
                } else {
                    match self.filter {
                        Filter::All => true,
                        Filter::Videos => item.kind.video(),
                        Filter::Shaders => item.kind.shader(),
                        Filter::Favorites => item.favorite,
                    }
                };
                format
                    && (query.is_empty()
                        || item.title.to_lowercase().contains(&query)
                        || item.kind.label().to_lowercase().contains(&query)
                        || item.resolution().to_lowercase().contains(&query))
            })
            .cloned()
            .collect();
        match self.sort {
            SortOrder::Default => {}
            SortOrder::Name => {
                items.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
            }
            SortOrder::Favorites => {
                items.sort_by_key(|item| (!item.favorite, item.title.to_lowercase()));
            }
        }
        ScrollArea::vertical()
            .max_height((bounds.bottom() - grid_top).max(80.0))
            .auto_shrink([false; 2])
            .show(&mut grid, |ui| {
                if items.is_empty() {
                    self.empty_state(ui, width, shaders, &query);
                    return;
                }
                let gap = 14.0;
                let columns = (((width + gap) / (190.0 + gap)).floor() as usize).clamp(2, 5);
                let card_width = (width - gap * (columns as f32 - 1.0)) / columns as f32;
                let preview_height = (card_width * 0.60).max(92.0);
                let card_height = preview_height + 66.0;
                let rows = items.len().div_ceil(columns);
                let (allocated, _) = ui.allocate_exact_size(
                    vec2(width, rows as f32 * (card_height + gap) + 28.0),
                    Sense::hover(),
                );
                for (row, cards) in items.chunks(columns).enumerate() {
                    for (column, item) in cards.iter().enumerate() {
                        let x = allocated.left() + 2.0 + column as f32 * (card_width + gap);
                        let yy = allocated.top() + 2.0 + row as f32 * (card_height + gap);
                        let r = rect(x, yy, card_width - 4.0, card_height);
                        if ui.clip_rect().intersects(r) {
                            self.card(&mut child(ui, r, &item.id), r, preview_height, item);
                        }
                    }
                }
                ui.add_space(28.0);
            });
    }

    fn empty_state(&mut self, ui: &mut Ui, width: f32, shaders: bool, query: &str) {
        let total_shaders = self
            .snapshot
            .config
            .library
            .iter()
            .filter(|item| item.kind.shader())
            .count();
        let library_empty = self.snapshot.config.library.is_empty();
        let (symbol, title, body, action) = if library_empty && !shaders {
            (
                "library",
                "Your library is empty",
                "Add a video or shader to bring your desktop to life.",
                Some(("Add Wallpaper", false)),
            )
        } else if shaders && total_shaders == 0 {
            (
                "shaders",
                "No shaders yet",
                "Add a WGSL shader file to see it here.",
                Some(("Add Shader", true)),
            )
        } else if !query.is_empty() {
            (
                "search",
                "No matches found",
                "Try another name, resolution, or filter.",
                None,
            )
        } else if self.filter == Filter::Favorites && !shaders {
            (
                "star_outline",
                "No favorites yet",
                "Star a wallpaper to keep it close at hand.",
                None,
            )
        } else {
            ("search", "Nothing to show", "Try another filter.", None)
        };
        let (alloc, _) = ui.allocate_exact_size(vec2(width, 270.0), Sense::hover());
        let card = rect(
            alloc.left() + 2.0,
            alloc.top() + 4.0,
            (width - 4.0).max(10.0),
            254.0,
        );
        style::panel(ui.painter(), card, 18);
        let cx = card.center().x;
        let icon_center = pos2(cx, card.top() + 64.0);
        ui.painter().circle_filled(
            icon_center,
            32.0,
            Color32::from_rgba_unmultiplied(186, 255, 229, 22),
        );
        icon(
            ui,
            Rect::from_center_size(icon_center, Vec2::splat(28.0)),
            symbol,
        );
        style::text_sb(
            ui.painter(),
            pos2(cx, card.top() + 118.0),
            Align2::CENTER_CENTER,
            title,
            17.0,
            TEXT,
        );
        style::text(
            ui.painter(),
            pos2(cx, card.top() + 144.0),
            Align2::CENTER_CENTER,
            body,
            12.0,
            MUTED,
        );
        if let Some((label, shader_picker)) = action
            && button(
                ui,
                rect(cx - 82.0, card.top() + 172.0, 164.0, 38.0),
                label,
                Some("plus"),
                Tone::Primary,
            )
            .clicked()
        {
            self.pick(shader_picker);
        }
    }

    fn card(&mut self, ui: &mut Ui, r: Rect, preview_height: f32, item: &Wallpaper) {
        let selected = self.selected == item.id;
        let applied = self.snapshot.config.current == item.id
            || self
                .snapshot
                .config
                .assignments
                .values()
                .any(|id| id == &item.id);
        let active = applied && self.snapshot.telemetry.status == lunareth_shared::RESUME_MESSAGE;
        let popup_open = egui::Popup::is_any_open(ui.ctx());
        let hovered = self.dialog.is_none() && !popup_open && ui.rect_contains_pointer(r);
        let hover_t =
            ui.ctx()
                .animate_bool_with_time(ui.scope_id().with("card-hover"), hovered, 0.12);
        let bg = color_lerp(
            Color32::from_rgb(31, 34, 40),
            Color32::from_rgb(38, 42, 49),
            hover_t,
        );
        {
            let p = ui.painter();
            p.rect_filled(r, 8, bg);
        }
        let image = rect(
            r.left() + 1.0,
            r.top() + 1.0,
            r.width() - 2.0,
            preview_height,
        );
        let radius = CornerRadius {
            nw: 7,
            ne: 7,
            sw: 0,
            se: 0,
        };
        let target = ui
            .interact(image, ui.scope_id().with("preview"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        target.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, selected, &item.title)
        });
        let live = self.snapshot.config.performance != PerformanceProfile::Eco
            && self.snapshot.config.hover_previews
            && !popup_open
            && self.dialog.is_none()
            && ui.rect_contains_pointer(r)
            && self
                .live
                .as_mut()
                .is_some_and(|preview| preview.paint(ui, image, radius, item, &self.snapshot));
        if live {
            if item.kind.shader() {
                style::mask_top_corners(ui.painter(), image, 7.0, bg);
            }
        } else {
            self.preview(ui, image, item, radius);
        }

        let kind_label = item.kind.label();
        let kind_w = 30.0
            + ui.painter()
                .layout_no_wrap(
                    kind_label.into(),
                    FontId::new(10.0, style::semibold()),
                    TEXT,
                )
                .size()
                .x;
        let chip = rect(image.left() + 10.0, image.bottom() - 31.0, kind_w, 21.0);
        ui.painter().rect(
            chip,
            7,
            Color32::from_black_alpha(168),
            Stroke::new(1.0, Color32::from_white_alpha(26)),
            StrokeKind::Inside,
        );
        icon(
            ui,
            rect(chip.left() + 7.0, chip.center().y - 6.0, 12.0, 12.0),
            if item.kind.shader() {
                "shaders"
            } else {
                "play"
            },
        );
        style::text_family(
            ui.painter(),
            pos2(chip.left() + 24.0, chip.center().y),
            Align2::LEFT_CENTER,
            kind_label,
            10.0,
            Color32::from_rgb(235, 243, 255),
            style::semibold(),
        );
        if active {
            style::active(ui.painter(), pos2(image.left() + 10.0, image.top() + 9.0));
        }

        let star = rect(image.right() - 37.0, image.top() + 8.0, 28.0, 28.0);
        ui.painter()
            .circle_filled(star.center(), 14.0, Color32::from_black_alpha(150));
        let star_resp = button(
            ui,
            star,
            "",
            Some(if item.favorite {
                "star_filled"
            } else {
                "star_outline"
            }),
            Tone::Ghost,
        )
        .on_hover_text(if item.favorite {
            "Remove from Favorites"
        } else {
            "Add to Favorites"
        });
        if star_resp.clicked() {
            self.command(Command::Favorite(item.id.clone()));
        }

        let title_r = rect(
            r.left() + 12.0,
            image.bottom() + 9.0,
            r.width() - 24.0 - 28.0,
            24.0,
        );
        style::clipped_text_sb(ui.painter(), title_r, &item.title, 13.6, TEXT);
        let title_resp = ui
            .interact(title_r, ui.scope_id().with("title"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(&item.title);

        let menu = button(
            ui,
            rect(r.right() - 29.0, image.bottom() + 8.0, 24.0, 24.0),
            "",
            Some("more_dots"),
            Tone::Ghost,
        )
        .on_hover_text("Wallpaper options");
        let menu_id = menu.id;
        egui::Popup::menu(&menu)
            .id(menu_id.with("menu"))
            .show(|ui| {
                ui.set_min_width(180.0);
                if ui.button("Rename").clicked() {
                    self.dialog = Some(Dialog::Rename {
                        id: item.id.clone(),
                        title: item.title.clone(),
                        focus: false,
                    });
                    ui.close();
                }
                if ui.button("Set as wallpaper").clicked() {
                    self.select_or_apply(item.id.clone(), true);
                    ui.close();
                }
                if item.path.is_some() && ui.button("Open file location").clicked() {
                    self.open_item_location(item);
                    ui.close();
                }
                ui.separator();
                if ui.button("Remove from library").clicked() {
                    self.dialog = Some(Dialog::Remove {
                        id: item.id.clone(),
                        title: item.title.clone(),
                    });
                    ui.close();
                }
            });

        let meta_y = r.bottom() - 27.0;
        let offset = tag(ui, pos2(r.left() + 10.0, meta_y), &item.resolution(), 9.8);
        if r.width() >= 184.0 {
            tag(
                ui,
                pos2(r.left() + 10.0 + offset, meta_y),
                &item.frame_rate(),
                9.8,
            );
        }

        if target.clicked() || title_resp.clicked() {
            self.select_or_apply(item.id.clone(), true);
        }
        let border = if selected {
            ACCENT
        } else {
            color_lerp(
                EDGE,
                Color32::from_rgba_unmultiplied(186, 255, 229, 190),
                hover_t,
            )
        };
        let p = ui.painter();
        p.rect_stroke(
            r,
            14,
            Stroke::new(if selected { 1.7 } else { 1.0 }, border),
            StrokeKind::Inside,
        );
        if selected {
            p.rect_stroke(
                r.expand(1.5),
                15,
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(186, 255, 229, 58)),
                StrokeKind::Inside,
            );
        }
    }

    pub(super) fn inspector(&mut self, ui: &mut Ui, bounds: Rect) {
        let mut scroll = child(ui, bounds, "inspector-scroll");
        ScrollArea::vertical()
            .max_height(bounds.height())
            .auto_shrink([false; 2])
            .show(&mut scroll, |ui| {
                let w = bounds.width();
                let item = self.snapshot.config.wallpaper(&self.selected).cloned();
                if let Some(item) = item {
                    let active = self.snapshot.config.assigned(&self.target) == item.id
                        && self.snapshot.telemetry.status == lunareth_shared::RESUME_MESSAGE;
                    let preview_h = (w * 9.0 / 16.0).clamp(140.0, 230.0);
                    let content_height = 20.0 + preview_h + 386.0 + if item.kind.video() { 48.0 } else { 0.0 };
                    let (stack, _) =
                        ui.allocate_exact_size(vec2(w, content_height), Sense::hover());
                    let (ox, oy) = (stack.left(), stack.top());
                    let mut body = child(ui, stack, "inspector-content");
                    style::text_sb(
                        body.painter(),
                        pos2(ox, oy),
                        Align2::LEFT_TOP,
                        "SELECTED WALLPAPER",
                        9.2,
                        FAINT,
                    );
                    let image = rect(ox, oy + 20.0, w, preview_h);
                    style::soft_shadow(body.painter(), image, 14);
                    self.preview(&body, image, &item, CornerRadius::same(14));
                    let kind_label = item.kind.label();
                    let kind_w = 30.0
                        + body
                            .painter()
                            .layout_no_wrap(
                                kind_label.into(),
                                FontId::new(10.0, style::semibold()),
                                TEXT,
                            )
                            .size()
                            .x;
                    let chip = rect(image.left() + 10.0, image.bottom() - 31.0, kind_w, 21.0);
                    body.painter().rect(
                        chip,
                        7,
                        Color32::from_black_alpha(168),
                        Stroke::new(1.0, Color32::from_white_alpha(26)),
                        StrokeKind::Inside,
                    );
                    icon(
                        &body,
                        rect(chip.left() + 7.0, chip.center().y - 6.0, 12.0, 12.0),
                        if item.kind.shader() {
                            "shaders"
                        } else {
                            "play"
                        },
                    );
                    style::text_family(
                        body.painter(),
                        pos2(chip.left() + 24.0, chip.center().y),
                        Align2::LEFT_CENTER,
                        kind_label,
                        10.0,
                        Color32::from_rgb(235, 243, 255),
                        style::semibold(),
                    );
                    if active {
                        style::active(body.painter(), pos2(image.left() + 10.0, image.top() + 9.0));
                    }

                    let title_y = image.bottom() + 14.0;
                    let title_r = rect(ox, title_y, w, 25.0);
                    style::clipped_text_sb(body.painter(), title_r, &item.title, 18.5, TEXT);
                    body.interact(title_r, body.scope_id().with("ins-title"), Sense::hover())
                        .on_hover_text(&item.title);

                    let tag_y = title_y + 30.0;
                    let mut tx = ox;
                    for label in [
                        item.kind.label().to_string(),
                        item.resolution(),
                        item.frame_rate(),
                    ] {
                        tx += tag(&mut body, pos2(tx, tag_y), &label, 10.2);
                    }

                    let cta_y = tag_y + 32.0;
                    let cta_label = if active {
                        "Active on this Display"
                    } else if self.target.is_empty() {
                        "Set as Wallpaper"
                    } else {
                        "Apply to Display"
                    };
                    if button(
                        &mut body,
                        rect(ox, cta_y, w, 40.0),
                        cta_label,
                        Some(if active { "check" } else { "play" }),
                        if active {
                            Tone::Selected
                        } else {
                            Tone::Primary
                        },
                    )
                    .clicked()
                    {
                        self.select_or_apply(item.id.clone(), true);
                    }

                    let secondary_y = cta_y + 48.0;
                    let secondary_count = if item.path.is_some() { 3 } else { 2 };
                    let gap = 8.0;
                    let bw = (w - gap * (secondary_count as f32 - 1.0)) / secondary_count as f32;
                    if button(
                        &mut body,
                        rect(ox, secondary_y, bw, 34.0),
                        if item.favorite { "Saved" } else { "Favorite" },
                        Some(if item.favorite {
                            "star_filled"
                        } else {
                            "star_outline"
                        }),
                        Tone::Neutral,
                    )
                    .on_hover_text(if item.favorite {
                        "Remove from Favorites"
                    } else {
                        "Add to Favorites"
                    })
                    .clicked()
                    {
                        self.command(Command::Favorite(item.id.clone()));
                    }
                    if button(
                        &mut body,
                        rect(ox + bw + gap, secondary_y, bw, 34.0),
                        "Next",
                        Some("next"),
                        Tone::Neutral,
                    )
                    .on_hover_text("Next wallpaper (Ctrl+Right)")
                    .clicked()
                    {
                        self.command(Command::Next);
                    }
                    if item.path.is_some()
                        && button(
                            &mut body,
                            rect(ox + (bw + gap) * 2.0, secondary_y, bw, 34.0),
                            "Locate",
                            Some("folder_open"),
                            Tone::Neutral,
                        )
                        .on_hover_text("Open file location")
                        .clicked()
                    {
                        self.open_item_location(&item);
                    }

                    let edit_height = if item.kind.video() { 48.0 } else { 0.0 };
                    if item.kind.video() && button(&mut body, rect(ox, secondary_y + 46.0, w, 34.0),
                        "Edit wallpaper", Some("settings"), Tone::Neutral).clicked() {
                        self.video_editor = Some((item.id.clone(), self.snapshot.config.video_preferences(&item.id)));
                    }
                    let playback_r = rect(ox, secondary_y + 50.0 + edit_height, w, 204.0);
                    self.playback(&mut body, playback_r);
                } else {
                    let content_height = 308.0;
                    let (stack, _) =
                        ui.allocate_exact_size(vec2(w, content_height), Sense::hover());
                    let empty = rect(stack.left(), stack.top(), w, 300.0);
                    style::panel(ui.painter(), empty, 16);
                    let logo_r = Rect::from_center_size(
                        pos2(empty.center().x, empty.top() + 72.0),
                        Vec2::splat(72.0),
                    );
                    ui.painter().circle_filled(
                        logo_r.center(),
                        44.0,
                        Color32::from_rgba_unmultiplied(186, 255, 229, 20),
                    );
                    ui.put(
                        logo_r,
                        egui::Image::from_bytes(
                            "bytes://lunareth-empty-brand.png",
                            include_bytes!("../../../assets/brand/lunareth_logo_512.png"),
                        )
                        .fit_to_exact_size(logo_r.size())
                        .corner_radius(16),
                    );
                    style::text_sb(
                        ui.painter(),
                        pos2(empty.center().x, empty.top() + 134.0),
                        Align2::CENTER_CENTER,
                        "No wallpaper selected",
                        15.5,
                        TEXT,
                    );
                    style::text(
                        ui.painter(),
                        pos2(empty.center().x, empty.top() + 160.0),
                        Align2::CENTER_CENTER,
                        "Choose a wallpaper from your library.",
                        11.8,
                        MUTED,
                    );
                    if self.snapshot.config.library.is_empty()
                        && button(
                            ui,
                            rect(empty.center().x - 78.0, empty.top() + 190.0, 156.0, 34.0),
                            "Add Wallpaper",
                            Some("plus"),
                            Tone::Primary,
                        )
                        .clicked()
                    {
                        self.pick(false);
                    }
                }
            });
    }

    pub(super) fn draw_video_editor(&mut self, ctx: &egui::Context) {
        let Some((id, mut p)) = self.video_editor.take() else { return; };
        let Some(item) = self.snapshot.config.wallpaper(&id) else { return; };
        let title = item.title.clone();
        let mut open = true;
        let mut save = false;
        let mut cancel = false;
        egui::Window::new("Edit wallpaper").id(egui::Id::new("video-editor"))
            .open(&mut open).collapsible(false).resizable(false).default_width(350.0)
            .show(ctx, |ui| {
                ui.label(RichText::new(title).strong());
                ui.horizontal_wrapped(|ui| {
                    ui.label("Fit mode");
                    ui.selectable_value(&mut p.scaling, None, "Global");
                    for scaling in [Scaling::Fill, Scaling::Fit, Scaling::Stretch] {
                        ui.selectable_value(&mut p.scaling, Some(scaling), scaling.label());
                    }
                });
                ui.add(egui::Slider::new(&mut p.speed, 0.5..=2.0).step_by(0.25).text("Playback speed"));
                ui.add(egui::Slider::new(&mut p.zoom, 1.0..=2.5).step_by(0.05).text("Zoom"));
                ui.add_enabled(p.zoom > 1.0, egui::Slider::new(&mut p.focus_x, 0.0..=1.0).text("Horizontal focus"));
                ui.add_enabled(p.zoom > 1.0, egui::Slider::new(&mut p.focus_y, 0.0..=1.0).text("Vertical focus"));
                ui.label(RichText::new("Changes affect playback only. Some codecs may not support variable speed. Span mode uses its global fit.").color(MUTED).size(11.0));
                ui.horizontal(|ui| {
                    if ui.button("Reset").clicked() { p = Default::default(); }
                    save = ui.add_enabled(self.connected, egui::Button::new("Apply")).clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
        if save { self.command(Command::SetVideoPreferences { id, settings: p.cleaned() }); }
        else if open && !cancel { self.video_editor = Some((id, p)); }
    }

    fn playback(&mut self, ui: &mut Ui, r: Rect) {
        style::panel(ui.painter(), r, 14);
        section_heading(ui, r, "play", "Playback");
        let pad = 14.0;
        let x = r.left() + pad;
        let config = self.snapshot.config.clone();
        let paused = config.paused;
        let controls_y = r.top() + 40.0;
        if button(
            ui,
            rect(x, controls_y, 42.0, 34.0),
            "",
            Some(if paused { "play" } else { "pause" }),
            Tone::Primary,
        )
        .on_hover_text(if paused {
            "Resume wallpaper (Space)"
        } else {
            "Pause wallpaper (Space)"
        })
        .clicked()
        {
            self.command(Command::Pause(!paused));
        }
        if button(
            ui,
            rect(x + 48.0, controls_y, 34.0, 34.0),
            "",
            Some(if config.muted {
                "volume_mute"
            } else {
                "volume_high"
            }),
            Tone::Neutral,
        )
        .on_hover_text(if config.muted {
            "Unmute (Ctrl+M)"
        } else {
            "Mute (Ctrl+M)"
        })
        .clicked()
        {
            self.command(Command::SetMuted(!config.muted));
        }
        let slider_x = x + 90.0;
        let value_w = 40.0;
        let slider_w = (r.right() - pad - value_w - slider_x).max(50.0);
        let mut vol = self.volume as f32;
        let volume_res = style::slider(
            ui,
            rect(slider_x, controls_y, slider_w, 34.0),
            &mut vol,
            0.0..=100.0,
            "volume",
            "Wallpaper volume",
        );
        self.volume = vol.round().clamp(0.0, 100.0) as u8;
        style::text_sb(
            ui.painter(),
            pos2(r.right() - pad, controls_y + 17.0),
            Align2::RIGHT_CENTER,
            &format!("{:.0}%", self.volume),
            11.0,
            MUTED,
        );
        if slider_commit(ui, &volume_res) && self.volume != config.volume {
            self.command(Command::SetVolume(self.volume));
        }

        let label_x = x + 2.0;
        let control_x = x + 78.0;
        let control_w = (r.right() - pad - control_x).max(80.0);
        let fps_y = r.top() + 86.0;
        let scaling_y = r.top() + 120.0;
        style::text(
            ui.painter(),
            pos2(label_x, fps_y + 14.0),
            Align2::LEFT_CENTER,
            "Frame Rate",
            11.4,
            MUTED,
        );
        let fps_row = rect(control_x, fps_y, control_w, 28.0);
        for (index, fps) in Fps::ALL.into_iter().enumerate() {
            if segment(
                ui,
                fps_row,
                index,
                Fps::ALL.len(),
                fps.label(),
                config.performance == PerformanceProfile::Custom && config.fps == fps,
            ) {
                self.command(Command::SetFps(fps));
            }
        }
        style::text(
            ui.painter(),
            pos2(label_x, scaling_y + 14.0),
            Align2::LEFT_CENTER,
            "Scaling",
            11.4,
            MUTED,
        );
        let scaling_row = rect(control_x, scaling_y, control_w, 28.0);
        for (index, scaling) in Scaling::ALL.into_iter().enumerate() {
            if segment(
                ui,
                scaling_row,
                index,
                Scaling::ALL.len(),
                scaling.label(),
                config.scaling == scaling,
            ) {
                self.command(Command::SetScaling(scaling));
            }
        }
        let display_y = r.top() + 154.0;
        style::text(
            ui.painter(),
            pos2(label_x, display_y + 16.0),
            Align2::LEFT_CENTER,
            "Display",
            11.4,
            MUTED,
        );
        let mut select = child(
            ui,
            rect(control_x, display_y, control_w, 32.0),
            "display-target",
        );
        let total = self.snapshot.displays.len();
        let all = format!("All Monitors ({total})");
        let display_label = self
            .snapshot
            .displays
            .iter()
            .find(|display| display.id == self.target)
            .map_or(all.as_str(), |display| display.label());
        ComboBox::from_id_salt("target")
            .selected_text(display_label)
            .width(control_w)
            .show_ui(&mut select, |ui| {
                ui.selectable_value(&mut self.target, String::new(), &all);
                for display in &self.snapshot.displays {
                    ui.selectable_value(&mut self.target, display.id.clone(), display.label());
                }
            });
    }

    fn audio(&mut self, ui: &mut Ui) {
        let enabled = self.snapshot.config.audio_reactive;
        group(ui, "System Audio", Some("audio"), None, |ui| {
            if setting_row(
                ui,
                "WASAPI Loopback",
                Some("Capture audio from your default output device."),
                enabled,
            ) {
                self.command(Command::SetAudio(!enabled));
            }
            ui.add_space(8.0);
            let mut value = self.gain;
            let committed = slider_block(
                ui,
                "Reactivity Gain",
                &format!("{value:.2}×"),
                &mut value,
                0.0..=3.0,
                "audio-gain",
            );
            self.gain = value;
            if committed && (self.gain - self.snapshot.config.audio_gain).abs() > f32::EPSILON {
                self.command(Command::SetAudioGain(self.gain));
            }
        });
        group(ui, "Live Levels", Some("bolt"), None, |ui| {
            let levels = self.snapshot.telemetry.audio;
            let names = ["Bass", "Mid", "Treble", "Level"];
            for (index, name) in names.into_iter().enumerate() {
                let raw = levels.get(index).copied().unwrap_or(0.0);
                let value = if raw.is_finite() {
                    raw.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                level_meter(ui, name, value, index);
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new(if enabled {
                    "Levels update live while a shader wallpaper is playing."
                } else {
                    "Turn on WASAPI Loopback to send audio levels to shaders."
                })
                .size(11.4)
                .color(MUTED),
            );
        });
    }

    fn displays(&mut self, ui: &mut Ui) {
        let config = self.snapshot.config.clone();
        let spanning = config.scaling == Scaling::Span;
        group(ui, "Wallpaper Layout", Some("displays"), None, |ui| {
            if setting_row(
                ui,
                "Span Across Monitors",
                Some("Use one wide wallpaper across every connected screen."),
                spanning,
            ) {
                self.command(Command::SetScaling(if spanning {
                    Scaling::Fill
                } else {
                    Scaling::Span
                }));
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new(if spanning {
                    "Span mode is on. Per-display assignments are paused."
                } else {
                    "Each display can use its own wallpaper."
                })
                .size(11.2)
                .color(MUTED),
            );
        });
        if self.snapshot.displays.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
            style::panel(ui.painter(), r, 10);
            icon(
                ui,
                rect(r.left() + 12.0, r.center().y - 8.0, 16.0, 16.0),
                "info",
            );
            style::text(
                ui.painter(),
                pos2(r.left() + 36.0, r.center().y),
                Align2::LEFT_CENTER,
                "Waiting for display information from Windows.",
                12.0,
                MUTED,
            );
            return;
        }
        for display in self.snapshot.displays.clone() {
            let title = display.label().to_string();
            let badge = display.primary.then_some("Primary");
            let assigned_id = config.assigned(&display.id).to_string();
            let assigned = config
                .wallpaper(&assigned_id)
                .map_or("No wallpaper", |item| item.title.as_str());
            let has_assignment = config.assignments.contains_key(&display.id);
            group(ui, &title, Some("displays"), badge, |ui| {
                info_row(
                    ui,
                    "Resolution",
                    &format!("{} × {}", display.width, display.height),
                );
                info_row(ui, "Scale", &format!("{} DPI", display.dpi));
                ui.add_space(6.0);
                style::text_sb(
                    ui.painter(),
                    pos2(ui.cursor().min.x + 2.0, ui.cursor().min.y + 7.0),
                    Align2::LEFT_CENTER,
                    "WALLPAPER",
                    9.2,
                    FAINT,
                );
                ui.add_space(20.0);
                ComboBox::from_id_salt(format!("display-wallpaper-{}", display.id))
                    .selected_text(assigned)
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        for item in &config.library {
                            if ui
                                .selectable_label(assigned_id == item.id, &item.title)
                                .clicked()
                            {
                                self.target = display.id.clone();
                                self.select_or_apply(item.id.clone(), true);
                            }
                        }
                    });
                if has_assignment {
                    ui.add_space(8.0);
                    let (row, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
                    if button(
                        ui,
                        rect(row.left(), row.top(), row.width().min(226.0), 32.0),
                        "Use All-Monitor Wallpaper",
                        Some("reset"),
                        Tone::Neutral,
                    )
                    .clicked()
                    {
                        self.command(Command::ClearAssignment(display.id.clone()));
                    }
                }
            });
        }
    }

    fn settings(&mut self, ui: &mut Ui) {
        if ui.available_width() >= 760.0 {
            ui.columns(2, |cols| {
                self.settings_windows(&mut cols[0]);
                self.settings_performance(&mut cols[1]);
                self.settings_pausing(&mut cols[1]);
                self.settings_updates(&mut cols[0]);
                self.settings_rotation(&mut cols[1]);
                self.settings_schedule(&mut cols[1]);
                self.settings_shader(&mut cols[1]);
                self.settings_about(&mut cols[0]);
                self.settings_shortcuts(&mut cols[1]);
                self.settings_reset(&mut cols[0]);
            });
        } else {
            self.settings_windows(ui);
            self.settings_updates(ui);
            self.settings_performance(ui);
            self.settings_pausing(ui);
            self.settings_rotation(ui);
            self.settings_schedule(ui);
            self.settings_shader(ui);
            self.settings_shortcuts(ui);
            self.settings_about(ui);
            self.settings_reset(ui);
        }
    }

    fn settings_windows(&mut self, ui: &mut Ui) {
        group(ui, "Windows Integration", Some("settings"), None, |ui| {
            let startup = self.snapshot.startup;
            if setting_row(
                ui,
                "Start with Windows",
                Some("Launch Lunareth when you sign in."),
                startup,
            ) {
                self.command(Command::SetStartup(!startup));
            }
            let hotkey = self.snapshot.config.hotkey;
            if setting_row(
                ui,
                "Next Wallpaper Hotkey",
                Some("Press Ctrl + Alt + Right in any app."),
                hotkey,
            ) {
                self.command(Command::SetHotkey(!hotkey));
            }
            let hover_previews = self.snapshot.config.hover_previews;
            if setting_row(
                ui,
                "Animated Library Previews",
                Some("Off uses static images. Eco mode always uses static previews."),
                hover_previews,
            ) {
                self.command(Command::SetHoverPreviews(!hover_previews));
            }
            ui.add_space(6.0);
            let gap = 8.0;
            let width = ui.available_width();
            let half = (width - gap) / 2.0;
            let (row, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
            if button(
                ui,
                rect(row.left(), row.top(), half, 34.0),
                "Config Folder",
                Some("folder_open"),
                Tone::Neutral,
            )
            .on_hover_text("Open the Lunareth configuration folder")
            .clicked()
            {
                self.open_folder(config_dir());
            }
            if button(
                ui,
                rect(row.left() + half + gap, row.top(), half, 34.0),
                "Logs",
                Some("info"),
                Tone::Neutral,
            )
            .on_hover_text("Open the Lunareth diagnostic logs")
            .clicked()
            {
                self.open_folder(lunareth_shared::logs_dir());
            }
            ui.add_space(8.0);
            let (copy_row, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
            if button(
                ui,
                rect(copy_row.left(), copy_row.top(), width, 34.0),
                "Copy Bug Report",
                Some("check"),
                Tone::Ghost,
            )
            .on_hover_text("Copy a privacy-safe report with paths redacted")
            .clicked()
            {
                let snap = self.connected.then_some(&self.snapshot);
                let report = lunareth_shared::build_support_report(
                    lunareth_shared::updater::CURRENT_VERSION,
                    snap,
                );
                ui.ctx().copy_text(report);
                self.notice = Some((
                    "Bug report copied (paths redacted). Paste it in Discord or GitHub.".into(),
                    false,
                    Instant::now(),
                ));
            }
        });
    }

    fn settings_updates(&mut self, ui: &mut Ui) {
        group(ui, "Updates", Some("bolt"), None, |ui| {
            let auto_update = self.snapshot.config.auto_update;
            if setting_row(
                ui,
                "Automatic Update Checks",
                Some("Check GitHub releases on launch. Download and installation require your approval."),
                auto_update,
            ) {
                self.command(Command::SetAutoUpdate(!auto_update));
            }
            ui.add_space(4.0);
            info_row(
                ui,
                "Installed Version",
                &format!("v{}", lunareth_shared::updater::CURRENT_VERSION),
            );
            ui.add_space(6.0);
            let busy = matches!(
                self.update_state,
                UpdateState::Checking | UpdateState::Downloading { .. } | UpdateState::Opening
            );
            let (btn_row, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
            if button(
                ui,
                rect(btn_row.left(), btn_row.top(), btn_row.width(), 34.0),
                if busy {
                    "Checking for Updates…"
                } else {
                    "Check for Updates"
                },
                Some("reset"),
                if busy { Tone::Ghost } else { Tone::Neutral },
            )
            .clicked()
                && !busy
            {
                self.trigger_update_check(true, self.snapshot.config.auto_update);
            }
            match self.update_state.clone() {
                UpdateState::Idle => {}
                UpdateState::Checking => {
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
                    style::spinner(ui, pos2(r.left() + 14.0, r.center().y), 7.0, ACCENT);
                    style::text(
                        ui.painter(),
                        pos2(r.left() + 30.0, r.center().y),
                        Align2::LEFT_CENTER,
                        "Checking GitHub releases…",
                        11.8,
                        SOFT,
                    );
                }
                UpdateState::UpToDate => {
                    state_text(ui, "You are running the latest Lunareth release.", SUCCESS);
                }
                UpdateState::Available { info } => {
                    state_text(ui, &format!("Lunareth v{} is available.", info.version), WARN);
                    ui.label(RichText::new(format!("Installer · {:.1} MiB", info.installer_size as f64 / 1_048_576.0)).color(MUTED));
                    if ui.button("Download update").clicked() {
                        self.request_update_download(info);
                    }
                    if ui.link("Review official release").clicked()
                        && let Err(error) = open_url("https://github.com/deadnexus106/lunarethwallpaper/releases/latest")
                    {
                        self.notice = Some((error.to_string(), true, Instant::now()));
                    }
                }
                UpdateState::Downloading { info, bytes } => {
                    state_text(ui, &format!("Downloading v{}…", info.version), ACCENT);
                    ui.add(egui::ProgressBar::new((bytes as f32 / info.installer_size.max(1) as f32).clamp(0.0, 1.0)).show_percentage());
                }
                UpdateState::Ready { info, path } => {
                    state_text(ui, &format!("v{} downloaded · SHA-256 verified", info.version), SUCCESS);
                    ui.label(RichText::new("Open normal Windows Setup to install. Keep antivirus enabled; do not proceed if security software flags the installer.").color(MUTED).size(11.8));
                    if ui.button("Open Windows Setup").clicked() {
                        self.request_update_open(info, path);
                    }
                }
                UpdateState::Opening => {
                    state_text(ui, "Rechecking installer before opening Windows Setup…", ACCENT);
                }
                UpdateState::Failed(message) => {
                    state_text(ui, &message, DANGER);
                }
            }
        });
    }

    fn settings_performance(&mut self, ui: &mut Ui) {
        group(ui, "Performance", Some("bolt"), None, |ui| {
            let selected = self.snapshot.config.performance;
            ui.horizontal_wrapped(|ui| {
                for profile in PerformanceProfile::ALL {
                    if ui.selectable_label(selected == profile, profile.label()).clicked() {
                        self.command(Command::SetPerformance(profile));
                    }
                }
            });
            ui.label(RichText::new(match selected {
                PerformanceProfile::Custom => "Original adaptive playback and manual frame-rate settings.",
                PerformanceProfile::Eco => "Up to 15 FPS, smaller video targets, no hover previews, Battery Saver pausing.",
                PerformanceProfile::Balanced => "Up to 30 FPS with adaptive GPU limits.",
                PerformanceProfile::Quality => "Up to 60 FPS without the weak-GPU target cap.",
            }).color(MUTED).size(11.8));
            let t = &self.snapshot.telemetry;
            let fmt = |v: Option<f64>| v.map_or("Unavailable".into(), |v| format!("{v:.1} MiB"));
            ui.label(format!("Daemon working set: {}", fmt(t.ram_mb)));
            ui.label(format!("Daemon private commit: {}", fmt(t.private_mb)));
            ui.label(format!("Daemon peak private commit this session: {}", fmt(t.peak_private_mb)));
            if let Some((working, private)) = self.studio_memory {
                ui.label(format!("Studio working set: {working:.1} MiB · Private commit: {private:.1} MiB"));
            }
            if let Some(scale) = t.adaptive_scale {
                ui.label(format!("Adaptive frame-rate multiplier: {:.0}%", scale * 100.0));
            }
            ui.label(RichText::new("Private commit helps diagnose sustained memory growth; Windows may cache resident pages.").color(MUTED).size(11.0));
            let trim = self.snapshot.config.auto_trim_memory;
            if setting_row(ui, "Automatic RAM relief", Some("Trim Lunareth’s own working set above 100 MiB, at most once every two minutes."), trim) {
                self.command(Command::SetAutoTrimMemory(!trim));
            }
            ui.label(format!("Successful trims this session: {}", self.snapshot.telemetry.memory_trims));
            ui.label(RichText::new("Optional: trimming resident pages can cause brief playback stutter and does not fix memory leaks.").size(11.0).color(MUTED));
        });
    }

    fn settings_pausing(&mut self, ui: &mut Ui) {
        group(ui, "Automatic Pausing", Some("pause"), None, |ui| {
            let fullscreen = self.snapshot.config.pause_fullscreen;
            if setting_row(
                ui,
                "Fullscreen Apps",
                Some("Hold playback while a game or video fills the screen."),
                fullscreen,
            ) {
                self.command(Command::SetFullscreenPause(!fullscreen));
            }
            let battery = self.snapshot.config.pause_battery;
            if setting_row(
                ui,
                "Battery Saver",
                Some("Hold during Windows Battery Saver. Eco mode always pauses."),
                battery,
            ) {
                self.command(Command::SetBatteryPause(!battery));
            }
            ui.separator();
            ui.label("Pause for specific apps");
            let input = self.pause_apps_input.get_or_insert_with(|| self.snapshot.config.pause_apps.join(", "));
            ui.add(TextEdit::singleline(input).hint_text("game.exe, editor.exe"));
            ui.horizontal(|ui| {
                if ui.button("Save rules").clicked() {
                    let apps = lunareth_shared::normalize_pause_apps(self.pause_apps_input.take().unwrap_or_default().split(',').map(str::to_owned).collect());
                    self.command(Command::SetPauseApps(apps));
                }
                if ui.button("Clear rules").clicked() {
                    self.pause_apps_input = None;
                    self.command(Command::SetPauseApps(Vec::new()));
                }
            });
            ui.label(RichText::new("Playback pauses only when an exact listed executable is in the foreground.").size(11.0).color(MUTED));
        });
    }

    fn settings_rotation(&mut self, ui: &mut Ui) {
        group(ui, "Wallpaper Rotation", Some("shuffle"), None, |ui| {
            let minutes = self.snapshot.config.rotation_minutes;
            let enabled = minutes > 0;
            if setting_row(
                ui,
                "Rotate Automatically",
                Some("Change the wallpaper on a timer."),
                enabled,
            ) {
                self.command(Command::SetRotation(if enabled { 0 } else { 15 }));
            }
            if enabled {
                ui.add_space(6.0);
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
                style::text(
                    ui.painter(),
                    pos2(row.left() + 2.0, row.center().y),
                    Align2::LEFT_CENTER,
                    "Change Every",
                    12.2,
                    SOFT,
                );
                let combo_w = (row.width() - 108.0).max(110.0);
                let mut combo = child(
                    ui,
                    rect(row.left() + 104.0, row.top(), combo_w, 34.0),
                    "rotation-interval",
                );
                ComboBox::from_id_salt("rotation-interval-pick")
                    .selected_text(rotation_label(minutes.max(1)))
                    .width(combo_w)
                    .show_ui(&mut combo, |ui| {
                        for option in [1u32, 5, 10, 15, 30, 60, 120, 240, 1440] {
                            if ui
                                .selectable_label(minutes == option, rotation_label(option))
                                .clicked()
                            {
                                self.command(Command::SetRotation(option));
                            }
                        }
                    });
                ui.add_space(6.0);
                let shuffle = self.snapshot.config.shuffle;
                if setting_row(
                    ui,
                    "Shuffle Order",
                    Some("Pick a random wallpaper instead of library order."),
                    shuffle,
                ) {
                    self.command(Command::SetShuffle(!shuffle));
                }
            } else {
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Turn on rotation to choose an interval and shuffle order.")
                        .size(11.4)
                        .color(MUTED),
                );
            }
            ui.separator();
            ui.label("Rotation playlist");
            ui.label(RichText::new("Choose wallpapers for rotation, or clear the selection to use the entire library.").color(MUTED).size(11.4));
            let library = &self.snapshot.config.library;
            let mut playlist = self.snapshot.config.playlist.clone();
            let original = playlist.clone();
            if ui.button("Use entire library").clicked() {
                playlist.clear();
            }
            ScrollArea::vertical().id_salt("rotation-playlist").max_height(160.0).show(ui, |ui| {
                for item in library {
                    let mut included = playlist.contains(&item.id);
                    if ui.checkbox(&mut included, item.title.as_str()).changed() {
                        if included { playlist.push(item.id.clone()); }
                        else { playlist.retain(|id| id != &item.id); }
                    }
                }
            });
            if playlist != original { self.command(Command::SetPlaylist(playlist)); }
            ui.separator();
            ui.label("Saved playlists");
            ui.horizontal(|ui| {
                ui.add(TextEdit::singleline(&mut self.playlist_name).hint_text("Playlist name").desired_width(150.0));
                if ui.button("Save current").clicked() {
                    self.command(Command::SavePlaylist(self.playlist_name.clone()));
                }
            });
            for (name, count) in self.snapshot.config.saved_playlists.iter().map(|(n, ids)| (n.clone(), ids.len())).collect::<Vec<_>>() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{name} ({count})"));
                    if ui.small_button("Load").clicked() { self.command(Command::LoadPlaylist(name.clone())); }
                    if ui.small_button("Remove").clicked() { self.command(Command::DeletePlaylist(name.clone())); }
                });
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new("Rotation pauses while playback is paused.")
                    .size(11.0)
                    .color(FAINT),
            );
        });
    }

    fn settings_schedule(&mut self, ui: &mut Ui) {
        group(ui, "Daily wallpaper schedule", Some("clock"), None, |ui| {
            ui.label(RichText::new("Uses your PC's local time. A schedule takes priority over interval rotation; manual pause still applies.").color(MUTED).size(11.0));
            let mut schedule = self.snapshot.config.daily_schedule.clone();
            let original = schedule.clone();
            let items: Vec<_> = self.snapshot.config.library.iter().map(|item| (item.id.clone(), item.title.clone())).collect();
            if !items.iter().any(|(id, _)| *id == self.schedule_wallpaper) {
                self.schedule_wallpaper = items.first().map(|(id, _)| id.clone()).unwrap_or_default();
            }
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut self.schedule_hour).range(0..=23).suffix(" h"));
                ui.add(egui::DragValue::new(&mut self.schedule_minute).range(0..=59).suffix(" min"));
            });
            ComboBox::from_id_salt("daily-wallpaper").selected_text(items.iter().find(|(id, _)| *id == self.schedule_wallpaper).map_or("Select wallpaper", |(_, title)| title.as_str())).show_ui(ui, |ui| {
                for (id, title) in &items { ui.selectable_value(&mut self.schedule_wallpaper, id.clone(), title); }
            });
            let minute = self.schedule_hour * 60 + self.schedule_minute;
            if ui.add_enabled(!self.schedule_wallpaper.is_empty() && (schedule.len() < 24 || schedule.contains_key(&minute)), egui::Button::new("Set time")).clicked() {
                schedule.insert(minute, self.schedule_wallpaper.clone());
            }
            for (minute, id) in original.iter() {
                let label = items.iter().find(|(key, _)| key == id).map_or("Unavailable", |(_, title)| title.as_str());
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{:02}:{:02} · {label}", minute / 60, minute % 60));
                    if ui.small_button("Remove").clicked() { schedule.remove(minute); }
                });
            }
            if !schedule.is_empty() && ui.small_button("Clear schedule").clicked() { schedule.clear(); }
            if schedule != original { self.command(Command::SetSchedule(schedule)); }
        });
    }

    fn settings_shader(&mut self, ui: &mut Ui) {
        group(ui, "Shader Playback", Some("shaders"), None, |ui| {
            let mut speed = self.speed;
            let committed = slider_block(
                ui,
                "Playback Speed",
                &format!("{speed:.2}×"),
                &mut speed,
                0.1..=3.0,
                "shader-speed",
            );
            self.speed = speed;
            if committed && (self.speed - self.snapshot.config.shader_speed).abs() > f32::EPSILON {
                self.command(Command::SetShaderSpeed(self.speed));
            }
            ui.add_space(6.0);
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
            style::text(
                ui.painter(),
                pos2(row.left() + 2.0, row.center().y),
                Align2::LEFT_CENTER,
                "Tint Color",
                12.2,
                SOFT,
            );
            let mut picker = child(
                ui,
                rect(row.right() - 166.0, row.center().y - 14.0, 34.0, 28.0),
                "tint-picker",
            );
            let response = picker.color_edit_button_srgb(&mut self.color);
            if slider_commit(ui, &response) && self.color != self.snapshot.config.shader_color {
                self.command(Command::SetShaderColor(self.color));
            }
            if button(
                ui,
                rect(row.right() - 126.0, row.center().y - 14.0, 126.0, 28.0),
                "Reset Tint",
                Some("reset"),
                Tone::Ghost,
            )
            .clicked()
            {
                self.color = [255; 3];
                self.command(Command::SetShaderColor(self.color));
            }
        });
    }

    fn settings_shortcuts(&mut self, ui: &mut Ui) {
        group(ui, "Keyboard Shortcuts", Some("info"), None, |ui| {
            for (label, keys) in [
                ("Search", "Ctrl + F"),
                ("Pause / Resume", "Space"),
                ("Next Wallpaper", "Ctrl + Right"),
                ("Mute", "Ctrl + M"),
                ("Switch Page", "Ctrl + 1…6"),
            ] {
                shortcut_row(ui, label, keys);
            }
        });
    }

    fn settings_about(&mut self, ui: &mut Ui) {
        group(ui, "About Lunareth", None, None, |ui| {
            let (head, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
            let logo = rect(head.left(), head.top() + 2.0, 44.0, 44.0);
            ui.put(
                logo,
                egui::Image::from_bytes(
                    "bytes://lunareth-brand.png",
                    include_bytes!("../../../assets/brand/lunareth_logo_512.png"),
                )
                .fit_to_exact_size(logo.size())
                .corner_radius(11),
            );
            style::text_sb(
                ui.painter(),
                pos2(logo.right() + 12.0, head.top() + 15.0),
                Align2::LEFT_CENTER,
                "Lunareth Studio",
                15.0,
                TEXT,
            );
            style::text(
                ui.painter(),
                pos2(logo.right() + 12.0, head.top() + 34.0),
                Align2::LEFT_CENTER,
                &format!(
                    "Version {} · Live wallpapers for Windows",
                    lunareth_shared::updater::CURRENT_VERSION
                ),
                11.0,
                MUTED,
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new("Videos and shaders as lightweight live wallpapers.")
                    .size(11.6)
                    .color(MUTED),
            );
            ui.add_space(8.0);
            let gap = 8.0;
            let width = ui.available_width();
            let half = (width - gap) / 2.0;
            let (row, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
            if button(
                ui,
                rect(row.left(), row.top(), half, 34.0),
                "GitHub",
                Some("external"),
                Tone::Neutral,
            )
            .clicked()
                && let Err(error) = open_url("https://github.com/deadnexus106/lunarethwallpaper")
            {
                self.external_error(error.to_string());
            }
            if button(
                ui,
                rect(row.left() + half + gap, row.top(), half, 34.0),
                "Discord",
                None,
                Tone::Neutral,
            )
            .clicked()
                && let Err(error) = open_discord()
            {
                self.external_error(error.to_string());
            }
        });
    }

    fn settings_reset(&mut self, ui: &mut Ui) {
        group(ui, "Library data", Some("folder_open"), None, |ui| {
            ui.label(RichText::new("Settings and backups are stored outside the installation folder. Keep original wallpaper files in a permanent location.").size(12.0).color(MUTED));
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(self.connected, egui::Button::new("Export configuration")).clicked()
                    && let Some(path) = rfd::FileDialog::new().add_filter("Lunareth backup", &["json"]).set_file_name("lunareth-backup.json").save_file()
                {
                    match self.snapshot.config.export_backup(&path) {
                        Ok(()) => self.notice = Some(("Configuration exported".into(), false, Instant::now())),
                        Err(error) => self.external_error(error.to_string()),
                    }
                }
                if ui.add_enabled(self.connected, egui::Button::new("Restore configuration…")).clicked()
                    && let Some(path) = rfd::FileDialog::new().add_filter("Lunareth backup", &["json"]).pick_file()
                { self.dialog = Some(Dialog::RestoreBackup(path)); }
            });
            ui.label(RichText::new("Configuration backups contain library paths and settings, not the video files; keep them private.").color(MUTED).size(11.0));
            if ui.button("Open data and backups").clicked() {
                self.open_folder(config_dir());
            }
        });
        group(ui, "Reset", Some("reset"), None, |ui| {
            ui.label(
                RichText::new(
                    "Restore default playback and layout settings. Your wallpaper library and assignments stay untouched.",
                )
                .size(11.4)
                .color(MUTED),
            );
            ui.add_space(10.0);
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
            if button(
                ui,
                rect(row.left(), row.top(), row.width().min(210.0), 34.0),
                "Reset Preferences…",
                Some("reset"),
                Tone::Neutral,
            )
            .clicked()
            {
                self.dialog = Some(Dialog::ResetPreferences);
            }
        });
    }

    fn open_folder(&mut self, dir: anyhow::Result<std::path::PathBuf>) {
        let result = dir.and_then(|path| {
            std::fs::create_dir_all(&path)?;
            let explorer = system_executable("explorer.exe")?;
            Process::new(explorer).arg(path).spawn()?;
            Ok(())
        });
        if let Err(error) = result {
            self.external_error(error.to_string());
        }
    }

    pub(super) fn draw_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        match &dialog {
            Dialog::Rename { id, .. } | Dialog::Remove { id, .. }
                if self.snapshot.config.wallpaper(id).is_none() =>
            {
                return;
            }
            _ => {}
        }
        let screen = ctx.content_rect();
        let _ = egui::Area::new(egui::Id::unique("lunareth-modal-backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(screen.size(), Sense::hover());
                ui.painter()
                    .rect_filled(r, 0.0, Color32::from_black_alpha(160));
            });
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut confirmed: Option<Command> = None;
        let (icon_name, title, subtitle) = match &dialog {
            Dialog::Rename { .. } => (
                "edit",
                "Rename Wallpaper",
                "Choose a new name for this wallpaper.",
            ),
            Dialog::Remove { .. } => (
                "trash",
                "Remove Wallpaper",
                "The original file stays on your disk.",
            ),
            Dialog::RestoreBackup(_) => ("folder_open", "Restore Configuration", "Replace settings and library references from this backup."),
            Dialog::ResetPreferences => (
                "reset",
                "Reset Preferences",
                "Restore default Lunareth settings.",
            ),
        };
        let modal = egui::Area::new(egui::Id::unique("lunareth-modal"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgb(31, 34, 40))
                    .stroke(Stroke::new(
                        1.0,
                        Color32::from_rgba_unmultiplied(186, 255, 229, 76),
                    ))
                    .corner_radius(18)
                    .inner_margin(22)
                    .show(ui, |ui| {
                        ui.set_width(360.0);
                        let inner_w = 360.0;
                        let (head, _) = ui.allocate_exact_size(vec2(inner_w, 44.0), Sense::hover());
                        let icon_box = rect(head.left(), head.top(), 40.0, 40.0);
                        style::glass(ui.painter(), icon_box, 12);
                        icon(
                            ui,
                            Rect::from_center_size(icon_box.center(), Vec2::splat(20.0)),
                            icon_name,
                        );
                        style::text_sb(
                            ui.painter(),
                            pos2(head.left() + 54.0, head.top() + 12.0),
                            Align2::LEFT_CENTER,
                            title,
                            17.5,
                            TEXT,
                        );
                        style::text(
                            ui.painter(),
                            pos2(head.left() + 54.0, head.top() + 31.0),
                            Align2::LEFT_CENTER,
                            subtitle,
                            11.5,
                            MUTED,
                        );
                        ui.add_space(16.0);
                        match &mut dialog {
                            Dialog::Rename { id, title, focus } => {
                                let (field_r, _) = ui
                                    .allocate_exact_size(vec2(inner_w, 42.0), Sense::hover());
                                style::panel(ui.painter(), field_r, 10);
                                let field = ui.put(
                                    rect(
                                        field_r.left() + 12.0,
                                        field_r.top() + 5.0,
                                        field_r.width() - 24.0,
                                        32.0,
                                    ),
                                    TextEdit::singleline(title)
                                        .frame(egui::Frame::NONE)
                                        .desired_width(f32::INFINITY)
                                        .align(Align2::LEFT_CENTER),
                                );
                                if !*focus {
                                    field.request_focus();
                                    *focus = true;
                                }
                                if field.has_focus() {
                                    ui.painter().rect_stroke(
                                        field_r,
                                        10,
                                        Stroke::new(1.2, ACCENT),
                                        StrokeKind::Inside,
                                    );
                                }
                                let enter =
                                    field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                                let (cancel, save) =
                                    dialog_buttons(ui, inner_w, "Save Name", Tone::Primary);
                                if cancel {
                                    close = true;
                                }
                                if (save || enter) && !title.trim().is_empty() {
                                    confirmed = Some(Command::Rename {
                                        id: id.clone(),
                                        title: title.trim().to_string(),
                                    });
                                }
                            }
                            Dialog::Remove { id, title } => {
                                ui.label(
                                    RichText::new(format!(
                                        "Remove “{}” from your library?",
                                        title
                                    ))
                                    .size(12.5)
                                    .color(SOFT),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new("You can add the file again at any time.")
                                        .size(11.4)
                                        .color(MUTED),
                                );
                                let (cancel, remove) =
                                    dialog_buttons(ui, inner_w, "Remove", Tone::Danger);
                                if cancel {
                                    close = true;
                                }
                                if remove {
                                    confirmed = Some(Command::Remove(id.clone()));
                                }
                            }
                            Dialog::RestoreBackup(path) => {
                                ui.label(RichText::new("The current configuration will be backed up. Original media files are never deleted. All referenced media must still exist.").color(SOFT));
                                let (cancel, restore) = dialog_buttons(ui, inner_w, "Restore", Tone::Danger);
                                if cancel { close = true; }
                                if restore { confirmed = Some(Command::RestoreBackup(path.clone())); }
                            }
                            Dialog::ResetPreferences => {
                                ui.label(
                                    RichText::new(
                                        "This restores volume, frame rate, scaling, pause, rotation, tint, and update preferences.",
                                    )
                                    .size(12.2)
                                    .color(SOFT),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new("Your wallpaper library and assignments stay.")
                                        .size(11.4)
                                        .color(MUTED),
                                );
                                let (cancel, reset) =
                                    dialog_buttons(ui, inner_w, "Reset Preferences", Tone::Danger);
                                if cancel {
                                    close = true;
                                }
                                if reset {
                                    confirmed = Some(Command::ResetSettings);
                                }
                            }
                        }
                    });
            });
        let modal_rect = modal.response.rect;
        let clicked_outside = ctx.input(|i| {
            i.pointer.primary_clicked()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|pos| !modal_rect.contains(pos))
        });
        if close || clicked_outside {
            self.dialog = None;
        } else if let Some(command) = confirmed {
            self.command(command);
        } else {
            self.dialog = Some(dialog);
        }
    }

    pub(super) fn notifications(&mut self, ui: &mut Ui, area: Rect) {
        let fallback = if self.connected {
            self.snapshot
                .telemetry
                .error
                .as_deref()
                .map(|error| (error, true))
        } else if let Some(error) = self.connection_error.as_deref() {
            Some((error, true))
        } else {
            Some(("Connecting to the wallpaper daemon…", false))
        };
        let dismissible = self.notice.as_ref().is_some_and(|(_, error, time)| {
            time.elapsed() < Duration::from_secs(if *error { 14 } else { 4 })
        });
        let current = self
            .notice
            .as_ref()
            .and_then(|(message, error, time)| {
                (time.elapsed() < Duration::from_secs(if *error { 14 } else { 4 }))
                    .then_some((message.as_str(), *error))
            })
            .or(fallback);
        let Some((message, error)) = current else {
            return;
        };
        let width = (area.width() - 24.0).clamp(260.0, 460.0);
        let r = rect(
            area.center().x - width * 0.5,
            area.bottom() - 54.0,
            width,
            42.0,
        );
        let mut top = child(ui, r, "notice");
        top.set_clip_rect(r);
        style::soft_shadow(top.painter(), r, 13);
        top.painter().rect(
            r,
            13,
            Color32::from_rgb(29, 30, 31),
            Stroke::new(
                1.0,
                if error {
                    Color32::from_rgba_unmultiplied(255, 167, 167, 128)
                } else {
                    EDGE
                },
            ),
            StrokeKind::Inside,
        );
        let accent = if error { DANGER } else { ACCENT };
        top.painter().rect_filled(
            rect(r.left(), r.top() + 10.0, 3.0, r.height() - 20.0),
            2,
            accent,
        );
        top.painter()
            .circle_filled(pos2(r.left() + 18.0, r.center().y), 3.5, accent);
        let text_rect = rect(
            r.left() + 30.0,
            r.top() + 1.0,
            r.width() - if dismissible { 66.0 } else { 42.0 },
            r.height() - 2.0,
        );
        style::clipped_text(
            top.painter(),
            text_rect,
            message,
            12.0,
            if error {
                Color32::from_rgb(255, 196, 204)
            } else {
                TEXT
            },
        );
        let mut dismiss = false;
        if dismissible
            && button(
                &mut top,
                rect(r.right() - 32.0, r.center().y - 13.0, 26.0, 26.0),
                "",
                Some("win_close"),
                Tone::Ghost,
            )
            .on_hover_text("Dismiss")
            .clicked()
        {
            dismiss = true;
        }
        top.interact(text_rect, top.scope_id().with("message"), Sense::hover())
            .on_hover_text(message);
        if dismiss {
            self.notice = None;
        }
    }

    pub(super) fn external_error(&mut self, message: String) {
        self.notice = Some((message, true, Instant::now()));
    }
}

fn color_lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    Color32::from(egui::lerp(
        egui::Rgba::from(a)..=egui::Rgba::from(b),
        t.clamp(0.0, 1.0),
    ))
}

fn filter_width(ui: &Ui, label: &str, count: usize) -> f32 {
    let p = ui.painter();
    let label_w = p
        .layout_no_wrap(label.into(), FontId::new(12.2, style::semibold()), TEXT)
        .size()
        .x;
    let count_w = p
        .layout_no_wrap(
            count.to_string(),
            FontId::new(10.6, style::semibold()),
            MUTED,
        )
        .size()
        .x;
    label_w + 6.0 + count_w + 26.0
}

fn filter_tab(ui: &mut Ui, r: Rect, label: &str, count: usize, selected: bool) -> bool {
    let response = ui.interact(r, ui.scope_id().with(("filter", label)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.10);
    let p = ui.painter();
    if selected {
        style::accent_fill(p, r, 9, true);
    } else if hover > 0.0 {
        p.rect(
            r,
            9,
            Color32::from_white_alpha((hover * 10.0) as u8),
            Stroke::new(1.0, Color32::from_white_alpha((hover * 20.0) as u8)),
            StrokeKind::Inside,
        );
    }
    let count_text = count.to_string();
    let label_w = p
        .layout_no_wrap(label.into(), FontId::new(12.2, style::semibold()), TEXT)
        .size()
        .x;
    let count_w = p
        .layout_no_wrap(
            count_text.clone(),
            FontId::new(10.6, style::semibold()),
            MUTED,
        )
        .size()
        .x;
    let total = label_w + 6.0 + count_w;
    let start = r.center().x - total / 2.0;
    style::text_family(
        p,
        pos2(start, r.center().y),
        Align2::LEFT_CENTER,
        label,
        12.2,
        if selected { Color32::WHITE } else { SOFT },
        style::semibold(),
    );
    style::text_family(
        p,
        pos2(start + label_w + 6.0, r.center().y),
        Align2::LEFT_CENTER,
        &count_text,
        10.6,
        if selected {
            Color32::from_white_alpha(200)
        } else {
            FAINT
        },
        style::semibold(),
    );
    response.clicked()
}

fn slider_commit(ui: &Ui, response: &egui::Response) -> bool {
    response.drag_stopped()
        || response.clicked()
        || (response.changed() && !ui.input(|input| input.pointer.any_down()))
}

fn slider_block(
    ui: &mut Ui,
    label: &str,
    value_text: &str,
    value: &mut f32,
    range: RangeInclusive<f32>,
    key: &str,
) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    style::text(
        ui.painter(),
        pos2(r.left() + 2.0, r.top() + 9.0),
        Align2::LEFT_CENTER,
        label,
        12.2,
        SOFT,
    );
    style::text_sb(
        ui.painter(),
        pos2(r.right() - 2.0, r.top() + 9.0),
        Align2::RIGHT_CENTER,
        value_text,
        11.8,
        TEXT,
    );
    let result = style::slider(
        ui,
        rect(r.left(), r.top() + 20.0, r.width(), 22.0),
        value,
        range,
        key,
        label,
    );
    slider_commit(ui, &result)
}

fn segment(ui: &mut Ui, r: Rect, index: usize, count: usize, label: &str, selected: bool) -> bool {
    let gap = 4.0;
    let w = (r.width() - gap * (count as f32 - 1.0)) / count as f32;
    let seg = rect(r.left() + index as f32 * (w + gap), r.top(), w, r.height());
    let response = ui.interact(seg, ui.scope_id().with(("segment", label)), Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, label));
    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.08);
    let p = ui.painter();
    if selected {
        style::accent_fill(p, seg, 7, false);
    } else {
        p.rect(
            seg,
            7,
            Color32::from_rgb(31, 32, 33),
            Stroke::new(1.0, EDGE),
            StrokeKind::Inside,
        );
        if hover > 0.0 {
            p.rect_filled(seg, 7, Color32::from_white_alpha((hover * 14.0) as u8));
        }
    }
    style::text_family(
        p,
        seg.center(),
        Align2::CENTER_CENTER,
        label,
        10.8,
        if selected {
            ON_ACCENT
        } else if response.hovered() {
            TEXT
        } else {
            SOFT
        },
        style::semibold(),
    );
    response.clicked()
}

fn section_heading(ui: &Ui, r: Rect, symbol: &str, title: &str) {
    icon(
        ui,
        rect(r.left() + 14.0, r.top() + 13.0, 17.0, 17.0),
        symbol,
    );
    style::text_sb(
        ui.painter(),
        pos2(r.left() + 39.0, r.top() + 21.5),
        Align2::LEFT_CENTER,
        title,
        14.0,
        TEXT,
    );
}

fn group(
    ui: &mut Ui,
    title: &str,
    symbol: Option<&str>,
    badge: Option<&str>,
    content: impl FnOnce(&mut Ui),
) {
    egui::Frame::new()
        .fill(Color32::from_rgb(29, 30, 31))
        .stroke(Stroke::new(1.0, EDGE))
        .corner_radius(8)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_min_width((ui.available_width() - 10.0).max(180.0));
            let (head, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
            let tx = if let Some(symbol) = symbol {
                icon(
                    ui,
                    rect(head.left(), head.center().y - 9.0, 18.0, 18.0),
                    symbol,
                );
                head.left() + 27.0
            } else {
                head.left()
            };
            style::text_sb(
                ui.painter(),
                pos2(tx, head.center().y),
                Align2::LEFT_CENTER,
                title,
                14.2,
                TEXT,
            );
            if let Some(badge) = badge {
                let bw = ui
                    .painter()
                    .layout_no_wrap(badge.into(), FontId::new(9.6, style::semibold()), ACCENT)
                    .size()
                    .x
                    + 18.0;
                let br = rect(head.right() - bw, head.center().y - 10.0, bw, 20.0);
                ui.painter().rect(
                    br,
                    10,
                    Color32::from_rgba_unmultiplied(186, 255, 229, 24),
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(186, 255, 229, 70)),
                    StrokeKind::Inside,
                );
                style::text_sb(
                    ui.painter(),
                    br.center(),
                    Align2::CENTER_CENTER,
                    badge,
                    9.6,
                    ACCENT,
                );
            }
            ui.add_space(10.0);
            content(ui);
        });
    ui.add_space(12.0);
}

fn setting_row(ui: &mut Ui, label: &str, description: Option<&str>, enabled: bool) -> bool {
    let height = if description.is_some() { 44.0 } else { 32.0 };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let bg = ui.painter().add(egui::Shape::Noop);
    let switch = rect(r.right() - 42.0, r.center().y - 11.0, 38.0, 22.0);
    let row_area = Rect::from_min_max(r.min, pos2(switch.left() - 8.0, r.bottom()));
    let row_response = ui.interact(
        row_area,
        ui.scope_id().with(("setting-row", label)),
        Sense::click(),
    );
    row_response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, enabled, label));
    let switch_response = toggle(ui, switch, label, enabled);
    let p = ui.painter();
    if let Some(description) = description {
        style::text(
            p,
            pos2(r.left() + 6.0, r.top() + 14.0),
            Align2::LEFT_CENTER,
            label,
            13.0,
            TEXT,
        );
        style::text(
            p,
            pos2(r.left() + 6.0, r.top() + 31.0),
            Align2::LEFT_CENTER,
            description,
            11.0,
            MUTED,
        );
    } else {
        style::text(
            p,
            pos2(r.left() + 6.0, r.center().y),
            Align2::LEFT_CENTER,
            label,
            13.0,
            TEXT,
        );
    }
    if row_response.hovered() || row_response.has_focus() || switch_response.hovered() {
        p.set(
            bg,
            egui::Shape::rect_filled(r, CornerRadius::same(8), Color32::from_white_alpha(8)),
        );
    }
    switch_response.clicked() || row_response.clicked()
}

fn info_row(ui: &mut Ui, label: &str, value: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    style::text(
        ui.painter(),
        pos2(r.left() + 2.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        12.0,
        MUTED,
    );
    style::text_sb(
        ui.painter(),
        pos2(r.right() - 2.0, r.center().y),
        Align2::RIGHT_CENTER,
        value,
        12.0,
        TEXT,
    );
}

fn state_text(ui: &mut Ui, message: &str, color: Color32) {
    let galley = ui.painter().layout(
        message.to_string(),
        FontId::proportional(11.6),
        color,
        ui.available_width(),
    );
    let (r, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), galley.size().y + 8.0),
        Sense::hover(),
    );
    ui.painter()
        .galley(pos2(r.left() + 2.0, r.top() + 4.0), galley, color);
}

fn level_meter(ui: &mut Ui, name: &str, value: f32, index: usize) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    let target =
        ui.ctx()
            .animate_value_with_time(ui.scope_id().with(("meter", index)), value, 0.12);
    let p = ui.painter();
    style::text(
        p,
        pos2(r.left() + 2.0, r.center().y),
        Align2::LEFT_CENTER,
        name,
        11.8,
        SOFT,
    );
    let value_w = 36.0;
    let bar_x = r.left() + 58.0;
    let bar_w = (r.width() - 58.0 - value_w - 8.0).max(40.0);
    let bar = rect(bar_x, r.center().y - 4.0, bar_w, 8.0);
    style::progress(p, bar, target.max(0.012));
    style::text_sb(
        p,
        pos2(r.right() - 2.0, r.center().y),
        Align2::RIGHT_CENTER,
        &format!("{:.0}%", target * 100.0),
        11.2,
        TEXT,
    );
}

fn shortcut_row(ui: &mut Ui, label: &str, keys: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    let p = ui.painter();
    style::text(
        p,
        pos2(r.left() + 2.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        12.0,
        SOFT,
    );
    let kw = p
        .layout_no_wrap(keys.into(), FontId::new(10.4, style::semibold()), TEXT)
        .size()
        .x
        + 16.0;
    let kr = rect(r.right() - kw, r.center().y - 10.0, kw, 20.0);
    p.rect(
        kr,
        6,
        Color32::from_rgb(32, 33, 34),
        Stroke::new(1.0, EDGE),
        StrokeKind::Inside,
    );
    style::text_family(
        p,
        kr.center(),
        Align2::CENTER_CENTER,
        keys,
        10.4,
        TEXT,
        style::semibold(),
    );
}

fn dialog_buttons(ui: &mut Ui, inner_w: f32, confirm_label: &str, tone: Tone) -> (bool, bool) {
    ui.add_space(14.0);
    let (row, _) = ui.allocate_exact_size(vec2(inner_w, 38.0), Sense::hover());
    let gap = 10.0;
    let bw = (inner_w - gap) / 2.0;
    let cancel = button(
        ui,
        rect(row.left(), row.top(), bw, 38.0),
        "Cancel",
        None,
        Tone::Neutral,
    )
    .clicked();
    let confirm = button(
        ui,
        rect(row.left() + bw + gap, row.top(), bw, 38.0),
        confirm_label,
        None,
        tone,
    )
    .clicked();
    (cancel, confirm)
}

fn rotation_label(minutes: u32) -> String {
    if minutes >= 60 && minutes.is_multiple_of(60) {
        let hours = minutes / 60;
        if hours == 1 {
            "1 hour".into()
        } else {
            format!("{hours} hours")
        }
    } else if minutes == 1 {
        "1 minute".into()
    } else {
        format!("{minutes} minutes")
    }
}
