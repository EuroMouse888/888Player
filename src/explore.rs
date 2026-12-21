use super::*;
use std::collections::HashSet;

fn from_likes(session: Option<google::Session>) -> Vec<Track> {
    if let Some(g) = session {
        return g.recent_likes().map(|p| p.tracks).unwrap_or_default();
    }
    let first = std::cell::RefCell::new(Vec::new());
    let result = music::browse_pages("VLLM", &|page| {
        *first.borrow_mut() = page.tracks.clone();
        false
    });
    result
        .map(|p| p.tracks)
        .unwrap_or_else(|_| first.into_inner())
}

pub fn load(
    session: Option<google::Session>,
    mut seeds: Vec<Track>,
    publish: &dyn Fn(&music::Page) -> bool,
) -> Result<music::Page, String> {
    let catalog = std::thread::spawn(|| music::browse("FEmusic_explore"));
    seeds.extend(from_likes(session));
    let mut page = music::Page::default();
    let mut seen: HashSet<_> = seeds.iter().map(|t| t.url.clone()).collect();
    let mut artists = HashSet::new();
    let mut ids = HashSet::new();
    let mut jobs = Vec::new();
    for t in playlist::shuffled(seeds) {
        let Some(id) = t.url.strip_prefix(music::VIDEO) else {
            continue;
        };
        let label = if t.artist.is_empty() {
            t.title
        } else {
            t.artist
        };
        if !ids.insert(id.to_owned()) || !artists.insert(label.to_lowercase()) {
            continue;
        }
        let radio = format!("radio:{id}");
        jobs.push((label, std::thread::spawn(move || music::browse(&radio))));
        if jobs.len() == 3 {
            break;
        }
    }
    for (name, job) in jobs {
        if let Ok(Ok(mix)) = job.join() {
            let items: Vec<_> = mix
                .tracks
                .into_iter()
                .filter(|t| t.url.starts_with(music::VIDEO) && seen.insert(t.url.clone()))
                .take(16)
                .collect();
            if !items.is_empty() {
                page.shelves.push(music::Shelf {
                    title: format!("More like {name}"),
                    items,
                    ..Default::default()
                });
                if !publish(&page) {
                    return Err("Cancelled".into());
                }
            }
        }
    }
    match catalog.join().map_err(|_| "Explore unavailable")? {
        Ok(mut native) => {
            page.artwork = native.artwork;
            if !native.links.is_empty() || !native.tracks.is_empty() {
                native.shelves.push(music::Shelf {
                    title: "From YouTube Music".into(),
                    items: native.tracks,
                    links: native.links,
                });
            }
            for mut shelf in native.shelves {
                if shelf.title.is_empty() {
                    shelf.title = "Discover".into()
                }
                if !shelf.items.is_empty() || !shelf.links.is_empty() {
                    page.shelves.push(shelf)
                }
            }
        }
        Err(e) if page.shelves.is_empty() => return Err(e),
        _ => (),
    }
    Ok(page)
}
