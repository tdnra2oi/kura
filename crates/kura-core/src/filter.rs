use crate::model::FileEntry;

/// Returns `true` when `name` matches the incremental filename filter `query`.
///
/// An empty `query` matches every entry. Non-empty queries perform a
/// case-insensitive Unicode substring match (`to_lowercase`) without trimming
/// whitespace so filenames containing spaces can be filtered directly.
pub fn matches_filename_filter(name: &str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let needle = query.to_lowercase();
    name.to_lowercase().contains(&needle)
}

/// Returns the indices of `entries` whose `name` matches `query`, preserving
/// their existing order.
pub fn filter_entry_indices(entries: &[FileEntry], query: &str) -> Vec<usize> {
    if query.is_empty() {
        return (0..entries.len()).collect();
    }
    let needle = query.to_lowercase();
    entries
        .iter()
        .enumerate()
        .filter_map(|(ix, entry)| entry.name.to_lowercase().contains(&needle).then_some(ix))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{filter_entry_indices, matches_filename_filter};
    use crate::model::FileEntry;
    use std::path::PathBuf;

    fn entry(name: &str, is_dir: bool) -> FileEntry {
        FileEntry {
            name: name.to_string(),
            path: PathBuf::from("fixtures").join(name),
            is_dir,
            size: 0,
            modified: None,
        }
    }

    #[test]
    fn empty_query_matches_all_names() {
        assert!(matches_filename_filter("README.md", ""));
        assert!(matches_filename_filter("", ""));
    }

    #[test]
    fn matches_case_insensitive_ascii_and_unicode_substrings() {
        assert!(matches_filename_filter("README.md", "readme"));
        assert!(matches_filename_filter("readme.md", "README"));
        assert!(matches_filename_filter("Report_2026_Final.PDF", "2026_f"));
        assert!(matches_filename_filter("議事録_2026年12月.txt", "議事録"));
        assert!(matches_filename_filter("Über_Doc.txt", "über"));
        assert!(!matches_filename_filter("README.md", "changelog"));
    }

    #[test]
    fn preserves_whitespace_so_filenames_with_spaces_can_be_filtered() {
        assert!(matches_filename_filter("My Document.txt", "my doc"));
        assert!(matches_filename_filter("My Document.txt", " "));
        assert!(!matches_filename_filter("MyDocument.txt", " "));
    }

    #[test]
    fn filter_entry_indices_preserves_order_and_handles_no_matches() {
        let entries = vec![
            entry("Alpha_Dir", true),
            entry("Beta_Dir", true),
            entry("alpha_notes.txt", false),
            entry("gamma.rs", false),
        ];

        assert_eq!(filter_entry_indices(&entries, ""), vec![0, 1, 2, 3]);
        assert_eq!(filter_entry_indices(&entries, "ALPHA"), vec![0, 2]);
        assert_eq!(filter_entry_indices(&entries, ".rs"), vec![3]);
        assert_eq!(
            filter_entry_indices(&entries, "nonexistent"),
            Vec::<usize>::new()
        );
    }
}
