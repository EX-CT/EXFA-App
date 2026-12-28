//! Pictures of items from the image server of the game's maker, the one the web app uses too. Each is asked for once and
//! then kept on disk. Without a connection the app works the same, with empty frames.
use futures::{channel::mpsc::{unbounded, UnboundedSender}, StreamExt};
use gpui_kit::{App, BorrowAppContext, Global};
use std::{cell::RefCell, collections::HashMap, fs, path::{Path, PathBuf}, sync::{mpsc, Arc, Mutex}, time::Duration};

const WORKERS: usize = 4;
const MAX_BYTES: u64 = 4 << 20;

type Key = (u64, bool, u32);

struct Pictures {
    folder: PathBuf,
    wanted: mpsc::Sender<Key>,
    /// Some(true) is on disk, Some(false) cannot be had, None is on its way.
    known: RefCell<HashMap<Key, Option<bool>>>,
}
impl Global for Pictures {}

fn file(folder: &Path, (id, render, size): Key) -> PathBuf {
    folder.join(format!("{id}-{}-{size}", if render { "render" } else { "icon" }))
}

fn fetch(agent: &ureq::Agent, folder: &Path, key: Key) -> Option<()> {
    let (id, render, size) = key;
    let url = format!("https://images.evetech.net/types/{id}/{}?size={size}", if render { "render" } else { "icon" });
    let bytes = agent.get(&url).call().ok()?.body_mut().with_config().limit(MAX_BYTES).read_to_vec().ok()?;
    let target = file(folder, key);
    let part = target.with_extension("part");
    fs::write(&part, bytes).ok()?;
    fs::rename(&part, &target).ok()
}

/// Starts fetching. Without this call, as in the tests, there are no pictures and no network access.
pub fn start(cx: &mut App) {
    let Some(folder) = dirs::cache_dir().map(|folder| folder.join("EXFA").join("pictures")) else { return };
    if fs::create_dir_all(&folder).is_err() {
        return;
    }
    let (wanted, queue) = mpsc::channel::<Key>();
    let queue = Arc::new(Mutex::new(queue));
    let (done, mut arrived) = unbounded::<(Key, bool)>();
    for _ in 0..WORKERS {
        let (queue, done, folder): (_, UnboundedSender<_>, _) = (queue.clone(), done.clone(), folder.clone());
        std::thread::spawn(move || {
            let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).user_agent("EXFA-Desktop").build().into();
            loop {
                let next = queue.lock().ok().and_then(|queue| queue.recv().ok());
                let Some(key) = next else { return };
                if done.unbounded_send((key, fetch(&agent, &folder, key).is_some())).is_err() {
                    return;
                }
            }
        });
    }
    cx.set_global(Pictures { folder, wanted, known: RefCell::default() });
    cx.spawn(async move |cx| {
        while let Some(first) = arrived.next().await {
            let mut batch = vec![first];
            while let Ok(more) = arrived.try_recv() {
                batch.push(more);
            }
            cx.update(|cx| {
                cx.update_global(|pictures: &mut Pictures, _| pictures.known.borrow_mut().extend(batch.into_iter().map(|(key, here)| (key, Some(here)))));
                cx.refresh_windows();
            });
        }
    }).detach();
}

/// The file with the picture of an item, once it is there. `size` is in pixels on the screen.
pub fn path(id: u64, render: bool, size: f32, cx: &App) -> Option<PathBuf> {
    let pictures = cx.try_global::<Pictures>()?;
    // Icons exist in two sizes only.
    let sizes: &[u32] = if render { &[64, 128, 256, 512] } else { &[32, 64] };
    let size = sizes.iter().copied().find(|own| *own as f32 >= size * 1.25).unwrap_or(*sizes.last()?);
    let key = (id, render, size);
    let mut known = pictures.known.borrow_mut();
    let here = *known.entry(key).or_insert_with(|| {
        if file(&pictures.folder, key).exists() {
            return Some(true);
        }
        let _ = pictures.wanted.send(key);
        None
    });
    (here == Some(true)).then(|| file(&pictures.folder, key))
}
