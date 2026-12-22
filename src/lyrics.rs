use super::*;

#[derive(Default)]
pub struct Lyrics {
    target: Option<Track>,
    pub pending: Option<Receiver<Sheet>>,
    sheet: Sheet,
    line: Option<usize>,
    follow: bool,
    offset: f32,
    playing: bool,
}
#[derive(Default)]
pub struct Sheet {
    lines: Vec<(f32, String)>,
    plain: String,
    source: &'static str,
}

fn time(input: &str) -> Option<f32> {
    let mut total = 0.;
    let mut fields = 0;
    for part in input.split(':') {
        total = total * 60. + part.parse::<f32>().ok()?;
        fields += 1;
    }
    (fields >= 2 && total.is_finite() && total >= 0.).then_some(total)
}
fn parse(raw: &str) -> Vec<(f32, String)> {
    let mut lines = Vec::new();
    for row in raw.lines() {
        let mut rest = row.trim().trim_start_matches('\u{feff}');
        let mut stamps = Vec::new();
        while let Some((tag, text)) = rest.strip_prefix('[').and_then(|v| v.split_once(']')) {
            if let Some(t) = time(tag) {
                stamps.push(t)
            }
            rest = text.trim();
        }
        if !rest.is_empty() {
            for stamp in stamps {
                lines.push((stamp, rest.to_owned()));
            }
        }
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    lines
}
fn search(t: &Track) -> Option<Sheet> {
    let artist = t.artist.trim_end_matches(" - Topic").trim();
    if artist.is_empty() {
        return None;
    }
    let title = t
        .title
        .split_once(" - ")
        .filter(|(a, _)| a.eq_ignore_ascii_case(artist))
        .map(|(_, b)| b)
        .unwrap_or(&t.title);
    let params = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("artist_name", artist)
        .append_pair("track_name", title)
        .finish();
    let out = cmd("curl.exe")
        .args([
            "-q",
            "-fsS",
            "--max-time",
            "6",
            "-A",
            "888Player/1.0",
            &format!("https://lrclib.net/api/search?{params}"),
        ])
        .output()
        .ok()?;
    let data: Value = serde_json::from_slice(&out.stdout).ok()?;
    let mut found = Sheet {
        source: "LRCLIB",
        ..Default::default()
    };
    for item in data.as_array()? {
        if !item["trackName"].as_str()?.eq_ignore_ascii_case(title)
            || !item["artistName"].as_str()?.eq_ignore_ascii_case(artist)
        {
            continue;
        }
        if t.len > 0.
            && item["duration"]
                .as_f64()
                .is_some_and(|s| (s - t.len as f64).abs() > 4.)
        {
            continue;
        }
        if let Some(raw) = item["syncedLyrics"].as_str() {
            found.lines = parse(raw);
            if !found.lines.is_empty() {
                return Some(found);
            }
        }
        if let Some(raw) = item["plainLyrics"].as_str() {
            found.plain = raw.into();
        }
    }
    (!found.plain.is_empty()).then_some(found)
}
fn load(t: &Track) -> Sheet {
    if PathBuf::from(&t.url).is_file() {
        if let Ok(raw) = std::fs::read_to_string(PathBuf::from(&t.url).with_extension("lrc")) {
            return Sheet {
                lines: parse(&raw),
                plain: raw,
                source: "LRC",
            };
        }
    }
    if let Some(sheet) = search(t) {
        return sheet;
    }
    if let Some(id) = t.url.strip_prefix(music::VIDEO) {
        if let Ok(page) = music::browse(&format!("lyrics:{id}")) {
            if !page.lyrics.is_empty() {
                return Sheet {
                    lines: parse(&page.lyrics),
                    plain: page.lyrics,
                    source: "YouTube Music",
                };
            }
        }
        if let Some(raw) = music::subtitle_lyrics(id) {
            return Sheet {
                lines: parse(&raw),
                plain: raw,
                source: "YouTube captions",
            };
        }
    }
    Sheet {
        plain: "No lyrics found for this track.".into(),
        ..Default::default()
    }
}
impl Lyrics {
    pub fn open(&mut self, t: Track, playing: bool) {
        let (tx, rx) = channel();
        *self = Self {
            target: Some(t.clone()),
            pending: Some(rx),
            follow: true,
            playing,
            ..Default::default()
        };
        std::thread::spawn(move || {
            let _ = tx.send(load(&t));
        });
    }
    pub fn show(&mut self, ctx: &Context, current: Option<&Track>, pos: f32) -> Option<f32> {
        let target = self.target.as_ref()?;
        let same = current.is_some_and(|t| t.url == target.url);
        if self.playing && !same {
            if let Some(t) = current {
                self.open(t.clone(), true);
                return None;
            }
        }
        if let Some(sheet) = self.pending.as_ref().and_then(|r| r.try_recv().ok()) {
            self.sheet = sheet;
            self.pending = None;
        }
        let mut open = true;
        let mut seek = None;
        desktop::dialog(ctx, "Lyrics", &mut open, [510., 590.], |ui| {
            ui.heading(&target.title);
            ui.label(format!("{}   {}", target.artist, self.sheet.source));
            if self.pending.is_some() {
                ui.spinner();
                return;
            }
            if self.sheet.lines.is_empty() {
                ui.label(tr(&self.sheet.plain));
                return;
            }
            if same {
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut self.follow, crate::tr("Follow")).changed() {
                        self.line = None;
                    }
                    ui.add(
                        Slider::new(&mut self.offset, -8.0..=8.0)
                            .step_by(0.1)
                            .suffix(" s")
                            .text(crate::tr("Offset")),
                    );
                });
            }
            let active = self
                .sheet
                .lines
                .partition_point(|(at, _)| *at <= pos + self.offset)
                .checked_sub(1);
            let height = ui
                .available_height()
                .min(ctx.screen_rect().height() - 110.)
                .max(80.);
            ScrollArea::vertical()
                .id_salt("timed-lines")
                .max_height(height)
                .show(ui, |ui| {
                    for (i, (at, text)) in self.sheet.lines.iter().enumerate() {
                        let on = same && active == Some(i);
                        let mut style = RichText::new(text).size(18.);
                        if on {
                            style = style.strong().color(ui.visuals().hyperlink_color);
                        }
                        let r = ui.add(Label::new(style).wrap().sense(if same {
                            Sense::click()
                        } else {
                            Sense::hover()
                        }));
                        if on && self.follow && self.line != active {
                            r.scroll_to_me(Some(Align::Center));
                        }
                        if r.clicked() {
                            seek = Some((at - self.offset).max(0.));
                        }
                        ui.add_space(7.);
                    }
                });
            self.line = active;
        });
        if !open {
            *self = Self::default();
        }
        seek
    }
}
#[test]
fn timestamps() {
    let l = parse("[ar:Artist]\n[00:03.50][01:05.25]Example\n[00:00:02.000]First");
    assert_eq!(l.iter().map(|x| x.0).collect::<Vec<_>>(), [2., 3.5, 65.25]);
}
