use std::sync::mpsc::Receiver;

use gpui::{Bounds, Pixels};

use super::sign_in::spec;
use crate::api::{self, Action};
use crate::web::{self, Content, Control, Event};

const PAGE: &str = "https://soundcloud.com/robots.txt";
const SCRIPT: &str = r#"(()=>{if(location.origin!=="https://soundcloud.com"||window.top!==window||window.__scAction)return;window.__scAction=1;const A=__ACTION__;const send=m=>window.ipc.postMessage(m);const keep=v=>{document.cookie="datadome="+v+"; domain=.soundcloud.com; path=/; max-age=31536000; secure; samesite=lax"};const drop=()=>{document.cookie="datadome=; domain=.soundcloud.com; path=/; max-age=0; secure; samesite=lax"};const run=async()=>{try{const h={"Accept":"application/json","Authorization":"OAuth "+A.token};if(A.body)h["Content-Type"]=A.form?"application/x-www-form-urlencoded; charset=UTF-8":"application/json";if(A.graph)h["Apollographql-Client-Name"]="v2";const r=await fetch(A.url,{method:A.method,headers:h,body:A.body??undefined,credentials:"include"});if(r.ok){if(A.graph){try{const j=await r.json();if(Array.isArray(j.errors)&&j.errors.length)return{ok:false,status:r.status,url:""}}catch(e){return{ok:false,status:r.status,url:""}}}return{ok:true,status:r.status,url:""}}let url="";let body="";try{body=(await r.text()).slice(0,16384)}catch(e){}if(r.status===403){try{const j=JSON.parse(body);if(typeof j.url==="string"&&(j.url.startsWith("https://geo.captcha-delivery.com/captcha/")||j.url.startsWith("https://geo.captcha-delivery.com/interstitial/"))&&j.url.length<4096)url=j.url}catch(e){}}return{ok:false,status:r.status,url,text:body.slice(0,400)}}catch(e){return{ok:false,status:0,url:"",text:String(e).slice(0,200)}}};const solve=url=>new Promise(done=>{const f=document.createElement("iframe");f.src=url;f.style.cssText="position:fixed;inset:0;width:100%;height:100%;border:0;background:#121212";document.body.style.cssText="margin:0;background:#121212;overflow:hidden";document.body.replaceChildren(f);const on=e=>{if(e.origin!=="https://geo.captcha-delivery.com")return;const d=typeof e.data==="string"?e.data:JSON.stringify(e.data);const m=/datadome=([A-Za-z0-9~_.\-]{1,512})/.exec(d||"");if(!m)return;removeEventListener("message",on);keep(m[1]);send("cookie:"+m[1]);f.remove();done()};addEventListener("message",on);send("show")});const go=async()=>{if(A.cookie)keep(A.cookie);let r=await run();if(!r.ok&&r.url.includes("t=bv")&&A.cookie){drop();send("forget");r=await run()}for(let i=0;i<2&&!r.ok&&r.url&&!r.url.includes("t=bv");i++){await solve(r.url);r=await run()}send(r.ok?"ok":"fail:"+r.status+" "+(r.url?"captcha":(r.text||"")))};if(document.body)go();else addEventListener("DOMContentLoaded",go)})()"#;

#[derive(serde::Serialize)]
struct Payload<'a> {
    #[serde(flatten)]
    action: &'a Action,
    cookie: Option<String>,
}

fn accept(body: &str) -> Option<String> {
    if let Some(cookie) = body.strip_prefix("cookie:") {
        if api::valid_cookie(cookie) {
            crate::token::save_cookie(cookie);
        }
        return None;
    }
    if body == "forget" {
        crate::token::forget_cookie();
        return None;
    }
    (body == "ok" || body.starts_with("fail:")).then(|| body.to_owned())
}

fn script(action: &Action) -> Option<String> {
    let payload = Payload {
        action,
        cookie: crate::token::load_cookie(),
    };
    let json = serde_json::to_string(&payload).ok()?;
    Some(SCRIPT.replace("__ACTION__", &json))
}

pub fn open(
    action: &Action,
    parent: Bounds<Pixels>,
    scale: f32,
) -> Option<(Control, Receiver<Event>)> {
    let mut spec = spec(
        crate::i18n::tr("Confirm you're human").into(),
        Content::Script {
            url: PAGE,
            script: script(action)?,
            accept,
            keep: false,
        },
        parent,
        scale,
        (440., 600.),
    );
    spec.hidden = true;
    Some(web::open(spec))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use crate::api::Session;
    use crate::web::Event;

    #[test]
    #[ignore]
    fn relike_through_webview() {
        let session = Session::new(crate::token::load());
        let library = session.library(&crate::api::Library::default()).unwrap();
        let user = library.user_id.unwrap();
        let track = *library.liked.iter().next().unwrap();
        let action = session.like_action(user, track, true).unwrap();
        let (control, events) = super::open(&action, Default::default(), 1.).unwrap();
        let mut found = None;
        loop {
            match events.recv_timeout(Duration::from_secs(25)) {
                Ok(Event::Found(value)) => found = Some(value),
                Ok(Event::Closed) => break,
                Err(_) => {
                    control.close();
                    break;
                }
            }
        }
        println!("relike: {found:?}");
    }

    #[test]
    #[ignore]
    fn comment_unlike_through_webview() {
        let session = Session::new(crate::token::load());
        let library = session.library(&crate::api::Library::default()).unwrap();
        let track = *library.liked.iter().next().unwrap();
        let comments = session.comments(track, crate::api::CommentSort::Newest);
        let ids: Vec<u64> = comments.iter().map(|comment| comment.id).collect();
        let likes = session.comment_likes(track, &ids);
        let Some(comment) = ids
            .iter()
            .find(|id| likes.get(id).is_some_and(|like| !like.1))
        else {
            println!("no unliked comment");
            return;
        };
        let action = session.comment_like_action(track, *comment, false).unwrap();
        let (control, events) = super::open(&action, Default::default(), 1.).unwrap();
        let mut found = None;
        loop {
            match events.recv_timeout(Duration::from_secs(25)) {
                Ok(Event::Found(value)) => found = Some(value),
                Ok(Event::Closed) => break,
                Err(_) => {
                    control.close();
                    break;
                }
            }
        }
        println!("comment unlike: {found:?}");
    }

    #[test]
    #[ignore]
    fn empty_comment_reaches_api() {
        let session = Session::new(crate::token::load());
        let library = session.library(&crate::api::Library::default()).unwrap();
        let track = *library.liked.iter().next().unwrap();
        let action = session.comment_action(track, "", 0).unwrap();
        let (control, events) = super::open(&action, Default::default(), 1.).unwrap();
        let mut found = None;
        loop {
            match events.recv_timeout(Duration::from_secs(25)) {
                Ok(Event::Found(value)) => found = Some(value),
                Ok(Event::Closed) => break,
                Err(_) => {
                    control.close();
                    break;
                }
            }
        }
        println!("empty comment: {found:?}");
    }

    #[test]
    #[ignore]
    fn comment_to_missing_track() {
        let session = Session::new(crate::token::load());
        let action = session
            .comment_action(1, "проверка & test", 12_345)
            .unwrap();
        let (control, events) = super::open(&action, Default::default(), 1.).unwrap();
        let mut found = None;
        loop {
            match events.recv_timeout(Duration::from_secs(25)) {
                Ok(Event::Found(value)) => found = Some(value),
                Ok(Event::Closed) => break,
                Err(_) => {
                    control.close();
                    break;
                }
            }
        }
        println!("missing track: {found:?}");
    }
}
