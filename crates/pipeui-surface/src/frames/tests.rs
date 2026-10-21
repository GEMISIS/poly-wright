use std::sync::Arc;

use super::*;
use crate::model::Size;
use crate::seams::OsRng;

/// A backend with nothing but the required methods.
struct Bare;

impl Backend for Bare {
    fn profile(&self) -> &str {
        "bare"
    }

    fn create(&mut self, _: u64, _: &Layout) -> Result<Map<String, Value>, String> {
        Ok(Map::new())
    }

    fn frame(&mut self, _: u32, _: Option<&[Rect]>) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn a_backend_sends_no_handles_by_default() {
    let mut bare = Bare;
    assert_eq!(bare.profile(), "bare");
    assert!(
        bare.create(1, &layout(Format::Bgra8, 1, 1))
            .unwrap()
            .is_empty()
    );
    assert!(bare.frame(0, None).is_ok());
    assert!(bare.take_handles().is_empty());
}

fn layout(format: Format, width: u32, height: u32) -> Layout {
    Layout::new("file", format, Size::new(width, height, 1.0), 2)
}

/// Write `pixel(x, y)` for every pixel of `slot`.
fn fill(path: &str, layout: &Layout, slot: u32, pixel: &dyn Fn(u32, u32) -> [u8; 4]) {
    let mut bytes = vec![0u8; layout.slot_bytes as usize];
    for y in 0..layout.height {
        for x in 0..layout.width {
            let at = (y * layout.stride + x * 4) as usize;
            bytes[at..at + 4].copy_from_slice(&pixel(x, y));
        }
    }
    let file = OpenOptions::new().write(true).open(path).unwrap();
    write_at(&file, &bytes, u64::from(slot) * layout.slot_bytes);
}

#[cfg(unix)]
fn write_at(file: &File, bytes: &[u8], offset: u64) {
    std::os::unix::fs::FileExt::write_all_at(file, bytes, offset).unwrap();
}

#[cfg(windows)]
fn write_at(file: &File, bytes: &[u8], offset: u64) {
    use std::os::windows::fs::FileExt;
    assert_eq!(file.seek_write(bytes, offset).unwrap(), bytes.len());
}

fn store() -> (tempfile::TempDir, FileStore, Arc<FrameBoard>) {
    let base = tempfile::tempdir().unwrap();
    let dir = FramesDir::create(base.path(), &OsRng).unwrap();
    let board = Arc::new(FrameBoard::new());
    let store = FileStore::new(dir, Arc::clone(&board));
    (base, store, board)
}

#[test]
fn the_folder_is_private_and_removed_on_drop() {
    let base = tempfile::tempdir().unwrap();
    let dir = FramesDir::create(base.path(), &OsRng).unwrap();
    let path = dir.path().to_owned();
    assert!(
        path.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("pw-")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }
    fs::write(path.join("x"), b"x").unwrap();
    drop(dir);
    assert!(!path.exists());
    assert!(FramesDir::create(&base.path().join("missing"), &OsRng).is_err());
}

#[test]
fn bgra_frames_are_swizzled_into_the_canvas() {
    let (_base, mut store, board) = store();
    let layout = layout(Format::Bgra8, 4, 3);
    let path = store.create(1, &layout).unwrap();
    assert!(path.starts_with(&*store.dir().to_string_lossy()));
    assert_eq!(fs::metadata(&path).unwrap().len(), layout.file_bytes());
    fill(&path, &layout, 1, &|x, y| [x as u8, y as u8, 7, 255]);
    store.copy(1, None).unwrap();
    let canvas = board.lock().clone();
    assert_eq!((canvas.width, canvas.height), (4, 3));
    assert_eq!(canvas.pixel(3, 2), Some([7, 2, 3, 255]));
    assert_eq!(canvas.pixel(4, 0), None);
    assert_eq!(canvas.pixel(0, 3), None);
}

#[test]
fn only_damage_is_copied_and_rgba_is_kept() {
    let (_base, mut store, board) = store();
    let layout = layout(Format::Rgba8, 4, 4);
    let path = store.create(1, &layout).unwrap();
    fill(&path, &layout, 0, &|_, _| [1, 2, 3, 4]);
    store.copy(0, None).unwrap();
    fill(&path, &layout, 0, &|_, _| [9, 9, 9, 9]);
    store
        .copy(0, Some(&[Rect::new(1, 1, 2, 2), Rect::new(3, 3, 1, 1)]))
        .unwrap();
    let canvas = board.lock().clone();
    assert_eq!(canvas.pixel(0, 0), Some([1, 2, 3, 4]));
    assert_eq!(canvas.pixel(1, 1), Some([9, 9, 9, 9]));
    assert_eq!(canvas.pixel(2, 2), Some([9, 9, 9, 9]));
    assert_eq!(canvas.pixel(3, 1), Some([1, 2, 3, 4]));
    assert_eq!(canvas.pixel(3, 3), Some([9, 9, 9, 9]));
}

#[test]
fn a_new_generation_replaces_the_file_and_resizes_the_canvas() {
    let (_base, mut store, board) = store();
    let first = store.create(1, &layout(Format::Rgba8, 2, 2)).unwrap();
    store.copy(0, None).unwrap();
    let second = store.create(2, &layout(Format::Rgba8, 3, 1)).unwrap();
    assert!(!std::path::Path::new(&first).exists());
    store.copy(1, None).unwrap();
    assert_eq!(board.lock().width, 3);
    assert!(std::path::Path::new(&second).exists());
    // The folder went away: the next file can't be created.
    fs::remove_dir_all(store.dir()).unwrap();
    assert!(store.create(3, &layout(Format::Rgba8, 3, 1)).is_err());
}

#[test]
fn copying_before_a_file_exists_is_an_error() {
    let (_base, mut store, _board) = store();
    assert_eq!(
        store.copy(0, None),
        Err("there is no frames file yet".to_owned())
    );
}

#[test]
fn a_truncated_file_is_an_error_not_a_crash() {
    let (_base, mut store, _board) = store();
    let layout = layout(Format::Bgra8, 8, 8);
    let path = store.create(1, &layout).unwrap();
    OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(10)
        .unwrap();
    let error = store.copy(1, None).unwrap_err();
    assert!(error.contains("truncated or resized"), "{error}");
}

#[test]
fn the_board_never_blocks_its_reader() {
    let board = FrameBoard::new();
    let guard = board.lock();
    assert!(board.try_lock().is_none());
    drop(guard);
    assert!(board.try_lock().is_some());
    let board = Arc::new(FrameBoard::new());
    let poisoner = Arc::clone(&board);
    let _ = std::thread::spawn(move || {
        let _guard = poisoner.lock();
        panic!("poison the board");
    })
    .join();
    assert!(board.try_lock().is_some());
    assert_eq!(board.lock().width, 0);
}

#[test]
fn canvases_start_transparent() {
    let canvas = Canvas::new(2, 1);
    assert_eq!(canvas.rgba, vec![0; 8]);
    assert_eq!(canvas.pixel(1, 0), Some([0, 0, 0, 0]));
    let short = Canvas {
        width: 2,
        height: 2,
        rgba: Vec::new(),
    };
    assert_eq!(short.pixel(0, 0), None);
}
