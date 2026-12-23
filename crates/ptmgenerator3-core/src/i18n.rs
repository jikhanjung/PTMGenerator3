//! The texts of the user interface, in English and Korean.
//!
//! The English text is the key, as it was in PTMGenerator2's Qt catalogues. A test in the
//! application crate checks that every text it uses is here.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    Korean,
}

impl Language {
    pub const ALL: [Self; 2] = [Self::English, Self::Korean];

    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Korean => "ko",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.code() == code)
    }

    /// Its own name for itself.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Korean => "한국어",
        }
    }

    /// The text in this language; the English if there is no translation.
    pub fn text(self, english: &'static str) -> &'static str {
        match self {
            Self::English => english,
            Self::Korean => korean(english).unwrap_or(english),
        }
    }
}

pub fn korean(english: &str) -> Option<&'static str> {
    KOREAN
        .iter()
        .find(|(key, _)| *key == english)
        .map(|&(_, korean)| korean)
}

/// Puts values into the `{name}` places of a text.
pub fn fill(text: &str, values: &[(&str, &str)]) -> String {
    let mut filled = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        filled += &rest[..open];
        rest = &rest[open..];
        let value = values.iter().find_map(|(name, value)| {
            let after = rest[1..].strip_prefix(name)?.strip_prefix('}')?;
            Some((value, after))
        });
        (filled, rest) = match value {
            Some((value, after)) => (filled + value, after),
            None => (filled + "{", &rest[1..]),
        };
    }
    filled + rest
}

