(()=>{
 if(location.origin!=="https://music.youtube.com")return "waiting";
 const id="VIDEO_ID", want=WANT_LIKE;
 if(new URL(location.href).searchParams.get("v")!==id)return "wrong page";
 const bars=document.querySelectorAll("ytmusic-player-bar ytmusic-like-button-renderer");
 const bar=[...bars].find(x=>x.data?.target?.videoId===id ||
   x.data?.serviceEndpoints?.some(e=>e.likeEndpoint?.target?.videoId===id));
 const buttons=document.querySelectorAll("like-button-view-model button");
 const modern=[...buttons].filter(b=>b.closest("ytmusic-player-bar,ytmusic-player-page,ytmusic-player,ytmusic-player-bar-renderer"));
 const b=bar?.querySelector("#button-shape-like button,#like-button-renderer button,#like-button,button.like,yt-button-shape.like button")
   || (modern.length===1?modern[0]:buttons.length===1?buttons[0]:null);
 if(!b || b.disabled || b.getAttribute("aria-disabled")==="true")return "waiting";
 const status=bar?.getAttribute("like-status")||bar?.data?.likeStatus;
 const pressed=b.getAttribute("aria-pressed");
 const liked=pressed==="true"?true:pressed==="false"?false:
   status==="LIKE"?true:status==="INDIFFERENT"?false:null;
 if(liked===null)return "missing pressed";
 if(liked===want){
    window.readyAt??=Date.now();
    return Date.now()-window.readyAt>1200?"done":"confirming";
 }
 window.readyAt=null;
 if(!window.clicked){
    if(status==="DISLIKE" || document.querySelector("dislike-button-view-model button[aria-pressed=true]"))return "disliked";
    if(window.heartButton!==b){window.heartButton=b;return "waiting";}
    window.clicked=true;
    b.click();
 }
 return "pressed";
})()
