//! Attachments in the conversation: what the user drops on the window or
//! pastes into the composer, the chips the composer shows for them, the
//! pictures under a message that carried some, and the viewer a click on
//! one opens.
//!
//! The window never reads, hashes or decodes a file. A drop or a paste
//! becomes [`Command::StageAttachment`], and the chip waits with a spinner
//! for [`polywright_core::Event::AttachmentStaged`]; a picture's pixels come
//! from the worker too, and are made a texture once.
//!
//! ```ignore
//! attachments::take_input(ui.ctx(), focused, &mut ui_state.attachments, out);
//! attachments::chips(ui, model, &mut ui_state.attachments, out);
//! let staged = attachments::take(model, &mut ui_state.attachments);
//! ```

use std::collections::BTreeMap;
use std::path::Path;

use eframe::egui::{
    self, Align, Color32, ColorImage, CornerRadius, Id, Layout, Margin, Rect, Sense, Stroke,
    TextureHandle, TextureOptions, Ui, vec2,
};
use polywright_core::Command;
use polywright_core::attachment::{AttachmentSource, StagedAttachment};
use polywright_core::conversation::Attachment;
use polywright_core::project_file::PictureLoad;

use super::Out;
use crate::icons::{self, Icon};
use crate::model::Model;
use crate::theme::{Text, colors, radius, space};
use crate::widgets::{IconButton, Size, dialog_close, spinner};

/// What the composer says while files are dragged over the window.
pub(crate) const DROP_HINT: &str = "Drop to attach";

/// What a chip's remove button is called.
pub(crate) const REMOVE: &str = "Remove attachment";

/// What the viewer's close button is called.
pub(crate) const CLOSE_VIEWER: &str = "Close";

/// What a picture pasted from the clipboard is called until the worker
/// names it.
pub(crate) const PASTED: &str = "Pasted image";

/// The side of a chip's thumbnail.
pub(crate) const CHIP: f32 = 44.0;

/// The tallest a picture under a message is drawn.
pub(crate) const IN_MESSAGE: f32 = 120.0;

/// Where the composer says whether its field has focus, for paste.
pub(crate) fn focus_id() -> Id {
    Id::unique("polywright-composer-focused")
}

/// One attachment the composer holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Chip {
    /// The window's id for it, which the worker's answer carries.
    pub(crate) id: u64,
    /// Its name, until the worker names it.
    pub(crate) name: String,
}

/// What the window keeps of attachments between frames.
#[derive(Default)]
pub(crate) struct AttachmentsUi {
    /// What the composer holds, in the order added.
    pub(crate) chips: Vec<Chip>,
    /// The id the next one gets.
    next: u64,
    /// The attachment the viewer shows, while it is open.
    pub(crate) viewing: Option<Attachment>,
    /// Pictures made textures, by their bytes' SHA-256.
    textures: BTreeMap<String, TextureHandle>,
}

impl AttachmentsUi {
    /// Hold `name` in the composer, and ask the worker to stage `source`.
    pub(crate) fn stage(&mut self, name: String, source: AttachmentSource, out: &mut Out<'_>) {
        let id = self.next;
        self.next += 1;
        self.chips.push(Chip { id, name });
        out.outbox.push(Command::StageAttachment { id, source });
    }
}

/// Whether what the composer holds can be sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Held {
    /// Nothing.
    Nothing,
    /// Something, every one staged.
    Ready,
    /// Something the worker is still staging: Send waits for it.
    Staging,
}

/// Whether what `state` holds can be sent.
pub(crate) fn held(model: &Model, state: &AttachmentsUi) -> Held {
    let staged = &model.attachments.staged;
    if state
        .chips
        .iter()
        .any(|chip| !staged.contains_key(&chip.id))
    {
        return Held::Staging;
    }
    match state
        .chips
        .iter()
        .any(|chip| matches!(staged.get(&chip.id), Some(Ok(_))))
    {
        true => Held::Ready,
        false => Held::Nothing,
    }
}

/// What the composer holds that the worker staged, in order, letting go of
/// every chip.
pub(crate) fn take(model: &Model, state: &mut AttachmentsUi) -> Vec<StagedAttachment> {
    std::mem::take(&mut state.chips)
        .into_iter()
        .filter_map(|chip| match model.attachments.staged.get(&chip.id) {
            Some(Ok(staged)) => Some(staged.clone()),
            _ => None,
        })
        .collect()
}

