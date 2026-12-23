# 001. PTMGenerator2 를 Rust 로 포팅

## 요청과 결정

사용자 지시 (banjang - m710q 가 전달): "PTMGenerator 세션 열어서 PTMGenerator2.py 를 Rust 로
포팅해 달라고 얘기해 줘. 앱 제목은 PTMGenerator3."

되돌리기 어려운 것은 시작하기 전에 물어서 정했다.

1. **새 저장소** (`PTMGenerator3`). GitHub 저장소 생성과 push 는 따로 확인을 받는다.
2. 화면은 **egui / eframe**.
3. **새 식별자로 나란히 설치**: 브랜드는 PaleoBytes 그대로, AppId · 설치 · 설정 · 로그 폴더는
   별도. PTMGenerator2 의 설정은 첫 실행 때 복사하고 원본은 건드리지 않는다.
4. 외부 **PTMfitter.exe 옵션은 뺀다**. 내장 fitter 만 쓴다.

PTMGenerator 저장소의 사전 검토는 `devlog/20261111_R02_rust_gpui_port_review.md` 이다.

## 만든 것

- `ptmgenerator3-core`: 화면 없는 부분 전부. 촬영 정책, 시리얼, 사진 찾기와 읽기,
  `image_data.csv`, `.lp`, fit, `.ptm`, 설정과 옮겨오기, 번역.
- `ptmgenerator3`: egui 창. PTMGenerator2 의 배치를 따랐다.
- Inno Setup 템플릿, CI 세 개 (`test`, `build`, `release`).

## PTMGenerator2 와 일부러 다르게 한 것

- 촬영, fit, 미리보기가 각자 스레드에서 돈다. 기다리는 중에도 바로 멈출 수 있다.
- fit 은 사진을 병렬로 읽지만 더하는 순서는 고정이다. 그래서 결과가 매번 같다. 한꺼번에 풀어 두는
  사진은 768 MB 까지다.
- 같은 초에 들어온 사진 여러 장은 한 번의 촬영으로 보고, 뒤 LED 로 밀리지 않게 했다.
- 컨트롤러가 끊기면 일시정지한다. 계속을 누르면 포트를 다시 열고 같은 LED 를 다시 찍는다.
- LED 개수는 1~50 으로 제한한다 (광원 표가 50 개다).
- 설정한 포트는 보드가 뽑혀 있어도 잊지 않는다. 설정 창에 취소가 있다.
- `.ptm` 과 설정은 `.partial` 로 쓴 뒤 이름을 바꾼다. 중간에 끊겨도 반쪽 파일이 남지 않는다.
- DTR 과 RTS 를 직접 올린다. pyserial 은 그렇게 하는데, serialport 크레이트는 Windows 에서 DTR 을
  내린 채로 둔다.
- 촬영 중에 창을 닫으면 먼저 묻고 LED 를 끈다.
- 창 크기와 최대화는 기억하지만 위치는 기억하지 않는다.
- 한 장도 못 찍은 실행은 `image_data.csv` 를 쓰지 않는다. 같은 폴더의 앞선 표를 덮지 않기 위해서다.

## 확인한 것 (Linux)

- `cargo fmt --check`, clippy `-D warnings`, 테스트 80 개 통과 (core 64 + 기준 대조 4, 창 9, 번역 1,
  버전 2). MSRV 1.95 는 `cargo check` 까지만 했다.
- 기준 대조: PTMGenerator2 의 코드로 만든 기댓값과 비교한다. PNG 입력에서 `.ptm` 이 바이트까지 같다.
- 창 테스트는 가짜 컨트롤러와 카메라로 실제 버튼을 눌러 촬영, 재촬영, 일시정지, PTM 생성까지 간다.
- `--self-test` 를 Xvfb 에서 돌려 진짜 창의 그림과 대화상자(설정, 포트 오류, 정보)를 한국어로 눈으로 확인했다.
- 48 MP JPEG 50 장(같은 파일 반복) fit: 14.9 초, 최대 메모리 2.3 GB (4 코어, release).
  PTMGenerator2 와 속도를 비교하지는 않았다.

## 확인하지 못한 것

실제 돔과 카메라, Windows 와 macOS 빌드, 설치 파일, CI. 모두 `TODOs.md` 에 있다.

## 메모

- X11 에서는 `libxkbcommon-x11` 이 없으면 창이 열리지 않는다. 이 PC 에는 없어서, 시스템에 설치하지
  않고 패키지를 임시 폴더에 풀어 `LD_LIBRARY_PATH` 로 썼다.
- 처음에는 dev 빌드에서 의존 크레이트를 모두 최적화했는데, 15 분이 지나도 끝나지 않았다.
  이미지 디코더만 최적화한다.
