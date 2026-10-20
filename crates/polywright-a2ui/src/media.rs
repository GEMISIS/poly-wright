//! Pictures and video: `Image`, drawn natively from a project file, and
//! `Video`, played by PolyWright's own player page in the OS webview (like
//! `Model3D`) until a native player exists.
//!
//! ```json
//! {"id": "cover", "component": "Image", "src": "thumbnails/ep12.png",
//!  "alt": "Episode 12's thumbnail", "caption": "Episode 12", "fit": "cover", "height": 160}
//! {"id": "cut", "component": "Video", "file": "footage/ep12-rough.mp4",
//!  "poster": "thumbnails/ep12.png", "muted": true, "aspect": "16:9"}
//! ```
//!
//! An Image's `src` names the image itself (a path, or `{"file": ...}`),
//! or reads a project path from somewhere else: `{"path": "where"}` from
//! data or a template item, `{"file": "assets.json", "path": "/cover"}`
//! from a JSON file. A path read that way that is not an image file in the
//! project draws as no image.

use serde_json::Value;

use crate::document::{Literal, Props, TEXT, invalid};
use crate::web::project_path_error;
use crate::{A2uiError, Bound, ComponentKind, ImageFit};

/// The image files `Image` shows, by extension.
pub const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

/// The video files `Video` plays, by extension.
pub const VIDEO_EXTENSIONS: [&str; 4] = ["mp4", "m4v", "mov", "webm"];

/// The shortest an Image's `height` may be.
pub const MIN_IMAGE_HEIGHT: u32 = 24;

/// The tallest an Image's `height` may be.
pub const MAX_IMAGE_HEIGHT: u32 = 2000;

/// What an Image's `src` takes, for messages.
const SRC: &str = r#"a .png, .jpg, .jpeg, .gif or .webp file in the project, such as "thumbnails/ep12.png" or {"file": "thumbnails/ep12.png"}, or a binding that reads one, such as {"path": "where"} or {"file": "data/assets.json", "path": "/cover"}"#;

/// What a Video's `file` takes, for messages.
const VIDEO: &str = r#"a .mp4, .m4v, .mov or .webm file in the project, such as "footage/ep12.mp4" or {"file": "footage/ep12.mp4"}"#;

/// Whether `file`'s extension is one of `extensions`, in any letter case.
fn has_extension(file: &str, extensions: &[&str]) -> bool {
    file.rsplit_once('.')
        .is_some_and(|(_, extension)| extensions.contains(&extension.to_ascii_lowercase().as_str()))
}

/// Whether `file` is an image `Image` shows.
pub fn is_image_file(file: &str) -> bool {
    has_extension(file, &IMAGE_EXTENSIONS)
}

/// Whether `file` is a video `Video` plays.
pub fn is_video_file(file: &str) -> bool {
    has_extension(file, &VIDEO_EXTENSIONS)
}

/// Whether `path` names an image in the project: a project path with an
/// image's extension.
pub fn is_project_image(path: &str) -> bool {
    project_path_error(path).is_none() && is_image_file(path)
}

impl Props<'_> {
    /// An Image.
    pub(crate) fn image(&self) -> Result<ComponentKind, A2uiError> {
        let value = self.required("src", SRC)?;
        let src = self.binding(
            "src",
            value,
            &Literal {
                want: SRC,
                accepts: Value::is_string,
            },
        )?;
        // A path named in place must be an image; one read from elsewhere
        // is checked when it is drawn.
        let named = match &src {
            Bound::Literal(Value::String(path)) => Some(path),
            Bound::File {
                path,
                pointer: None,
            } => Some(path),
            _ => None,
        };
        if let Some(path) = named {
            if let Some(why) = project_path_error(path) {
                return Err(invalid(format!(
                    "component {:?} (Image): \"src\" {why}",
                    self.id
                )));
            }
            if !is_image_file(path) {
                return Err(self.wrong("src", SRC, value));
            }
        }
        let caption = match self.fields.get("caption") {
            None | Some(Value::Null) => None,
            Some(caption) => Some(self.binding("caption", caption, &TEXT)?),
        };
        let fit = match self.fields.get("fit") {
            None => ImageFit::Contain,
            Some(fit) => match fit.as_str() {
                Some("contain") => ImageFit::Contain,
                Some("cover") => ImageFit::Cover,
                _ => return Err(self.wrong("fit", r#"one of "contain" or "cover""#, fit)),
            },
        };
        let height = match self.fields.get("height") {
            None | Some(Value::Null) => None,
            Some(height) => match height.as_f64() {
                Some(pixels)
                    if (f64::from(MIN_IMAGE_HEIGHT)..=f64::from(MAX_IMAGE_HEIGHT))
                        .contains(&pixels) =>
                {
                    Some(pixels.round() as u32)
                }
                _ => {
                    let want =
                        format!("a number of pixels from {MIN_IMAGE_HEIGHT} to {MAX_IMAGE_HEIGHT}");
                    return Err(self.wrong("height", &want, height));
                }
            },
        };
        Ok(ComponentKind::Image {
            src,
            alt: self.bound("alt", &TEXT)?,
            caption,
            fit,
            height,
        })
    }

    /// A Video.
    pub(crate) fn video(&self) -> Result<ComponentKind, A2uiError> {
        let file = self.project_file("file", VIDEO, is_video_file)?;
        let poster = match self.fields.get("poster") {
            None | Some(Value::Null) => None,
            Some(_) => Some(self.project_file("poster", SRC, is_image_file)?),
        };
        let flag = |prop: &str, default: bool| match self.fields.get(prop) {
            None => Ok(default),
            Some(Value::Bool(on)) => Ok(*on),
            Some(other) => Err(self.wrong(prop, "true or false", other)),
        };
        Ok(ComponentKind::Video {
            file,
            poster,
            controls: flag("controls", true)?,
            muted: flag("muted", false)?,
            size: self.size()?,
            trim: flag("trim", false)?,
            bind: self.media_bind()?,
        })
    }

    /// The project file `prop` names, as `"path"` or `{"file": "path"}`,
    /// which must be one `fits` (and takes `want`, for messages).
    pub(crate) fn project_file(
        &self,
        prop: &str,
        want: &str,
        fits: fn(&str) -> bool,
    ) -> Result<String, A2uiError> {
        let value = self.required(prop, want)?;
        let file = match value {
            Value::String(file) => file,
            Value::Object(binding) => match binding.get("file") {
                Some(Value::String(file)) if binding.len() == 1 => file,
                _ => return Err(self.wrong(prop, want, value)),
            },
            other => return Err(self.wrong(prop, want, other)),
        };
        if let Some(why) = project_path_error(file) {
            return Err(invalid(format!(
                "component {:?} ({}): {prop:?} {why}",
                self.id, self.type_name
            )));
        }
        if !fits(file) {
            return Err(self.wrong(prop, want, value));
        }
        Ok(file.clone())
    }
}