/// Stage what was dropped on the window this frame, and the pictures
/// pasted while the composer's field had focus (`focused`).
pub(crate) fn take_input(
    ctx: &egui::Context,
    focused: bool,
    state: &mut AttachmentsUi,
    out: &mut Out<'_>,
) {
    let (dropped, pasted) = ctx.input(|input| {
        let pasted: Vec<_> = input
            .events
            .iter()
            .filter_map(|event| match event {
                egui::Event::PasteImage(image) if focused => Some(image.clone()),
                _ => None,
            })
            .collect();
        (input.raw.dropped_files.clone(), pasted)
    });
    for file in dropped {
        let path = file.path().to_path_buf();
        if path.as_os_str().is_empty() {
            continue;
        }
        state.stage(file_name(&path), AttachmentSource::File(path), out);
    }
    for image in pasted {
        let [width, height] = image.size;
        let rgba: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
        let source = AttachmentSource::Pixels {
            width: width as u32,
            height: height as u32,
            rgba: rgba.into(),
        };
        state.stage(PASTED.to_string(), source, out);
    }
}

/// The last part of `path`.
fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The icon for a file of type `mime`, or, before its type is known, called
/// `name`.
pub(crate) fn icon_for(mime: Option<&str>, name: &str) -> Icon {
    let extension = name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase());
    let family = match mime {
        Some(mime) => mime.split('/').next().unwrap_or_default().to_string(),
        None => match extension.as_deref() {
            Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "svg") => "image",
            Some("mp4" | "mov" | "webm" | "mkv") => "video",
            Some("wav" | "mp3" | "m4a" | "aac" | "flac" | "ogg") => "audio",
            Some("glb" | "gltf" | "obj" | "stl" | "fbx" | "usdz") => "model",
            _ => "",
        }
        .to_string(),
    };
    match family.as_str() {
        "image" => Icon::Picture,
        "video" => Icon::Film,
        "audio" => Icon::Sound,
        "model" => Icon::Cube,
        _ => Icon::File,
    }
}

/// The types of picture the worker decodes.
const SHOWN: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// The texture of the picture of type `mime` whose bytes hash to `sha256`,
/// kept at `path`:
/// made once the worker has decoded it, and asked for the first time it is
/// wanted. `None` until then, or when it isn't a picture PolyWright shows.
pub(crate) fn texture(
    ctx: &egui::Context,
    model: &Model,
    state: &mut AttachmentsUi,
    out: &mut Out<'_>,
    (sha256, mime, path): (&str, &str, &str),
) -> Option<TextureHandle> {
    if !SHOWN.contains(&mime) {
        return None;
    }
    if let Some(texture) = state.textures.get(sha256) {
        return Some(texture.clone());
    }
    let asked = out.outbox.iter().any(|command| {
        matches!(command, Command::LoadAttachmentPicture { sha256: s, .. } if s == sha256)
    });
    let picture = match model.attachments.pictures.get(sha256) {
        Some(Some(PictureLoad::Ready(picture))) => picture,
        Some(_) => return None,
        None if asked => return None,
        None => {
            out.outbox.push(Command::LoadAttachmentPicture {
                sha256: sha256.to_string(),
                path: path.to_string(),
            });
            return None;
        }
    };
    let size = [picture.width as usize, picture.height as usize];
    let image = ColorImage::from_rgba_unmultiplied(size, &picture.rgba);
    let name = format!("attachment-{sha256}");
    let texture = panel_egui::texture::load(ctx, name, image, TextureOptions::LINEAR);
    state.textures.insert(sha256.to_string(), texture.clone());
    Some(texture)
}

/// The composer's chips: a thumbnail or an icon each, with its name, a
/// spinner while the worker stages it, why it couldn't when it couldn't,
/// and a button that removes it.
pub(crate) fn chips(ui: &mut Ui, model: &Model, state: &mut AttachmentsUi, out: &mut Out<'_>) {
    if state.chips.is_empty() {
        return;
    }
    let mut removed = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(space::S8, space::S8);
        for chip in state.chips.clone() {
            let staged = model.attachments.staged.get(&chip.id).cloned();
            if chip_ui(ui, model, state, out, (&chip, staged.as_ref())) {
                removed = Some(chip.id);
            }
        }
    });
    if let Some(id) = removed {
        state.chips.retain(|chip| chip.id != id);
    }
    ui.add_space(space::S8);
}

