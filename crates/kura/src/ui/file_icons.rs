use super::file_list::FileTableDelegate;
use gpui_kit::component::table::TableState;
use gpui_kit::{App, BackgroundExecutor, Context, RenderImage, Task};
use image::{Frame, RgbaImage};
use kura_core::file_icon::{IconCacheKey, IconRequest, ShellIconBitmap, resolve_file_icons_batch};
use kura_core::path::paths_equal;
use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;

/// Maximum number of file icon entries retained in memory (~0.5-2 MiB for 16x16-32x32 BGRA8).
pub(super) const DEFAULT_MAX_CACHED_ICONS: usize = 512;

pub(super) type IconBatchFuture =
    Pin<Box<dyn Future<Output = Vec<Option<ShellIconBitmap>>> + Send>>;

pub(super) type IconBatchResolver =
    Arc<dyn Fn(Vec<IconRequest>, BackgroundExecutor) -> IconBatchFuture + Send + Sync>;

/// Production file icon resolver backed by `kura_core::file_icon::resolve_file_icons_batch`
/// on GPUI's `BackgroundExecutor`.
pub(super) fn default_icon_resolver() -> IconBatchResolver {
    Arc::new(|requests, executor| {
        Box::pin(executor.spawn(async move { resolve_file_icons_batch(&requests) }))
    })
}

/// Test-only resolver that immediately returns `None` for every request without touching OS APIs.
#[cfg(test)]
pub(super) fn noop_icon_resolver() -> IconBatchResolver {
    Arc::new(|requests, _executor| Box::pin(std::future::ready(vec![None; requests.len()])))
}

enum CachedIconState {
    Loading(u64),
    Ready(Arc<RenderImage>),
    Failed,
}

struct CachedIconEntry {
    state: CachedIconState,
    last_used: u64,
}

struct QueuedIconRequest {
    request_id: u64,
    request: IconRequest,
}

/// Viewport-driven async cache of OS file icons for [`FileTableDelegate`].
///
/// `icon_for_file` performs an O(1) cache lookup during `render_td` and coalesces all
/// uncached visible rows from a frame into a single `BackgroundExecutor` batch.
/// Evicted `RenderImage`s are explicitly released via `App::drop_image`, and the in-flight
/// `Task<()>` is cancelled automatically on drop.
pub(super) struct FileIconStore {
    entries: HashMap<IconCacheKey, CachedIconEntry>,
    access_clock: u64,
    next_request_id: u64,
    pending_queue: Vec<QueuedIconRequest>,
    in_flight_task: Option<Task<()>>,
    resolver: IconBatchResolver,
    max_entries: usize,
}

impl FileIconStore {
    pub(super) fn new(resolver: IconBatchResolver) -> Self {
        Self::with_capacity(resolver, DEFAULT_MAX_CACHED_ICONS)
    }

