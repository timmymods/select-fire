//! Select Fire: native PengVIn plugin for per-character, per-weapon fire modes.
use pengvin_mod::{Host, LogLevel, NativeMod, declare_mod};
use pengvin_mod::input::{Pad,PAD_DPAD_RIGHT,PAD_LEFT_SHOULDER,PAD_RIGHT_SHOULDER};
use pengvin_mod::overlay::Overlay;
use std::collections::HashMap;
use std::path::{Path,PathBuf};
use std::sync::{Mutex,OnceLock,LazyLock};
use std::sync::atomic::{AtomicBool,AtomicU64,Ordering};
use pengvin_mod::hooks::{Memory,Regs};
mod name_catalog;
mod sized_icons;
use std::time::{Duration,Instant};
const PED:u64=0x6471f11ff69d8a77;
const SELECTED:u64=0xa8fed2547bda3a0f;
const SHOOTING:u64=0x32f80e5ecb9e97d7;
const CURRENT_GUID:u64=0xc498b5e24b6de1d7;
const CLIP_AMMO:u64=0x767f0ae99870ff7a;
const RESERVE_AMMO:u64=0xde0ae69bb7dc0ec5;
const CINEMATIC_CAM:u64=0xce552407408387f8;
const CINEMATIC_IDLE:u64=0x7a1b32df74b52d9a;
const CUTSCENE_ACTIVE:u64=0x5729033625eda6f2;
const WANTED:u64=0xf6740262543acd06;
#[allow(dead_code)] const RECOG_APPEARANCE:u64=0x13862361f7fda81f;
#[allow(dead_code)] const RECOG_IDENTITY:u64=0xb436a07f7a99227e;
#[allow(dead_code)] const RECOG_VEHICLE:u64=0x030e16e5ab6d70f9;
#[allow(dead_code)] const IS_LONGARM:u64=0xdca728e5a6798c28;
#[allow(dead_code)] const ACTIVE_PROMPT_TEXT:u64=0x3f87dcbc45a6bb22;
const ENTITY_COORDS:u64=0x6c660bb25792a0f9;
const PROJECTILE_NEAR:u64=0x26129b3b0ae36455;
#[allow(dead_code)] const LAUNCHED_PROJECTILE:u64=0x45c31b9f8782a497;
#[allow(dead_code)] const LAST_PED_VEHICLE:u64=0x1baf6545a8d34cfd;
#[allow(dead_code)] const VEHICLE_INVENTORY:u64=0xe4281958371dfeec;
#[allow(dead_code)] const INV_ROOT_GUID:u64=0x1cbf7518d855d957;
const PED_VEHICLE:u64=0xe5d157829f6b52fe;
const PED_IN_SEAT:u64=0x8f49ac9944bf22dd;
const IN_VEHICLE:u64=0xe2da35f466854298;
const HUD:usize=0x0999abd8;
const QUICK:u32=0x2c790e9c;
const VFN:usize=0x04df8430;
fn rd<T:Copy>(h:Host,a:usize)->Option<T>{unsafe{h.memory().read_val(a)}}
fn ptr(x:u64)->bool{x>=0x10000 && x>>47==0 && x&3==0}
fn wheel(h:Host)->Option<bool>{
 let b=h.title_base();
 for off in [0x09848c01,0x0abbe2e0,0x0abbe2e1,0x07446278] {if rd::<u8>(h,b+off)?!=0{return Some(false);}}
 let mgr=rd::<u64>(h,b+HUD).filter(|&x|ptr(x))? as usize;
 let entries=rd::<u64>(h,mgr+0x20).filter(|&x|ptr(x))? as usize;
 let count=rd::<u16>(h,mgr+0x28)? as usize;if !(1..=4096).contains(&count){return None}
 let(mut lo,mut hi)=(0,count);while lo<hi {let mid=(lo+hi)/2;let e=entries+mid*16;let v=rd::<u32>(h,e)?;if v<QUICK{lo=mid+1}else if v>QUICK{hi=mid}else{
 let c=rd::<u64>(h,e+8).filter(|&x|ptr(x))? as usize;let vt=rd::<u64>(h,c).filter(|&x|ptr(x))? as usize;
 if rd::<u64>(h,vt+0x28)? != (b+VFN) as u64{return None}if rd::<u8>(h,c+0x3a)?!=2||rd::<u16>(h,c+0x38)?!=0{return Some(false)}
 let vis=rd::<u32>(h,c+0x34)?;return Some(vis&2!=0||vis&1==0)
 }}None
}
// Strip GTA's ~formatting~ sequences before comparing localized labels.
fn clean_label(input:&str)->String{let mut formatted=false;let mut out=String::new();for ch in input.chars(){if ch=='~'{formatted=!formatted;}else if !formatted{out.push(ch);}}out.trim().to_lowercase()}
fn name_weapon(s:&str)->Option<u32>{let n=clean_label(s);let mut it=name_catalog::NAMES.iter().filter(|&&(v,_)|v==n).map(|&(_,id)|id);let id=it.next()?;if it.any(|other|other!=id){None}else{Some(id)}}
fn label_text(m:Memory,root:usize)->Option<String>{let label=mr::<u64>(m,root+0x78).filter(|&v|ptr(v))? as usize;let text=mr::<u64>(m,label+0x18).filter(|&v|ptr(v))? as usize;let bytes=mr::<u64>(m,text+0x10).filter(|&v|ptr(v))? as usize;let mut b=[0u8;128];if !m.read(bytes,&mut b){return None}let end=b.iter().position(|&x|x==0)?;Some(clean_label(std::str::from_utf8(&b[..end]).ok()?))}
fn label_weapon(m:Memory,root:usize)->Option<u32>{name_weapon(&label_text(m,root)?)}
static UI_MEMORY:OnceLock<Memory>=OnceLock::new();
thread_local!{static COLLECTION_CALL:std::cell::RefCell<Option<(usize,u64,u32,u32,u64)>>=const{std::cell::RefCell::new(None)};}
#[allow(dead_code)] static COLLECTION_IDS:LazyLock<Mutex<Vec<u32>>>=LazyLock::new(||Mutex::new(Vec::new()));
#[allow(dead_code)] static COLLECTION_ROWS:LazyLock<Mutex<Vec<String>>>=LazyLock::new(||Mutex::new(Vec::new()));
#[allow(dead_code)]
unsafe extern "C" fn collection_before(tag:usize,raw:*mut Regs){if raw.is_null(){return}let Some(&m)=UI_MEMORY.get()else{return};let ctx=unsafe{&*raw}.rcx as usize;let Some(args)=mr::<u64>(m,ctx).filter(|&v|ptr(v))else{return};let Some(ret)=mr::<u64>(m,ctx+8).filter(|&v|ptr(v))else{return};let a=args as usize;let x=mr::<u32>(m,a).unwrap_or(u32::MAX);let y=mr::<u32>(m,a+8).unwrap_or(u32::MAX);let z=mr::<u64>(m,a+0x10).unwrap_or(0);if tag<=2&&!matches!(x,0xc0000002|0xc0000003){return}if tag==3&&!COLLECTION_IDS.try_lock().is_ok_and(|ids|ids.contains(&x)){return}COLLECTION_CALL.with(|v|*v.borrow_mut()=Some((tag,ret,x,y,z)));}
#[allow(dead_code)]
unsafe extern "C" fn collection_after(_:usize,_:*mut Regs){let Some(&m)=UI_MEMORY.get()else{return};COLLECTION_CALL.with(|v|{let Some((tag,ret,x,y,z))=v.borrow_mut().take()else{return};let result=mr::<u64>(m,ret as usize).unwrap_or(u64::MAX);if tag<=2&&result as u32!=u32::MAX{if let Ok(mut ids)=COLLECTION_IDS.try_lock(){if ids.len()<32&&!ids.contains(&(result as u32)){ids.push(result as u32);}}}let mut detail=String::new();if tag==3&&ptr(z){let guid0=mr::<u64>(m,z as usize).unwrap_or(0);let guid1=mr::<u64>(m,z as usize+8).unwrap_or(0);let item=mr::<u32>(m,z as usize+0x10).unwrap_or(0);detail=format!(" item={item:08x} guid={guid0:016x}{guid1:016x}");}if let Ok(mut q)=COLLECTION_ROWS.try_lock(){if q.len()<128{q.push(format!("inventory-collection kind={tag} a={x:08x} b={y:08x} result={result:016x}{detail}"));}}});}

thread_local!{static TRUNK_CHILD_CALL:std::cell::RefCell<Option<(u32,u32,u32,u64)>>=const{std::cell::RefCell::new(None)};}
#[allow(dead_code)] static TRUNK_CHILD_ROWS:LazyLock<Mutex<Vec<String>>>=LazyLock::new(||Mutex::new(Vec::new()));
#[allow(dead_code)]
unsafe extern "C" fn trunk_child_before(_:usize,raw:*mut Regs){if raw.is_null(){return}let Some(&m)=UI_MEMORY.get()else{return};let r=unsafe{&*raw};let Some(args)=mr::<u64>(m,r.rcx as usize).filter(|&v|ptr(v))else{return};let a=args as usize;let Some(inv)=mr::<u32>(m,a)else{return};if inv&0xff000000!=0xa2000000{return}let slot=mr::<u32>(m,a+0x10).unwrap_or(0);let index=mr::<u32>(m,a+0x18).unwrap_or(u32::MAX);let out=mr::<u64>(m,a+0x20).unwrap_or(0);TRUNK_CHILD_CALL.with(|v|*v.borrow_mut()=Some((inv,slot,index,out)));}
#[allow(dead_code)]
unsafe extern "C" fn trunk_child_after(_:usize,_:*mut Regs){let Some(&m)=UI_MEMORY.get()else{return};TRUNK_CHILD_CALL.with(|v|{let Some((inv,slot,index,out))=v.borrow_mut().take()else{return};let mut data=[0u8;40];let good=ptr(out)&&m.read(out as usize,&mut data);let id=if good{u32::from_le_bytes(data[16..20].try_into().unwrap())}else{0};let a=if good{u64::from_le_bytes(data[0..8].try_into().unwrap())}else{0};let b=if good{u64::from_le_bytes(data[8..16].try_into().unwrap())}else{0};if let Ok(mut q)=TRUNK_CHILD_ROWS.try_lock(){if q.len()<64{q.push(format!("trunk-child inv={inv:08x} slot={slot:08x} index={index} item={id:08x} guid={a:016x}{b:016x}"));}}});}

#[allow(dead_code)] static DUP_GUID_A0:AtomicU64=AtomicU64::new(0);#[allow(dead_code)] static DUP_GUID_A1:AtomicU64=AtomicU64::new(0);#[allow(dead_code)] static DUP_GUID_B0:AtomicU64=AtomicU64::new(0);#[allow(dead_code)] static DUP_GUID_B1:AtomicU64=AtomicU64::new(0);
#[allow(dead_code)] static DUP_PROBE_AT:AtomicU64=AtomicU64::new(0);#[allow(dead_code)] static DUP_PROBE_ROWS:LazyLock<Mutex<Vec<String>>>=LazyLock::new(||Mutex::new(Vec::new()));
#[allow(dead_code)]
fn inspect_ui_guids(m:Memory,root:usize,tile:usize,focus:u32){let now=UI_CLOCK.get_or_init(Instant::now).elapsed().as_millis() as u64+1;let prev=DUP_PROBE_AT.load(Ordering::Relaxed);if now.saturating_sub(prev)<500{return}DUP_PROBE_AT.store(now,Ordering::Relaxed);let ids=[[DUP_GUID_A0.load(Ordering::Acquire),DUP_GUID_A1.load(Ordering::Acquire)],[DUP_GUID_B0.load(Ordering::Acquire),DUP_GUID_B1.load(Ordering::Acquire)]];if ids.iter().any(|v|v[0]==0&&v[1]==0){return}let mut matches=Vec::new();for (name,base) in [("root",root),("tile",tile)]{let mut block=[0u8;512];if !m.read(base,&mut block){continue}for off in (0..=496).step_by(4){for(i,id)in ids.iter().enumerate(){if block[off..off+8]==id[0].to_le_bytes()&&block[off+8..off+16]==id[1].to_le_bytes(){matches.push(format!("{name}+{off:x}:{}",i+1));}}}for off in (0..512).step_by(8){let v=u64::from_le_bytes(block[off..off+8].try_into().unwrap());if !ptr(v){continue}let mut child=[0u8;256];if !m.read(v as usize,&mut child){continue}for k in (0..=240).step_by(4){for(i,id)in ids.iter().enumerate(){if child[k..k+8]==id[0].to_le_bytes()&&child[k+8..k+16]==id[1].to_le_bytes(){matches.push(format!("{name}+{off:x}->{k:x}:{}",i+1));}}}}}if let Ok(mut q)=DUP_PROBE_ROWS.try_lock(){if q.len()<32{q.push(format!("wheel-instance focus={focus} matches={}",if matches.is_empty(){"none".to_string()}else{matches.join(",")}));}}}

// Test-only: count sampled UI root hashes; no text, pointers or game data saved.
static HUD_TRACE_ACTIVE:AtomicBool=AtomicBool::new(false);
static MOUSE_FIRE_DOWN:AtomicBool=AtomicBool::new(false);
// 1.0.2.1 keyboard-device filter: F13 is PengVIn's synthetic left mouse button.
// The gate is set only after the selected shot limit, and cleared on physical release.
static MOUSE_KEY_BLOCK:AtomicU64=AtomicU64::new(0);
static MOUSE_KEY_BASE:AtomicU64=AtomicU64::new(0);
unsafe fn filter_mouse_fire_inner(){
 let Some(&mem)=UI_MEMORY.get()else{return};let base=MOUSE_KEY_BASE.load(Ordering::Acquire) as usize;
 let Some(index)=mr::<u32>(mem,base+0x09ab1ae8)else{return};if index>1{return}
 let address=base+0x09ab17e8+(index as usize)*0x100+0x7c;
 if mr::<u8>(mem,address).is_some_and(|v|v!=0){let _=unsafe{mem.write(address,&[0])};}
}