/// One chip. Returns whether its remove button was clicked.
fn chip_ui(
    ui: &mut Ui,
    model: &Model,
    state: &mut AttachmentsUi,
    out: &mut Out<'_>,
    (chip, staged): (&Chip, Option<&Result<StagedAttachment, String>>),
) -> bool {
    let p = colors(ui);
    let failed = matches!(staged, Some(Err(_)));
    let stroke = match failed {
        true => p.danger,
        false => p.border,
    };
    let frame = egui::Frame::NONE
        .fill(p.raised)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin::same(space::S4 as i8));
    let mut remove = false;
    let response = frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            let (rect, _) = ui.allocate_exact_size(vec2(CHIP, CHIP), Sense::hover());
            match staged {
                None => {
                    let icon = icon_for(None, &chip.name);
                    tile(ui, rect, icon, p.text_tertiary);
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                    child.centered_and_justified(|ui| spinner(ui, 16.0));
                }
                Some(Err(_)) => tile(ui, rect, Icon::Warning, p.danger),
                Some(Ok(staged)) => {
                    let key = (
                        staged.blob.sha256.as_str(),
                        staged.blob.mime_type.as_str(),
                        staged.path.as_str(),
                    );
                    match texture(ui.ctx(), model, state, out, key) {
                        Some(texture) => thumbnail(ui, rect, &texture),
                        None => {
                            let icon = icon_for(Some(staged.blob.mime_type.as_str()), &chip.name);
                            tile(ui, rect, icon, p.text_secondary);
                        }
                    }
                }
            }
            ui.vertical(|ui| {
                ui.set_max_width(160.0);
                let name = Text::Callout.color(chip.name.as_str(), p.text);
                ui.add(egui::Label::new(name).truncate());
                let line = match staged {
                    None => "Adding…".to_string(),
                    Some(Err(why)) => why.clone(),
                    Some(Ok(staged)) => human_size(staged.blob.size),
                };
                let color = if failed { p.danger } else { p.text_tertiary };
                ui.add(egui::Label::new(Text::Caption.color(line, color)).truncate());
            });
            remove = IconButton::new(Icon::Close, REMOVE)
                .size(Size::Small)
                .show(ui)
                .clicked();
        });
    });
    if let Some(Err(why)) = staged {
        response.response.on_hover_text(why);
    }
    remove
}

/// A byte count as people read it, such as `240 KB`.
fn human_size(bytes: u64) -> String {
    match bytes {
        b if b < 1024 => format!("{b} B"),
        b if b < 1024 * 1024 => format!("{} KB", b / 1024),
        b => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
    }
}

/// An icon centered on a quiet tile filling `rect`.
pub(crate) fn tile(ui: &Ui, rect: Rect, icon: Icon, color: Color32) {
    let p = colors(ui);
    ui.painter()
        .rect_filled(rect, CornerRadius::same(radius::TAG), p.inset);
    let side = (rect.width() * 0.45).round();
    let icon_rect = Rect::from_center_size(rect.center(), vec2(side, side));
    icons::paint(ui.painter(), icon_rect, icon, color);
}

/// `texture` filling `rect`, cropped to its shape, with rounded corners.
pub(crate) fn thumbnail(ui: &Ui, rect: Rect, texture: &TextureHandle) {
    let [w, h] = texture.size().map(|side| side as f32);
    let scale = (rect.width() / w).max(rect.height() / h);
    let shown = vec2(rect.width() / (w * scale), rect.height() / (h * scale));
    let uv = Rect::from_center_size(egui::pos2(0.5, 0.5), shown);
    egui::Image::new(texture)
        .uv(uv)
        .corner_radius(CornerRadius::same(radius::TAG))
        .paint_at(ui, rect);
}