    pub(super) fn with_capacity(resolver: IconBatchResolver, max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            access_clock: 0,
            next_request_id: 0,
            pending_queue: Vec::new(),
            in_flight_task: None,
            resolver,
            max_entries: max_entries.max(1),
        }
    }

    /// Returns the cached native icon for `path`, or queues an async resolution and returns `None`
    /// so the caller renders the fallback vector icon without blocking.
    pub(super) fn icon_for_file(
        &mut self,
        path: &Path,
        cx: &mut Context<TableState<FileTableDelegate>>,
    ) -> Option<Arc<RenderImage>> {
        let key = IconCacheKey::for_file(path);
        if let Some(entry) = self.entries.get_mut(&key) {
            self.access_clock = self.access_clock.wrapping_add(1);
            entry.last_used = self.access_clock;
            return match &entry.state {
                CachedIconState::Ready(image) => Some(Arc::clone(image)),
                CachedIconState::Loading(_) | CachedIconState::Failed => None,
            };
        }

        self.access_clock = self.access_clock.wrapping_add(1);
        self.next_request_id = self.next_request_id.wrapping_add(1);
        let request_id = self.next_request_id;
        let last_used = self.access_clock;

        self.entries.insert(
            key.clone(),
            CachedIconEntry {
                state: CachedIconState::Loading(request_id),
                last_used,
            },
        );
        self.pending_queue.push(QueuedIconRequest {
            request_id,
            request: IconRequest {
                key,
                path: path.to_path_buf(),
            },
        });

        if self.in_flight_task.is_none() {
            self.spawn_drain_task(cx);
        }

        None
    }

    /// Invalidates path-scoped cached icons (`.exe`, `.lnk`, `.ico`, etc.) inside `dir`,
    /// leaving extension-scoped icons cached.
    pub(super) fn invalidate_dir_path_icons(&mut self, dir: &Path, cx: &mut App) {
        let keys_to_remove: Vec<IconCacheKey> = self
            .entries
            .keys()
            .filter(|key| {
                key.path()
                    .and_then(Path::parent)
                    .is_some_and(|parent| paths_equal(parent, dir))
            })
            .cloned()
            .collect();

        for key in keys_to_remove {
            if let Some(entry) = self.entries.remove(&key)
                && let CachedIconState::Ready(image) = entry.state
            {
                cx.drop_image(image, None);
            }
        }

        self.pending_queue.retain(|queued| {
            !queued
                .request
                .key
                .path()
                .and_then(Path::parent)
                .is_some_and(|parent| paths_equal(parent, dir))
        });
    }

    fn spawn_drain_task(&mut self, cx: &mut Context<TableState<FileTableDelegate>>) {
        let resolver = Arc::clone(&self.resolver);
        let task = cx.spawn(async move |table, cx| {
            loop {
                let batch = match table.update(cx, |table, _cx| {
                    let icons = table.delegate_mut().file_icons_mut();
                    let batch = icons.take_pending_batch();
                    if batch.is_empty() {
                        icons.in_flight_task = None;
                    }
                    batch
                }) {
                    Ok(batch) if !batch.is_empty() => batch,
                    Ok(_) => break,
                    Err(err) => {
                        tracing::trace!(error = %err, "FileTable dropped before icon batch started");
                        break;
                    }
                };

                let requests: Vec<IconRequest> =
                    batch.iter().map(|queued| queued.request.clone()).collect();
                let resolved = (resolver)(requests, cx.background_executor().clone()).await;

                if let Err(err) = table.update(cx, |table, cx| {
                    let changed = table
                        .delegate_mut()
                        .file_icons_mut()
                        .apply_batch_results(batch, resolved, cx);
                    if changed {
                        cx.notify();
                    }
                }) {
                    tracing::trace!(error = %err, "FileTable dropped before icon batch completed");
                    break;
                }
            }
        });
        self.in_flight_task = Some(task);
    }

    fn take_pending_batch(&mut self) -> Vec<QueuedIconRequest> {
        std::mem::take(&mut self.pending_queue)
    }

    fn apply_batch_results(
        &mut self,
        batch: Vec<QueuedIconRequest>,
        results: Vec<Option<ShellIconBitmap>>,
        cx: &mut App,
    ) -> bool {
        let mut changed = false;
        let mut results_iter = results.into_iter();

        for queued in batch {
            let maybe_bitmap = results_iter.next().flatten();
            let is_current = self.entries.get(&queued.request.key).is_some_and(|entry| {
                matches!(entry.state, CachedIconState::Loading(id) if id == queued.request_id)
            });
            if !is_current {
                continue;
            }

            self.access_clock = self.access_clock.wrapping_add(1);
            let last_used = self.access_clock;
            let next_state = match maybe_bitmap.and_then(bitmap_to_render_image) {
                Some(image) => {
                    changed = true;
                    CachedIconState::Ready(image)
                }
                None => CachedIconState::Failed,
            };

            if let Some(entry) = self.entries.get_mut(&queued.request.key) {
                entry.state = next_state;
                entry.last_used = last_used;
            }
        }

        self.evict_if_over_cap(cx);
        changed
    }

    fn evict_if_over_cap(&mut self, cx: &mut App) {
        while self.entries.len() > self.max_entries {
            let victim_key = self
                .entries
                .iter()
                .filter(|(_, entry)| !matches!(entry.state, CachedIconState::Loading(_)))
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(key, _)| key.clone());

            let Some(victim_key) = victim_key else {
                break;
            };

            if let Some(entry) = self.entries.remove(&victim_key)
                && let CachedIconState::Ready(image) = entry.state
            {
                cx.drop_image(image, None);
            }
        }
    }
}

/// Saturation retention percentage applied to Windows Shell icons so vivid system colors
/// harmonize with Kura's muted UI palette while preserving color-coded file recognition.
const ICON_SATURATION_PERCENT: u32 = 72;

fn bitmap_to_render_image(bitmap: ShellIconBitmap) -> Option<Arc<RenderImage>> {
    let (width, height, mut bgra) = bitmap.into_parts();
    soften_icon_saturation(&mut bgra, ICON_SATURATION_PERCENT);
    let buffer = RgbaImage::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
}

