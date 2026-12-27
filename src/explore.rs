use super::*;
use std::collections::HashSet;
const MAX_PLAYLISTS: usize = 96;

fn recommendations(page: &mut music::Page, source: &music::Page) {
    let title = "Recommended playlists";
    let mut links = if page.shelves.first().is_some_and(|s| s.title == title) {
        page.shelves.remove(0).links
    } else { Vec::new() };
    let mut seen: HashSet<_> = links.iter().map(|(_,id)| id.clone()).collect();
    for (name, id) in source.shelves.iter().flat_map(|s| &s.links).chain(&source.links) {
        if links.len() >= MAX_PLAYLISTS { break; }
        if !id.starts_with("VL") || id == "VLLM" || !seen.insert(id.clone()) { continue; }
        if let Some(url) = source.artwork.get(id) {
            page.artwork.insert(id.clone(), url.clone());
        }
        links.push((name.clone(),id.clone()));
    }
    if !links.is_empty() {
        page.shelves.insert(0, music::Shelf {title:title.into(),links,..Default::default()});
    }
}

#[test]
fn refresh_promotes_unseen_playlists_and_songs(){
    let mut page=music::Page::default();
    page.shelves.push(music::Shelf{links:vec![("a".into(),"VLold".into()),("b".into(),"VLnew".into())],
        items:["old","new"].map(|url|Track{url:url.into(),..Default::default()}).to_vec(),..Default::default()});
    prioritize_new(&mut page,&HashSet::from(["old".into(),"VLold".into()]));
    assert_eq!(page.shelves[0].links[0].1,"VLnew");
    assert_eq!(page.shelves[0].items[0].url,"new");
}
#[test]
fn first_shelf_combines_unique_playlists() {
    let mut p = music::Page::default();
    p.shelves.push(music::Shelf {title:"More like A".into(),..Default::default()});
    let mut src = music::Page::default();
    src.links = (0..35).map(|i|(format!("List {i}"),format!("VLPL{i}"))).collect();
    src.links.push(("Artist".into(),"UC123".into()));
    recommendations(&mut p, &src);
    recommendations(&mut p, &src);
    assert_eq!(p.shelves[0].links.len(), 35);
    assert_eq!(p.shelves[1].title,"More like A");
}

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

fn prioritize_new(page:&mut music::Page,previous:&HashSet<String>){
    if previous.is_empty(){return}
    for shelf in &mut page.shelves{
        shelf.links.sort_by_key(|(_,id)|previous.contains(id));
        shelf.items.sort_by_key(|t|previous.contains(&t.url));
    }
}
pub fn load(
    session: Option<google::Session>,
    mut seeds: Vec<Track>,
    previous:&HashSet<String>,
    publish: &dyn Fn(&music::Page) -> bool,
) -> Result<music::Page, String> {
    let publish=|p:&music::Page|{
        if previous.is_empty(){return publish(p)}
        let mut next=p.clone();
        prioritize_new(&mut next,previous);
        publish(&next)
    };
    let likes = std::thread::spawn(move || from_likes(session));
    let mut page = music::Page::default();
    let catalog = music::browse("FEmusic_explore");
    if let Ok(native) = &catalog {
        recommendations(&mut page, native);
        if !page.shelves.is_empty() && !publish(&page) { return Err("Cancelled".into()); }
    }
    seeds.extend(likes.join().unwrap_or_default());
    if !previous.is_empty(){seeds=playlist::shuffled(seeds);}
    let queries = playlist_queries(&seeds);
    let extra = (page.shelves.first().is_none_or(|s| s.links.len() < MAX_PLAYLISTS))
        .then(|| {
            let query = queries[0].clone();
            std::thread::spawn(move || music::browse(&format!("playlists:{query}")))
        });
    let mut seen: HashSet<_> = seeds.iter().map(|t| t.url.clone()).chain(previous.iter().cloned()).collect();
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
    if let Some(Ok(Ok(more))) = extra.map(|job| job.join()) {
        recommendations(&mut page, &more);
        if !publish(&page) { return Err("Cancelled".into()); }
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
    for query in queries.iter().skip(1) {
        if recommendation_count(&page) >= MAX_PLAYLISTS { break; }
        if !publish(&page) { return Err("Cancelled".into()); }
        if let Ok(more) = music::browse(&format!("playlists:{query}")) {
            recommendations(&mut page, &more);
        }
    }
    match catalog {
        Ok(mut native) => {
            page.artwork.extend(native.artwork);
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
    prioritize_new(&mut page,previous);
    Ok(page)
}

fn recommendation_count(page: &music::Page) -> usize {
    page.shelves.first().filter(|s| s.title == "Recommended playlists")
        .map_or(0, |s| s.links.len())
}

fn playlist_queries(seeds: &[Track]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut queries: Vec<_> = seeds.iter().map(|t| t.artist.trim())
        .filter(|s| !s.is_empty() && seen.insert(s.to_lowercase()))
        .take(3).map(|artist| format!("{artist} mix")).collect();
    for q in ["music hits", "new music releases", "chill mix", "workout music", "indie mix", "dance hits"] {
        if queries.len() >= 6 { break; }
        queries.push(q.into());
    }
    queries
}

#[test]
#[ignore = "Public YouTube Music catalog, no account"]
fn public_recommended_playlists() {
    let mut page = music::Page::default();
    for query in std::iter::once("FEmusic_explore".to_owned())
        .chain(playlist_queries(&[]).into_iter().map(|q| format!("playlists:{q}"))) {
        if recommendation_count(&page) >= MAX_PLAYLISTS { break; }
        if let Ok(src) = music::browse(&query) {
            recommendations(&mut page, &src);
        }
    }
    let count = page.shelves.first().map_or(0, |s| s.links.len());
    println!("Unique playlists: {count}");
    assert!(count > 20);
}
