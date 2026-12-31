{
// A box shows the first of its children that fits its width, or else the last one. Its own natural
// width is that of the first child, so its width never depends on the choice.
const root=/*root*/null,name='data-exact-view-that-fits',shown='data-exact-fits',apart='dialog,[popover]',known=new Map(),
  // What a turn writes to a box, its attributes and its style, holds nothing of this script: the
  // script has attributes of its own, and each box has a rule for its natural width.
  settled='data-exact-fit',measuring='data-exact-fit-measure',intrinsic='contain-intrinsic-inline-size',
  sheet=new CSSStyleSheet(),
  sizes=new ResizeObserver(()=>refit([...known.keys()].filter(moved),requestAnimationFrame));
// Forgets the changes that this script makes. A page that never changes has no need of it.
let settle=()=>{};
const px=value=>parseFloat(value)||0;
function width(box){
  const style=getComputedStyle(box);
  return px(style.width)-(style.boxSizing==='border-box'?
    px(style.paddingLeft)+px(style.paddingRight)+px(style.borderLeftWidth)+px(style.borderRightWidth):0);
}
// What the choice depends on besides the contents: the width of the box and of the window, and the
// font that the versions inherit.
function around(box){
  if(!box.getClientRects().length)return '';
  const {fontFamily,fontSize,fontWeight,fontStyle,fontStretch,letterSpacing,wordSpacing}=getComputedStyle(box);
  return [width(box),innerWidth,fontFamily,fontSize,fontWeight,fontStyle,fontStretch,letterSpacing,wordSpacing].join();
}
const moved=box=>box.isConnected&&around(box)!==known.get(box).around;
const depth=box=>{let n=0;while(box=box.parentElement)n++;return n;};
function add(box){
  // Another module on the page has a script and boxes of its own.
  const id=Math.random();
  const rule=sheet.cssRules[sheet.insertRule(`[${settled}="${id}"]{}`,sheet.cssRules.length)];
  known.set(box,{id,rule,around:''});
}
function drop(box){
  sheet.deleteRule([...sheet.cssRules].indexOf(known.get(box).rule));
  known.delete(box);
}
function choose(box,at){
  box.versions.forEach((version,i)=>version.toggleAttribute(shown,i===at));
  box.at=at;
}
// Lays the boxes out no more often than they are nested, however many there are.
function fit(boxes){
  const levels=[];
  for(const box of boxes)(levels[depth(box)]??=[]).push({box});
  // A box in a version that is not on screen gets its boxes when the box around it measures. One
  // that is hidden for another reason has none.
  const order=levels.filter(Boolean).map(level=>{
    level=level.filter(({box})=>box.getClientRects().length);
    for(const {box} of level){
      box.setAttribute(settled,known.get(box).id);
      box.setAttribute(measuring,'');
    }
    return level;
  }).reverse();
  // The width of a box inside a version counts for that version.
  for(const level of order){
    for(const item of level){
      item.versions=[...item.box.children].filter(version=>!version.matches(apart)&&getComputedStyle(version).display!=='none');
      item.widths=getComputedStyle(item.box).gridTemplateColumns.split(' ').map(px);
    }
    for(const {box,widths} of level)known.get(box).rule.style.setProperty(intrinsic,(widths[0]??0)+'px','important');
  }
  for(const level of order.reverse()){
    for(const item of level)choose(item,0);
    for(const {box} of level)box.removeAttribute(measuring);
    // A choice can add or remove a scrollbar. A box then only goes on to a later version, so that
    // it cannot alternate between two. One that has not come to rest after eight layouts shows its
    // last version, as in the shared engine.
    for(let more=true,left=8;more;left--){
      const next=level.map(({box,widths,versions,at})=>{
        const room=width(box)+.02,first=widths.findIndex(natural=>natural<=room);
        return Math.max(at,Math.min(first<0?1e9:first,versions.length-1));
      });
      more=false;
      level.forEach((item,i)=>{
        if(next[i]>item.at){
          choose(item,left>1?next[i]:item.versions.length-1);
          more=true;
        }
      });
    }
  }
}
function refit(boxes,observing=now=>now()){
  // A choice can show or hide the boxes inside the versions, so they choose with it.
  const changed=new Set(boxes);
  boxes=[...known.keys()].filter(box=>box.isConnected&&box.hasAttribute(name)&&(changed.has(box)||boxes.some(outer=>outer.contains(box))));
  if(!boxes.length)return;
  const sheets=root.getRootNode().adoptedStyleSheets;
  if(!sheets.includes(sheet))sheets.push(sheet);
  // The browser reports an error for a size that changes while it delivers sizes, so those are observed
  // again in the next frame.
  sizes.disconnect();
  fit(boxes);
  for(const box of boxes)known.get(box).around=around(box);
  settle();
  observing(observe);
}
function observe(){
  // A row of a windowed list can be given to an item without a box.
  for(const box of known.keys())if(box.isConnected&&box.hasAttribute(name))sizes.observe(box);
  else drop(box);
  if(known.size)sizes.observe(document.documentElement);
}
function find(){
  const added=[...root.querySelectorAll(`[${name}]`)].filter(box=>!known.has(box));
  for(const box of added)add(box);
  refit(added);
}
function change(rows){
  const boxes=new Set();
  for(const {type,target} of rows)for(const box of known.keys()){
    if(box.contains(target)||type==='attributes'&&target.contains(box)&&moved(box))boxes.add(box);
  }
  refit([...boxes]);
  if(rows.some(row=>row.type==='childList'||row.attributeName===name))find();
}
const all=()=>refit([...known.keys()]);
// WebKit can resolve ready without sending loadingdone.
const loading=()=>document.fonts.ready.then(all);
document.fonts.addEventListener('loading',loading);
if(document.fonts.status==='loading')loading();
// The natural size of an image is known when it has loaded.
const loaded=({target})=>refit([...known.keys()].filter(box=>box.contains(target)));
root.addEventListener('load',loaded,true);
/*added*/
find();
}
