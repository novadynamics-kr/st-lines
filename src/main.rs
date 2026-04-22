use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    time::Instant,
};

use anyhow::{bail, Context, Result};
use chrono::{DateTime, Local, TimeZone};
use clap::Parser;
use crc32fast::Hasher;
use indicatif::{ProgressBar, ProgressStyle};
use pathdiff::diff_paths;
use walkdir::WalkDir;

#[derive(Debug, Parser)]
#[command(
    name = "st-lines",
    version,
    about = "Count IEC 61131-3 Structured Text lines with and without comments.",
    arg_required_else_help = true,
    after_help = "Examples:\n  st-lines s1.st s2.st \"s 3.st\" ./folder1 \"./folder 2\"\n  st-lines --out report.txt ./project"
)]
struct Cli {
    /// Output file path. Defaults to lines_yyyy-mm-dd_hhmmss.csv.
    #[arg(long = "out", value_name = "FILE")]
    out: Option<PathBuf>,

    /// Files or folders to scan. Explicit files are processed as given,
    /// and directories are searched recursively for .st files.
    #[arg(value_name = "PATH", required = true, num_args = 1..)]
    paths: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
struct FileReport {
    relative_path: String,
    size_bytes: usize,
    lines_with_comments: usize,
    lines_without_comments: usize,
    crc32: String,
}

/// Parses command-line arguments, processes the requested files, and writes the report.
///
/// # Inputs
/// - Command-line arguments parsed into `Cli`, including optional output path and one or more input paths.
///
/// # Returns
/// - `Ok(())` when at least one file is processed successfully and the report file is written.
/// - An error when argument parsing, file discovery, file analysis, or report writing fails.
fn main() -> Result<()> {
    let cli = Cli::parse();
    let started_at = Local::now();
    let timer = Instant::now();
    let cwd = std::env::current_dir().context("failed to determine current working directory")?;
    let output_path = cli
        .out
        .unwrap_or_else(|| PathBuf::from(default_output_filename(&started_at)));

    let files = collect_input_files(&cli.paths, &cwd)?;
    if files.is_empty() {
        bail!("no input files were found");
    }

    println!("Found {} file(s) to process.", files.len());
    println!("Started at: {}", started_at.format("%Y-%m-%d %H:%M:%S %Z"));

    let progress_bar = build_progress_bar(files.len() as u64)?;
    let mut reports = Vec::with_capacity(files.len());
    let mut failed_files = Vec::new();

    for file_path in &files {
        let display_path = to_relative_display(file_path, &cwd);
        progress_bar.set_message(display_path.clone());

        match analyze_file(file_path, &cwd) {
            Ok(report) => reports.push(report),
            Err(error) => failed_files.push((display_path, error)),
        }

        progress_bar.inc(1);
    }

    progress_bar.finish_with_message("done");

    if reports.is_empty() {
        bail!("all files failed to process");
    }

    write_output_file(&output_path, &reports)
        .with_context(|| format!("failed to write report to {}", output_path.display()))?;

    let finished_at = Local::now();
    let elapsed = timer.elapsed();

    println!(
        "Completed at: {}",
        finished_at.format("%Y-%m-%d %H:%M:%S %Z")
    );
    println!(
        "Elapsed: {:02}:{:02}:{:02}",
        elapsed.as_secs() / 3600,
        (elapsed.as_secs() % 3600) / 60,
        elapsed.as_secs() % 60
    );
    println!(
        "Processed: {} succeeded, {} failed",
        reports.len(),
        failed_files.len()
    );
    println!("Output: {}", output_path.display());

    if !failed_files.is_empty() {
        eprintln!("Failed files:");
        for (path, error) in failed_files {
            eprintln!("  {}: {}", path, error);
        }
    }

    Ok(())
}

/// Collects unique files from the provided input paths.
///
/// Explicit files are added directly, while directories are searched recursively for `.st` files.
/// Relative paths are resolved against the current working directory.
///
/// # Inputs
/// - `inputs`: File and directory paths provided by the user.
/// - `cwd`: Current working directory used to resolve relative paths and sort display names.
///
/// # Returns
/// - A sorted list of unique file paths to analyze.
/// - An error if any input path cannot be accessed or is not a regular file or directory.
fn collect_input_files(inputs: &[PathBuf], cwd: &Path) -> Result<Vec<PathBuf>> {
    let mut unique_files = BTreeMap::<PathBuf, PathBuf>::new();

    for input in inputs {
        let absolute_input = if input.is_absolute() {
            input.clone()
        } else {
            cwd.join(input)
        };

        let metadata = fs::metadata(&absolute_input)
            .with_context(|| format!("unable to access {}", input.display()))?;

        if metadata.is_file() {
            let dedupe_key = canonicalize_or_fallback(&absolute_input);
            unique_files.entry(dedupe_key).or_insert(absolute_input);
            continue;
        }

        if metadata.is_dir() {
            for entry in WalkDir::new(&absolute_input)
                .follow_links(false)
                .into_iter()
                .filter_map(|entry| entry.ok())
            {
                if entry.file_type().is_file() && is_st_file(entry.path()) {
                    let discovered_file = entry.path().to_path_buf();
                    let dedupe_key = canonicalize_or_fallback(&discovered_file);
                    unique_files.entry(dedupe_key).or_insert(discovered_file);
                }
            }

            continue;
        }

        bail!("unsupported input type: {}", input.display());
    }

    let mut files: Vec<PathBuf> = unique_files.into_values().collect();
    files.sort_by(|left, right| {
        to_relative_display(left, cwd).cmp(&to_relative_display(right, cwd))
    });
    Ok(files)
}

/// Reads one file and calculates the values written to the report.
///
/// The function counts non-empty lines before and after removing ST comments,
/// records the original file size in bytes, and computes the CRC32 value from the original file bytes.
///
/// # Inputs
/// - `file_path`: Absolute or resolved path to the file being analyzed.
/// - `cwd`: Current working directory used to build the relative display path.
///
/// # Returns
/// - A `FileReport` containing the relative path, file size, line counts, and CRC32 value.
/// - An error if the file cannot be read.
fn analyze_file(file_path: &Path, cwd: &Path) -> Result<FileReport> {
    let bytes =
        fs::read(file_path).with_context(|| format!("failed to read {}", file_path.display()))?;
    let content = String::from_utf8_lossy(&bytes);

    let size_bytes = bytes.len();
    let lines_with_comments = count_non_empty_lines(&content);
    let stripped = strip_st_comments(&content);
    let lines_without_comments = count_non_empty_lines(&stripped);
    let crc32 = format_crc32(&bytes);

    Ok(FileReport {
        relative_path: to_relative_display(file_path, cwd),
        size_bytes,
        lines_with_comments,
        lines_without_comments,
        crc32,
    })
}

/// Writes all collected file results to the output report file.
///
/// The report is written as CSV with a header row followed by one row per file.
///
/// # Inputs
/// - `output_path`: Destination path for the generated report file.
/// - `reports`: File analysis results to serialize.
///
/// # Returns
/// - `Ok(())` when the parent directory is created if needed and the file is written successfully.
/// - An error if directory creation, file creation, or file writing fails.
fn write_output_file(output_path: &Path, reports: &[FileReport]) -> Result<()> {
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let file = File::create(output_path)?;
    let mut writer = BufWriter::new(file);

    writeln!(
        writer,
        "filename,lines(with comments),lines(without comments),size(bytes),CRC32"
    )?;

    for report in reports {
        writeln!(
            writer,
            "{},{},{},{},{}",
            escape_csv_field(&report.relative_path),
            report.lines_with_comments,
            report.lines_without_comments,
            report.size_bytes,
            report.crc32
        )?;
    }

    writer.flush()?;
    Ok(())
}

/// Creates and configures the progress bar used during file processing.
///
/// # Inputs
/// - `total`: Total number of files expected to be processed.
///
/// # Returns
/// - A configured `ProgressBar` instance with elapsed time, bar, count, percentage, and message fields.
/// - An error if the progress bar template cannot be created.
fn build_progress_bar(total: u64) -> Result<ProgressBar> {
    let progress_bar = ProgressBar::new(total);
    let style = ProgressStyle::with_template(
        "[{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} {percent:>3}% {msg}",
    )?
    .progress_chars("##-");

    progress_bar.set_style(style);
    Ok(progress_bar)
}

/// Escapes one string field for CSV output.
///
/// Fields containing commas, quotes, or line breaks are wrapped in double quotes,
/// and inner quotes are doubled according to CSV rules.
///
/// # Inputs
/// - `value`: Raw field text to serialize.
///
/// # Returns
/// - A CSV-safe field string.
fn escape_csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

/// Builds the default output file name from the current local timestamp.
///
/// # Inputs
/// - `timestamp`: Local timestamp captured at the start of program execution.
///
/// # Returns
/// - A file name formatted as `lines_yyyy-mm-dd_hhmmss.csv`.
fn default_output_filename<Tz: TimeZone>(timestamp: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    format!("lines_{}.csv", timestamp.format("%Y-%m-%d_%H%M%S"))
}

/// Counts non-empty lines in a text block.
///
/// A line is counted only when its trimmed content is not empty.
///
/// # Inputs
/// - `content`: Text to inspect line by line.
///
/// # Returns
/// - The number of non-empty lines in `content`.
fn count_non_empty_lines(content: &str) -> usize {
    content
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count()
}

/// Removes IEC 61131-3 ST comments from the given source text.
///
/// Comment blocks start with `(*` and end with `*)`. Newline characters inside comments are preserved
/// so that line numbering remains stable for later counting. Comment-like text inside single-quoted or
/// double-quoted strings is kept unchanged.
///
/// # Inputs
/// - `content`: Original ST source text.
///
/// # Returns
/// - A new string with ST comments removed and line breaks preserved.
fn strip_st_comments(content: &str) -> String {
    let mut output = String::with_capacity(content.len());
    let chars: Vec<char> = content.chars().collect();
    let mut index = 0;
    let mut in_comment = false;
    let mut in_single_quoted_string = false;
    let mut in_double_quoted_string = false;

    while index < chars.len() {
        let current = chars[index];
        let next = chars.get(index + 1).copied();

        if in_comment {
            if current == '*' && next == Some(')') {
                in_comment = false;
                index += 2;
                continue;
            }

            if current == '\r' || current == '\n' {
                output.push(current);
            }

            index += 1;
            continue;
        }

        if in_single_quoted_string {
            output.push(current);

            if current == '\'' {
                if next == Some('\'') {
                    output.push('\'');
                    index += 2;
                    continue;
                }

                in_single_quoted_string = false;
            }

            index += 1;
            continue;
        }

        if in_double_quoted_string {
            output.push(current);

            if current == '"' {
                if next == Some('"') {
                    output.push('"');
                    index += 2;
                    continue;
                }

                in_double_quoted_string = false;
            }

            index += 1;
            continue;
        }

        if current == '(' && next == Some('*') {
            in_comment = true;
            index += 2;
            continue;
        }

        if current == '\'' {
            in_single_quoted_string = true;
            output.push(current);
            index += 1;
            continue;
        }

        if current == '"' {
            in_double_quoted_string = true;
            output.push(current);
            index += 1;
            continue;
        }

        output.push(current);
        index += 1;
    }

    output
}

/// Computes the CRC32 checksum of the original file bytes.
///
/// # Inputs
/// - `bytes`: Raw file contents.
///
/// # Returns
/// - An uppercase 8-character hexadecimal CRC32 string.
fn format_crc32(bytes: &[u8]) -> String {
    let mut hasher = Hasher::new();
    hasher.update(bytes);
    format!("{:08X}", hasher.finalize())
}

/// Checks whether a path has the `.st` extension, ignoring case.
///
/// # Inputs
/// - `path`: Path to inspect.
///
/// # Returns
/// - `true` when the path extension is `st` in any ASCII case.
/// - `false` otherwise.
fn is_st_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.eq_ignore_ascii_case("st"))
        .unwrap_or(false)
}

