# st-lines

`st-lines`는 IEC 61131-3 ST(Structured Text) 소스 파일의 줄 수를 계산하는 Rust 기반 커맨드라인 도구입니다.

- 주석 포함 줄 수 계산
- 주석 제외 줄 수 계산
- 파일별 CRC32 계산
- 여러 파일/폴더 동시 처리
- 폴더 입력 시 하위 폴더까지 재귀 탐색
- 전체 파일 수, 진행 그래프, 경과 시간, 완료 시간 표시

## 빌드 환경

- Rust stable
- Cargo

Rust가 설치되어 있지 않다면 [rustup](https://rustup.rs/)으로 설치할 수 있습니다.

## 빌드 방법

디버그 빌드:

```bash
cargo build
```

릴리스 빌드:

```bash
cargo build --release
```

생성 파일:

- 디버그: `target/debug/st-lines`
- 릴리스: `target/release/st-lines`

Windows에서는 실행 파일 이름이 `st-lines.exe`입니다.

## 실행 방법

기본 형식:

```bash
st-lines [OPTIONS] <PATH>...
```

예:

```bash
st-lines s1.st s2.st "s 3.st" ./folder1 "./folder 2"
```

Cargo로 바로 실행:

```bash
cargo run -- s1.st s2.st ./folder1
```

출력 파일명을 지정하려면 `--out` 옵션을 사용합니다.

```bash
st-lines --out result.csv s1.st ./folder1
```

옵션을 지정하지 않으면 기본 출력 파일명은 아래 형식입니다.

```text
lines_yyyy-mm-dd_hhmmss.csv
```

예:

```text
lines_2026-04-22_143045.csv
```

## 입력 규칙

- 단일 파일, 여러 파일, 폴더를 함께 지정할 수 있습니다.
- 폴더를 지정하면 하위 폴더까지 재귀적으로 탐색하여 `.st` 파일을 수집합니다.
- 명시적으로 지정한 파일은 확장자와 관계없이 그대로 처리합니다.
- 같은 파일이 중복 입력되면 한 번만 처리합니다.

예:

```bash
st-lines s1.st s2.st "s 3.txt" ./folder1 "./folder 2"
```

## 출력 정보

실행 중 콘솔에 아래 정보가 표시됩니다.

- 전체 대상 파일 수
- 진행 그래프
- 경과 시간
- 완료 시간
- 성공/실패 파일 수
- 결과 파일 경로

## 출력 파일 형식

출력 파일은 CSV 형식으로 저장됩니다.

출력 파일 첫 줄에는 헤더가 기록됩니다.

```text
filename,lines(with comments),lines(without comments),size(bytes),CRC32
```

이후 각 줄에 파일별 결과가 쉼표(`,`)로 구분되어 기록됩니다.

```text
relative/path/file.st,120,93,4096,1A2B3C4D
```

각 컬럼 의미:

- `filename`: 현재 작업 폴더 기준 상대 경로
- `lines(with comments)`: 주석 포함 줄 수
- `lines(without comments)`: 주석 제외 줄 수
- `size(bytes)`: 파일 원본 크기(byte)
- `CRC32`: 파일 원본 바이트 기준 CRC-32/ISO 3309, 8자리 대문자 HEX

## 줄 수 계산 기준

- 빈 줄은 제외합니다.
- 주석 포함 줄 수는 원본 파일 기준 비어 있지 않은 줄 수입니다.
- 주석 제외 줄 수는 ST 주석을 제거한 뒤 비어 있지 않은 줄 수입니다.

## ST 주석 규칙

ST 주석은 `(*` 로 시작하고 `*)` 로 끝납니다.

- 한 줄 주석 가능
- 여러 줄 주석 가능

예:

```st
PROGRAM PLC_PRG
VAR
   myVar : INT; (* comment for myVar *)
END_VAR

   (* comment multi-line
    * myVar ....
    * warning ...
    *)
   myVar := 1000;
END_PROGRAM
```

이 도구는 문자열 내부의 `(* ... *)` 패턴은 주석으로 처리하지 않습니다.

## 코드 품질 대시보드

이 프로젝트에는 참고 자료 구조를 반영한 코드 품질 수집 스크립트와 HTML 대시보드가 포함되어 있습니다.

메트릭 수집 및 대시보드 생성:

```bash
python scripts/metrics.py
```

생성 파일:

- `output/metrics.json`
- `output/metrics_history.json`
- `output/dashboard.html`
- `output/logs/rustfmt.txt`
- `output/logs/clippy.txt`
- `output/logs/tests.txt`

수집 항목:

- Rust 소스 파일 줄 수
- `cargo fmt --all --check`
- `cargo clippy --all-targets --all-features`
- `cargo test --all-targets`
- 테스트 함수 제외 문서화 비율
- `cargo-tarpaulin` 설치 시 선택적 커버리지

대시보드는 JSON이 내장된 형태로 생성되므로 `output/dashboard.html`을 바로 열 수 있습니다.

## 도움말

명령행 도움말:

```bash
st-lines --help
```

또는:

```bash
cargo run -- --help
```
