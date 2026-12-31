use std::borrow::Cow;
use std::path::{Component, Path, PathBuf};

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
                Some(Component::Prefix(_) | Component::ParentDir) | None => {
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
                    root_path.clone_from(&current);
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

/// Parses a user-entered address bar string into a lexically normalized target path.
///
/// Trims surrounding whitespace, strips a single pair of outer double quotes
/// (e.g. from Windows "Copy as path"), expands Windows `%ENV_VAR%` references
/// and leading `~`, expands bare Windows drive letters (`C:` -> `C:\`), resolves
/// relative paths against `base_dir`, and normalizes the result.
///
/// Returns `None` when the input is empty or contains only whitespace/empty quotes.
pub fn parse_address_input(raw: &str, base_dir: &Path) -> Option<PathBuf> {
    parse_address_input_with(raw, base_dir, dirs::home_dir, |name| {
        std::env::var(name).ok()
    })
}

/// Parses a user-entered address bar string using caller-supplied home directory
/// and environment variable resolvers.
///
/// Mirrors [`parse_address_input`] without reading process-global environment variables
/// or OS user directories.
pub fn parse_address_input_with<FHome, FEnv>(
    raw: &str,
    base_dir: &Path,
    home_dir: FHome,
    env_var: FEnv,
) -> Option<PathBuf>
where
    FHome: FnOnce() -> Option<PathBuf>,
    FEnv: Fn(&str) -> Option<String>,
{
    let trimmed = raw.trim();
    let unquoted = if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed[1..trimmed.len() - 1].trim()
    } else {
        trimmed
    };
    if unquoted.is_empty() {
        return None;
    }

    let env_expanded = expand_windows_env_vars(unquoted, &env_var);
    let drive_expanded = expand_windows_bare_drive(&env_expanded);
    let candidate = expand_tilde(&drive_expanded, home_dir);

    let resolved = if base_dir.as_os_str().is_empty() {
        candidate
    } else {
        base_dir.join(&candidate)
    };
    Some(normalize_path(&resolved))
}

#[cfg(windows)]
fn expand_windows_env_vars(input: &str, env_var: &impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        if let Some(end) = after_start.find('%') {
            let var_name = &after_start[..end];
            if !var_name.is_empty()
                && let Some(val) = env_var(var_name)
            {
                out.push_str(&val);
                rest = &after_start[end + 1..];
                continue;
            }
            out.push('%');
            rest = after_start;
        } else {
            out.push_str(&rest[start..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(not(windows))]
fn expand_windows_env_vars(input: &str, _env_var: &impl Fn(&str) -> Option<String>) -> String {
    input.to_string()
}

#[cfg(windows)]
fn expand_windows_bare_drive(input: &str) -> Cow<'_, str> {
    let bytes = input.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        Cow::Owned(format!("{}:\\", (bytes[0] as char).to_ascii_uppercase()))
    } else {
        Cow::Borrowed(input)
    }
}

#[cfg(not(windows))]
fn expand_windows_bare_drive(input: &str) -> Cow<'_, str> {
    Cow::Borrowed(input)
}

fn expand_tilde(input: &str, home_dir: impl FnOnce() -> Option<PathBuf>) -> PathBuf {
    if input == "~" {
        return home_dir().unwrap_or_else(|| PathBuf::from(input));
    }
    if let Some(rest) = input
        .strip_prefix("~/")
        .or_else(|| input.strip_prefix("~\\"))
        && let Some(home) = home_dir()
    {
        return if rest.is_empty() {
            home
        } else {
            home.join(rest)
        };
    }
    PathBuf::from(input)
}

#[cfg(test)]
mod tests {
    use super::*;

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

        let wide_a1 = PathBuf::from(OsString::from_wide(&[u16::from(b'a'), 0xD800]));
        let wide_a1_dup = PathBuf::from(OsString::from_wide(&[u16::from(b'a'), 0xD800]));
        let wide_a2 = PathBuf::from(OsString::from_wide(&[u16::from(b'a'), 0xD801]));
        let wide_upper_a1 = PathBuf::from(OsString::from_wide(&[u16::from(b'A'), 0xD800]));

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
        assert_eq!(path_breadcrumbs(Path::new("")), Vec::new());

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