static HUD_TRACE_SAMPLE:AtomicU64=AtomicU64::new(0);
static HUD_TRACE_COUNTS:LazyLock<Mutex<HashMap<u32,u32>>>=LazyLock::new(||Mutex::new(HashMap::new()));
static UI_WANTED:AtomicU64=AtomicU64::new(0);
static UI_HOOK_FAILED:AtomicBool=AtomicBool::new(false);
// Sample the player's law component only during our own wanted native call.
static LAW_CAPTURE_ACTIVE:AtomicBool=AtomicBool::new(false);
static LAW_HEAT_BYTE:AtomicU64=AtomicU64::new(u64::MAX);
unsafe fn capture_law_component_inner(raw:*mut Regs){
 if !LAW_CAPTURE_ACTIVE.load(Ordering::Relaxed){return}let Some(&m)=UI_MEMORY.get()else{return};
 let Some(rax)=read_hook_register(m,raw,std::mem::offset_of!(Regs,rax)) else{return};
 if ptr(rax){if let Some(v)=mr::<u8>(m,rax as usize+0xcc8d){LAW_HEAT_BYTE.store(v as u64,Ordering::Release);}}
}
// One atomic publishes slot, tab and weapon together; 0 means unknown.
static UI_RESULT:AtomicU64=AtomicU64::new(0);
static UI_LABEL_INFO:LazyLock<Mutex<Option<(u32,u32,u32,String)>>>=LazyLock::new(||Mutex::new(None));
static UI_ITEM_COUNTERS:LazyLock<Mutex<Option<(u32,u32,u32,u32,u32)>>>=LazyLock::new(||Mutex::new(None));
static UI_FOCUS:AtomicU64=AtomicU64::new(u64::MAX);
static UI_LAST_VALID:AtomicU64=AtomicU64::new(0);
static UI_LEFT_AT:AtomicU64=AtomicU64::new(0);
static UI_CLOCK:OnceLock<Instant>=OnceLock::new();
static UI_INITIAL_ALLOWED:AtomicBool=AtomicBool::new(false);
static UI_EQUIPPED:AtomicU64=AtomicU64::new(0);
fn restore_brief_return(last:u64,focus:u32,tab:u32,now:u64,left:u64,name:u32)->u64 {
 if tab==0 && last!=0 && ((last>>32) as u32)==focus+1 && last as u32==name && left!=0 && now.saturating_sub(left)<=150 {last}else{0}
}
fn mr<T:Copy>(m:Memory,a:usize)->Option<T>{unsafe{m.read_val(a)}}
// The host owns the callback frame; use its guarded reader instead of dereferencing
// the raw pointer. Failed reads simply leave the current observation unknown.
fn read_hook_register(m:Memory,raw:*const Regs,offset:usize)->Option<u64>{
 if raw.is_null()||offset>std::mem::size_of::<Regs>()-std::mem::size_of::<u64>(){return None}
 mr::<u64>(m,(raw as usize).checked_add(offset)?)
}
fn root_valid(m:Memory,r:usize)->bool{let Some(l)=mr::<u64>(m,r+0x190).filter(|&v|ptr(v))else{return false};let Some(q)=mr::<u64>(m,r+0x1a0).filter(|&v|ptr(v))else{return false};let(Some(a),Some(b))=(mr::<u64>(m,l as usize),mr::<u64>(m,q as usize))else{return false};a!=0&&a==b&&mr::<u64>(m,r+0x18).is_some_and(ptr)&&mr::<u64>(m,r+0x20).is_some_and(ptr)}
unsafe fn capture_wheel_inner(raw:*mut Regs){
 if UI_WANTED.load(Ordering::Relaxed)==0{return}let Some(&m)=UI_MEMORY.get()else{return};
 let Some(rdx)=read_hook_register(m,raw,std::mem::offset_of!(Regs,rdx))else{return};
 let hash=mr::<u32>(m,rdx as usize).unwrap_or(0);
 if hash!=0&&HUD_TRACE_ACTIVE.load(Ordering::Relaxed)&&HUD_TRACE_SAMPLE.fetch_add(1,Ordering::Relaxed)%8==0 {if let Ok(mut counts)=HUD_TRACE_COUNTS.try_lock(){if counts.len()<128||counts.contains_key(&hash){*counts.entry(hash).or_insert(0)+=1;}}}
 if hash!=0xaae9639c{return}let Some(r8)=read_hook_register(m,raw,std::mem::offset_of!(Regs,r8))else{return};let addr=r8 as usize;
 for off in [0usize,0x6c,0x70,0x78,0xfc,0x104,0x108,0x110,0x114,0x118,0x13e,0x13f,0x148,0x150,0x151]{
  let Some(root)=addr.checked_sub(off)else{continue};if !root_valid(m,root){continue}
  let focus=mr::<u32>(m,root+0xfc).unwrap_or(u32::MAX);let tab=mr::<u32>(m,root+0x104).unwrap_or(u32::MAX);
  let current=((tab as u64)<<32)|focus as u64;
  let previous=UI_FOCUS.swap(current,Ordering::AcqRel);
  if previous!=current {
   let last=UI_LAST_VALID.load(Ordering::Acquire);let now=UI_CLOCK.get_or_init(Instant::now).elapsed().as_millis() as u64+1;
   if last!=0 && (previous>>32)==0 && (previous as u32).checked_add(1)==Some((last>>32) as u32) {UI_LEFT_AT.store(now,Ordering::Release);}
   let name=if focus<8{label_weapon(m,root).unwrap_or(0)}else{0};
   let mut restored=if focus<8{restore_brief_return(last,focus,tab,now,UI_LEFT_AT.load(Ordering::Acquire),name)}else{0};
   // Opening only: retain the confirmed equipped gun if the engine briefly
   // resets focus and returns to the very same slot and name. Physical wheel
   // movement disables this fallback until the next LB press.
   if restored==0 && focus<8 && UI_INITIAL_ALLOWED.load(Ordering::Acquire) && last!=0 && tab==0 && (last>>32) as u32==focus+1 && last as u32==name && UI_EQUIPPED.load(Ordering::Acquire) as u32==name {restored=last;}
   UI_RESULT.store(restored,Ordering::Release);
  }
  // The focused slot and centre text are separate fields. Only use the text
  // after the wheel explicitly refreshes its centre-name field for this focus.
  if tab!=0||focus>=8{UI_RESULT.store(0,Ordering::Release);return}
  if off!=0x78{return}
  let result=(||{if tab!=0||focus>=8{return None}let list=mr::<u64>(m,root+0x20).filter(|&v|ptr(v))? as usize;let array=mr::<u64>(m,list+8).filter(|&v|ptr(v))? as usize;let entry=mr::<u64>(m,array+0x28+focus as usize*8).filter(|&v|ptr(v))? as usize;let tile=mr::<u64>(m,entry+8).filter(|&v|ptr(v))? as usize;
   if mr::<u32>(m,tile+8)?!=focus{return None}if let Ok(mut c)=UI_ITEM_COUNTERS.try_lock(){*c=Some((focus,mr::<u32>(m,root+0x110).unwrap_or(u32::MAX),mr::<u32>(m,root+0x114).unwrap_or(u32::MAX),mr::<u32>(m,tile+0x70).unwrap_or(u32::MAX),mr::<u32>(m,tile+0x74).unwrap_or(u32::MAX)));}let label=label_text(m,root).unwrap_or_default();if let Ok(mut info)=UI_LABEL_INFO.try_lock(){*info=Some((focus,mr::<u32>(m,tile+0x70).unwrap_or(u32::MAX),mr::<u32>(m,tile+0x74).unwrap_or(u32::MAX),label.clone()));}let id=name_weapon(&label).filter(|&id|weapon(id).is_some()).unwrap_or(0);Some(((focus as u64+1)<<32)|id as u64)})();
  let snapshot=result.unwrap_or(0);UI_RESULT.store(snapshot,Ordering::Release);if snapshot as u32!=0{UI_LAST_VALID.store(snapshot,Ordering::Release);}return
 }
}
// Host hooks invoke C-ABI callbacks. Keep Rust panics from crossing that boundary;
// this does not catch hardware faults, which are handled separately by the host.
unsafe extern "C" fn filter_mouse_fire(_:usize,_:*mut Regs){
 if std::panic::catch_unwind(std::panic::AssertUnwindSafe(||unsafe{filter_mouse_fire_inner()})).is_err(){MOUSE_KEY_BLOCK.store(0,Ordering::Release);}
}
unsafe extern "C" fn capture_law_component(_:usize,raw:*mut Regs){
 if std::panic::catch_unwind(std::panic::AssertUnwindSafe(||unsafe{capture_law_component_inner(raw)})).is_err(){LAW_CAPTURE_ACTIVE.store(false,Ordering::Release);LAW_HEAT_BYTE.store(u64::MAX,Ordering::Release);}
}
unsafe extern "C" fn capture_wheel(_:usize,raw:*mut Regs){
 if std::panic::catch_unwind(std::panic::AssertUnwindSafe(||unsafe{capture_wheel_inner(raw)})).is_err(){UI_RESULT.store(0,Ordering::Release);UI_HOOK_FAILED.store(true,Ordering::Release);UI_WANTED.store(0,Ordering::Release);}
}
// The timestamp matches PengVIn's own 1.0.2.1 script hook; the image size
// was independently verified from the supported executable's PE header.
const SUPPORTED_TITLE_TIMESTAMP:u32=1_794_606_036;
const SUPPORTED_TITLE_IMAGE_SIZE:u32=0x0b06_d000;
fn supported_title(timestamp:u32,size:u32)->bool{timestamp==SUPPORTED_TITLE_TIMESTAMP&&size==SUPPORTED_TITLE_IMAGE_SIZE}
fn setup_ui(h:Host)->bool{UI_HOOK_FAILED.store(false,Ordering::Release);UI_WANTED.store(0,Ordering::Release);let base=h.title_base();let _=UI_MEMORY.set(h.memory());MOUSE_KEY_BASE.store(base as u64,Ordering::Release);
 let sig=[0x56,0x57,0x53,0x48,0x83,0xec,0x40];let mut got=[0u8;7];
 let key_ok=h.memory().read(base+0x05457890,&mut got)&&got==sig&&unsafe{h.hooks().stage_entry(base+0x05457890,&sig,Some(filter_mouse_fire),None,0,Some(&MOUSE_KEY_BLOCK))};
 if !key_ok{h.log(LogLevel::Warn,"Select Fire: mouse input hook unavailable; refusing to enable the mod for safety");return false}
 ();let mut call=[0u8;5];if h.memory().read(base+0x53c106,&mut call)&&call==[0xe8,0x45,0,0,0]{let _ok=unsafe{h.hooks().stage_call(base+0x53c106,base+0x53c150,None,Some(capture_law_component),0,None,false)};();}let mut any=false;for &(off,sig) in &[(0x056b6b10usize,&[0x41,0x56,0x56,0x57,0x53][..]),(0x0230c540usize,&[0x56,0x57,0x53,0x48,0x83,0xec,0x40][..])]{let mut b=vec![0u8;sig.len()];if h.memory().read(base+off,&mut b)&&b==sig{any|=unsafe{h.hooks().stage_entry(base+off,sig,Some(capture_wheel),None,0,Some(&UI_WANTED))};}}any}
const GUID_AT_ATTACH:u64=0xa71add9a96d61dde;const INV_OF_PED:u64=0x5c09919cec2dcb5d;const INV_ITEM:u64=0x3b546f7668ff1710;
fn is_carried(h:Host,p:[u64;2],want:u32)->bool{
 #[repr(align(16))]struct Aligned([u64;24]);let Some(inv)= (unsafe{h.natives().call::<2>(INV_OF_PED,&[p[0],p[1]])}) else{return false};
 for attach in [0u64,2,3,9,10]{let mut g=Aligned([0;24]);let gp=g.0.as_mut_ptr() as u64;let ok=unsafe{h.natives().call::<2>(GUID_AT_ATTACH,&[p[0],p[1],gp,attach,0])}.unwrap_or([0,0]);if ok[0]&0xff==0||g.0[0]==0&&g.0[1]==0{continue}let mut rec=Aligned([0;24]);let ok=unsafe{h.natives().call::<2>(INV_ITEM,&[inv[0],gp,rec.0.as_mut_ptr() as u64,0])}.unwrap_or([0,0]);if ok[0]&0xff!=0&&(rec.0[2] as u32)==want{return true}}
 false
}
// Inventory attachment points map to the wheel's two sidearm and two
// longarm entries. The mapping is verified against the selected name below.
fn carried_wheel_slots(h:Host,p:[u64;2])->[u32;8]{
 #[repr(align(16))]struct Aligned([u64;24]);let mut slots=[0u32;8];
 let Some(inv)= (unsafe{h.natives().call::<2>(INV_OF_PED,&[p[0],p[1]])}) else{return slots};
 for (index,attach) in [(0usize,2u64),(1,3),(4,9),(6,10)]{let mut g=Aligned([0;24]);let gp=g.0.as_mut_ptr() as u64;let ok=unsafe{h.natives().call::<2>(GUID_AT_ATTACH,&[p[0],p[1],gp,attach,0])}.unwrap_or([0,0]);if ok[0]&0xff==0||g.0[0]==0&&g.0[1]==0{continue}let mut rec=Aligned([0;24]);let ok=unsafe{h.natives().call::<2>(INV_ITEM,&[inv[0],gp,rec.0.as_mut_ptr() as u64,0])}.unwrap_or([0,0]);if ok[0]&0xff!=0{slots[index]=rec.0[2] as u32;}}
 slots
}
// Isolated diagnostic: inspect the equipped and attachment-point inventory
// identifiers. Read only; the diagnostic does not alter weapon state.
#[allow(dead_code)]
fn guid_probe(h:Host,p:[u64;2])->String{
 #[repr(align(16))]struct A([u64;24]);let mut rows=Vec::new();let mut held=A([0;24]);let ok=unsafe{h.natives().call::<2>(CURRENT_GUID,&[p[0],p[1],held.0.as_mut_ptr() as u64])}.unwrap_or([0,0]);if ok[0]&0xff!=0&&held.0[0..2]!=[0,0]{rows.push(format!("held={:016x}{:016x}",held.0[0],held.0[1]));}
 let mut dukes=Vec::<[u64;2]>::new();let Some(inv)= (unsafe{h.natives().call::<2>(INV_OF_PED,&[p[0],p[1]])}) else{return rows.join(" ")};for attach in [0u64,2,3,9,10]{let mut guid=A([0;24]);let got=unsafe{h.natives().call::<2>(GUID_AT_ATTACH,&[p[0],p[1],guid.0.as_mut_ptr() as u64,attach,0])}.unwrap_or([0,0]);if got[0]&0xff==0||guid.0[0..2]==[0,0]{continue}let mut rec=A([0;24]);let found=unsafe{h.natives().call::<2>(INV_ITEM,&[inv[0],guid.0.as_mut_ptr() as u64,rec.0.as_mut_ptr() as u64,0])}.unwrap_or([0,0]);if found[0]&0xff!=0{rows.push(format!("a{attach}={:08x}:{:016x}{:016x}",rec.0[2] as u32,guid.0[0],guid.0[1]));if rec.0[2] as u32==0x298d4e30&&!dukes.contains(&[guid.0[0],guid.0[1]]){dukes.push([guid.0[0],guid.0[1]]);}}}if dukes.len()>=2{DUP_GUID_A0.store(dukes[0][0],Ordering::Release);DUP_GUID_A1.store(dukes[0][1],Ordering::Release);DUP_GUID_B0.store(dukes[1][0],Ordering::Release);DUP_GUID_B1.store(dukes[1][1],Ordering::Release);}else{DUP_GUID_A0.store(0,Ordering::Release);DUP_GUID_A1.store(0,Ordering::Release);DUP_GUID_B0.store(0,Ordering::Release);DUP_GUID_B1.store(0,Ordering::Release);}rows.join(" ")}
