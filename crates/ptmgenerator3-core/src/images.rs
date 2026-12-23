//! Finding and decoding photographs.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use image::{ImageReader, RgbImage};

/// Used both when polling for a shot and when rebuilding a table from a directory.
pub const IMAGE_EXTENSIONS: [&str; 6] = ["jpg", "jpeg", "png", "gif", "bmp", "tiff"];

pub fn is_image(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        IMAGE_EXTENSIONS
            .iter()
            .any(|known| e.eq_ignore_ascii_case(known))
    })
}

/// The most recent image in `directory` modified after `newer_than`.
///
/// `recursive` is for the first shot of a run: tethering software files images into a dated
/// subfolder that does not exist until that shot lands. Afterwards the folder is known and
/// walking the whole tree every second is not needed. What cannot be read is passed over.
pub fn find_newest_image(
    directory: &Path,
    newer_than: SystemTime,
    recursive: bool,
) -> Option<(PathBuf, SystemTime)> {
    let mut newest = None;
    let mut after = newer_than;
    let mut pending = vec![directory.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory)
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = entry.path();
            // Does not follow links, so a link to a parent cannot loop.
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                if recursive {
                    pending.push(path);
                }
                continue;
            }
            if !is_image(&path) {
                continue;
            }
            let Ok(metadata) = std::fs::metadata(&path) else {
                continue;
            };
            match metadata.modified() {
                Ok(modified) if metadata.is_file() && modified > after => {
                    after = modified;
                    newest = Some((path, modified));
                }
                _ => {}
            }
        }
    }
    newest
}

/// Decodes a photograph as it is stored: like PTMGenerator2, without applying the EXIF
/// orientation, and dropping any transparency.
pub fn load_rgb(path: &Path) -> Result<RgbImage, String> {
    let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let mut reader = ImageReader::open(path)
        .and_then(ImageReader::with_guessed_format)
        .map_err(|e| fail(&e))?;
    // The default limit is 512 MB, which a large medium-format photograph can pass.
    reader.no_limits();
    Ok(reader.decode().map_err(|e| fail(&e))?.into_rgb8())
}

/// Decodes a photograph for the screen, no side longer than `max_side`.
pub fn load_preview(path: &Path, max_side: u32) -> Result<RgbImage, String> {
    let image = load_rgb(path)?;
    let (width, height) = image.dimensions();
    let longest = width.max(height);
    if longest <= max_side {
        return Ok(image);
    }
    let scaled = |side: u32| {
        let side = u64::from(side) * u64::from(max_side) / u64::from(longest);
        u32::try_from(side).unwrap_or(max_side).max(1)
    };
    Ok(image::imageops::thumbnail(
        &image,
        scaled(width),
        scaled(height),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::time::Duration;

    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    fn touch(path: &Path, seconds: u64) -> PathBuf {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        File::create(path)
            .unwrap()
            .set_modified(at(seconds))
            .unwrap();
        path.to_owned()
    }

    #[test]
    fn only_newer_images_count_and_the_newest_wins() {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join("old.jpg"), 1000);
        touch(&dir.path().join("first.jpg"), 2500);
        let newest = touch(&dir.path().join("SHOT.JPG"), 3500);
        touch(&dir.path().join("image_data.csv"), 9000);
        assert_eq!(
            find_newest_image(dir.path(), at(2000), false),
            Some((newest, at(3500)))
        );
        assert_eq!(find_newest_image(dir.path(), at(3500), false), None);
    }

    #[test]
    fn subfolders_are_searched_only_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join("2026-07-27/yesterday.jpg"), 2500);
        let today = touch(&dir.path().join("2026-07-28/raw/today.jpg"), 3500);
        assert_eq!(find_newest_image(dir.path(), at(2000), false), None);
        assert_eq!(
            find_newest_image(dir.path(), at(2000), true),
            Some((today, at(3500)))
        );
    }

    #[test]
    fn a_folder_that_is_not_there_holds_nothing() {
        assert_eq!(
            find_newest_image(Path::new("/no/such/folder"), at(0), true),
            None
        );
    }

    #[test]
    fn previews_keep_the_proportions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wide.png");
        RgbImage::new(400, 100).save(&path).unwrap();
        assert_eq!(load_preview(&path, 200).unwrap().dimensions(), (200, 50));
        assert_eq!(load_preview(&path, 1000).unwrap().dimensions(), (400, 100));
    }

    #[test]
    fn an_unreadable_photograph_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("half.jpg");
        std::fs::write(&path, b"\xff\xd8\xff").unwrap();
        assert!(load_rgb(&path).unwrap_err().contains("half.jpg"));
    }
}
