use super::*;

#[derive(Default)]
pub struct Stats {
    id: String,
    pending: Option<Receiver<Result<Value,String>>>,
    data: Value,
    error: String,
    votes: Option<Receiver<Option<u64>>>,
    estimate: Option<String>,
}

fn date(raw:&str)->String {
    if raw.len()==8 && raw.bytes().all(|c|c.is_ascii_digit()) {
        format!("{}-{}-{}",&raw[..4],&raw[4..6],&raw[6..])
    } else {"—".into()}
}

fn count(value:u64)->String {
    let digits=value.to_string();
    let mut result=String::new();
    for (i,c) in digits.chars().enumerate() {
        if i>0 && (digits.len()-i)%3==0 {result.push(',');}
        result.push(c);
    }
    result
}

impl Stats {
    fn start(&mut self,id:&str,ctx:Context) {
        let (tx,rx)=channel();
        *self=Self{id:id.into(),pending:Some(rx),..Default::default()};
        let url=format!("{}{id}",music::VIDEO);
        std::thread::spawn(move || {
            let result=extract(&["--skip-download","--no-playlist","--retries","1","--ignore-no-formats-error","-j"],&url)
                .and_then(|raw|serde_json::from_str::<Value>(&raw).map_err(|e|e.to_string()))
                .map(|mut v| {
                    let mut data=serde_json::json!({});
                    for key in ["view_count","like_count","dislike_count","comment_count","upload_date","channel","channel_follower_count"] {
                        data[key]=v[key].take();
                    }
                    data
                });
            let _=tx.send(result);
            ctx.request_repaint();
        });
    }

    pub fn show(&mut self,ui:&mut Ui,url:&str) {
        let Some(id)=url.strip_prefix(music::VIDEO).filter(|s|s.len()==11 && s.bytes().all(|b|b.is_ascii_alphanumeric() || matches!(b,b'_'|b'-'))) else {return};
        if self.id!=id {self.start(id,ui.ctx().clone());}
        if let Some(result)=self.pending.as_ref().and_then(|r|r.try_recv().ok()) {
            self.pending=None;
            match result {
                Ok(data)=>self.data=data,
                Err(_)=>self.error="YouTube statistics unavailable".into(),
            }
        }
        if let Some(v)=self.votes.as_ref().and_then(|r|r.try_recv().ok()) {
            self.votes=None;
            self.estimate=Some(v.map(count).unwrap_or_else(||"Unavailable".into()));
        }
        ui.separator();
        ui.horizontal(|ui|{
            ui.strong("YouTube");
            if self.pending.is_some() {ui.spinner();}
            else if ui.small_button(crate::tr("Refresh")).clicked() {self.start(id,ui.ctx().clone());}
        });
        if !self.error.is_empty() {ui.label(&self.error);}
        let number=|key:&str|self.data[key].as_u64().map(count).unwrap_or_else(||"—".into());
        Grid::new("song-stats").striped(true).show(ui,|ui|{
            for (key,value) in [
                ("Channel",self.data["channel"].as_str().unwrap_or("—").to_owned()),
                ("Subscribers",number("channel_follower_count")),
                ("Uploaded",date(self.data["upload_date"].as_str().unwrap_or(""))),
                ("Views",number("view_count")),("Likes",number("like_count")),
                ("Comments",number("comment_count"))] {
                ui.label(crate::tr(key));ui.label(value);ui.end_row();
            }
            if self.data["dislike_count"].is_u64() {
                ui.label(crate::tr("Dislikes"));ui.label(number("dislike_count"));
            } else {
                ui.label(crate::tr("Dislikes (estimated)"));
                if let Some(label)=&self.estimate {ui.label(label);}
                else if self.votes.is_some() {ui.spinner();}
                else if ui.small_button(crate::tr("Check Return YouTube Dislike")).on_hover_text(crate::tr("Sends this video ID to returnyoutubedislikeapi.com for an unofficial estimate")).clicked() {
                    let (tx,rx)=channel();
                    self.votes=Some(rx);
                    let endpoint=format!("https://returnyoutubedislikeapi.com/votes?videoId={id}");
                    let ctx=ui.ctx().clone();
                    std::thread::spawn(move || {
                        let votes=cmd("curl.exe").args(["-q","-fsS","--max-time","8",&endpoint]).output().ok()
                            .filter(|o|o.status.success()).and_then(|o|serde_json::from_slice::<Value>(&o.stdout).ok())
                            .and_then(|v|v["dislikes"].as_u64());
                        let _=tx.send(votes);
                        ctx.request_repaint();
                    });
                }
            }
            ui.end_row();
        });
    }
}
#[test]
fn format_metadata() {
    assert_eq!(date("20240105"),"2024-01-05");
    assert_eq!(date(""),"—");
    assert_eq!(count(12345678),"12,345,678");
}
