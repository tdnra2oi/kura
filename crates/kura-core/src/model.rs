use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

/// Unique identifier for a workspace within Kura's single window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WorkspaceId(pub u64);

/// Unique identifier for a tab within a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TabId(pub u64);

/// Represents a single explorer tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub id: TabId,
    pub title: String,
    pub current_path: PathBuf,
    pub back_stack: Vec<PathBuf>,
    pub forward_stack: Vec<PathBuf>,
}

/// Metadata for a single file or directory entry shown in the explorer list.
#[derive(Debug, Clone)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// Returns a concise display name for a path after lexical normalization,
/// handling drive roots such as `C:\`.
pub fn display_name_for_path(path: &Path) -> String {
    let normalized = normalize_path(path);
    if let Some(name) = normalized.file_name() {
        let name = name.to_string_lossy();
        if !name.is_empty() {
            return name.into_owned();
        }
    }

    let raw = normalized.to_string_lossy();
    let trimmed = raw.trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        raw.into_owned()
    } else {
        trimmed.to_string()
    }
}

/// Lexically normalizes a path without requiring it to exist on disk.
///
/// Resolves `.` and `..` components, preserves leading `..` components on relative
/// paths, clamps `..` at root directories, and keeps an empty path empty.
pub fn normalize_path(path: &Path) -> PathBuf {
    if path.as_os_str().is_empty() {
        return PathBuf::new();
    }

    let mut stack: Vec<Component<'_>> = Vec::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => match stack.last() {
                Some(Component::Normal(_)) => {
                    stack.pop();
                }
                Some(Component::RootDir) => {
                    // Clamp `..` at root (e.g., `/../a` -> `/a`, `C:\..\a` -> `C:\a`).
                }
                Some(Component::Prefix(_)) | Some(Component::ParentDir) | None => {
                    stack.push(Component::ParentDir);
                }
                Some(Component::CurDir) => unreachable!("CurDir is never pushed onto stack"),
            },
            other => stack.push(other),
        }
    }

    if stack.is_empty() {
        PathBuf::from(".")
    } else {
        stack.into_iter().collect()
    }
}

/// Compares two paths after lexical normalization.
///
/// On Windows, valid UTF-8 paths are compared using Unicode lowercase folding
/// (falling back to exact `OsStr` equality for non-UTF-8 paths), while keeping
/// structurally distinct paths such as `C:\` vs `C:` and `/` vs `""` unequal.
pub fn paths_equal(a: &Path, b: &Path) -> bool {
    let norm_a = normalize_path(a);
    let norm_b = normalize_path(b);

    #[cfg(windows)]
    {
        match (norm_a.to_str(), norm_b.to_str()) {
            (Some(str_a), Some(str_b)) => str_a.to_lowercase() == str_b.to_lowercase(),
            _ => norm_a == norm_b,
        }
    }

    #[cfg(not(windows))]
    {
        norm_a == norm_b
    }
}

/// Reads a directory and returns entries sorted with directories first, then case-insensitive name.
pub fn read_directory(path: &Path) -> Result<Vec<FileEntry>, String> {
    let read_dir = fs::read_dir(path)
        .map_err(|err| format!("Failed to read '{}': {}", path.display(), err))?;

    let mut entries = Vec::new();
    for item in read_dir {
        let entry = match item {
            Ok(entry) => entry,
            Err(_) => continue,
        };

        let entry_path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let metadata = fs::metadata(&entry_path).ok();
        let is_dir = metadata
            .as_ref()
            .map(|m| m.is_dir())
            .unwrap_or_else(|| entry.file_type().map(|t| t.is_dir()).unwrap_or(false));
        let size = if is_dir {
            0
        } else {
            metadata.as_ref().map(|m| m.len()).unwrap_or(0)
        };
        let modified = metadata.and_then(|m| m.modified().ok());

        entries.push(FileEntry {
            name,
            path: entry_path,
            is_dir,
            size,
            modified,
        });
    }

    entries.sort_by_cached_key(|entry| (!entry.is_dir, entry.name.to_lowercase()));

    Ok(entries)
}

/// Formats a file size into human-readable units.
pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