#[allow(dead_code)]
fn weapon_carry_class(h:Host,hash:u32)->Option<u32>{let base=h.title_base();let sig=[0x41,0x57,0x41,0x56,0x41,0x54];let mut got=[0u8;6];if hash==0||!h.memory().read(base+0x00081790,&mut got)||got!=sig{return None}let lookup:unsafe extern "win64" fn(u32)->usize=unsafe{std::mem::transmute(base+0x00081790)};let def=unsafe{lookup(hash)};if !ptr(def as u64){return None}let a=rd::<u64>(h,def+0x28).filter(|&v|ptr(v))?;let b=rd::<u64>(h,a as usize+0x10).filter(|&v|ptr(v))?;rd::<u32>(h,b as usize+0x30).filter(|v|*v<=16)}
// Inspect the inventory tree's child pointers and item IDs, bounded and read-only.
#[allow(dead_code)]
fn inventory_tree(h:Host,inv:u32)->String{let base=h.title_base();let sig=[0x56,0x57,0x53,0x48,0x83,0xec,0x20];let mut got=[0u8;7];if !h.memory().read(base+0x00b44d50,&mut got)||got!=sig{return "lookup-signature-mismatch".into()}let Some(mgr)=rd::<u64>(h,base+0x0a922bd8).filter(|&v|ptr(v))else{return "manager-unavailable".into()};let lookup:unsafe extern "win64" fn(usize,u32)->usize=unsafe{std::mem::transmute(base+0x00b44d50)};let inventory=unsafe{lookup(mgr as usize,inv)};if !ptr(inventory as u64){return "inventory-unavailable".into()}let mut queue=Vec::new();for i in 0..13usize{if let Some(node)=rd::<u64>(h,inventory+0x70+i*8).filter(|&v|ptr(v)){queue.push((node as usize,format!("{i}"),0u8));}}let mut seen=std::collections::HashSet::new();let mut items=Vec::new();let mut cursor=0;while cursor<queue.len()&&cursor<2048{let(node,path,depth)=queue[cursor].clone();cursor+=1;if !seen.insert(node){continue}let item=rd::<u64>(h,node+0x38).filter(|&v|ptr(v)).and_then(|v|rd::<u32>(h,v as usize+8)).unwrap_or(0);let slot=rd::<u32>(h,node+0x40).unwrap_or(0);if (depth==1&&path.starts_with("1."))||weapon(item).is_some(){let a=rd::<u64>(h,node+0x20).unwrap_or(0);let b=rd::<u64>(h,node+0x28).unwrap_or(0);let flags=rd::<u8>(h,node+0x44).unwrap_or(0);let quantity=rd::<i64>(h,node+0x18).unwrap_or(-999);let class=weapon_carry_class(h,item).unwrap_or(u32::MAX);let longarm=unsafe{h.natives().call::<2>(IS_LONGARM,&[item as u64])}.map(|v|v[0]&0xff).unwrap_or(u64::MAX);items.push(format!("{path}:{item:08x}:{slot:08x}:{flags:02x}:q{quantity}:class{class}:long{longarm}:{a:016x}{b:016x}"));}if depth>=5{continue}let n=rd::<u16>(h,node+0x10).unwrap_or(0) as usize;let list=rd::<u64>(h,node+8).unwrap_or(0);if n>512||!ptr(list){continue}for i in 0..n{if queue.len()>=2048{break}if let Some(child)=rd::<u64>(h,list as usize+i*8).filter(|&v|ptr(v)){queue.push((child as usize,format!("{path}.{i}"),depth+1));}}}format!("nodes={} guns=[{}]",seen.len(),items.join(","))}
// Isolated, read-only vehicle inventory root enumeration.
#[allow(dead_code)]
fn trunk_roots(h:Host,p:[u64;2])->Option<String>{#[repr(align(16))]struct A([u64;24]);let veh=unsafe{h.natives().call::<2>(LAST_PED_VEHICLE,&[p[0],p[1]])}?;if veh==[0,0]{return None}let inv=unsafe{h.natives().call::<2>(VEHICLE_INVENTORY,&[veh[0],veh[1]])}?[0] as u32;if inv==u32::MAX||inv==0{return None}let mut rows=Vec::new();for slot in 0..13u64{let mut g=A([0;24]);let ok=unsafe{h.natives().call::<2>(INV_ROOT_GUID,&[inv as u64,slot,g.0.as_mut_ptr() as u64])}.unwrap_or([0,0]);if ok[0]&0xff==0||g.0[0..2]==[0,0]{continue}let mut item=A([0;24]);let ok=unsafe{h.natives().call::<2>(INV_ITEM,&[inv as u64,g.0.as_mut_ptr() as u64,item.0.as_mut_ptr() as u64,0])}.unwrap_or([0,0]);if ok[0]&0xff!=0{let bytes=unsafe{std::slice::from_raw_parts(item.0.as_ptr().cast::<u8>(),192)};let slot_hash=u32::from_le_bytes(bytes[0x24..0x28].try_into().unwrap());rows.push(format!("{slot}:item={:08x},slot={slot_hash:08x}",item.0[2] as u32));}}let tree=inventory_tree(h,inv);let player=unsafe{h.natives().call::<2>(INV_OF_PED,&[p[0],p[1]])}.map(|v|v[0] as u32).unwrap_or(0);let player_tree=if matches!(player,0xc0000002|0xc0000003){inventory_tree(h,player)}else{String::from("unknown")};let persistent=[0xb0000001u32,0xb0000002,0xb0000003].iter().map(|&id|format!("{id:08x}:{}",inventory_tree(h,id))).collect::<Vec<_>>().join(" ");Some(format!("inv={inv:08x} roots={} inventory-tree={tree} player={player:08x}:{player_tree} persistent={persistent}",rows.join(" ")))}

fn confirmed_icon_slots(known:&[u32;8],carried:&[u32;8],held:u32)->[u32;8]{let mut out=[0;8];for i in 0..8{let id=known[i];if id!=0&&(carried.contains(&id)||held==id){out[i]=id;}}out}
// Test-only, read-only HUD visibility changes. These are component IDs and
// flags, not rendered content; compare draw/holster with the weapon state.
#[allow(dead_code)]
fn hud_snapshot(h:Host)->Option<HashMap<u32,(u32,u32)>>{let base=h.title_base();let mgr=rd::<u64>(h,base+HUD).filter(|&v|ptr(v))? as usize;let data=rd::<u64>(h,mgr+0x20).filter(|&v|ptr(v))? as usize;let count=rd::<u16>(h,mgr+0x28)? as usize;if count==0||count>4096{return None}let mut out=HashMap::new();for i in 0..count{let e=data+i*16;let Some(key)=rd::<u32>(h,e)else{continue};let Some(c)=rd::<u64>(h,e+8).filter(|&v|ptr(v))else{continue};if let (Some(vis),Some(flags))=(rd::<u32>(h,c as usize+0x34),rd::<u32>(h,c as usize+0x38)){out.insert(key,(vis,flags));}}Some(out)}
// Test-only: bounded snapshots of HUD-owned component headers. Log only
// component IDs and changed offsets when the equipped weapon changes.
#[allow(dead_code)]
fn hud_header_snapshot(h:Host)->Option<HashMap<u32,[u8;256]>>{let mgr=rd::<u64>(h,h.title_base()+HUD).filter(|&v|ptr(v))? as usize;let data=rd::<u64>(h,mgr+0x20).filter(|&v|ptr(v))? as usize;let count=rd::<u16>(h,mgr+0x28)? as usize;if count==0||count>512{return None}let mut out=HashMap::new();for i in 0..count{let e=data+i*16;let Some(id)=rd::<u32>(h,e)else{continue};let Some(addr)=rd::<u64>(h,e+8).filter(|&v|ptr(v))else{continue};let mut bytes=[0u8;256];if h.memory().read(addr as usize,&mut bytes){out.insert(id,bytes);}}Some(out)}
#[allow(dead_code)]
fn hud_header_differences(before:&HashMap<u32,[u8;256]>,after:&HashMap<u32,[u8;256]>)->Vec<String>{let mut rows=Vec::new();for(id,b) in before{if let Some(a)=after.get(id){let changed=(0..64).filter(|&i|b[i*4..i*4+4]!=a[i*4..i*4+4]).map(|i|format!("{:02x}",i*4)).collect::<Vec<_>>();if !changed.is_empty()&&changed.len()<=16{rows.push(format!("{id:08x}:[{}]",changed.join(",")));}}}rows.sort();rows.truncate(40);rows}
// Test-only: ask the game for the currently held weapon's inventory id and magazine count.
fn clip_count(h:Host,p:[u64;2])->Option<u32>{
 let mut guid=[0u64;4];let a=guid.as_mut_ptr() as u64;
 let got=unsafe{h.natives().call::<2>(CURRENT_GUID,&[p[0],p[1],a])}?;
 if got[0]&0xff==0||guid[0]==0&&guid[1]==0{return None}
 let mut clip=0u32;
 let got=unsafe{h.natives().call::<2>(CLIP_AMMO,&[p[0],p[1],(&raw mut clip) as u64,a])}?;
 if got[0]&0xff!=0&&clip<10000{Some(clip)}else{None}
}
fn reserve_count(h:Host,p:[u64;2])->Option<u32>{
 #[repr(align(16))]struct Aligned([u64;4]);let mut guid=Aligned([0;4]);let ptr=guid.0.as_mut_ptr() as u64;
 let ok=unsafe{h.natives().call::<2>(CURRENT_GUID,&[p[0],p[1],ptr])}?;if ok[0]&0xff==0||(guid.0[0]==0&&guid.0[1]==0){return None}
 let value=unsafe{h.natives().call::<2>(RESERVE_AMMO,&[p[0],p[1],ptr])}?[0] as u32;if value>999_999{None}else{Some(value)}
}
fn law_probe(h:Host,p:[u64;2])->Option<[u32;4]>{
 LAW_HEAT_BYTE.store(u64::MAX,Ordering::Release);LAW_CAPTURE_ACTIVE.store(true,Ordering::Release);let wanted_call=unsafe{h.natives().call::<2>(WANTED,&[p[0],p[1]])};LAW_CAPTURE_ACTIVE.store(false,Ordering::Release);let wanted=wanted_call?[0] as u32;let out=[wanted,0,0,0];
 Some(out)
}

// Bounded read-only comparison of the game prompt manager. Only changed
// offsets are logged; prompt contents and addresses are not recorded.
#[allow(dead_code)]
fn prompt_snapshot(h:Host)->Option<Vec<u8>>{let p=rd::<u64>(h,h.title_base()+0x09e25800).filter(|&v|ptr(v))? as usize;let mut b=vec![0u8;0x1100];h.memory().read(p,&mut b).then_some(b)}
#[allow(dead_code)]
fn prompt_changed(a:&[u8],b:&[u8])->String{(0..a.len().min(b.len())/4).filter(|&i|a[i*4..i*4+4]!=b[i*4..i*4+4]).take(96).map(|i|format!("{:04x}",i*4)).collect::<Vec<_>>().join(",")}
// Inventory registered prompt controls, bounded and read-only. No prompt text is logged.
#[allow(dead_code)]
fn prompt_controls(h:Host)->Option<String>{let sys=rd::<u64>(h,h.title_base()+0x09e25800).filter(|&v|ptr(v))? as usize;let list=rd::<u64>(h,sys+0x128).filter(|&v|ptr(v))? as usize;let count=rd::<u16>(h,sys+0x130)? as usize;if count>512{return None}let mut controls=Vec::new();for i in 0..count{let Some(p)=rd::<u64>(h,list+i*8).filter(|&v|ptr(v))else{continue};let p=p as usize;let Some(n)=rd::<u32>(h,p+0x40)else{continue};if n>4{continue}for j in 0..n as usize{let Some(id)=rd::<u16>(h,p+0x30+j*4)else{continue};let flags=rd::<u32>(h,p+0xc0).unwrap_or(0);let runtime=rd::<u8>(h,p+0xc7c).unwrap_or(0);controls.push(format!("{id:04x}:{:02x}:{runtime:02x}",flags&0xff));}}controls.sort();Some(controls.join(","))}
fn detonation_clear(scan:Option<[u64;3]>,possible:bool)->bool{scan.is_some_and(|v|v[2]==0)&&!possible}
fn hud_should_shift(law:Option<[u32;4]>,heat:u64,dispatch_near:bool)->bool{law.is_some_and(|v|v[0]>0)||(heat!=u64::MAX&&heat&0x08!=0)||dispatch_near}
fn gameplay_hud_allowed(h:Host)->bool{let b=h.title_base();[0x09848c01,0x0abbe2e0,0x0abbe2e1,0x07446278].iter().all(|&off|rd::<u8>(h,b+off)==Some(0))}
fn native_flag(h:Host,id:u64)->bool{unsafe{h.natives().call::<2>(id,&[])}.is_some_and(|v|v[0]&0xff!=0)}
fn fade_after_delay(elapsed:f32,delay:f32,duration:f32)->f32{(1.0-(elapsed-delay).max(0.0)/duration).clamp(0.0,1.0)}
fn displayed_reserve(total:u32,clip:u32)->u32{total.saturating_sub(clip)}
fn digits(n:u32)->u32{if n==0{1}else{n.ilog10()+1}}
// Base weapons labeled Full Auto in Kerosene's game catalog. Burst is limited to
// weapons whose real-world inspiration has plausible burst-capable variants; it is
// a gameplay approximation, not a claim about GTA's fictional internals.
fn weapon_default(w:u32)->Option<(&'static str,bool)>{Some(match w{
 0x58a6daa2=>("Klose K17 MCD",false),
 0x78f78bad=>("AdB PD-90",false),0x5ea6e528=>("BZI Vatra",false),
 0x42a2194a=>("Schlamm DW-9",false),0x9b877501=>("Vom Feuer VF5",true),
 0xedda1bf8=>("Vom Feuer VF5C",true),0x241c85a2=>("Wortham W-10",false),
 0x817f229b=>("Zhang Wu Type 9",false),0xd20c3144=>("AdB FRA",false),
 0x298d4e30=>("Duke 556",true),0x01b42dd9=>("Kozlov Hind",false),
 0x5dd5e66d=>("Kozlov KZ-59",false),0xb371b958=>("Vom Feuer VF-G1",false),
 0x62315124=>("Kozlov KVGA-12",false),0xd1882243=>("AdB M350",false),
 0xf2fb85f4=>("Goodwin LMG 6",false),_=>return None})}