/// What a message carried, under it on the right: each picture at most
/// [`IN_MESSAGE`] tall, each other file as its icon and name. A click opens
/// the viewer.
pub(crate) fn in_message(
    ui: &mut Ui,
    model: &Model,
    state: &mut AttachmentsUi,
    out: &mut Out<'_>,
    attachments: &[Attachment],
) {
    if attachments.is_empty() {
        return;
    }
    ui.add_space(space::S8);
    ui.with_layout(
        Layout::right_to_left(Align::Min).with_main_wrap(true),
        |ui| {
            ui.spacing_mut().item_spacing = vec2(space::S8, space::S8);
            for attachment in attachments.iter().rev() {
                let key = (
                    attachment.blob.sha256.as_str(),
                    attachment.blob.mime_type.as_str(),
                    attachment.path.as_str(),
                );
                let response = match texture(ui.ctx(), model, state, out, key) {
                    Some(texture) => {
                        let [w, h] = texture.size().map(|side| side as f32);
                        let height = h.min(IN_MESSAGE);
                        let size = vec2(w * height / h, height);
                        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                        thumbnail(ui, rect, &texture);
                        response
                    }
                    None => file_chip(ui, attachment),
                };
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, &attachment.name)
                });
                let response = response.on_hover_text(&attachment.blob.stand_in);
                if response.clicked() {
                    state.viewing = Some(attachment.clone());
                }
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
            }
        },
    );
}

/// A file a message carried that isn't a picture shown: its icon and name.
fn file_chip(ui: &mut Ui, attachment: &Attachment) -> egui::Response {
    let p = colors(ui);
    let frame = egui::Frame::NONE
        .fill(p.raised)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin::symmetric(space::S8 as i8, space::S4 as i8));
    let shown = frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            let icon = icon_for(Some(attachment.blob.mime_type.as_str()), &attachment.name);
            icons::show(ui, icon, 16.0, p.text_secondary);
            let name = Text::Callout.color(attachment.name.as_str(), p.text);
            ui.add(egui::Label::new(name).truncate());
        });
    });
    ui.interact(
        shown.response.rect,
        shown.response.id.with("open"),
        Sense::click(),
    )
}

/// The viewer, while an attachment is open in it: the picture as large as
/// the window allows, or the file's icon, with its name and what it is.
pub(crate) fn viewer(ui: &mut Ui, model: &Model, state: &mut AttachmentsUi, out: &mut Out<'_>) {
    let Some(attachment) = state.viewing.clone() else {
        return;
    };
    let p = colors(ui);
    let screen = ui.ctx().content_rect();
    let frame = egui::Frame::NONE
        .fill(p.overlay)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(radius::DIALOG)
        .shadow(ui.visuals().window_shadow)
        .inner_margin(Margin::same(space::S24 as i8));
    let key = (
        attachment.blob.sha256.as_str(),
        attachment.blob.mime_type.as_str(),
        attachment.path.as_str(),
    );
    let texture = texture(ui.ctx(), model, state, out, key);
    let response = egui::Modal::new(Id::unique("polywright-attachment-viewer"))
        .frame(frame)
        .backdrop_color(p.scrim)
        .show(ui.ctx(), |ui| {
            let room = vec2(screen.width() * 0.8, screen.height() * 0.7);
            match &texture {
                Some(texture) => {
                    let [w, h] = texture.size().map(|side| side as f32);
                    let scale = (room.x / w).min(room.y / h).min(1.0);
                    let (rect, _) = ui.allocate_exact_size(vec2(w, h) * scale, Sense::hover());
                    thumbnail(ui, rect, texture);
                }
                None => {
                    let icon = icon_for(Some(attachment.blob.mime_type.as_str()), &attachment.name);
                    let (rect, _) = ui.allocate_exact_size(vec2(160.0, 160.0), Sense::hover());
                    tile(ui, rect, icon, p.text_secondary);
                }
            }
            ui.add_space(space::S12);
            ui.label(Text::BodyStrong.color(attachment.name.as_str(), p.text));
            let about = format!(
                "{} · {}",
                attachment.blob.mime_type,
                human_size(attachment.blob.size)
            );
            ui.label(Text::Caption.color(about, p.text_tertiary));
            let dialog = ui.min_rect().expand(space::S24);
            dialog_close(ui, dialog, CLOSE_VIEWER).clicked()
        });
    if response.inner || response.should_close() {
        state.viewing = None;
    }
}

#[cfg(test)]
mod tests;