            let non_utf8_leaf = OsString::from_wide(&[u16::from(b'a'), 0xD800]);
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
    fn parse_address_input_trims_unquotes_and_rejects_blank() {
        let base = Path::new("projects/kura");
        let no_home = || None;
        let no_env = |_: &str| None;

        assert_eq!(parse_address_input_with("", base, no_home, no_env), None);
        assert_eq!(
            parse_address_input_with("   \t  ", base, no_home, no_env),
            None
        );
        assert_eq!(
            parse_address_input_with(r#""""#, base, no_home, no_env),
            None
        );
        assert_eq!(
            parse_address_input_with(r#"  "   "  "#, base, no_home, no_env),
            None
        );
        assert_eq!(
            parse_address_input_with(r#"  "src/ui"  "#, base, no_home, no_env),
            Some(
                PathBuf::from("projects")
                    .join("kura")
                    .join("src")
                    .join("ui")
            )
        );
    }

    #[test]
    fn parse_address_input_resolves_relative_tilde_and_normalizes() {
        let base = Path::new("projects/kura");
        let fake_home = || Some(PathBuf::from("users/demo"));
        let no_env = |_: &str| None;

        assert_eq!(
            parse_address_input_with("sub", base, fake_home, no_env),
            Some(PathBuf::from("projects").join("kura").join("sub"))
        );
        assert_eq!(
            parse_address_input_with("../docs/.", base, fake_home, no_env),
            Some(PathBuf::from("projects").join("docs"))
        );
        assert_eq!(
            parse_address_input_with(".", base, fake_home, no_env),
            Some(PathBuf::from("projects").join("kura"))
        );
        assert_eq!(
            parse_address_input_with("~", Path::new(""), fake_home, no_env),
            Some(PathBuf::from("users").join("demo"))
        );
        assert_eq!(
            parse_address_input_with("~/Documents", Path::new(""), fake_home, no_env),
            Some(PathBuf::from("users").join("demo").join("Documents"))
        );
        assert_eq!(
            parse_address_input_with("~\\Downloads", Path::new(""), fake_home, no_env),
            Some(PathBuf::from("users").join("demo").join("Downloads"))
        );
        assert_eq!(
            parse_address_input_with("~literal", base, fake_home, no_env),
            Some(PathBuf::from("projects").join("kura").join("~literal"))
        );
        assert_eq!(
            parse_address_input_with("~", base, || None, no_env),
            Some(PathBuf::from("projects").join("kura").join("~"))
        );
    }

    #[cfg(windows)]
    #[test]
    fn parse_address_input_handles_windows_drives_env_vars_and_unc() {
        let base = Path::new(r"C:\Users\demo\work");
        let fake_home = || Some(PathBuf::from(r"C:\Users\demo"));
        let fake_env = |name: &str| match name {
            "APPDATA" => Some(r"C:\Users\demo\AppData\Roaming".to_string()),
            "APP_SUB" => Some("kura".to_string()),
            _ => None,
        };

        assert_eq!(
            parse_address_input_with("d:", base, fake_home, fake_env),
            Some(PathBuf::from(r"D:\"))
        );
        assert_eq!(
            parse_address_input_with(r#"  "c:"  "#, base, fake_home, fake_env),
            Some(PathBuf::from(r"C:\"))
        );
        assert_eq!(
            parse_address_input_with(r"%APPDATA%\%APP_SUB%", base, fake_home, fake_env),
            Some(PathBuf::from(r"C:\Users\demo\AppData\Roaming\kura"))
        );
        assert_eq!(
            parse_address_input_with(r"%UNKNOWN%\%APP_SUB%", base, fake_home, fake_env),
            Some(PathBuf::from(r"C:\Users\demo\work\%UNKNOWN%\kura"))
        );
        assert_eq!(
            parse_address_input_with("100%", base, fake_home, fake_env),
            Some(PathBuf::from(r"C:\Users\demo\work\100%"))
        );
        assert_eq!(
            parse_address_input_with("%%", base, fake_home, fake_env),
            Some(PathBuf::from(r"C:\Users\demo\work\%%"))
        );
        assert_eq!(
            parse_address_input_with(r"\Projects", base, fake_home, fake_env),
            Some(PathBuf::from(r"C:\Projects"))
        );
        assert_eq!(
            parse_address_input_with(r"\\server\share\docs\..\src", base, fake_home, fake_env),
            Some(PathBuf::from(r"\\server\share\src"))
        );
        assert_eq!(
            parse_address_input_with(r"~\Documents", base, fake_home, fake_env),
            Some(PathBuf::from(r"C:\Users\demo\Documents"))
        );
    }
}