fn soften_icon_saturation(bgra: &mut [u8], saturation_percent: u32) {
    let sat = saturation_percent.min(100);
    let inv = 100 - sat;
    for px in bgra.as_chunks_mut::<4>().0 {
        if px[3] == 0 {
            continue;
        }
        let b = u32::from(px[0]);
        let g = u32::from(px[1]);
        let r = u32::from(px[2]);
        let luma = (2126 * r + 7152 * g + 722 * b + 5000) / 10_000;
        px[0] = ((b * sat + luma * inv + 50) / 100).min(255) as u8;
        px[1] = ((g * sat + luma * inv + 50) / 100).min(255) as u8;
        px[2] = ((r * sat + luma * inv + 50) / 100).min(255) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::{FileIconStore, bitmap_to_render_image, noop_icon_resolver};
    use gpui_kit::TestAppContext;
    use kura_core::file_icon::{IconCacheKey, ShellIconBitmap};
    use std::path::{Path, PathBuf};

    fn sample_bitmap() -> ShellIconBitmap {
        ShellIconBitmap::new(2, 2, vec![255; 16]).expect("valid 2x2 bitmap")
    }

    #[test]
    fn soften_icon_saturation_reduces_chroma_and_skips_transparent_pixels() {
        let mut bgra = vec![0, 0, 255, 255, 0, 0, 255, 0];
        super::soften_icon_saturation(&mut bgra, 50);
        // Opaque pure red (B=0, G=0, R=255) moves halfway toward Rec.709 luma (~54).
        assert!(bgra[2] < 200 && bgra[2] > 120);
        assert!(bgra[0] > 15 && bgra[1] > 15);
        assert_eq!(bgra[3], 255);
        // Fully transparent pixel stays untouched.
        assert_eq!(&bgra[4..8], &[0, 0, 255, 0]);
    }

    #[test]
    fn bitmap_to_render_image_preserves_dimensions() {
        let image = bitmap_to_render_image(sample_bitmap()).expect("render image");
        assert_eq!(image.frame_count(), 1);
        let size = image.size(0);
        assert_eq!(size.width.0, 2);
        assert_eq!(size.height.0, 2);
    }

    #[gpui_kit::test]
    fn lru_eviction_drops_oldest_settled_entry(cx: &mut TestAppContext) {
        let mut store = FileIconStore::with_capacity(noop_icon_resolver(), 2);
        let key_a = IconCacheKey::Extension("txt".to_string());
        let key_b = IconCacheKey::Extension("rs".to_string());
        let key_c = IconCacheKey::Extension("md".to_string());

        cx.update(|cx| {
            let img = bitmap_to_render_image(sample_bitmap()).expect("image");
            store.entries.insert(
                key_a.clone(),
                super::CachedIconEntry {
                    state: super::CachedIconState::Ready(img.clone()),
                    last_used: 1,
                },
            );
            store.entries.insert(
                key_b.clone(),
                super::CachedIconEntry {
                    state: super::CachedIconState::Ready(img.clone()),
                    last_used: 5,
                },
            );
            store.entries.insert(
                key_c.clone(),
                super::CachedIconEntry {
                    state: super::CachedIconState::Ready(img),
                    last_used: 3,
                },
            );

            store.evict_if_over_cap(cx);
        });

        assert_eq!(store.entries.len(), 2);
        assert!(
            !store.entries.contains_key(&key_a),
            "oldest entry (last_used=1) should be evicted"
        );
        assert!(store.entries.contains_key(&key_b));
        assert!(store.entries.contains_key(&key_c));
    }

    #[gpui_kit::test]
    fn invalidate_dir_path_icons_only_removes_target_dir_paths(cx: &mut TestAppContext) {
        let mut store = FileIconStore::new(noop_icon_resolver());
        let ext_key = IconCacheKey::Extension("txt".to_string());
        let in_dir_key = IconCacheKey::for_file(Path::new("workspace/a/app.exe"));
        let other_dir_key = IconCacheKey::for_file(Path::new("workspace/b/app.exe"));

        cx.update(|cx| {
            let img = bitmap_to_render_image(sample_bitmap()).expect("image");
            for key in [&ext_key, &in_dir_key, &other_dir_key] {
                store.entries.insert(
                    key.clone(),
                    super::CachedIconEntry {
                        state: super::CachedIconState::Ready(img.clone()),
                        last_used: 1,
                    },
                );
            }

            store.invalidate_dir_path_icons(&PathBuf::from("workspace/a"), cx);
        });

        assert!(
            store.entries.contains_key(&ext_key),
            "extension icon should remain cached"
        );
        assert!(
            !store.entries.contains_key(&in_dir_key),
            "path icon in refreshed directory should be invalidated"
        );
        assert!(
            store.entries.contains_key(&other_dir_key),
            "path icon in another directory should remain cached"
        );
    }
}
