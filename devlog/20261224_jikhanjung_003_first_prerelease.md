# 첫 pre-release 와 artifact 한도

## 요청

사용자: "github.com 에 pre-release 하나 만들어줘."

## 있었던 일

- `v0.1.0-alpha.1` 태그를 2992e4b 에 달아 올렸다. Windows 빌드와 설치본 자가 점검은 통과했지만
  `upload-artifact` 가 "Artifact storage quota has been hit" 로 실패해 게시되지 않았다.
- 한도는 계정의 비공개 저장소가 함께 쓴다. 이 저장소가 쓰는 것은 17 MB 뿐이었다.

## 바꾼 것

- `build.yml` 은 릴리스 때 설치 파일을 artifact 대신 Actions 캐시에 넣고, `release.yml` 이 같은 실행의
  캐시에서 꺼낸다. 캐시는 한도가 따로다. 손으로 돌릴 때는 전처럼 artifact 로 받는다.
- 화면 사진 (`screens`) 을 올리지 못해도 빌드는 실패하지 않는다.
- 게시된 릴리스가 없었으므로, 사용자 확인을 받아 태그를 고친 커밋으로 옮겼다.

다른 저장소의 artifact 를 지우는 방법은 쓰지 않았다. 다음에 또 찰 수 있고, 사용량이 다시 계산되는
데도 시간이 걸린다.

## 확인한 것

- 2992e4b 의 `test` 는 macOS 두 작업까지 8 개 모두 통과했다.
- 캐시로 넘기는 것은 태그를 올려야만 돌아가므로 미리 시험하지 못했다. 결과는 릴리스 실행에 남는다.
