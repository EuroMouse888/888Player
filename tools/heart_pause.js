for(const name of ["loadstart","play","playing","volumechange"]){
 document.addEventListener(name,e=>{
   const m=e.target;
   if(m instanceof HTMLMediaElement){
     if(!m.muted)m.muted=true;
     if(!m.paused)m.pause();
   }
 },true);
}