/// Formats an optional modification timestamp in local time.
pub fn format_modified(time: Option<SystemTime>) -> String {
    match time {
        Some(t) => {
            let dt: DateTime<Local> = t.into();
            dt.format("%Y-%m-%d %H:%M").to_string()
        }
        None => "-".to_string(),
    }
}

/// Discovers available drive roots on Windows, or `/` on non-Windows platforms.
pub fn available_drives() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        ('A'..='Z')
            .map(|letter| PathBuf::from(format!("{}:\\", letter)))
            .filter(|drive| drive.exists())
            .collect()
    }

    #[cfg(not(windows))]
    {
        vec![PathBuf::from("/")]
    }
}

/// Returns breadcrumb segments `(label, full_path)` from root down to `path`.
///
/// The input path is lexically normalized first so resolved `.` and `..` segments
/// do not appear in labels or cumulative paths.
pub fn path_breadcrumbs(path: &Path) -> Vec<(String, PathBuf)> {
    let normalized = normalize_path(path);
    let mut segments = Vec::new();
    let mut current = PathBuf::new();

    for component in normalized.components() {
        current.push(component.as_os_str());
        match component {
            Component::Prefix(prefix) => {
                let label = prefix.as_os_str().to_string_lossy().into_owned();
                segments.push((label, current.clone()));
            }
            Component::RootDir => {
                // `Path::components` only emits `RootDir` after a `Prefix`; merge it into that segment.
                if let Some((label, root_path)) = segments.last_mut() {
                    if !label.ends_with('\\') && !label.ends_with('/') {
                        label.push(std::path::MAIN_SEPARATOR);
                    }
                    *root_path = current.clone();
                } else {
                    let label = component.as_os_str().to_string_lossy().into_owned();
                    segments.push((label, current.clone()));
                }
            }
            Component::CurDir => {
                segments.push((".".to_string(), current.clone()));
            }
            Component::ParentDir => {
                segments.push(("..".to_string(), current.clone()));
            }
            Component::Normal(part) => {
                segments.push((part.to_string_lossy().into_owned(), current.clone()));
            }
        }
    }

    segments
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_DIR_COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempTestDir(PathBuf);

    impl TempTestDir {
        fn new(name: &str) -> Self {
            let id = TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "kura_model_test_{}_{}_{}",
                std::process::id(),
                id,
                name
            ));
            if path.exists() {
                fs::remove_dir_all(&path).expect("failed to clean stale temp test dir");
            }
            fs::create_dir_all(&path).expect("failed to create temp test dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempTestDir {
        fn drop(&mut self) {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "best-effort cleanup in test fixture Drop"
            )]
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn read_directory_sorts_dirs_first_then_case_insensitive_name() {
        let temp = TempTestDir::new("sort_order");
        for dir in ["z_dir", "B_dir", "a_dir"] {
            fs::create_dir(temp.path().join(dir)).expect("failed to create test dir");
        }
        fs::write(temp.path().join("Z_file.txt"), b"hello").expect("failed to write Z_file.txt");
        fs::write(temp.path().join("b_file.txt"), b"hi").expect("failed to write b_file.txt");
        fs::write(temp.path().join("A_file.txt"), b"").expect("failed to write A_file.txt");
        fs::write(temp.path().join("m_file.txt"), b"hello world")
            .expect("failed to write m_file.txt");

        let entries = read_directory(temp.path()).expect("read_directory should succeed");
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        let is_dirs: Vec<bool> = entries.iter().map(|e| e.is_dir).collect();
        let sizes: Vec<u64> = entries.iter().map(|e| e.size).collect();

        assert_eq!(
            names,
            vec![
                "a_dir",
                "B_dir",
                "z_dir",
                "A_file.txt",
                "b_file.txt",
                "m_file.txt",
                "Z_file.txt",
            ]
        );
        assert_eq!(is_dirs, vec![true, true, true, false, false, false, false]);
        assert_eq!(sizes, vec![0, 0, 0, 0, 2, 11, 5]);
    }

    #[test]
    fn read_directory_sorts_unicode_mixed_case_consistently() {
        let temp = TempTestDir::new("unicode_sort");
        for dir in ["Ä_dir", "b_dir"] {
            fs::create_dir(temp.path().join(dir)).expect("failed to create unicode test dir");
        }
        fs::write(temp.path().join("ä_file.txt"), b"a").expect("failed to write ä_file.txt");
        fs::write(temp.path().join("b_file.txt"), b"b").expect("failed to write b_file.txt");

        let entries = read_directory(temp.path()).expect("read_directory should succeed");
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();

        assert_eq!(names, vec!["b_dir", "Ä_dir", "b_file.txt", "ä_file.txt"]);
    }

    #[test]
    fn read_directory_handles_empty_and_missing_directories() {
        let temp = TempTestDir::new("empty_and_missing");
        let empty = read_directory(temp.path()).expect("empty dir should succeed");
        assert!(empty.is_empty());

        let missing = read_directory(&temp.path().join("does_not_exist"));
        assert!(missing.is_err());
        assert!(missing.unwrap_err().contains("Failed to read"));
    }

    #[test]
    fn normalize_path_resolves_cur_and_parent_dirs() {
        assert_eq!(normalize_path(Path::new("./a")), PathBuf::from("a"));
        assert_eq!(
            normalize_path(Path::new("projects/./kura/./src")),
            PathBuf::from("projects").join("kura").join("src")
        );
        assert_eq!(
            normalize_path(Path::new("projects/kura/../docs")),
            PathBuf::from("projects").join("docs")
        );
        assert_eq!(
            normalize_path(Path::new("projects/kura/")),
            PathBuf::from("projects").join("kura")
        );
        assert_eq!(normalize_path(Path::new("")), PathBuf::new());
        assert_eq!(normalize_path(Path::new(".")), PathBuf::from("."));
        assert_eq!(normalize_path(Path::new("./.")), PathBuf::from("."));
        assert_eq!(normalize_path(Path::new("././")), PathBuf::from("."));
        assert_eq!(normalize_path(Path::new("a/..")), PathBuf::from("."));
        assert_eq!(normalize_path(Path::new("a/b/../..")), PathBuf::from("."));

        #[cfg(windows)]
        {
            assert_eq!(
                normalize_path(Path::new(r"C:\projects\.\kura\..\src")),
                PathBuf::from(r"C:\projects\src")
            );
            assert_eq!(
                normalize_path(Path::new("C:/projects/kura/")),
                PathBuf::from(r"C:\projects\kura")
            );
            assert_eq!(normalize_path(Path::new(r"C:\")), PathBuf::from(r"C:\"));
            assert_eq!(normalize_path(Path::new(r"C:\\\")), PathBuf::from(r"C:\"));
            assert_eq!(normalize_path(Path::new(r"C:\.")), PathBuf::from(r"C:\"));
            assert_eq!(normalize_path(Path::new("C:")), PathBuf::from("C:"));
        }
    }

    #[test]
    fn normalize_path_preserves_leading_parent_dirs_and_clamps_at_root() {
        assert_eq!(normalize_path(Path::new("..")), PathBuf::from(".."));
        assert_eq!(
            normalize_path(Path::new("../..")),
            PathBuf::from("..").join("..")
        );
        assert_eq!(
            normalize_path(Path::new("../../a")),
            PathBuf::from("..").join("..").join("a")
        );
        assert_eq!(
            normalize_path(Path::new("../a/../b")),
            PathBuf::from("..").join("b")
        );
        assert_eq!(
            normalize_path(Path::new("a/../../../b")),
            PathBuf::from("..").join("..").join("b")
        );

        #[cfg(windows)]
        {
            assert_eq!(normalize_path(Path::new("/../a")), PathBuf::from(r"\a"));
            assert_eq!(normalize_path(Path::new("/..")), PathBuf::from(r"\"));
            assert_eq!(normalize_path(Path::new(r"\a\..\..")), PathBuf::from(r"\"));
            assert_eq!(
                normalize_path(Path::new(r"C:\..\a")),
                PathBuf::from(r"C:\a")
            );
            assert_eq!(
                normalize_path(Path::new(r"C:\a\..\..")),
                PathBuf::from(r"C:\")
            );
            assert_eq!(
                normalize_path(Path::new(r"\\server\share\..\a")),
                PathBuf::from(r"\\server\share\a")
            );
            assert_eq!(
                normalize_path(Path::new(r"\\server\share")),
                PathBuf::from(r"\\server\share\")
            );
            assert_eq!(
                normalize_path(Path::new(r"C:..\a")),
                PathBuf::from(r"C:..\a")
            );
            assert_eq!(normalize_path(Path::new(r"C:a\..\b")), PathBuf::from("C:b"));
            assert_eq!(
                normalize_path(Path::new(r"C:a\..\..\b")),
                PathBuf::from(r"C:..\b")
            );
            assert_eq!(normalize_path(Path::new(r"C:a\..")), PathBuf::from("C:"));
            assert_eq!(normalize_path(Path::new("C:.")), PathBuf::from("C:"));
        }

        #[cfg(not(windows))]
        {
            assert_eq!(normalize_path(Path::new("/")), PathBuf::from("/"));
            assert_eq!(normalize_path(Path::new("///")), PathBuf::from("/"));
            assert_eq!(normalize_path(Path::new("/.")), PathBuf::from("/"));
            assert_eq!(normalize_path(Path::new("/a/b/../..")), PathBuf::from("/"));
            assert_eq!(normalize_path(Path::new("/../a")), PathBuf::from("/a"));
            assert_eq!(normalize_path(Path::new("/..")), PathBuf::from("/"));
        }
    }

    #[test]
    fn paths_equal_compares_normalized_paths_by_platform_rules() {
        assert!(paths_equal(
            Path::new("projects/kura/"),
            Path::new("projects/./kura/src/..")
        ));
        assert!(!paths_equal(
            Path::new("projects/kura"),
            Path::new("projects/docs")
        ));
        assert!(paths_equal(Path::new(""), Path::new("")));
        assert!(!paths_equal(Path::new("/"), Path::new("")));
        assert!(!paths_equal(Path::new("."), Path::new("")));
        assert!(paths_equal(Path::new("."), Path::new("./.")));
        assert!(paths_equal(Path::new("."), Path::new("a/..")));
        assert!(paths_equal(Path::new("./a"), Path::new("a")));
        assert!(!paths_equal(Path::new("/a"), Path::new("a")));
        assert!(paths_equal(Path::new(".."), Path::new("../.")));
        assert!(!paths_equal(Path::new(".."), Path::new("../..")));
        assert!(paths_equal(Path::new("/../a"), Path::new("/a")));
        assert!(!paths_equal(Path::new("../../a"), Path::new("a")));
        assert!(paths_equal(Path::new("../../a"), Path::new(".././../a/")));

        #[cfg(windows)]
        {
            assert!(paths_equal(
                Path::new("projects/Kura"),
                Path::new("projects/kura")
            ));
            assert!(paths_equal(
                Path::new("projects/kura"),
                Path::new(r"projects\kura")
            ));
            assert!(paths_equal(
                Path::new("projects/Äpfel"),
                Path::new("projects/äpfel")
            ));
            assert!(paths_equal(
                Path::new("projects/Café"),
                Path::new("projects/CAFÉ")
            ));
            assert!(!paths_equal(
                Path::new("projects/straße"),
                Path::new("projects/STRASSE")
            ));
            assert!(!paths_equal(Path::new(r"C:\"), Path::new("C:")));
            assert!(paths_equal(Path::new(r"C:\"), Path::new("c:/")));
            assert!(paths_equal(Path::new("C:"), Path::new("c:.")));
            assert!(paths_equal(Path::new(r"C:a\.."), Path::new("c:")));
            assert!(!paths_equal(
                Path::new(r"C:\projects"),
                Path::new(r"\projects")
            ));
            assert!(paths_equal(
                Path::new(r"C:\projects\"),
                Path::new("c:/PROJECTS/./")
            ));
            assert!(paths_equal(Path::new(r"C:\..\a"), Path::new(r"c:\a")));
            assert!(!paths_equal(Path::new(r"\"), Path::new("")));
            assert!(paths_equal(
                Path::new(r"\\server\share"),
                Path::new(r"\\SERVER\SHARE\")
            ));
            assert!(paths_equal(
                Path::new(r"\\server\share\docs"),
                Path::new(r"\\SERVER\SHARE\a\..\DOCS\")
            ));
        }

        #[cfg(not(windows))]
        {
            assert!(!paths_equal(
                Path::new("projects/Kura"),
                Path::new("projects/kura")
            ));
            assert!(!paths_equal(
                Path::new("projects/Äpfel"),
                Path::new("projects/äpfel")
            ));
            assert!(paths_equal(Path::new("/"), Path::new("///")));
        }
    }

    #[cfg(windows)]
    #[test]
    fn paths_equal_falls_back_to_exact_os_str_comparison_for_non_utf8_paths() {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;

        let wide_a1 = PathBuf::from(OsString::from_wide(&[b'a' as u16, 0xD800]));
        let wide_a1_dup = PathBuf::from(OsString::from_wide(&[b'a' as u16, 0xD800]));
        let wide_a2 = PathBuf::from(OsString::from_wide(&[b'a' as u16, 0xD801]));
        let wide_upper_a1 = PathBuf::from(OsString::from_wide(&[b'A' as u16, 0xD800]));

        assert!(paths_equal(&wide_a1, &wide_a1_dup));
        assert!(!paths_equal(&wide_a1, &wide_a2));
        assert!(!paths_equal(&wide_a1, &wide_upper_a1));
    }

    #[test]
    fn path_breadcrumbs_builds_cumulative_segments() {
        assert_eq!(
            path_breadcrumbs(Path::new("projects/kura/src")),
            vec![
                ("projects".to_string(), PathBuf::from("projects")),
                ("kura".to_string(), PathBuf::from("projects").join("kura")),
                (
                    "src".to_string(),
                    PathBuf::from("projects").join("kura").join("src"),
                ),
            ]
        );
        assert_eq!(
            path_breadcrumbs(Path::new("projects/./kura/../docs")),
            vec![
                ("projects".to_string(), PathBuf::from("projects")),
                ("docs".to_string(), PathBuf::from("projects").join("docs")),
            ]
        );
        assert_eq!(
            path_breadcrumbs(Path::new(".")),
            vec![(".".to_string(), PathBuf::from("."))]
        );
        assert_eq!(
            path_breadcrumbs(Path::new("./.")),
            vec![(".".to_string(), PathBuf::from("."))]
        );
        assert_eq!(
            path_breadcrumbs(Path::new("a/..")),
            vec![(".".to_string(), PathBuf::from("."))]
        );
        assert_eq!(
            path_breadcrumbs(Path::new("..")),
            vec![("..".to_string(), PathBuf::from(".."))]
        );
        assert_eq!(
            path_breadcrumbs(Path::new("../../a")),
            vec![
                ("..".to_string(), PathBuf::from("..")),
                ("..".to_string(), PathBuf::from("..").join("..")),
                ("a".to_string(), PathBuf::from("..").join("..").join("a")),
            ]
        );
        assert!(path_breadcrumbs(Path::new("")).is_empty());

        #[cfg(windows)]
        {
            assert_eq!(
                path_breadcrumbs(Path::new(r"C:\")),
                vec![(r"C:\".to_string(), PathBuf::from(r"C:\"))]
            );
            assert_eq!(
                path_breadcrumbs(Path::new("C:")),
                vec![("C:".to_string(), PathBuf::from("C:"))]
            );
            assert_eq!(
                path_breadcrumbs(Path::new(r"C:projects\kura")),
                vec![
                    ("C:".to_string(), PathBuf::from("C:")),
                    ("projects".to_string(), PathBuf::from("C:projects")),
                    ("kura".to_string(), PathBuf::from(r"C:projects\kura")),
                ]
            );
            assert_eq!(
                path_breadcrumbs(Path::new(r"C:..\a")),
                vec![
                    ("C:".to_string(), PathBuf::from("C:")),
                    ("..".to_string(), PathBuf::from("C:..")),
                    ("a".to_string(), PathBuf::from(r"C:..\a")),
                ]
            );
            assert_eq!(
                path_breadcrumbs(Path::new(r"C:\projects\kura")),
                vec![
                    (r"C:\".to_string(), PathBuf::from(r"C:\")),
                    ("projects".to_string(), PathBuf::from(r"C:\projects")),
                    ("kura".to_string(), PathBuf::from(r"C:\projects\kura")),
                ]
            );
            assert_eq!(
                path_breadcrumbs(Path::new(r"C:\projects\.\kura\..\src")),
                vec![
                    (r"C:\".to_string(), PathBuf::from(r"C:\")),
                    ("projects".to_string(), PathBuf::from(r"C:\projects")),
                    ("src".to_string(), PathBuf::from(r"C:\projects\src")),
                ]
            );
            assert_eq!(
                path_breadcrumbs(Path::new(r"C:\..\a")),
                vec![
                    (r"C:\".to_string(), PathBuf::from(r"C:\")),
                    ("a".to_string(), PathBuf::from(r"C:\a")),
                ]
            );
            assert_eq!(
                path_breadcrumbs(Path::new(r"\")),
                vec![(r"\".to_string(), PathBuf::from(r"\"))]
            );
            assert_eq!(
                path_breadcrumbs(Path::new(r"\projects\kura")),
                vec![
                    (r"\".to_string(), PathBuf::from(r"\")),
                    ("projects".to_string(), PathBuf::from(r"\projects")),
                    ("kura".to_string(), PathBuf::from(r"\projects\kura")),
                ]
            );
            assert_eq!(
                path_breadcrumbs(Path::new(r"\..\projects")),
                vec![
                    (r"\".to_string(), PathBuf::from(r"\")),
                    ("projects".to_string(), PathBuf::from(r"\projects")),
                ]
            );
            assert_eq!(
                path_breadcrumbs(Path::new(r"\\server\share")),
                vec![(
                    r"\\server\share\".to_string(),
                    PathBuf::from(r"\\server\share\"),
                )]
            );
            assert_eq!(
                path_breadcrumbs(Path::new(r"\\server\share\docs")),
                vec![
                    (
                        r"\\server\share\".to_string(),
                        PathBuf::from(r"\\server\share\"),
                    ),
                    ("docs".to_string(), PathBuf::from(r"\\server\share\docs")),
                ]
            );
            assert_eq!(
                path_breadcrumbs(Path::new(r"\\server\share\a\..\docs")),
                vec![
                    (
                        r"\\server\share\".to_string(),
                        PathBuf::from(r"\\server\share\"),
                    ),
                    ("docs".to_string(), PathBuf::from(r"\\server\share\docs")),
                ]
            );
        }

        #[cfg(not(windows))]
        {
            assert_eq!(
                path_breadcrumbs(Path::new("/")),
                vec![("/".to_string(), PathBuf::from("/"))]
            );
            assert_eq!(
                path_breadcrumbs(Path::new("/projects/kura")),
                vec![
                    ("/".to_string(), PathBuf::from("/")),
                    ("projects".to_string(), PathBuf::from("/projects")),
                    ("kura".to_string(), PathBuf::from("/projects/kura")),
                ]
            );
            assert_eq!(
                path_breadcrumbs(Path::new("/../projects/./kura")),
                vec![
                    ("/".to_string(), PathBuf::from("/")),
                    ("projects".to_string(), PathBuf::from("/projects")),
                    ("kura".to_string(), PathBuf::from("/projects/kura")),
                ]
            );
        }

        // Invariant: for any non-empty path, the final breadcrumb path equals normalize_path(path).
        let samples: &[&str] = &[
            ".",
            "./.",
            "..",
            "../../a",
            "projects/./kura/../docs",
            "/../projects/kura/",
        ];
        for sample in samples {
            let p = Path::new(sample);
            let crumbs = path_breadcrumbs(p);
            assert_eq!(
                crumbs.last().map(|(_, path)| path),
                Some(&normalize_path(p)),
                "last breadcrumb path mismatch for '{sample}'"
            );
        }
    }

    #[test]
    fn display_name_for_path_handles_regular_trailing_and_root_paths() {
        assert_eq!(display_name_for_path(Path::new("projects/kura")), "kura");
        assert_eq!(display_name_for_path(Path::new("projects/kura/")), "kura");
        assert_eq!(
            display_name_for_path(Path::new("/")),
            std::path::MAIN_SEPARATOR_STR
        );
        assert_eq!(display_name_for_path(Path::new(".")), ".");
        assert_eq!(display_name_for_path(Path::new("..")), "..");
        assert_eq!(display_name_for_path(Path::new("")), "");

        #[cfg(windows)]
        {
            assert_eq!(display_name_for_path(Path::new(r"C:\")), "C:");
            assert_eq!(display_name_for_path(Path::new("C:")), "C:");
            assert_eq!(
                display_name_for_path(Path::new(r"\\server\share")),
                r"\\server\share"
            );
        }
    }

    #[test]
    fn display_name_for_path_normalizes_unnormalized_paths() {
        assert_eq!(
            display_name_for_path(Path::new("projects/kura/..")),
            "projects"
        );
        assert_eq!(
            display_name_for_path(Path::new("projects/./kura/../docs/")),
            "docs"
        );
        assert_eq!(display_name_for_path(Path::new("./a")), "a");
        assert_eq!(display_name_for_path(Path::new("./.")), ".");
        assert_eq!(display_name_for_path(Path::new("a/..")), ".");
        assert_eq!(display_name_for_path(Path::new("a/b/../..")), ".");
        assert_eq!(display_name_for_path(Path::new("../.")), "..");
        assert_eq!(display_name_for_path(Path::new("a/../..")), "..");
        assert_eq!(
            display_name_for_path(Path::new("../../")),
            PathBuf::from("..").join("..").to_string_lossy()
        );
        assert_eq!(display_name_for_path(Path::new("../../a")), "a");
        assert_eq!(
            display_name_for_path(Path::new("/..")),
            std::path::MAIN_SEPARATOR_STR
        );
        assert_eq!(
            display_name_for_path(Path::new("///")),
            std::path::MAIN_SEPARATOR_STR
        );
        assert_eq!(display_name_for_path(Path::new("/../a")), "a");

        #[cfg(windows)]
        {
            use std::ffi::OsString;
            use std::os::windows::ffi::OsStringExt;

            assert_eq!(display_name_for_path(Path::new(r"C:\projects\..")), "C:");
            assert_eq!(display_name_for_path(Path::new(r"C:\..")), "C:");
            assert_eq!(display_name_for_path(Path::new(r"C:\\\")), "C:");
            assert_eq!(display_name_for_path(Path::new(r"C:\.")), "C:");
            assert_eq!(display_name_for_path(Path::new(r"C:a\..")), "C:");
            assert_eq!(display_name_for_path(Path::new(r"C:\..\a")), "a");
            assert_eq!(
                display_name_for_path(Path::new(r"\\server\share\docs\..")),
                r"\\server\share"
            );
            assert_eq!(
                display_name_for_path(Path::new(r"\\server\share\..\docs")),
                "docs"
            );

            let non_utf8_leaf = OsString::from_wide(&[b'a' as u16, 0xD800]);
            let non_utf8_path = PathBuf::from("projects").join(non_utf8_leaf);
            assert_eq!(display_name_for_path(&non_utf8_path), "a\u{FFFD}");
        }

        // Invariant: display_name_for_path(p) always matches display_name_for_path(&normalize_path(p)).
        let samples = [
            "",
            ".",
            "./.",
            "..",
            "../..",
            "../../a",
            "projects/kura/..",
            "projects/./kura/../docs/",
            "/../projects/kura/",
            "/..",
        ];
        for sample in samples {
            let path = Path::new(sample);
            assert_eq!(
                display_name_for_path(path),
                display_name_for_path(&normalize_path(path)),
                "display_name_for_path mismatch for '{sample}'"
            );
        }
    }

    #[test]
    fn format_size_formats_bytes_kb_mb_and_gb() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1023), "1023 B");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(1024 * 1024), "1.0 MB");
        assert_eq!(format_size(1024 * 1024 * 1024), "1.0 GB");
        assert_eq!(format_size(5 * 1024 * 1024 * 1024), "5.0 GB");
    }

    #[test]
    fn format_modified_handles_none_and_timestamp() {
        assert_eq!(format_modified(None), "-");

        let epoch = SystemTime::UNIX_EPOCH;
        let expected = DateTime::<Local>::from(epoch)
            .format("%Y-%m-%d %H:%M")
            .to_string();
        assert_eq!(format_modified(Some(epoch)), expected);
    }
}