#[rustfmt::skip]
pub const KOREAN: &[(&str, &str)] = &[
    ("Open Folder", "폴더 열기"),
    ("Preferences", "설정"),
    ("About", "정보"),
    ("File", "파일"),
    ("Edit", "편집"),
    ("Help", "도움말"),
    ("Quit", "끝내기"),
    ("Test Shot", "시험 촬영"),
    ("Take All Pictures", "전체 촬영"),
    ("Retake Picture", "재촬영"),
    ("Pause", "일시정지"),
    ("Continue", "계속"),
    ("Stop", "촬영 중지"),
    ("Generate PTM", "PTM 만들기"),
    ("Paused", "일시정지됨"),
    ("Continued", "다시 시작됨"),
    (
        "The capture ended with an internal error, see the log.",
        "내부 오류로 촬영이 끝났습니다. 로그를 확인하세요.",
    ),
    ("Stopped", "중지됨"),
    ("Image files not found or not enough images in the directory.", "사진 파일이 없거나 너무 적습니다."),
    ("{count} of {total} photographed", "{total}장 중 {count}장 촬영됨"),
    ("Dome", "돔"),
    ("No photograph", "사진 없음"),
    ("Use this photograph", "이 사진 사용"),
    ("Connect the dome", "돔을 연결하세요"),
    ("Choose the port its controller is plugged into.", "컨트롤러가 꽂힌 포트를 선택하세요."),
    ("Choose the port", "포트 선택"),
    ("Ready to photograph", "촬영 준비가 됐습니다"),
    (
        "Open the folder your camera software saves to, then take all pictures.",
        "카메라 프로그램이 사진을 저장하는 폴더를 연 다음 전체 촬영을 누르세요.",
    ),
    ("No serial port configured", "시리얼 포트가 설정되지 않았습니다"),
    ("No serial port", "시리얼 포트 없음"),
    ("No serial port is configured, so the LEDs and the camera shutter cannot be triggered. Nothing will be photographed.\n\nChoose the controller's port in Edit › Preferences, or continue anyway to try out the interface without hardware.", "시리얼 포트가 설정되지 않아 LED와 카메라 셔터를 제어할 수 없습니다. 촬영은 이루어지지 않습니다.\n\n편집 › 설정에서 컨트롤러의 포트를 지정하거나, 하드웨어 없이 화면만 확인하려면 그대로 진행하세요."),
    ("Continue anyway", "그대로 진행"),
    ("Cancel", "취소"),
    ("Failed to get image file", "사진 파일을 가져오지 못했습니다"),
    ("New image detected: {path}", "새 사진: {path}"),
    ("All pictures ({count}) taken", "전체 {count}장 촬영 완료"),
    ("No images to process.", "처리할 사진이 없습니다."),
    ("Save PTM file", "PTM 파일 저장"),
    ("Serial port unavailable", "시리얼 포트를 열 수 없음"),
    ("{port} could not be opened, so the LEDs and the camera shutter cannot be triggered. Nothing will be photographed.\n\n{reason}\n\nCheck the controller is connected and not in use by another program, or choose a different port in Edit › Preferences.", "{port} 을(를) 열 수 없어 LED와 카메라 셔터를 제어할 수 없습니다. 촬영은 이루어지지 않습니다.\n\n{reason}\n\n컨트롤러가 연결되어 있고 다른 프로그램이 사용 중이 아닌지 확인하거나, 편집 › 설정에서 다른 포트를 선택하세요."),
    ("Could not open {port}", "{port} 을(를) 열 수 없습니다"),
    ("Opening the serial port...", "시리얼 포트를 여는 중..."),
    ("The controller stopped responding, so the capture is paused.\n\n{reason}\n\nCheck the cable, then press Continue.", "컨트롤러가 응답하지 않아 촬영을 일시정지했습니다.\n\n{reason}\n\n케이블을 확인한 뒤 계속을 누르세요."),
    ("Capturing into {directory}", "{directory} 에 촬영 중"),
    ("Saved {path}", "{path} 저장됨"),
    ("The images could not be fitted: {reason}", "이미지를 피팅할 수 없습니다: {reason}"),
    ("PTM generation cancelled", "PTM 생성이 취소되었습니다"),
    ("Fitting the PTM...", "PTM 피팅 중..."),
    ("Fitting the PTM: image {done} of {count}", "PTM 피팅 중: {count}장 중 {done}장"),
    ("Error", "오류"),
    ("OK", "확인"),
    ("Language", "언어"),
    ("Serial Port", "시리얼 포트"),
    ("None", "없음"),
    ("Refresh", "새로 고침"),
    ("Number of LEDs", "LED 개수"),
    ("Retry Count", "재시도 횟수"),
    ("Post Shutter Polling", "셔터 후 대기 시간"),
    ("Light Position Adjustment", "광원 위치 보정"),
    ("Could not write {path}: {reason}", "{path} 을(를) 쓸 수 없습니다: {reason}"),
    ("Could not read {path}: {reason}", "{path} 을(를) 읽을 수 없습니다: {reason}"),
    ("The preferences could not be saved: {reason}", "설정을 저장할 수 없습니다: {reason}"),
    ("Distributed under the terms of the {licence} License.", "{licence} 라이선스로 배포됩니다."),
    ("Copy diagnostics", "진단 정보 복사"),
    ("LED {led}: firing", "LED {led}: 촬영"),
    ("LED {led}: waiting for the photograph", "LED {led}: 사진 대기 중"),
    ("LED {led}: captured", "LED {led}: 촬영됨"),
    ("LED {led}: retaking", "LED {led}: 다시 촬영"),
    ("LED {led}: no photograph arrived", "LED {led}: 사진이 오지 않음"),
    ("Testing the shutter...", "셔터를 시험하는 중..."),
    ("A capture is running. Stop it and quit?", "촬영이 진행 중입니다. 중지하고 끝낼까요?"),
    ("Stop and quit", "중지하고 끝내기"),
    ("The photograph could not be shown: {reason}", "사진을 표시할 수 없습니다: {reason}"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn places(text: &str) -> BTreeSet<&str> {
        text.split('{')
            .skip(1)
            .filter_map(|t| t.split_once('}'))
            .map(|(name, _)| name)
            .collect()
    }

    #[test]
    fn every_text_is_there_once_with_the_same_places() {
        let keys: BTreeSet<_> = KOREAN.iter().map(|(key, _)| key).collect();
        assert_eq!(keys.len(), KOREAN.len(), "a text is there twice");
        for (english, korean) in KOREAN {
            assert_eq!(places(english), places(korean), "{english}");
            assert!(!korean.is_empty(), "{english}");
        }
    }

    #[test]
    fn filled_values_are_not_filled_again() {
        assert_eq!(
            fill("{a} of {b}{c}", &[("a", "{b}"), ("b", "2")]),
            "{b} of 2{c}"
        );
    }
}
