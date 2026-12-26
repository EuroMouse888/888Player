(()=>{
 if(location.origin!=="https://music.youtube.com")return "waiting";
 const id="VIDEO_ID", want=WANT_LIKE;
 if(new URL(location.href).searchParams.get("v")!==id)return "wrong page";
 const buttons=document.querySelectorAll("like-button-view-model button");
 if(buttons.length!==1)return "waiting";
 const b=buttons[0], pressed=b.getAttribute("aria-pressed");
 if(!["false","true"].includes(pressed))return "missing pressed";
 if(document.querySelector("dislike-button-view-model button[aria-pressed=true]"))return "disliked";
 if((pressed==="true")===want){
    window.readyAt??=Date.now();
    return Date.now()-window.readyAt>1800?"done":"confirming";
 }
 if(!window.clicked){window.clicked=true;b.click();}
 return "pressed";
})()