// Optional per-install settings. Unknown or invalid values leave the default intact.
#[derive(Debug)] struct Settings { keyboard_key:u8, click_volume:f32, weapons:HashMap<u32,WeaponPolicy> }
#[derive(Clone,Copy,Debug,PartialEq,Eq)] enum WeaponPolicy { Off, Semi, Burst }
static SETTINGS:OnceLock<Settings>=OnceLock::new();
impl Default for Settings { fn default()->Self { Self{keyboard_key:b'T',click_volume:0.35,weapons:HashMap::new()} } }
fn parse_settings(text:&str)->Settings {
 let mut out=Settings::default(); let mut section="";
 for raw in text.lines(){let line=raw.split('#').next().unwrap_or("").trim();
  if line.starts_with('[')&&line.ends_with(']'){section=&line[1..line.len()-1];continue}
  let Some((key,value))=line.split_once('=') else{continue};let key=key.trim();let value=value.trim();
  match (section,key) {
   ("general","keyboard_key") => {let bytes=value.as_bytes();if bytes.len()==1&&bytes[0].is_ascii_alphanumeric(){out.keyboard_key=bytes[0].to_ascii_uppercase();}},
   ("general","click_volume") => {if let Ok(v)=value.parse::<u8>(){if v<=100{out.click_volume=v as f32/100.0;}}},
   ("weapons",_) => {if let Ok(id)=u32::from_str_radix(key.trim_start_matches("0x"),16){if weapon_default(id).is_some(){let policy=match value.to_ascii_lowercase().as_str(){"off"=>Some(WeaponPolicy::Off),"semi"=>Some(WeaponPolicy::Semi),"burst"=>Some(WeaponPolicy::Burst),_=>None};if let Some(policy)=policy{out.weapons.insert(id,policy);}}}},
   _=>{}
  }
 }
 out
}
// Config lives in the persistent host data directory, which survives mod updates.
// Migrate an existing install-directory config once without overwriting user changes.
fn settings_text(data:&Path, install:&Path)->String {
 use std::io::Write;
 const DEFAULT:&str=include_str!("../package/select-fire/select-fire.ini");
 let path=data.join("select-fire.ini");
 if let Ok(value)=std::fs::read_to_string(&path){return value}
 let value=std::fs::read_to_string(install.join("select-fire.ini")).unwrap_or_else(|_|DEFAULT.to_string());
 if std::fs::create_dir_all(data).is_ok(){
  match std::fs::OpenOptions::new().write(true).create_new(true).open(&path){
   Ok(mut file)=>{let _=file.write_all(value.as_bytes());},
   Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>return std::fs::read_to_string(&path).unwrap_or(value),
   Err(_)=>{}
  }
 }
 value
}
fn weapon(w:u32)->Option<(&'static str,bool)>{let (name,burst)=weapon_default(w)?;match SETTINGS.get().and_then(|s|s.weapons.get(&w)){Some(WeaponPolicy::Off)=>None,Some(WeaponPolicy::Semi)=>Some((name,false)),Some(WeaponPolicy::Burst)=>Some((name,true)),None=>Some((name,burst))}}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Default)] enum Mode{#[default] Auto,Semi,Burst}
impl Mode{
 fn next(self,burst:bool)->Self{match(self,burst){(Self::Auto,_)=>Self::Semi,(Self::Semi,true)=>Self::Burst,_=>Self::Auto}}
 #[allow(dead_code)] fn label(self)->&'static str{match self{Self::Auto=>"AUTO",Self::Semi=>"SEMI",Self::Burst=>"3-ROUND BURST"}}
 fn limit(self)->u8{match self{Self::Auto=>0,Self::Semi=>1,Self::Burst=>3}}
 fn from_str(s:&str)->Option<Self>{match s{"AUTO"=>Some(Self::Auto),"SEMI"=>Some(Self::Semi),"BURST"=>Some(Self::Burst),_=>None}}
 fn save(self)->&'static str{match self{Self::Auto=>"AUTO",Self::Semi=>"SEMI",Self::Burst=>"BURST"}}
}
// 256px RGBA assets are downsampled from vector-like artwork and tinted by
// the overlay; fall back to the original vectors if image loading is unavailable.
fn icon_size_index(size:usize)->Option<usize>{if !(sized_icons::SIZES[0]..=*sized_icons::SIZES.last()?).contains(&size){return None}sized_icons::SIZES.iter().enumerate().min_by_key(|(_,candidate)|candidate.abs_diff(size)).map(|(index,_)|index)}
fn draw_badge(o:&Overlay,mode:Mode,cx:f32,cy:f32,r:f32,alpha:f32,wheel:bool){
 let variant=match (wheel,mode){(false,Mode::Auto)=>0,(false,Mode::Semi)=>1,(false,Mode::Burst)=>2,(true,Mode::Auto)=>3,(true,Mode::Semi)=>4,(true,Mode::Burst)=>5};
 let size=(2.0*r).round() as usize;
 let (key,data):(u64,&[u8])=if let Some(index)=icon_size_index(size){
  (0x53464d4f44000000 | ((sized_icons::SIZES[index] as u64)<<8) | variant as u64,sized_icons::SIZED_ICONS[variant][index])
 }else{
  match (wheel,mode){
   (false,Mode::Auto)=>(0x53464d4f44450011,include_bytes!("../assets/hud_auto.png")),
   (false,Mode::Semi)=>(0x53464d4f44450012,include_bytes!("../assets/hud_semi.png")),
   (false,Mode::Burst)=>(0x53464d4f44450013,include_bytes!("../assets/hud_burst.png")),
   (true,Mode::Auto)=>(0x53464d4f44450021,include_bytes!("../assets/wheel_auto.png")),
   (true,Mode::Semi)=>(0x53464d4f44450022,include_bytes!("../assets/wheel_semi.png")),
   (true,Mode::Burst)=>(0x53464d4f44450023,include_bytes!("../assets/wheel_burst.png")),
  }
 };
 let tint=[1.0,1.0,1.0,alpha];if o.image_draw_memory(key,cx-r,cy-r,2.0*r,2.0*r,tint,false){return}if o.image_load_memory(key,data).is_some()&&o.image_draw_memory(key,cx-r,cy-r,2.0*r,2.0*r,tint,false){return}
 let white=[0.96,0.96,0.96,0.98*alpha];o.rect(cx-r,cy-r,2.0*r,2.0*r,[0.07,0.07,0.08,0.88*alpha],r);o.circle(cx,cy,r,white,(o.height*0.0013).max(1.0));match mode{Mode::Auto=>{let scale=o.height/1440.0*1.05;let(_,th)=o.measure("A",scale);o.text(cx,cy-th*0.5,"A",scale,white,1)},_=>{let n=if mode==Mode::Semi{1}else{3};let width=r*0.23;let gap=r*0.20;let total=n as f32*width+(n-1) as f32*gap;for i in 0..n{let x=cx-total*0.5+i as f32*(width+gap);o.rect(x,cy-r*0.45,width,r*0.90,white,width*0.4);}}}
}
type GunGuid=[u64;2];
#[derive(Clone,Copy,Debug,PartialEq,Eq)]struct GunInstance{gun:u32,guid:GunGuid}
fn load(path:&Path)->HashMap<(u32,u32,u64,u64),Mode>{let mut out=HashMap::new();if let Ok(text)=std::fs::read_to_string(path){for line in text.lines(){let Some((key,value))=line.split_once('=')else{continue};let k:Vec<_>=key.trim().split(':').collect();if k.len()!=4{continue}let (Ok(owner),Ok(gun),Ok(a),Ok(b))=(u32::from_str_radix(k[0],16),u32::from_str_radix(k[1],16),u64::from_str_radix(k[2],16),u64::from_str_radix(k[3],16))else{continue};if !matches!(owner,0xc0000002|0xc0000003)||(a==0&&b==0){continue}let Some(mode)=Mode::from_str(value.trim())else{continue};if weapon_default(gun).is_none(){continue}out.insert((owner,gun,a,b),mode);}}out}
fn save(path:&Path,m:&HashMap<(u32,u32,u64,u64),Mode>)->std::io::Result<()>{let mut rows:Vec<_>=m.iter().collect();rows.sort_by_key(|(k,_)|**k);let mut data=String::from("# Select Fire: character:weapon:guid0:guid1 = AUTO, SEMI, or BURST\n");for ((owner,gun,a,b),mode) in rows{data.push_str(&format!("{owner:08x}:{gun:08x}:{a:016x}:{b:016x}={}\n",mode.save()));}let tmp=path.with_extension("tmp");std::fs::write(&tmp,data)?;std::fs::rename(tmp,path)}
fn current_guid(h:Host,p:[u64;2],gun:u32)->Option<[u64;2]>{
 if weapon(gun).is_none(){return None}
 #[repr(align(16))] struct Aligned([u64;24]);
 let mut value=Aligned([0;24]);
 let ok=unsafe{h.natives().call::<2>(CURRENT_GUID,&[p[0],p[1],value.0.as_mut_ptr() as u64])}?;
 if ok[0]&0xff==0||value.0[0..2]==[0,0]{None}else{Some([value.0[0],value.0[1]])}
}
fn gun_snapshot(h:Host,p:[u64;2],held_weapon:u32,previous:&[Option<GunInstance>;8])->(Option<GunInstance>,[Option<GunInstance>;8]){#[repr(align(16))]struct A([u64;24]);let mut slots=[None;8];let Some(inv)=(unsafe{h.natives().call::<2>(INV_OF_PED,&[p[0],p[1]])})else{return(None,slots)};let mut held=None;let mut g=A([0;24]);let ok=unsafe{h.natives().call::<2>(CURRENT_GUID,&[p[0],p[1],g.0.as_mut_ptr() as u64])}.unwrap_or([0,0]);if ok[0]&0xff!=0&&(g.0[0]!=0||g.0[1]!=0)&&weapon(held_weapon).is_some(){let mut rec=A([0;24]);let valid=unsafe{h.natives().call::<2>(INV_ITEM,&[inv[0],g.0.as_mut_ptr() as u64,rec.0.as_mut_ptr() as u64,0])}.unwrap_or([0,0]);if valid[0]&0xff!=0&&rec.0[2] as u32==held_weapon{held=Some(GunInstance{gun:held_weapon,guid:[g.0[0],g.0[1]]});}}
 for(index,attach)in[(0usize,2u64),(1,3),(4,9),(6,10)]{let mut guid=A([0;24]);let ok=unsafe{h.natives().call::<2>(GUID_AT_ATTACH,&[p[0],p[1],guid.0.as_mut_ptr() as u64,attach,0])}.unwrap_or([0,0]);if ok[0]&0xff==0||guid.0[0..2]==[0,0]{continue}let mut rec=A([0;24]);let ok=unsafe{h.natives().call::<2>(INV_ITEM,&[inv[0],guid.0.as_mut_ptr() as u64,rec.0.as_mut_ptr() as u64,0])}.unwrap_or([0,0]);if ok[0]&0xff!=0{slots[index]=Some(GunInstance{gun:rec.0[2] as u32,guid:[guid.0[0],guid.0[1]]});}}
 if let Some(item)=held{for i in [0usize,1,4,6]{if slots[i].is_none()&&previous[i]==Some(item){slots[i]=Some(item);break}}}
 (held,slots)}
#[allow(dead_code)]
fn resolve_slot_instance(trunk:bool,found:Option<GunInstance>,gun:u32)->Option<GunInstance>{if trunk{return None}found.filter(|item|item.gun==gun)}
// A seated vehicle wheel can expose multiple choices without the player
// accessing a trunk. Unknown seat state stays conservative.
fn storage_wheel_candidate(vehicle:Option<bool>,candidate:u32,slot:u8,focus:u32,total:u32)->bool{
 vehicle!=Some(true)&&candidate!=0&&matches!(slot,1|2|5|7)&&focus.checked_add(1)==Some(slot as u32)&&total>1&&total<1000
}
fn unique_instance(trunk:bool,gun:u32,slots:&[Option<GunInstance>;8],held:Option<GunInstance>)->Option<GunInstance>{
 if trunk{return None}
 let mut found=None;
 for item in slots.iter().copied().flatten().chain(held){
  if item.gun!=gun{continue}
  match found{None=>found=Some(item),Some(previous) if previous==item=>{},Some(_)=>return None}
 }
 found
}
fn wheel_instance(s:&State,_slot:usize,gun:u32)->Option<GunInstance>{unique_instance(s.trunk_context,gun,&s.slot_instances,s.held_instance)}

#[allow(dead_code)]
struct State{
 click_sender:Option<std::sync::mpsc::Sender<WorkerTask>>,
 wheel:Option<bool>,previous_wheel:bool,weapon:u32,in_vehicle:bool,driver:Option<bool>,character:Option<u32>,held_instance:Option<GunInstance>,badge_instance:Option<GunInstance>,slot_instances:[Option<GunInstance>;8],instances_at:Instant,trunk_context:bool,tree_probe_done:bool,label_last:Option<(u32,u32,u32,String)>,counter_last:Option<(u32,u32,u32,u32,u32)>,guid_at:Instant,guid_last:String,modes:HashMap<(u32,u32,u64,u64),Mode>,path:PathBuf,
 previous_buttons:u32,direct_down:Option<(Instant,GunInstance)>,direct_passthrough:bool,bomb_possible:bool,bomb_seen:bool,a_down:Option<(Instant,u32,u8)>,pending_tap:Option<(u8,Instant)>,hover:u32,hover_instance:Option<GunInstance>,hover_slot:u8,slot_since:Instant,last_candidate:u32,carried_check_at:Instant,carried_for:u32,badge_weapon:u32,badge_clip:u32,badge_reserve:u32,badge_show_at:Instant,badge_hide_at:Option<Instant>,badge_hide_delay:f32,badge_target:bool,hud_allowed:bool,scene_blocked:bool,law_at:Instant,law_values:Option<[u32;4]>,law_baseline:HashMap<u32,[u8;256]>,law_diff:Option<(Instant,HashMap<u32,[u8;256]>,[u32;4],[u32;4])>,law_heartbeat:Instant,heat_debug_last:Option<u64>,heat_debug_snapshot:HashMap<u32,[u8;256]>,incident_debug_last:Option<[u64;5]>,projectile_at:Instant,projectile_value:Option<[u64;2]>,near_value:Option<[u64;3]>,prompt_probe:Option<u8>,prompt_controls_value:Option<String>,prompt_baseline:Vec<u8>,prompt_diff:Option<(Instant,Vec<u8>,bool)>,icons_at:Instant,known_slots:[u32;8],observed_slots:[bool;8],preview_slot:u8,preview_id:u32,hud_at:Instant,hud_seen:HashMap<u32,(u32,u32)>,hud_roots_at:Instant,hud_trace_start:Option<Instant>,hud_bytes_at:Instant,hud_watch_at:Instant,hud_watch_changes:u32,hud_baseline:HashMap<u32,[u8;256]>,hud_diff:Option<(Instant,HashMap<u32,[u8;256]>,u32,u32)>,wheel_opened_at:Instant,wheel_closed_at:Option<Instant>,bumper_released_at:Option<Instant>,wheel_weapons:bool,keyboard_wheel_held:bool,icon_slots:[u32;8],
 vehicle_diag:Option<(bool,u32,bool,Option<u32>)>,vehicle_fire_held:bool,vehicle_start_clip:Option<u32>,vehicle_shots:u8,vehicle_pad:Option<(u32,u8,u8)>,rt_held:bool,shots:u8,shot_events:u8,previous_shot:bool,last_trigger_weapon:u32,
 hand_probe_at:Instant,hand_probe_last:Option<[u64;5]>,mouse_held:bool,mouse_start_clip:Option<u32>,mouse_shots:u8,
 start:Instant,clip:Option<u32>,start_clip:Option<u32>,blocked_logged:bool,
}
fn mode_for(s:&State,item:Option<GunInstance>)->Mode{match(s.character,item){(Some(owner),Some(item))=>{let mode=s.modes.get(&(owner,item.gun,item.guid[0],item.guid[1])).copied().unwrap_or_default();if mode==Mode::Burst&&!weapon(item.gun).is_some_and(|(_,burst)|burst){Mode::Auto}else{mode}},_=>Mode::Auto}}
// Pre-render several small variations per category so button presses don't synthesize audio.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum ClickKind{Pistol,Smg,Rifle,Heavy}
fn click_kind(gun:u32)->ClickKind{match gun{
 0x58a6daa2=>ClickKind::Pistol,
 0x78f78bad|0x5ea6e528|0x42a2194a|0x9b877501|0xedda1bf8|0x241c85a2|0x817f229b=>ClickKind::Smg,
 0x62315124|0xf2fb85f4=>ClickKind::Heavy,
 _=>ClickKind::Rifle,
}}
fn click_samples(kind:ClickKind,variation:usize)->Vec<f32>{
 let bytes:&[u8]=match kind{
  ClickKind::Pistol=>include_bytes!("../assets/click-smg.f32"),
  ClickKind::Smg=>include_bytes!("../assets/click-pistol.f32"),
  ClickKind::Rifle=>include_bytes!("../assets/click-heavy.f32"),
  ClickKind::Heavy=>include_bytes!("../assets/click-rifle.f32"),
 };
 let source:Vec<f32>=bytes.chunks_exact(4).map(|v|f32::from_le_bytes([v[0],v[1],v[2],v[3]])).collect();
 // Keep each recording recognizable while adding a little pitch variation.
 let rate=[0.97f32,0.985,1.0,1.015,1.03][variation%5];
 let count=((source.len()-1) as f32/rate) as usize;
 // Windowed-sinc interpolation preserves the high-frequency transient much
 // better than linear interpolation, which can make short clicks sound dull.
 let mut out:Vec<f32>=(0..count).map(|i|{
  let position=i as f32*rate;let center=position.floor() as isize;
  let mut sum=0.0f32;let mut weight=0.0f32;
  for offset in -7isize..=8{let at=center+offset;if at<0||at>=source.len() as isize{continue}
   let d=position-at as f32;let a=std::f32::consts::PI*d;
   let sinc=if d.abs()<0.00001{1.0}else{a.sin()/a};
   let window=if d.abs()<8.0{0.5+0.5*(a/8.0).cos()}else{0.0};
   let w=sinc*window;sum+=source[at as usize]*w;weight+=w;
  }
  if weight.abs()>0.00001{sum/weight}else{0.0}
 }).collect();
 // Match average energy while leaving headroom for sharp peaks.
 let energy=|x:&[f32]|(x.iter().map(|v|v*v).sum::<f32>()/x.len() as f32).sqrt();
 let measured=energy(&out);let target=energy(&source);let peak=out.iter().fold(0.0f32,|a,v|a.max(v.abs()));
 let gain=if measured>0.0&&peak>0.0{(target/measured).min(0.95/peak)}else{1.0};
 for sample in &mut out{*sample*=gain;}
 // Give the newly opened short-lived output a moment to settle before the
 // transient; otherwise its first audible samples can occasionally be lost.
 let mut padded=vec![0.0f32;1440];padded.extend(out);padded
}
fn selector_click(h:Host,gun:u32){
 static CLICKS:OnceLock<Vec<Vec<Vec<f32>>>>=OnceLock::new();
 static SEQUENCE:AtomicU64=AtomicU64::new(0);
 static LAST:AtomicU64=AtomicU64::new(5);
 let clicks=CLICKS.get_or_init(||[ClickKind::Pistol,ClickKind::Smg,ClickKind::Rifle,ClickKind::Heavy].iter().map(|&kind|(0..5).map(|v|click_samples(kind,v)).collect()).collect());
 // Vary the selection with timing and avoid the same sample twice in a row.
 let elapsed=UI_CLOCK.get_or_init(Instant::now).elapsed().as_nanos() as u64;
 let index=SEQUENCE.fetch_add(1,Ordering::Relaxed);
 let mixed=elapsed.wrapping_add(index.wrapping_mul(0x9e37_79b9_7f4a_7c15));
 let mut variation=((mixed ^ (mixed >> 23) ^ (mixed >> 41))%5) as usize;
 if LAST.load(Ordering::Relaxed)==variation as u64{variation=(variation+1)%5;}
 LAST.store(variation as u64,Ordering::Relaxed);
 let samples=&clicks[click_kind(gun) as usize][variation];
 ();
 if !h.audio().play_pcm(7,48_000,1,samples,SETTINGS.get().map_or(0.35,|s|s.click_volume)){h.log(LogLevel::Warn,"select-fire click audio could not play");}

}
enum WorkerTask{Click(u32),Save(PathBuf,HashMap<(u32,u32,u64,u64),Mode>)}
fn cycle_mode(h:Host,s:&mut State,target:Option<GunInstance>){if let (Some(owner),Some(item))=(s.character,target){let Some((_,burst))=weapon(item.gun)else{return};let mode=mode_for(s,Some(item)).next(burst);s.modes.insert((owner,item.gun,item.guid[0],item.guid[1]),mode);if let Some(sender)=&s.click_sender{let _=sender.send(WorkerTask::Click(item.gun));if sender.send(WorkerTask::Save(s.path.clone(),s.modes.clone())).is_err(){h.log(LogLevel::Warn,"Could not queue fire mode save");}}}}
#[derive(Clone)]
struct OverlaySnapshot {
 hud_allowed:bool,wheel:Option<bool>,badge_weapon:u32,badge_target:bool,badge_show_at:Instant,badge_hide_at:Option<Instant>,badge_hide_delay:f32,scene_blocked:bool,badge_clip:u32,badge_reserve:u32,law_values:Option<[u32;4]>,dispatch_near:bool,badge_mode:Mode,
 wheel_weapons:bool,keyboard_wheel_held:bool,previous_buttons:u32,wheel_opened_at:Instant,bumper_released_at:Option<Instant>,wheel_closed_at:Option<Instant>,icon_slots:[u32;8],wheel_modes:[Option<Mode>;8],
}
impl OverlaySnapshot { fn from_state(s:&State)->Self { Self {
 hud_allowed:s.hud_allowed,wheel:s.wheel,badge_weapon:s.badge_weapon,badge_target:s.badge_target,badge_show_at:s.badge_show_at,badge_hide_at:s.badge_hide_at,badge_hide_delay:s.badge_hide_delay,scene_blocked:s.scene_blocked,badge_clip:s.badge_clip,badge_reserve:s.badge_reserve,law_values:s.law_values,dispatch_near:s.incident_debug_last.is_some_and(|x|x[0]==1&&x[3]!=u64::MAX),badge_mode:mode_for(s,s.badge_instance),
 wheel_weapons:s.wheel_weapons,keyboard_wheel_held:s.keyboard_wheel_held,previous_buttons:s.previous_buttons,wheel_opened_at:s.wheel_opened_at,bumper_released_at:s.bumper_released_at,wheel_closed_at:s.wheel_closed_at,icon_slots:s.icon_slots,wheel_modes:std::array::from_fn(|i|wheel_instance(s,i,s.icon_slots[i]).map(|item|mode_for(s,Some(item)))),
} } }
// Preserve the last input filter while the script or overlay owns the state lock.
// Each bit is set only when the corresponding physical control was suppressed.
const PAD_BLOCK_RT:u64=1;const PAD_BLOCK_RB:u64=2;const PAD_BLOCK_RIGHT:u64=4;
fn apply_cached_pad_filter(p:&mut Pad,mask:u64){
 let original_buttons=p.buttons;
 if mask&PAD_BLOCK_RT!=0{p.right_trigger=0.0;}
 if mask&PAD_BLOCK_RB!=0{p.buttons&=!PAD_RIGHT_SHOULDER;}
 // A newly pressed chord belongs to the game/other mods, even if the last
 // unmodified input callback suppressed a plain D-pad tap.
 if mask&PAD_BLOCK_RIGHT!=0&&original_buttons&!(PAD_DPAD_RIGHT|PAD_LEFT_SHOULDER)==0{p.buttons&=!PAD_DPAD_RIGHT;}
}
fn wheel_capture_needed(wheel:Option<bool>,lb:bool,tab:bool,was_enabled:bool)->bool{lb||tab||wheel==Some(true)||(wheel.is_none()&&was_enabled)}
fn plain_selector_chord(buttons:u32,wheel:bool)->bool{
 let allowed=PAD_DPAD_RIGHT|if wheel{PAD_LEFT_SHOULDER}else{0};
 buttons&!allowed==0
}
fn is_first_connected_pad(slot:u32,mut is_connected:impl FnMut(u32)->bool)->bool{
 slot<4&&(0..slot).all(|i|!is_connected(i))
}
struct SelectFire{host:Host,state:Mutex<State>,overlay_cache:Mutex<Option<OverlaySnapshot>>,player_ready:AtomicBool,wheel_pad_held:AtomicBool,pad_block:AtomicU64,active_pad:AtomicU64,pad_reset:AtomicBool,click_worker:Mutex<Option<std::thread::JoinHandle<()>>>}
impl NativeMod for SelectFire{
 const HAS_GAMEPAD_LISTENER:bool=true; const HAS_KEY_LISTENER:bool=true; const HAS_MOUSE_LISTENER:bool=true; const HAS_OVERLAY:bool=true;
 fn init(h:Host)->Result<Self,String>{if !supported_title(h.title_timestamp(),h.title_image_size()){return Err("Select Fire: unsupported title build; no hooks installed".into())}let config=settings_text(Path::new(h.data_dir()),Path::new(h.mod_dir()));let _=SETTINGS.set(parse_settings(&config));for id in [PED,SELECTED,SHOOTING,IN_VEHICLE,CURRENT_GUID,CLIP_AMMO,GUID_AT_ATTACH,INV_OF_PED,INV_ITEM]{if !h.natives().exists(id){return Err(format!("native {id:x} unavailable"))}}if !setup_ui(h){return Err("weapon wheel hooks unavailable".to_string())}let path=Path::new(h.data_dir()).join("fire-modes-by-instance.txt");let modes=load(&path);let (click_sender,click_receiver)=std::sync::mpsc::channel();let click_worker=std::thread::spawn(move || {while let Ok(task)=click_receiver.recv(){match task{WorkerTask::Click(gun)=>selector_click(h,gun),WorkerTask::Save(path,modes)=>if let Err(e)=save(&path,&modes){h.log(LogLevel::Warn,&format!("Could not save fire mode: {e}"));}}}});h.log(LogLevel::Info,"Select Fire loaded.");Ok(Self{host:h,overlay_cache:Mutex::new(None),player_ready:AtomicBool::new(false),wheel_pad_held:AtomicBool::new(false),pad_block:AtomicU64::new(0),active_pad:AtomicU64::new(4),pad_reset:AtomicBool::new(false),state:Mutex::new(State{click_sender:Some(click_sender),wheel:None,previous_wheel:false,weapon:0,in_vehicle:true,driver:None,character:None,held_instance:None,badge_instance:None,slot_instances:[None;8],instances_at:Instant::now()-Duration::from_secs(1),trunk_context:false,tree_probe_done:false,label_last:None,counter_last:None,guid_at:Instant::now(),guid_last:String::new(),modes,path,previous_buttons:0,direct_down:None,direct_passthrough:false,bomb_possible:false,bomb_seen:false,a_down:None,pending_tap:None,hover:0,hover_instance:None,hover_slot:0,slot_since:Instant::now(),last_candidate:0,carried_check_at:Instant::now(),carried_for:0,badge_weapon:0,badge_clip:0,badge_reserve:0,badge_show_at:Instant::now(),badge_hide_at:None,badge_hide_delay:0.15,badge_target:false,hud_allowed:false,scene_blocked:false,law_at:Instant::now(),law_values:None,law_baseline:HashMap::new(),law_diff:None,law_heartbeat:Instant::now(),heat_debug_last:None,heat_debug_snapshot:HashMap::new(),incident_debug_last:None,projectile_at:Instant::now(),projectile_value:None,near_value:None,prompt_probe:None,prompt_controls_value:None,prompt_baseline:Vec::new(),prompt_diff:None,icons_at:Instant::now(),known_slots:[0;8],observed_slots:[false;8],preview_slot:0,preview_id:0,hud_at:Instant::now(),hud_seen:HashMap::new(),hud_roots_at:Instant::now(),hud_trace_start:None,hud_bytes_at:Instant::now(),hud_watch_at:Instant::now(),hud_watch_changes:0,hud_baseline:HashMap::new(),hud_diff:None,wheel_opened_at:Instant::now(),wheel_closed_at:None,bumper_released_at:None,wheel_weapons:false,keyboard_wheel_held:false,icon_slots:[0;8],vehicle_diag:None,vehicle_fire_held:false,vehicle_start_clip:None,vehicle_shots:0,vehicle_pad:None,rt_held:false,shots:0,shot_events:0,previous_shot:false,last_trigger_weapon:0,hand_probe_at:Instant::now()-Duration::from_secs(1),hand_probe_last:None,mouse_held:false,mouse_start_clip:None,mouse_shots:0,start:Instant::now(),clip:None,start_clip:None,blocked_logged:false}),click_worker:Mutex::new(Some(click_worker))})}
 fn shutdown(&self){self.player_ready.store(false,Ordering::Release);UI_WANTED.store(0,Ordering::Release);self.pad_block.store(0,Ordering::Release);MOUSE_KEY_BLOCK.store(0,Ordering::Release);self.state.lock().unwrap_or_else(|e|e.into_inner()).click_sender.take();if let Some(worker)=self.click_worker.lock().unwrap_or_else(|e|e.into_inner()).take(){let _=worker.join();}}
 fn tick(&self,_:u32,_:f64,ready:bool){
  self.player_ready.store(ready,Ordering::Release);
  if !ready{UI_WANTED.store(0,Ordering::Release);return}
  if !self.host.natives().on_script_thread(){return}
  let w=wheel(self.host);let p=unsafe{self.host.natives().call(PED,&[])}.unwrap_or([0,0]);if p==[0,0]{return}
  let weap=unsafe{self.host.natives().call(SELECTED,&[p[0],p[1]])}.unwrap_or([0,0])[0] as u32;
  let character=unsafe{self.host.natives().call::<2>(INV_OF_PED,&[p[0],p[1]])}.map(|v|v[0] as u32).filter(|v|matches!(v,0xc0000002|0xc0000003));
  let shot=unsafe{self.host.natives().call(SHOOTING,&[p[0],p[1]])}.unwrap_or([0,0])[0]&0xff!=0;
  let vehicle=unsafe{self.host.natives().call(IN_VEHICLE,&[p[0],p[1],0])}.map(|v: [u64; 2]|v[0]&0xff!=0);
  let driver=if vehicle==Some(true){let veh=unsafe{self.host.natives().call::<2>(PED_VEHICLE,&[p[0],p[1],0])};veh.filter(|v|*v!=[0,0]).and_then(|v|unsafe{self.host.natives().call::<2>(PED_IN_SEAT,&[v[0],v[1],u64::MAX])}).filter(|v|*v!=[0,0]).map(|seat|seat==p)}else{None};
  let clip=clip_count(self.host,p);let reserve=if weap!=0&&weapon(weap).is_some(){reserve_count(self.host,p)}else{None};let hud_allowed=gameplay_hud_allowed(self.host);let scene_blocked=native_flag(self.host,CINEMATIC_CAM)||native_flag(self.host,CINEMATIC_IDLE)||native_flag(self.host,CUTSCENE_ACTIVE);
  let Ok(mut s)=self.state.try_lock() else{return};let previous_slots=s.slot_instances;let previous_hud_weapon=s.weapon;
  let tab_held=self.host.input().is_key_down(0x09);let lb_held=self.wheel_pad_held.load(Ordering::Acquire);let gate=wheel_capture_needed(w,lb_held,tab_held,UI_WANTED.load(Ordering::Acquire)!=0)&&!UI_HOOK_FAILED.load(Ordering::Acquire);UI_WANTED.store(u64::from(gate),Ordering::Release);if tab_held!=s.keyboard_wheel_held{if tab_held{s.bumper_released_at=None;s.wheel_closed_at=None;}else if s.wheel==Some(true)&&s.wheel_weapons{s.bumper_released_at=Some(Instant::now());}s.keyboard_wheel_held=tab_held;}
  if character!=s.character{();s.character=character;s.held_instance=None;s.badge_instance=None;s.slot_instances=[None;8];s.tree_probe_done=false;s.known_slots=[0;8];s.icon_slots=[0;8];s.hover=0;s.carried_for=0;s.pending_tap=None;s.direct_down=None;}if s.instances_at.elapsed()>=Duration::from_millis(250)||weap!=s.weapon||current_guid(self.host,p,weap)!=s.held_instance.map(|item|item.guid){let (held,slots)=gun_snapshot(self.host,p,weap,&s.slot_instances);if held!=s.held_instance{s.shots=0;s.shot_events=0;s.start_clip=clip;s.vehicle_shots=0;s.vehicle_start_clip=clip;}s.held_instance=held;s.slot_instances=slots;s.instances_at=Instant::now();}let vd=(vehicle==Some(true),weap,shot,clip);if vd.0&&s.vehicle_diag!=Some(vd){();}s.vehicle_diag=Some(vd);if s.projectile_at.elapsed()>=Duration::from_secs(1){
   s.projectile_at=Instant::now();
   if let Some(v)=unsafe{self.host.natives().call::<2>(ENTITY_COORDS,&[p[0],p[1],1])}{
    let mut near=[u64::MAX;3];
    for (i,(radius,flag)) in [(1000f32,0u64),(1000f32,1u64),(100000f32,1u64)].iter().enumerate(){
     let args=[v[0],v[1],0x25eae03c,radius.to_bits() as u64,*flag];
     if let Some(result)=unsafe{self.host.natives().call::<2>(PROJECTILE_NEAR,&args)}{near[i]=result[0];}
    }
    if near[2]==1{s.bomb_possible=true;s.bomb_seen=true;}
    else if near[2]==0&&s.bomb_seen{s.bomb_possible=false;s.bomb_seen=false;}
    s.near_value=Some(near);
   }
  }
  if s.law_values.is_none()||s.law_at.elapsed()>=Duration::from_millis(150){
   s.law_at=Instant::now();
   s.law_values=law_probe(self.host,p);
   // Keep the two signals used to place the HUD badge near incident stars.
   let near=unsafe{self.host.natives().call::<2>(0x2C0DA863D96CBF7C,&[p[0],p[1]])}.map(|r|r[0]).unwrap_or(u64::MAX);
   let incident=unsafe{self.host.natives().call::<2>(0xC6083B9EAAA46238,&[p[0],p[1],0,0])}.map(|r|r[0]).unwrap_or(u64::MAX);
   s.incident_debug_last=Some([near,u64::MAX,u64::MAX,incident,u64::MAX]);
  }
  // Mark an attempted sticky throw immediately, before the once-per-second scan.
  if weap==0x25eae03c&&(shot||(s.rt_held&&!s.in_vehicle)){s.bomb_possible=true;}
  if vehicle==Some(true)&&s.vehicle_fire_held{if let (Some(start),Some(now))=(s.vehicle_start_clip,clip){if now<=start{s.vehicle_shots=s.vehicle_shots.max((start-now).min(255) as u8);}}if shot&&!s.previous_shot{s.vehicle_shots=s.vehicle_shots.max(1);}}
  if s.rt_held && clip!=s.clip {();}
  let mouse_down=MOUSE_FIRE_DOWN.load(Ordering::Acquire);
  if mouse_down&&!s.mouse_held{s.mouse_start_clip=clip;s.mouse_shots=0;();}
  if !mouse_down&&s.mouse_held{();s.mouse_start_clip=None;s.mouse_shots=0;}
  s.mouse_held=mouse_down;
  if mouse_down {if let (Some(start),Some(now))=(s.mouse_start_clip,clip){if now<=start{s.mouse_shots=s.mouse_shots.max((start-now).min(255) as u8);}}
   let limit=mode_for(&s,s.held_instance).limit();
   let should_block=limit>0&&s.mouse_shots>=limit&&w==Some(false)&&hud_allowed&&!scene_blocked&&weapon(weap).is_some();MOUSE_KEY_BLOCK.store(should_block as u64,Ordering::Release);

  }
  s.clip=clip;
  if s.rt_held && let (Some(start),Some(now))=(s.start_clip,clip) && now<=start {
   let spent=(start-now).min(u8::MAX as u32) as u8;
   if spent>s.shots {s.shots=spent;();}
  }
  if scene_blocked!=s.scene_blocked{();s.scene_blocked=scene_blocked;}
  if previous_hud_weapon!=0&&weap==0{();}
  let badge_target=hud_allowed&&!scene_blocked&&w.is_some()&&vehicle.is_some()&&weapon(weap).is_some()&&s.held_instance.is_some()&&clip.is_some()&&reserve.is_some();
  if badge_target{if !s.badge_target||s.badge_weapon!=weap{s.badge_show_at=Instant::now();}s.badge_weapon=weap;s.badge_instance=s.held_instance;s.badge_clip=clip.unwrap_or(0);s.badge_reserve=displayed_reserve(reserve.unwrap_or(0),s.badge_clip);s.badge_hide_at=None;}else if s.badge_target{let held=s.badge_instance;let longarm=held.is_some_and(|item|[4usize,6].iter().any(|&i|previous_slots[i]==Some(item)));let other_longarm=held.is_some_and(|item|[4usize,6].iter().filter_map(|&i|previous_slots[i]).any(|other|other!=item));let hand_item=unsafe{self.host.natives().call::<2>(0x2F6EB4591092CCC0,&[p[0],p[1]])}.map(|r|r[0]&0xff!=0);let carrying=unsafe{self.host.natives().call::<2>(0xB0D3D66927F932D5,&[p[0],p[1]])}.map(|r|r!=[0,0]);s.badge_hide_delay=if !scene_blocked&&vehicle==Some(false)&&weap==0&&longarm&&(!other_longarm||hand_item==Some(true)||carrying==Some(true)){0.65}else{0.15};();s.badge_hide_at=Some(Instant::now());}s.badge_target=badge_target;s.hud_allowed=hud_allowed;
  if driver!=s.driver{();s.driver=driver;}
  let was_open=s.previous_wheel;UI_EQUIPPED.store(weap as u64,Ordering::Release);s.wheel=w;s.weapon=weap;s.in_vehicle=vehicle.unwrap_or(true);s.previous_wheel=w==Some(true);
  if w==Some(true){if !was_open{s.trunk_context=false;s.wheel_opened_at=Instant::now();s.wheel_closed_at=None;}let ui_focus=UI_FOCUS.load(Ordering::Acquire);if ui_focus!=u64::MAX{s.wheel_weapons=ui_focus>>32==0;}if !was_open||s.icons_at.elapsed()>Duration::from_secs(1){let fresh=carried_wheel_slots(self.host,p);if !was_open{();}let refreshed=confirmed_icon_slots(&s.known_slots,&fresh,weap);if !was_open{s.icon_slots=refreshed;s.observed_slots=[false;8];s.preview_slot=0;s.preview_id=0;}else{for i in 0..8{if !s.observed_slots[i]{s.icon_slots[i]=refreshed[i];}}}s.icons_at=Instant::now();}let snapshot=UI_RESULT.load(Ordering::Acquire);let candidate=snapshot as u32;let slot=((snapshot>>32)&0xff) as u8;if slot!=s.hover_slot||candidate!=s.last_candidate{
    // Focused wheel tiles can cycle through storage guns without changing slots.
    // Clear the old image immediately, including when the new label is unsupported.
    if (1..=8).contains(&slot){let idx=slot as usize-1;if s.icon_slots[idx]!=candidate{s.icon_slots[idx]=0;}s.observed_slots[idx]=true;}
    s.preview_slot=0;s.preview_id=0;
    ();s.hover_slot=slot;s.last_candidate=candidate;s.slot_since=Instant::now();}
   if candidate!=s.carried_for||s.carried_check_at.elapsed()>Duration::from_secs(1){s.carried_for=if candidate!=0&&is_carried(self.host,p,candidate){candidate}else{0};s.carried_check_at=Instant::now();}
   if let Ok(c)=UI_ITEM_COUNTERS.try_lock(){if let Some((f,_,_,_,total))=*c{if storage_wheel_candidate(vehicle,candidate,slot,f,total){s.trunk_context=true;}}}
   s.hover_instance=if candidate!=0&&candidate==s.carried_for&&s.slot_since.elapsed()>=Duration::from_millis(350)&&(1..=8).contains(&slot){wheel_instance(&s,(slot-1) as usize,candidate)}else{None};s.hover=if s.hover_instance.is_some(){candidate}else{0};
   if (1..=8).contains(&slot)&&candidate!=0&&s.slot_since.elapsed()>=Duration::from_millis(350){let idx=(slot-1) as usize;
    // A name confirmed by the wheel can be shown while browsing trunk storage,
    // but only carried items may be used for the A-button mode control below.
    s.icon_slots[idx]=candidate;s.preview_slot=slot;s.preview_id=candidate;
    if s.hover!=0{let selected=s.hover;s.known_slots[idx]=selected;}
   }
  }else{s.hover=0;s.hover_instance=None;s.hover_slot=0;s.last_candidate=0;s.a_down=None;s.pending_tap=None;if was_open&&w==Some(false){s.wheel_closed_at=Some(s.bumper_released_at.unwrap_or_else(Instant::now));UI_RESULT.store(0,Ordering::Release);UI_FOCUS.store(u64::MAX,Ordering::Release);UI_INITIAL_ALLOWED.store(false,Ordering::Release);UI_LEFT_AT.store(0,Ordering::Release);}}
  if let Some((slot,deadline))=s.pending_tap {let f=UI_FOCUS.load(Ordering::Acquire);let current=if f>>32==0&&(f as u32)<8{f as u8+1}else{0};if Instant::now()>deadline||w!=Some(true)||current!=slot{s.pending_tap=None;}else if s.hover!=0&&s.hover_slot==slot&&(UI_RESULT.load(Ordering::Acquire) as u32)==s.hover{let target=s.hover_instance;s.pending_tap=None;cycle_mode(self.host,&mut s,target);}}
  if s.last_trigger_weapon!=weap {s.shots=0;s.shot_events=0;s.previous_shot=shot;s.last_trigger_weapon=weap;}
  if s.rt_held&&shot&&!s.previous_shot&&!s.in_vehicle&&w==Some(false)&&weapon(weap).is_some(){s.shot_events=s.shot_events.saturating_add(1);s.shots=s.shots.max(s.shot_events);();}
  s.previous_shot=shot;

 }
 fn overlay(&self,o:&Overlay){
  // The script tick can stop during loading: inspect the title's live loading
  // flag here as well, so a cached weapon badge cannot leak onto the screen.
  let loading=rd::<u32>(self.host,self.host.title_base()+0x07453ed0).map_or(true,|v|v!=0);
  if !self.player_ready.load(Ordering::Acquire)||loading||!gameplay_hud_allowed(self.host){return}
  let fresh=self.state.try_lock().ok().map(|state|OverlaySnapshot::from_state(&state));
  let s={let Ok(mut cache)=self.overlay_cache.lock() else{return};if let Some(snapshot)=fresh{*cache=Some(snapshot);}let Some(snapshot)=cache.as_ref() else{return};snapshot.clone()};
  // Approximation only: numeric sizing and drawn-weapon state, not the
  // engine's actual ammo-HUD layout/alpha. Kept in the isolated test build.
  if s.hud_allowed&&s.wheel.is_some()&&s.badge_weapon!=0{
   let opacity=if s.badge_target{(s.badge_show_at.elapsed().as_secs_f32()/0.25).clamp(0.0,1.0)}else if let Some(t)=s.badge_hide_at{fade_after_delay(t.elapsed().as_secs_f32(),if s.scene_blocked{0.0}else{s.badge_hide_delay},0.5)}else{0.0};
   if opacity>0.0{let h=o.height;let radius=0.013*h;let number_width=((digits(s.badge_clip)+digits(s.badge_reserve)) as f32*0.014*h)+0.012*h;let cx=o.width-0.035*h-number_width-radius-0.020*h;let heat=LAW_HEAT_BYTE.load(Ordering::Acquire);let stars=hud_should_shift(s.law_values,heat,s.dispatch_near);let cy=(0.039+if stars{0.068}else{0.0})*h;draw_badge(o,s.badge_mode,cx,cy,radius,opacity,false);}

  }
  if !s.wheel_weapons{return}
  let fade=if s.wheel==Some(true)&&(s.previous_buttons&PAD_LEFT_SHOULDER!=0||s.keyboard_wheel_held){(s.wheel_opened_at.elapsed().as_secs_f32()/0.25).clamp(0.0,1.0)}else if let Some(closed)=s.bumper_released_at.or(s.wheel_closed_at){(1.0-closed.elapsed().as_secs_f32()/0.18).clamp(0.0,1.0)}else{0.0};if fade<=0.0{return}
  // Script focus runs clockwise from the top; geometry below is
  // counter-clockwise from the right.
  const SLOTS:[(f32,f32);8]=[(0.269,0.0),(0.214,-0.149),(0.0,-0.250),(-0.214,-0.149),(-0.269,0.0),(-0.214,0.150),(0.0,0.252),(0.214,0.150)];
  const FOCUS_TO_POSITION:[usize;8]=[2,1,0,7,6,5,4,3];
  for (slot,&id) in s.icon_slots.iter().enumerate(){if weapon(id).is_none(){continue}let(dx,dy)=SLOTS[FOCUS_TO_POSITION[slot]];let h=o.height;let cx=o.width*0.5+(-0.0013+dx-0.0875+0.016)*h;let cy=(0.5-0.0124+dy-0.056+0.014)*h;let radius=0.0125*h;
   if let Some(mode)=s.wheel_modes[slot]{draw_badge(o,mode,cx,cy,radius,fade,true);}
  }
 }
 fn on_mouse(&self,buttons:u8,_dx:i32,_dy:i32,_wheel:i32)->bool {let down=buttons&1!=0;MOUSE_FIRE_DOWN.store(down,Ordering::Release);if !down{MOUSE_KEY_BLOCK.store(0,Ordering::Release);}false}
 fn on_key(&self,vk:u8,down:bool,repeats:u16,modifiers:u8)->bool {
  if vk==0x09&&down&&self.player_ready.load(Ordering::Acquire)&&!UI_HOOK_FAILED.load(Ordering::Acquire){UI_WANTED.store(1,Ordering::Release);}
  if vk!=SETTINGS.get().map_or(b'T',|s|s.keyboard_key)||!down||modifiers!=0{return false}
  let Ok(mut s)=self.state.try_lock()else{return false};
  if !s.hud_allowed||s.scene_blocked{return false}
  if s.wheel==Some(true)&&s.wheel_weapons {
   let f=UI_FOCUS.load(Ordering::Acquire);
   let slot=if f>>32==0&&(f as u32)<8{f as u8+1}else{0};
   if slot==0||s.trunk_context{return false}
   if repeats==0 {if s.hover!=0&&s.hover_slot==slot&&(UI_RESULT.load(Ordering::Acquire) as u32)==s.hover {let target=s.hover_instance;cycle_mode(self.host,&mut s,target);}else{s.pending_tap=Some((slot,Instant::now()+Duration::from_millis(850)));}}
   return true
  }
  if s.wheel==Some(false)&&(!s.in_vehicle||s.driver.is_some())&&weapon(s.weapon).is_some()&&s.held_instance.is_some(){
   if repeats==0{let target=s.held_instance;cycle_mode(self.host,&mut s,target);();}
   return true
  }
  false
 }
 fn on_gamepad(&self,slot:u32,connected:bool,p:&mut Pad)->u32{
  if slot>=4{return 0}
  let slot=slot as u64;
  if connected&&self.active_pad.load(Ordering::Acquire)==4 {
   if !is_first_connected_pad(slot as u32,|i|self.host.input().pad_state(i).is_some()){return 0}
   let _=self.active_pad.compare_exchange(4,slot,Ordering::AcqRel,Ordering::Acquire);
  }
  if self.active_pad.load(Ordering::Acquire)!=slot{return 0}
  self.wheel_pad_held.store(connected&&p.buttons&PAD_LEFT_SHOULDER!=0,Ordering::Release);
  if connected&&p.buttons&PAD_LEFT_SHOULDER!=0&&self.player_ready.load(Ordering::Acquire)&&!UI_HOOK_FAILED.load(Ordering::Acquire){UI_WANTED.store(1,Ordering::Release);}
  if !connected{self.pad_block.store(0,Ordering::Release);self.pad_reset.store(true,Ordering::Release);self.active_pad.store(4,Ordering::Release);}
  let Ok(mut s)=self.state.try_lock()else{if connected{apply_cached_pad_filter(p,self.pad_block.load(Ordering::Acquire));}return 0};
  if self.pad_reset.swap(false,Ordering::AcqRel){s.previous_buttons=0;s.direct_down=None;s.direct_passthrough=false;s.vehicle_fire_held=false;s.vehicle_start_clip=None;s.vehicle_shots=0;s.a_down=None;s.pending_tap=None;s.rt_held=false;s.shots=0;s.shot_events=0;}
  if !connected{return 0}
  let b=p.buttons;let physical_rt=p.right_trigger;let wheel_chord=plain_selector_chord(b,true);if s.in_vehicle{let diag=(b,(p.left_trigger*10.0).round() as u8,(p.right_trigger*10.0).round() as u8);if s.vehicle_pad!=Some(diag){();s.vehicle_pad=Some(diag);}}else{s.vehicle_pad=None;}let was_lb=s.previous_buttons&PAD_LEFT_SHOULDER!=0;let lb_now=b&PAD_LEFT_SHOULDER!=0;
  if lb_now&&!was_lb{s.bumper_released_at=None;s.wheel_closed_at=None;UI_INITIAL_ALLOWED.store(true,Ordering::Release);}else if was_lb&&!lb_now{s.bumper_released_at=if s.wheel==Some(true)&&s.wheel_weapons{Some(Instant::now())}else{None};}
  if !lb_now||p.right_x.abs()>0.30||p.right_y.abs()>0.30||p.left_trigger>0.25||p.right_trigger>0.25{UI_INITIAL_ALLOWED.store(false,Ordering::Release);}
  let was_a=s.previous_buttons&PAD_DPAD_RIGHT!=0;let a=b&PAD_DPAD_RIGHT!=0;let lb=b&PAD_LEFT_SHOULDER!=0;
  if a&&!was_a&&lb&&wheel_chord&&s.wheel==Some(true){();let f=UI_FOCUS.load(Ordering::Acquire);let slot=if f>>32==0&&(f as u32)<8{f as u8+1}else{0};s.a_down=Some((Instant::now(),s.hover,slot));}
  if !a&&was_a{if let Some((t,target,slot))=s.a_down.take(){if lb&&wheel_chord&&s.wheel==Some(true)&&t.elapsed()<=Duration::from_millis(350)&&slot!=0 {let f=UI_FOCUS.load(Ordering::Acquire);let current=if f>>32==0&&(f as u32)<8{f as u8+1}else{0};if slot==current {if target!=0&&target==s.hover&&(UI_RESULT.load(Ordering::Acquire) as u32)==target{let instance=s.hover_instance;cycle_mode(self.host,&mut s,instance);}else{s.pending_tap=Some((slot,Instant::now()+Duration::from_millis(850)));}}}}}
  if lb&&wheel_chord&&s.wheel==Some(true){p.buttons &= !PAD_DPAD_RIGHT;}
  if !wheel_chord{s.a_down=None;s.pending_tap=None;}
  // A short D-pad-right tap changes the drawn weapon only if the wide owned-
  // projectile query succeeded and no sticky throw is pending. Holding it is
  // passed to the game for partner controls; vehicle signals are untouched.
  let right_now=b&PAD_DPAD_RIGHT!=0;let right_was=s.previous_buttons&PAD_DPAD_RIGHT!=0;
  if s.in_vehicle&&s.driver==Some(false)&&s.weapon==0x25eae03c&&(p.right_trigger>0.25||b&PAD_RIGHT_SHOULDER!=0){s.bomb_possible=true;}
  let safe=detonation_clear(s.near_value,s.bomb_possible);
  let eligible=plain_selector_chord(b,false)&&!lb&&s.wheel==Some(false)&&(!s.in_vehicle||s.driver==Some(false))&&s.hud_allowed&&!s.scene_blocked&&weapon(s.weapon).is_some();
  if right_now&&!right_was&&eligible&&safe{if let Some(item)=s.held_instance{s.direct_down=Some((Instant::now(),item));s.direct_passthrough=false;}}
  if let Some((started,target))=s.direct_down{
   if right_now {
    if !eligible||!safe||s.held_instance!=Some(target)||started.elapsed()>Duration::from_millis(350){s.direct_down=None;s.direct_passthrough=true;}
    else if started.elapsed()<Duration::from_millis(150){p.buttons&=!PAD_DPAD_RIGHT;}
   } else {s.direct_down=None;if eligible&&safe&&s.held_instance==Some(target)&&started.elapsed()<=Duration::from_millis(350){cycle_mode(self.host,&mut s,Some(target));();}}
  }
  if !right_now{s.direct_passthrough=false;}
  let fire_in_car=s.in_vehicle&&match s.driver{Some(true)=>b&PAD_RIGHT_SHOULDER!=0,Some(false)=>p.right_trigger>0.25||(b&PAD_RIGHT_SHOULDER!=0),None=>false};
  if fire_in_car&&!s.vehicle_fire_held{s.vehicle_start_clip=s.clip;s.vehicle_shots=0;}
  if !fire_in_car{s.vehicle_start_clip=None;s.vehicle_shots=0;}
  s.vehicle_fire_held=fire_in_car;
  if fire_in_car&&s.wheel==Some(false)&&weapon(s.weapon).is_some(){let limit=mode_for(&s,s.held_instance).limit();if limit>0&&s.vehicle_shots>=limit{if s.driver==Some(true){p.buttons &= !PAD_RIGHT_SHOULDER;}else if s.driver==Some(false){p.right_trigger=0.0;p.buttons &= !PAD_RIGHT_SHOULDER;}}}
  s.previous_buttons=b;let held=p.right_trigger>0.25;
  if held!=s.rt_held {();if held{s.blocked_logged=false;s.start_clip=s.clip;}else{s.start_clip=None;}}
  if !held{s.shots=0;s.shot_events=0;}s.rt_held=held;
  let mode=mode_for(&s,s.held_instance);let limit=mode.limit();
  if held&&limit>0&&s.shots>=limit&&!s.in_vehicle&&s.wheel==Some(false)&&weapon(s.weapon).is_some(){if !s.blocked_logged{();s.blocked_logged=true;}p.right_trigger=0.0;}
  let mut mask=0;if physical_rt>0.25&&p.right_trigger==0.0{mask|=PAD_BLOCK_RT;}if b&PAD_RIGHT_SHOULDER!=0&&p.buttons&PAD_RIGHT_SHOULDER==0{mask|=PAD_BLOCK_RB;}if b&PAD_DPAD_RIGHT!=0&&p.buttons&PAD_DPAD_RIGHT==0{mask|=PAD_BLOCK_RIGHT;}self.pad_block.store(mask,Ordering::Release);
  0
 }
}
declare_mod!(SelectFire);
#[cfg(test)]mod tests{use super::*;
 #[test]fn wheel_capture_gate_tracks_open_and_input(){assert!(!wheel_capture_needed(Some(false),false,false,true));assert!(wheel_capture_needed(Some(false),true,false,false));assert!(wheel_capture_needed(Some(false),false,true,false));assert!(wheel_capture_needed(Some(true),false,false,false));assert!(wheel_capture_needed(None,false,false,true));assert!(!wheel_capture_needed(None,false,false,false));}
 #[test]fn chooses_first_connected_controller_in_any_supported_slot(){assert!(is_first_connected_pad(0,|_|false));assert!(is_first_connected_pad(2,|_|false));assert!(!is_first_connected_pad(2,|i|i==1));assert!(!is_first_connected_pad(4,|_|false));}
 #[test]fn cached_pad_filter_keeps_trigger_and_vehicle_shoulder_blocked_during_contention(){let mut pad=Pad{buttons:PAD_RIGHT_SHOULDER,right_trigger:1.0,..Default::default()};apply_cached_pad_filter(&mut pad,PAD_BLOCK_RT|PAD_BLOCK_RB);assert_eq!(pad.right_trigger,0.0);assert_eq!(pad.buttons&PAD_RIGHT_SHOULDER,0);}
 #[test]fn selector_chords_do_not_consume_other_shortcuts(){use pengvin_mod::input::PAD_RIGHT_THUMB;assert!(plain_selector_chord(PAD_DPAD_RIGHT,false));assert!(plain_selector_chord(PAD_LEFT_SHOULDER|PAD_DPAD_RIGHT,true));assert!(!plain_selector_chord(PAD_RIGHT_SHOULDER|PAD_DPAD_RIGHT,false));assert!(!plain_selector_chord(PAD_RIGHT_THUMB|PAD_DPAD_RIGHT,false));assert!(!plain_selector_chord(PAD_LEFT_SHOULDER|PAD_RIGHT_SHOULDER|PAD_DPAD_RIGHT,true));let mut pad=Pad{buttons:PAD_RIGHT_SHOULDER|PAD_DPAD_RIGHT,..Default::default()};apply_cached_pad_filter(&mut pad,PAD_BLOCK_RIGHT);assert_ne!(pad.buttons&PAD_DPAD_RIGHT,0);}
 #[test]fn seated_wheel_is_not_mistaken_for_trunk(){assert!(!storage_wheel_candidate(Some(true),0x58a6daa2,1,0,12));assert!(storage_wheel_candidate(Some(false),0x58a6daa2,1,0,12));assert!(storage_wheel_candidate(None,0x58a6daa2,1,0,12));assert!(!storage_wheel_candidate(Some(false),0x58a6daa2,1,0,1));assert!(!storage_wheel_candidate(Some(false),0x58a6daa2,1,u32::MAX,12));}

 #[test]fn title_build_guard_rejects_unknown_metadata(){assert!(supported_title(SUPPORTED_TITLE_TIMESTAMP,SUPPORTED_TITLE_IMAGE_SIZE));assert!(!supported_title(0,SUPPORTED_TITLE_IMAGE_SIZE));assert!(!supported_title(SUPPORTED_TITLE_TIMESTAMP,0));assert!(!supported_title(SUPPORTED_TITLE_TIMESTAMP+1,SUPPORTED_TITLE_IMAGE_SIZE));}
 #[test]fn hook_register_reads_fail_closed(){
  use pengvin_mod::{Utf8,hooks::MemoryApi};
  unsafe extern "C" fn reject(_:usize,_:*mut u8,_:usize)->bool{false}
  unsafe extern "C" fn write(_:usize,_:*const u8,_:usize)->bool{false}
  extern "C" fn readable(_:usize,_:usize)->bool{false}
  unsafe extern "C" fn pattern(_:usize,_:usize,_:Utf8)->usize{0}
  unsafe extern "C" fn call(_:usize,_:*const u64,_:usize,_:*mut u64,_:*mut u32)->bool{false}
  extern "C" fn tls()->usize{0} extern "C" fn tid()->u32{0}
  let mem=Memory::new(MemoryApi{read:reject,write,is_readable:readable,find_pattern:pattern,call_win64:call,title_tls_block:tls,win32_tid:tid});
  assert_eq!(read_hook_register(mem,std::ptr::null(),0),None);
  assert_eq!(read_hook_register(mem,0x10000usize as *const Regs,std::mem::offset_of!(Regs,rax)),None);
  assert_eq!(read_hook_register(mem,usize::MAX as *const Regs,std::mem::offset_of!(Regs,rax)),None);
  assert_eq!(read_hook_register(mem,0x10000usize as *const Regs,std::mem::size_of::<Regs>()),None);
 }
 #[test]fn hook_wrappers_accept_null_arguments(){unsafe{filter_mouse_fire(0,std::ptr::null_mut());capture_law_component(0,std::ptr::null_mut());capture_wheel(0,std::ptr::null_mut());}}
 #[test]fn icon_sizes_cover_common_resolutions(){for size in [18,19,27,28,36,37,54,56]{let index=icon_size_index(size).expect("common resolution icon");assert_eq!(sized_icons::SIZES[index],size);}assert_eq!(icon_size_index(15),None);assert_eq!(icon_size_index(129),None);assert_eq!(sized_icons::SIZES[icon_size_index(38).unwrap()],37);}
 #[test]fn settings_migration_preserves_existing_values(){let root=std::env::temp_dir().join(format!("select-fire-config-{}",std::process::id()));let _=std::fs::remove_dir_all(&root);let data=root.join("data");let install=root.join("mod");std::fs::create_dir_all(&install).unwrap();std::fs::write(install.join("select-fire.ini"),"[general]\nkeyboard_key = L\n").unwrap();assert_eq!(parse_settings(&settings_text(&data,&install)).keyboard_key,b'L');std::fs::write(install.join("select-fire.ini"),"[general]\nkeyboard_key = P\n").unwrap();assert_eq!(parse_settings(&settings_text(&data,&install)).keyboard_key,b'L');std::fs::write(data.join("select-fire.ini"),"[general]\nkeyboard_key = Q\n").unwrap();assert_eq!(parse_settings(&settings_text(&data,&install)).keyboard_key,b'Q');std::fs::remove_dir_all(root).unwrap();}
 #[test]fn settings_parse_and_validate(){let s=parse_settings("[general]\nkeyboard_key = l\nclick_volume = 20\n[weapons]\n0x298d4e30 = semi\n0x9b877501 = off\n0x12345678 = burst\n");assert_eq!(s.keyboard_key,b'L');assert_eq!(s.click_volume,0.2);assert_eq!(s.weapons.get(&0x298d4e30),Some(&WeaponPolicy::Semi));assert_eq!(s.weapons.get(&0x9b877501),Some(&WeaponPolicy::Off));assert!(!s.weapons.contains_key(&0x12345678));let s=parse_settings("[general]\nkeyboard_key=ALT+T\nclick_volume=101\n");assert_eq!(s.keyboard_key,b'T');assert_eq!(s.click_volume,0.35);}
 #[test]fn wheel_instance_must_match_and_is_disabled_when_browsing_storage(){let a=GunInstance{gun:0x298d4e30,guid:[11,12]};let b=GunInstance{gun:0x298d4e30,guid:[21,22]};assert_eq!(resolve_slot_instance(false,Some(a),a.gun),Some(a));assert_eq!(resolve_slot_instance(false,Some(b),b.gun),Some(b));assert_eq!(resolve_slot_instance(false,Some(a),0x5dd5e66d),None);assert_eq!(resolve_slot_instance(true,Some(a),a.gun),None);}
 #[test]fn unique_gun_identity_rejects_duplicates_and_storage(){let a=GunInstance{gun:1,guid:[1,2]};let b=GunInstance{gun:1,guid:[3,4]};let c=GunInstance{gun:2,guid:[5,6]};let mut slots=[None;8];slots[4]=Some(a);slots[6]=Some(c);assert_eq!(unique_instance(false,1,&slots,None),Some(a));assert_eq!(unique_instance(false,1,&slots,Some(a)),Some(a));assert_eq!(unique_instance(false,1,&slots,Some(b)),None);assert_eq!(unique_instance(true,1,&slots,None),None);}
 #[test]fn selector_sounds_have_categories_and_variations(){assert_eq!(click_kind(0x58a6daa2),ClickKind::Pistol);assert_eq!(click_kind(0x9b877501),ClickKind::Smg);assert_eq!(click_kind(0x298d4e30),ClickKind::Rifle);assert_eq!(click_kind(0xf2fb85f4),ClickKind::Heavy);let a=click_samples(ClickKind::Rifle,0);let b=click_samples(ClickKind::Rifle,1);assert_ne!(a,b);assert!(a.iter().all(|v|v.is_finite()&&v.abs()<=1.0));}
 #[test]fn detonation_guard_fails_closed(){assert!(!detonation_clear(None,false));assert!(!detonation_clear(Some([0,0,u64::MAX]),false));assert!(!detonation_clear(Some([0,0,1]),false));assert!(!detonation_clear(Some([0,0,0]),true));assert!(detonation_clear(Some([0,0,0]),false));}
 #[test]fn icon_slots_follow_confirmed_names(){let mut known=[0;8];known[4]=11;known[6]=22;let mut carried=[0;8];carried[4]=22;carried[6]=11;assert_eq!(confirmed_icon_slots(&known,&carried,0),known);carried[6]=0;let out=confirmed_icon_slots(&known,&carried,11);assert_eq!((out[4],out[6]),(11,22));let out=confirmed_icon_slots(&known,&carried,0);assert_eq!((out[4],out[6]),(0,22));}
 #[test]fn brief_focus_return(){let snap=(7u64<<32)|0x5dd5e66d;assert_eq!(restore_brief_return(snap,6,0,1100,1000,0x5dd5e66d),snap);assert_eq!(restore_brief_return(snap,5,0,1100,1000,0x5dd5e66d),0);assert_eq!(restore_brief_return(snap,6,0,1200,1000,0x5dd5e66d),0);assert_eq!(restore_brief_return(snap,6,0,1100,1000,0),0);assert_eq!(restore_brief_return(snap,6,1,1100,1000,0x5dd5e66d),0);}
 #[test]fn hud_fade_delay(){assert_eq!(fade_after_delay(0.1,0.15,0.5),1.0);assert!((fade_after_delay(0.4,0.15,0.5)-0.5).abs()<0.0001);assert_eq!(fade_after_delay(0.7,0.15,0.5),0.0);}
 #[test]fn ammo_display_reserve(){assert_eq!(displayed_reserve(200,200),0);assert_eq!(displayed_reserve(40,40),0);assert_eq!(displayed_reserve(300,40),260);assert_eq!(displayed_reserve(10,20),0);}
 #[test]fn heat_stars_shift_hud(){assert!(!hud_should_shift(Some([0,0,0,0]),0,false));assert!(!hud_should_shift(Some([0,0,0,0]),u64::MAX,false));assert!(!hud_should_shift(Some([0,0,0,0]),0x10,false));assert!(hud_should_shift(Some([0,0,0,0]),0x08,false));assert!(hud_should_shift(Some([1,0,0,0]),0,false));assert!(hud_should_shift(Some([0,0,0,0]),0,true));}
 #[test]fn ammo_digit_width(){assert_eq!(digits(0),1);assert_eq!(digits(9),1);assert_eq!(digits(10),2);assert_eq!(digits(9999),4);}
 #[test]fn label_lookup(){assert_eq!(name_weapon("~COLOR_COLLECTIBLE_UNIQUE~Raul's Heist 556~s~"),Some(0x298d4e30));assert_eq!(name_weapon("~COLOR_COLLECTIBLE_UNIQUE~Guardia Brothers VF5~s~"),Some(0x9b877501));assert_eq!(name_weapon("unknown"),None);}
 #[test]fn weapon_scope(){assert!(weapon(0x298d4e30).is_some());assert!(weapon(0x9b877501).is_some());assert!(weapon(0xe685e32f).is_none());assert!(weapon(0x1cdd313e).is_none());assert!(weapon(0).is_none());}
 #[test]fn mode_cycles(){assert_eq!(Mode::Auto.next(false),Mode::Semi);assert_eq!(Mode::Semi.next(false),Mode::Auto);assert_eq!(Mode::Semi.next(true),Mode::Burst);assert_eq!(Mode::Burst.next(true),Mode::Auto);}
 #[test]fn persisted_modes(){let p=std::env::temp_dir().join(format!("select-fire-test-{}",std::process::id()));let mut a=HashMap::new();a.insert((0xc0000003,0x298d4e30,1,2),Mode::Burst);a.insert((0xc0000003,0x298d4e30,3,4),Mode::Semi);a.insert((0xc0000002,0x298d4e30,1,2),Mode::Auto);save(&p,&a).unwrap();assert_eq!(load(&p),a);std::fs::remove_file(p).unwrap();}
}
