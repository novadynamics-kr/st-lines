# st-lines

`st-lines` is a Rust-based command-line tool for counting lines in IEC 61131-3 Structured Text (ST) source files.

- Count lines with comments
- Count lines without comments
- Calculate CRC32 for each file
- Process multiple files and folders in one run
- Recursively scan subdirectories when a folder is provided
- Show the total file count, progress bar, elapsed time, and completion time

For the Korean documentation, see [README.ko.md](README.ko.md).

## Requirements

- Rust stable
- Cargo

If Rust is not installed yet, you can install it with [rustup](https://rustup.rs/).

## Build

Debug build:

```bash
cargo build
```

Release build:

```bash
cargo build --release
```

Generated binary:

- Debug: `target/debug/st-lines`
- Release: `target/release/st-lines`

On Windows, the executable file name is `st-lines.exe`.

## Usage

Basic form:

```bash
st-lines [OPTIONS] <PATH>...
```

Example:

```bash
st-lines s1.st s2.st "s 3.st" ./folder1 "./folder 2"
```

Run directly with Cargo:

```bash
cargo run -- s1.st s2.st ./folder1
```

Use `--out` to specify the output file name:

```bash
st-lines --out result.csv s1.st ./folder1
```

If `--out` is omitted, the default output file name uses this format:

```text
lines_yyyy-mm-dd_hhmmss.csv
```

Example:

```text
lines_2026-04-22_143045.csv
```

## Input Rules

- You can pass single files, multiple files, folders, or a mix of them.
- When a folder is provided, the tool recursively collects `.st` files from all subdirectories.
- Files explicitly provided on the command line are processed as-is, regardless of extension.
- Duplicate files are processed only once.

Example:

```bash
st-lines s1.st s2.st "s 3.txt" ./folder1 "./folder 2"
```

## Console Output

During execution, the tool shows:

- Total number of files to process
- Progress bar
- Elapsed time
- Completion time
- Number of successful and failed files
- Output file path

## Output File Format

The output file is written in CSV format.

The first line of the output file contains the header:

```text
filename,lines(with comments),lines(without comments),size(bytes),CRC32
```

Each following line contains one file result separated by commas:

```text
relative/path/file.st,120,93,4096,1A2B3C4D
```

Column meanings:

- `filename`: relative path from the current working directory
- `lines(with comments)`: non-empty line count from the original file
- `lines(without comments)`: non-empty line count after removing ST comments
- `size(bytes)`: original file size in bytes
- `CRC32`: CRC-32/ISO 3309 of the original file bytes, shown as 8 uppercase hexadecimal digits

## Line Counting Rules

- Empty lines are excluded.
- `lines(with comments)` is counted from the original content.
- `lines(without comments)` is counted after ST comments are removed.

## ST Comment Rules

ST comments start with `(*` and end with `*)`.

- Single-line comments are supported
- Multi-line comments are supported

Example:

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

The tool does not treat `(* ... *)` inside string literals as comments.

## Code Quality Dashboard

This project includes a lightweight quality collector and HTML dashboard inspired by the reference dashboard workflow.

Generate metrics and the dashboard:

```bash
python scripts/metrics.py
```

Generated files:

- `output/metrics.json`
- `output/metrics_history.json`
- `output/dashboard.html`
- `output/logs/rustfmt.txt`
- `output/logs/clippy.txt`
- `output/logs/tests.txt`

Tracked checks:

- Rust source file line counts
- `cargo fmt --all --check`
- `cargo clippy --all-targets --all-features`
- `cargo test --all-targets`
- Non-test function documentation coverage
- Optional coverage via `cargo-tarpaulin` when installed

The dashboard is generated with embedded JSON, so `output/dashboard.html` can be opened directly from disk.

## Help

Command-line help:

```bash
st-lines --help
```

Or:

```bash
cargo run -- --help
```
