//! The capture table: one slot per LED, mirrored to `image_data.csv` beside the photographs
//! so that a run can be reopened. PTMGenerator2 reads and writes the same file.
//!
//! A shot that failed stays in the table with "-" for its directory and filename. That keeps
//! rows, LEDs and light directions aligned; never compact the list.

use std::path::{Path, PathBuf};

use crate::images::is_image;

pub const CSV_NAME: &str = "image_data.csv";
/// What a failed shot looks like in the table.
pub const MISSING: &str = "-";

/// One LED's shot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureSlot {
    pub led_index: usize,
    pub directory: String,
    pub filename: String,
    pub include: bool,
}

impl CaptureSlot {
    pub fn missing(led_index: usize) -> Self {
        Self {
            led_index,
            directory: MISSING.to_owned(),
            filename: MISSING.to_owned(),
            include: false,
        }
    }

    pub fn captured_at(led_index: usize, path: &Path) -> Self {
        let text = |part: Option<&std::ffi::OsStr>| {
            part.map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        Self {
            led_index,
            directory: text(path.parent().map(Path::as_os_str)),
            filename: text(path.file_name()),
            include: true,
        }
    }

    /// False for a shot that never arrived.
    pub fn captured(&self) -> bool {
        self.filename != MISSING
    }

    /// Belongs in the fit: it arrived, and the user has not unchecked it.
    pub fn usable(&self) -> bool {
        self.captured() && self.include
    }

    pub fn path(&self) -> PathBuf {
        Path::new(&self.directory).join(&self.filename)
    }
}

/// Puts a finished or missing shot into the table: over the row it retakes, else at the end.
pub fn record(slots: &mut Vec<CaptureSlot>, slot: CaptureSlot) {
    match slots.get_mut(slot.led_index) {
        Some(row) => *row = slot,
        None => slots.push(slot),
    }
}

/// UTF-8 is what gets written, possibly with a byte-order mark from a spreadsheet. CP949 is
/// what old versions wrote on Korean Windows. Latin-1 decodes anything: a mangled name still
/// beats refusing to open the run.
fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    encoding_rs::EUC_KR
        .decode_without_bom_handling_and_without_replacement(bytes)
        .unwrap_or_else(|| encoding_rs::mem::decode_latin1(bytes))
        .into_owned()
}

/// Loads a capture table. Rows that make no sense are skipped rather than losing the run;
/// the three-column rows from before the include flag count as included.
pub fn read_csv(path: &Path) -> std::io::Result<Vec<CaptureSlot>> {
    let text = decode(&std::fs::read(path)?);
    let slots = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes())
        .records()
        .flatten()
        .filter_map(|row| {
            let include = match row.len() {
                3 => true,
                4 => row[3].eq_ignore_ascii_case("true"),
                _ => return None,
            };
            Some(CaptureSlot {
                led_index: row[0].trim().parse().ok()?,
                directory: row[1].to_owned(),
                filename: row[2].to_owned(),
                include,
            })
        })
        .collect();
    Ok(slots)
}

/// Writes the capture table, always as UTF-8.
pub fn write_csv(path: &Path, slots: &[CaptureSlot]) -> std::io::Result<()> {
    let mut writer = csv::WriterBuilder::new()
        .has_headers(false)
        .terminator(csv::Terminator::CRLF)
        .from_path(path)?;
    for slot in slots {
        writer.write_record([
            slot.led_index.to_string().as_str(),
            &slot.directory,
            &slot.filename,
            // Python's spelling, which PTMGenerator2 wrote and reads.
            if slot.include { "True" } else { "False" },
        ])?;
    }
    writer.flush()
}

/// Rebuilds the table for a directory of photographs that has no `image_data.csv`.
pub fn rebuild_from_directory(directory: &Path) -> std::io::Result<Vec<CaptureSlot>> {
    let mut files: Vec<(f64, String)> = std::fs::read_dir(directory)?
        .flatten()
        .filter(|entry| is_image(&entry.path()))
        .filter_map(|entry| {
            let time = creation_time(&std::fs::metadata(entry.path()).ok()?)?;
            Some((time, entry.file_name().to_string_lossy().into_owned()))
        })
        .collect();
    files.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    Ok(slots_from_times(&directory.to_string_lossy(), &files))
}

/// Seconds since the epoch. What Python's `getctime` gives: the creation time on Windows,
/// the time of the last change to the inode elsewhere.
#[cfg(windows)]
fn creation_time(metadata: &std::fs::Metadata) -> Option<f64> {
    let created = metadata.created().ok()?;
    let since = created.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(since.as_secs_f64())
}

#[cfg(unix)]
fn creation_time(metadata: &std::fs::Metadata) -> Option<f64> {
    use std::os::unix::fs::MetadataExt;
    Some(metadata.ctime() as f64 + metadata.ctime_nsec() as f64 * 1e-9)
}