/// Attempts to canonicalize a path and falls back to the original path on failure.
///
/// This is used for file de-duplication without failing the whole run if canonicalization is unavailable.
///
/// # Inputs
/// - `path`: Path to normalize.
///
/// # Returns
/// - The canonicalized path when available.
/// - The original path copy when canonicalization fails.
fn canonicalize_or_fallback(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Converts a path to a display-friendly relative path when possible.
///
/// Path separators are normalized to forward slashes for stable report output.
///
/// # Inputs
/// - `path`: File path to convert.
/// - `cwd`: Base directory used to compute the relative path.
///
/// # Returns
/// - A relative path string when `path` is under or comparable to `cwd`.
/// - The original path string when a relative path cannot be computed.
fn to_relative_display(path: &Path, cwd: &Path) -> String {
    diff_paths(path, cwd)
        .unwrap_or_else(|| path.to_path_buf())
        .to_string_lossy()
        .replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use chrono::{FixedOffset, TimeZone};

    use super::{
        count_non_empty_lines, default_output_filename, escape_csv_field, strip_st_comments,
    };

    #[test]
    fn strips_inline_and_multiline_comments() {
        let source = "\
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
";

        let stripped = strip_st_comments(source);

        assert_eq!(count_non_empty_lines(source), 10);
        assert_eq!(count_non_empty_lines(&stripped), 6);
    }

    #[test]
    fn keeps_comment_markers_inside_strings() {
        let source = "\
PROGRAM PLC_PRG
VAR
    textValue : STRING := '(*not a comment*)';
END_VAR
";

        let stripped = strip_st_comments(source);

        assert_eq!(count_non_empty_lines(&stripped), 4);
        assert!(stripped.contains("(*not a comment*)"));
    }

    #[test]
    fn handles_comments_that_start_and_end_on_same_line() {
        let source = "value := 1; (* ignored *) nextValue := 2;\n";
        let stripped = strip_st_comments(source);

        assert_eq!(stripped.trim(), "value := 1;  nextValue := 2;");
    }

    #[test]
    fn formats_default_output_file_name_with_date_and_time() {
        let timestamp = FixedOffset::east_opt(9 * 3600)
            .unwrap()
            .with_ymd_and_hms(2026, 4, 22, 14, 30, 45)
            .single()
            .unwrap();

        assert_eq!(
            default_output_filename(&timestamp),
            "lines_2026-04-22_143045.csv"
        );
    }

    #[test]
    fn escapes_csv_fields_when_needed() {
        assert_eq!(
            escape_csv_field("sample_data/with,comma\"quote\".st"),
            "\"sample_data/with,comma\"\"quote\"\".st\""
        );
        assert_eq!(
            escape_csv_field("sample_data/simple.st"),
            "sample_data/simple.st"
        );
    }
}