/// Takes the most frequent gap between files as the shot interval and reads any gap longer
/// than 1.5 times that as missed shots. Files must be in order of time.
///
/// Files of the same second are one shot in two formats: the first one is used. PTMGenerator2
/// moved every later photograph one LED on instead, which fitted them with the wrong light.
fn slots_from_times(directory: &str, files: &[(f64, String)]) -> Vec<CaptureSlot> {
    let gaps: Vec<i64> = files
        .windows(2)
        .map(|pair| (pair[1].0 - pair[0].0).round_ties_even() as i64)
        .collect();
    let captured = |led_index, filename: &String| CaptureSlot {
        led_index,
        directory: directory.to_owned(),
        filename: filename.clone(),
        include: true,
    };
    let Some((_, first)) = files.first().filter(|_| !gaps.is_empty()) else {
        return Vec::new(); // one photograph has no interval
    };
    let mut slots = vec![captured(0, first)];
    let Some(typical) = most_common(gaps.iter().copied().filter(|&gap| gap > 0)) else {
        return slots;
    };
    for (&gap, (_, filename)) in gaps.iter().zip(&files[1..]) {
        if gap == 0 {
            continue;
        }
        if gap as f64 > 1.5 * typical as f64 {
            let missed = (gap as f64 / typical as f64).round_ties_even() as usize - 1;
            for _ in 0..missed {
                slots.push(CaptureSlot::missing(slots.len()));
            }
        }
        slots.push(captured(slots.len(), filename));
    }
    slots
}

/// The most frequent value; the earliest one if several are.
fn most_common(values: impl Iterator<Item = i64>) -> Option<i64> {
    let mut counts: Vec<(i64, usize)> = Vec::new();
    for value in values {
        match counts.iter_mut().find(|(known, _)| *known == value) {
            Some((_, count)) => *count += 1,
            None => counts.push((value, 1)),
        }
    }
    let most = counts.iter().map(|&(_, count)| count).max()?;
    counts
        .iter()
        .find(|&&(_, count)| count == most)
        .map(|&(value, _)| value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(led_index: usize, directory: &str, filename: &str, include: bool) -> CaptureSlot {
        CaptureSlot {
            led_index,
            directory: directory.to_owned(),
            filename: filename.to_owned(),
            include,
        }
    }

    fn read(bytes: &[u8]) -> Vec<CaptureSlot> {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), bytes).unwrap();
        read_csv(file.path()).unwrap()
    }

    #[test]
    fn a_table_survives_the_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CSV_NAME);
        let slots = vec![
            slot(0, "삼엽충, 표본", "표본\"01\".jpg", true),
            CaptureSlot::missing(1),
            slot(2, "/shots", "c.jpg", false),
        ];
        write_csv(&path, &slots).unwrap();
        assert_eq!(read_csv(&path).unwrap(), slots);
        assert!(std::fs::read_to_string(&path).unwrap().contains("삼엽충"));
    }

    #[test]
    fn old_and_malformed_rows() {
        let rows =
            read(b"0,/shots,a.jpg\r\njunk\r\nx,/shots,b.jpg,True\r\n2,/shots,c.jpg,false\r\n");
        assert_eq!(
            rows,
            [
                slot(0, "/shots", "a.jpg", true),
                slot(2, "/shots", "c.jpg", false)
            ]
        );
    }

    #[test]
    fn every_encoding_the_table_has_been_written_in() {
        let expected = [slot(0, "삼엽충", "표본01.jpg", true)];
        let text = "0,삼엽충,표본01.jpg,True\r\n";
        assert_eq!(read(text.as_bytes()), expected);
        assert_eq!(read(&[b"\xef\xbb\xbf", text.as_bytes()].concat()), expected);
        assert_eq!(read(&encoding_rs::EUC_KR.encode(text).0), expected);
        assert_eq!(
            read(b"0,\xff\xfe,shot.jpg,True\r\n")[0].filename,
            "shot.jpg"
        );
    }

    #[test]
    fn a_retake_replaces_its_row() {
        let mut slots = vec![CaptureSlot::missing(0), CaptureSlot::missing(1)];
        record(&mut slots, slot(0, "d", "again.jpg", true));
        record(&mut slots, slot(2, "d", "next.jpg", true));
        let names: Vec<_> = slots.iter().map(|s| s.filename.as_str()).collect();
        assert_eq!(names, ["again.jpg", MISSING, "next.jpg"]);
    }

    fn names(times: &[(f64, &str)]) -> Vec<String> {
        let files: Vec<_> = times.iter().map(|&(t, n)| (t, n.to_owned())).collect();
        let slots = slots_from_times("d", &files);
        for (i, slot) in slots.iter().enumerate() {
            assert_eq!(slot.led_index, i, "rows and LEDs must stay aligned");
        }
        slots.into_iter().map(|s| s.filename).collect()
    }

    #[test]
    fn gaps_become_placeholders() {
        assert!(names(&[]).is_empty());
        assert!(names(&[(1000.0, "a")]).is_empty());
        assert_eq!(
            names(&[(1000.0, "a"), (1010.0, "b"), (1020.0, "c")]),
            ["a", "b", "c"]
        );
        assert_eq!(
            names(&[
                (0.0, "a"),
                (10.0, "b"),
                (40.0, "c"),
                (50.0, "d"),
                (70.2, "e"),
                (80.0, "f")
            ]),
            ["a", "b", "-", "-", "c", "d", "-", "e", "f"]
        );
    }

    #[test]
    fn two_files_of_one_shot_take_one_led() {
        assert_eq!(
            names(&[
                (0.0, "a"),
                (0.1, "a2"),
                (10.0, "b"),
                (10.1, "b2"),
                (20.0, "c")
            ]),
            ["a", "b", "c"]
        );
        assert_eq!(names(&[(5.0, "a"), (5.0, "b")]), ["a"]);
    }

    #[test]
    fn a_directory_is_read_for_images_only() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.JPG", "b.Tiff", "notes.txt"] {
            std::fs::write(dir.path().join(name), "").unwrap();
        }
        // Created within the same second: one shot.
        assert_eq!(rebuild_from_directory(dir.path()).unwrap().len(), 1);
    }
}
